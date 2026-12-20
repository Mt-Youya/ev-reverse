//! S3/R2 Multipart upload, concurrent streaming part upload, and in-flight upload management.

use super::etag::{
    parse_complete_multipart_xml, parse_create_multipart_xml, parse_list_multipart_uploads_xml,
    parse_list_parts_xml, MultipartUpload, UploadedPart,
};
use super::{R2Client, DEFAULT_PART_CONCURRENCY, DEFAULT_PART_SIZE, MAX_PUT_ATTEMPTS};
use anyhow::{anyhow, bail, Context, Result};
use reqwest::Method;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::sync::Semaphore;

impl R2Client {
    pub async fn create_multipart_upload(&self, key: &str) -> Result<String> {
        let mut url = self.object_url(Some(key))?;
        url.query_pairs_mut().append_pair("uploads", "");
        let resp = self.send_signed(Method::POST, url, Vec::new(), &[]).await?;
        let (status, text) = (resp.status(), resp.text().await?);
        if !status.is_success() {
            bail!("R2 create_multipart_upload({key}) failed ({status}): {text}");
        }
        parse_create_multipart_xml(&text)
            .ok_or_else(|| anyhow!("R2 create_multipart_upload({key}) missing UploadId: {text}"))
    }

    pub async fn upload_part(
        &self,
        key: &str,
        upload_id: &str,
        part_number: u32,
        bytes: Vec<u8>,
    ) -> Result<String> {
        let mut last_err = None;
        for attempt in 1..=MAX_PUT_ATTEMPTS {
            let mut url = self.object_url(Some(key))?;
            {
                let mut pairs = url.query_pairs_mut();
                pairs
                    .append_pair("partNumber", &part_number.to_string())
                    .append_pair("uploadId", upload_id);
            }
            match self.send_signed(Method::PUT, url, bytes.clone(), &[]).await {
                Ok(resp) if resp.status().is_success() => {
                    return Ok(resp
                        .headers()
                        .get("etag")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("")
                        .trim_matches('"')
                        .to_string());
                }
                Ok(resp) => {
                    last_err = Some(anyhow!(
                        "R2 upload_part({key} #{part_number}) HTTP {}: {}",
                        resp.status(),
                        resp.text().await.unwrap_or_default()
                    ));
                }
                Err(err) => last_err = Some(err),
            }
            if attempt < MAX_PUT_ATTEMPTS {
                tokio::time::sleep(Duration::from_secs(2 * attempt as u64)).await;
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("R2 upload_part({key} #{part_number}) failed")))
    }

    pub async fn complete_multipart_upload(
        &self,
        key: &str,
        upload_id: &str,
        parts: &[(u32, String)],
    ) -> Result<String> {
        let mut sorted = parts.to_vec();
        sorted.sort_by_key(|(n, _)| *n);
        let mut xml = String::from("<CompleteMultipartUpload>");
        for (num, etag) in &sorted {
            let clean = etag.trim_matches('"');
            xml.push_str(&format!(
                "<Part><PartNumber>{num}</PartNumber><ETag>\"{clean}\"</ETag></Part>"
            ));
        }
        xml.push_str("</CompleteMultipartUpload>");

        let mut url = self.object_url(Some(key))?;
        url.query_pairs_mut().append_pair("uploadId", upload_id);
        let resp = self
            .send_signed(
                Method::POST,
                url,
                xml.into_bytes(),
                &[("content-type", "application/xml")],
            )
            .await?;
        let (status, text) = (resp.status(), resp.text().await?);
        if !status.is_success() {
            bail!("R2 complete_multipart_upload({key}) failed ({status}): {text}");
        }
        Ok(parse_complete_multipart_xml(&text).unwrap_or_default())
    }

    pub async fn abort_multipart_upload(&self, key: &str, upload_id: &str) -> Result<()> {
        let mut url = self.object_url(Some(key))?;
        url.query_pairs_mut().append_pair("uploadId", upload_id);
        let resp = self
            .send_signed(Method::DELETE, url, Vec::new(), &[])
            .await?;
        if !resp.status().is_success() && resp.status().as_u16() != 404 {
            bail!(
                "R2 abort_multipart_upload({key}) failed ({}): {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            );
        }
        Ok(())
    }

    pub async fn list_multipart_uploads(&self, prefix: &str) -> Result<Vec<MultipartUpload>> {
        let mut url = self.object_url(None)?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("uploads", "");
            if !prefix.is_empty() {
                pairs.append_pair("prefix", prefix);
            }
        }
        let resp = self.send_signed(Method::GET, url, Vec::new(), &[]).await?;
        let (status, text) = (resp.status(), resp.text().await?);
        if !status.is_success() {
            bail!("R2 list_multipart_uploads failed ({status}): {text}");
        }
        Ok(parse_list_multipart_uploads_xml(&text))
    }

    pub async fn list_parts(&self, key: &str, upload_id: &str) -> Result<Vec<UploadedPart>> {
        let (mut out, mut marker) = (Vec::new(), None::<u32>);
        loop {
            let mut url = self.object_url(Some(key))?;
            {
                let mut pairs = url.query_pairs_mut();
                pairs.append_pair("uploadId", upload_id);
                if let Some(m) = marker {
                    pairs.append_pair("part-number-marker", &m.to_string());
                }
            }
            let resp = self.send_signed(Method::GET, url, Vec::new(), &[]).await?;
            let (status, text) = (resp.status(), resp.text().await?);
            if status.as_u16() == 404 {
                return Ok(Vec::new());
            }
            if !status.is_success() {
                bail!("R2 list_parts({key}) failed ({status}): {text}");
            }
            let (mut page, next) = parse_list_parts_xml(&text);
            out.append(&mut page);
            match next {
                Some(m) => marker = Some(m),
                None => break,
            }
        }
        Ok(out)
    }

    /// Stream a file from disk to R2, switching automatically to concurrent multipart upload when
    /// the file exceeds `part_size` (defaults to 8 MiB / 8 concurrent part uploads).
    pub async fn upload_file(
        &self,
        path: &Path,
        key: &str,
        part_size: usize,
        part_concurrency: usize,
    ) -> Result<String> {
        let chunk_size = if part_size == 0 {
            DEFAULT_PART_SIZE
        } else {
            part_size
        };
        let meta = tokio::fs::metadata(path)
            .await
            .with_context(|| format!("failed to stat {}", path.display()))?;
        if meta.len() <= chunk_size as u64 {
            let bytes = tokio::fs::read(path)
                .await
                .with_context(|| format!("failed to read {}", path.display()))?;
            return self.put_object(key, bytes).await;
        }

        let _obj_permit = self
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| anyhow!("R2 semaphore closed"))?;
        let upload_id = self.create_multipart_upload(key).await?;
        let concurrency = part_concurrency.clamp(1, DEFAULT_PART_CONCURRENCY * 4);
        let part_sem = Arc::new(Semaphore::new(concurrency));

        let mut file = tokio::fs::File::open(path)
            .await
            .with_context(|| format!("failed to open {}", path.display()))?;
        let mut handles = Vec::new();
        let mut part_number = 0u32;

        let upload_result: Result<Vec<(u32, String)>> = async {
            loop {
                let mut buf = vec![0u8; chunk_size];
                let mut filled = 0usize;
                while filled < chunk_size {
                    let n = file.read(&mut buf[filled..]).await?;
                    if n == 0 {
                        break;
                    }
                    filled += n;
                }
                if filled == 0 {
                    break;
                }
                buf.truncate(filled);
                part_number += 1;
                let permit = part_sem
                    .clone()
                    .acquire_owned()
                    .await
                    .map_err(|_| anyhow!("part semaphore closed"))?;
                let client = self.clone();
                let key_owned = key.to_string();
                let uid = upload_id.clone();
                let num = part_number;
                handles.push(tokio::spawn(async move {
                    let _permit = permit;
                    let etag = client.upload_part(&key_owned, &uid, num, buf).await?;
                    Ok::<(u32, String), anyhow::Error>((num, etag))
                }));
            }

            let mut completed = Vec::with_capacity(handles.len());
            for handle in handles {
                let part = handle
                    .await
                    .map_err(|e| anyhow!("multipart worker panicked: {e}"))??;
                completed.push(part);
            }
            Ok(completed)
        }
        .await;

        match upload_result {
            Ok(parts) => {
                match self
                    .complete_multipart_upload(key, &upload_id, &parts)
                    .await
                {
                    Ok(etag) => Ok(etag),
                    Err(err) => {
                        let _ = self.abort_multipart_upload(key, &upload_id).await;
                        Err(err)
                    }
                }
            }
            Err(err) => {
                let _ = self.abort_multipart_upload(key, &upload_id).await;
                Err(err)
            }
        }
    }
}
