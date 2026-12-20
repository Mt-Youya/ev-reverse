//! Pure-Rust S3/R2 SigV4 client, automatic proxy routing, multipart upload, and ETag verification.

mod etag;
mod multipart;
mod sigv4;

use anyhow::{anyhow, bail, Context, Result};
use reqwest::{header::HeaderName, Method};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use url::Url;

pub use etag::{
    md5_hex, multipart_etag, parse_complete_multipart_xml, parse_create_multipart_xml,
    parse_list_multipart_uploads_xml, parse_list_parts_xml, parse_list_xml, parse_rfc3339_utc_secs,
    verify_etag, verify_file_etag, MultipartUpload, UploadedPart,
};
pub use sigv4::{amz_date_now, hmac_sha256, sha256_hex, sigv4_headers};

use sigv4::aws_percent_encode;

pub const DEFAULT_BUCKET: &str = "cyrus-media-private";
pub const DEFAULT_PART_SIZE: usize = 8 * 1024 * 1024;
pub const DEFAULT_PART_CONCURRENCY: usize = 8;
pub const DEFAULT_LOCAL_PROXY: &str = "http://127.0.0.1:7897";
pub(super) const MAX_PUT_ATTEMPTS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum R2Route {
    Direct,
    Proxy(String),
}

impl R2Route {
    pub fn label(&self) -> String {
        match self {
            Self::Direct => "direct".to_string(),
            Self::Proxy(url) => format!("proxy {url}"),
        }
    }
}

/// Resolve the R2 network route following `R2_PROXY` (`direct` | URL | auto-probe 127.0.0.1:7897).
pub fn resolve_r2_route(
    env_proxy: Option<&str>,
    probe_local_proxy: impl FnOnce() -> bool,
) -> R2Route {
    let trimmed = env_proxy.map(str::trim).unwrap_or("");
    if trimmed.eq_ignore_ascii_case("direct") {
        return R2Route::Direct;
    }
    if !trimmed.is_empty() {
        return R2Route::Proxy(trimmed.to_string());
    }
    if probe_local_proxy() {
        R2Route::Proxy(DEFAULT_LOCAL_PROXY.to_string())
    } else {
        R2Route::Direct
    }
}

fn local_proxy_listening() -> bool {
    let addr: SocketAddr = "127.0.0.1:7897".parse().expect("valid loopback addr");
    TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_ok()
}

fn cred_from_manager(name: &str) -> Option<String> {
    let reader = Path::new("build").join("CredRead.exe");
    if !reader.is_file() {
        return None;
    }
    let out = Command::new(reader)
        .arg(format!("cf-evmedia-r2_{name}"))
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[derive(Debug, Clone)]
pub struct R2Config {
    pub endpoint: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub bucket: String,
    pub region: String,
    pub max_concurrency: usize,
    pub route: R2Route,
}

impl R2Config {
    pub fn from_env() -> Result<Self> {
        let endpoint = match std::env::var("R2_ENDPOINT") {
            Ok(ep) if !ep.trim().is_empty() => ep.trim().trim_end_matches('/').to_string(),
            _ => format!(
                "https://{}.r2.cloudflarestorage.com",
                std::env::var("R2_ACCOUNT_ID")
                    .context("missing R2_ENDPOINT or R2_ACCOUNT_ID")?
                    .trim()
            ),
        };
        let access_key_id = std::env::var("R2_ACCESS_KEY_ID")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| cred_from_manager("ACCESS_KEY_ID"))
            .context("missing R2_ACCESS_KEY_ID")?;
        let secret_access_key = std::env::var("R2_SECRET_ACCESS_KEY")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| cred_from_manager("SECRET_ACCESS_KEY"))
            .context("missing R2_SECRET_ACCESS_KEY")?;
        let env_proxy = std::env::var("R2_PROXY").ok();
        let route = resolve_r2_route(env_proxy.as_deref(), local_proxy_listening);
        Ok(Self {
            endpoint,
            access_key_id,
            secret_access_key,
            bucket: std::env::var("R2_BUCKET")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| DEFAULT_BUCKET.to_string()),
            region: std::env::var("R2_REGION")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "auto".to_string()),
            max_concurrency: 2,
            route,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct R2Object {
    pub key: String,
    pub size: u64,
    pub etag: String,
    pub last_modified: Option<String>,
}

#[derive(Clone)]
pub struct R2Client {
    config: R2Config,
    http: reqwest::Client,
    pub(super) permits: Arc<Semaphore>,
}

impl R2Client {
    pub fn new(config: R2Config) -> Result<Self> {
        let mut builder = reqwest::Client::builder()
            .timeout(Duration::from_secs(600))
            .no_proxy();
        if let R2Route::Proxy(ref proxy_url) = config.route {
            builder = builder.proxy(
                reqwest::Proxy::all(proxy_url)
                    .with_context(|| format!("invalid R2 proxy URL: {proxy_url}"))?,
            );
        }
        let http = builder.build()?;
        let permits = Arc::new(Semaphore::new(config.max_concurrency.max(1)));
        Ok(Self {
            config,
            http,
            permits,
        })
    }

    pub fn route_label(&self) -> String {
        self.config.route.label()
    }

    pub(super) fn object_url(&self, key: Option<&str>) -> Result<Url> {
        let base = format!(
            "{}/{}",
            self.config.endpoint.trim_end_matches('/'),
            aws_percent_encode(&self.config.bucket, true)
        );
        let full = match key {
            Some(k) => format!(
                "{base}/{}",
                aws_percent_encode(k.trim_start_matches('/'), false)
            ),
            None => base,
        };
        Url::parse(&full).with_context(|| format!("invalid R2 URL: {full}"))
    }

    pub(super) async fn send_signed(
        &self,
        method: Method,
        url: Url,
        body: Vec<u8>,
        extra: &[(&str, &str)],
    ) -> Result<reqwest::Response> {
        let headers = sigv4_headers(
            method.as_str(),
            &url,
            &sha256_hex(&body),
            &amz_date_now(),
            &self.config.region,
            "s3",
            &self.config.access_key_id,
            &self.config.secret_access_key,
            extra,
        )?;
        let mut req = self.http.request(method, url).body(body);
        for (k, v) in headers {
            req = req.header(HeaderName::from_bytes(k.as_bytes())?, v);
        }
        req.send().await.context("R2 HTTP request failed")
    }

    pub async fn list_objects(&self, prefix: &str) -> Result<Vec<R2Object>> {
        let (mut out, mut token) = (Vec::new(), None::<String>);
        loop {
            let mut url = self.object_url(None)?;
            {
                let mut pairs = url.query_pairs_mut();
                pairs
                    .append_pair("list-type", "2")
                    .append_pair("max-keys", "1000");
                if !prefix.is_empty() {
                    pairs.append_pair("prefix", prefix);
                }
                if let Some(ref t) = token {
                    pairs.append_pair("continuation-token", t);
                }
            }
            let resp = self.send_signed(Method::GET, url, Vec::new(), &[]).await?;
            let (status, text) = (resp.status(), resp.text().await?);
            if !status.is_success() {
                bail!("R2 list_objects failed ({status}): {text}");
            }
            let (mut page, next) = parse_list_xml(&text);
            out.append(&mut page);
            match next {
                Some(t) if !t.is_empty() => token = Some(t),
                _ => break,
            }
        }
        Ok(out)
    }

    pub async fn head_object(&self, key: &str) -> Result<Option<R2Object>> {
        let resp = self
            .send_signed(Method::HEAD, self.object_url(Some(key))?, Vec::new(), &[])
            .await?;
        if resp.status().as_u16() == 404 {
            return Ok(None);
        }
        if !resp.status().is_success() {
            bail!("R2 head_object({key}) failed: {}", resp.status());
        }
        let size = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let etag = resp
            .headers()
            .get("etag")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim_matches('"')
            .to_string();
        let last_modified = resp
            .headers()
            .get("last-modified")
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        Ok(Some(R2Object {
            key: key.to_string(),
            size,
            etag,
            last_modified,
        }))
    }

    pub async fn put_object(&self, key: &str, bytes: Vec<u8>) -> Result<String> {
        let _permit = self
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| anyhow!("R2 semaphore closed"))?;
        let mut last_err = None;
        for attempt in 1..=MAX_PUT_ATTEMPTS {
            let url = self.object_url(Some(key))?;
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
                        "R2 put_object({key}) HTTP {}: {}",
                        resp.status(),
                        resp.text().await.unwrap_or_default()
                    ))
                }
                Err(err) => last_err = Some(err),
            }
            if attempt < MAX_PUT_ATTEMPTS {
                tokio::time::sleep(Duration::from_secs(2 * attempt as u64)).await;
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow!("R2 put_object({key}) failed")))
    }

    pub async fn copy_object(&self, src_key: &str, dst_key: &str) -> Result<()> {
        let copy_src = format!(
            "/{}/{}",
            aws_percent_encode(&self.config.bucket, true),
            aws_percent_encode(src_key.trim_start_matches('/'), false)
        );
        let resp = self
            .send_signed(
                Method::PUT,
                self.object_url(Some(dst_key))?,
                Vec::new(),
                &[("x-amz-copy-source", &copy_src)],
            )
            .await?;
        if !resp.status().is_success() {
            bail!(
                "R2 copy_object({src_key} -> {dst_key}) failed ({}): {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            );
        }
        Ok(())
    }

    pub async fn delete_object(&self, key: &str) -> Result<()> {
        let resp = self
            .send_signed(Method::DELETE, self.object_url(Some(key))?, Vec::new(), &[])
            .await?;
        if !resp.status().is_success() && resp.status().as_u16() != 404 {
            bail!(
                "R2 delete_object({key}) failed ({}): {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            );
        }
        Ok(())
    }
}
