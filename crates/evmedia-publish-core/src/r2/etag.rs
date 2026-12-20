//! S3/R2 XML parsers (listing + multipart), RFC3339 timestamp parser, and ETag verification.

use super::R2Object;
use md5::{Digest, Md5};
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultipartUpload {
    pub key: String,
    pub upload_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadedPart {
    pub part_number: u32,
    pub size: u64,
    pub etag: String,
    pub last_modified: Option<String>,
}

fn xml_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

pub(super) fn extract_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(&xml[start..end])
}

pub fn parse_list_xml(xml: &str) -> (Vec<R2Object>, Option<String>) {
    let (mut out, mut rest) = (Vec::new(), xml);
    while let Some(start) = rest.find("<Contents>") {
        let after = &rest[start + 10..];
        let Some(end) = after.find("</Contents>") else {
            break;
        };
        let blk = &after[..end];
        if let (Some(k), Some(sz), Some(et)) = (
            extract_tag(blk, "Key"),
            extract_tag(blk, "Size"),
            extract_tag(blk, "ETag"),
        ) {
            out.push(R2Object {
                key: xml_unescape(k),
                size: sz.trim().parse().unwrap_or(0),
                etag: xml_unescape(et).trim_matches('"').to_string(),
                last_modified: extract_tag(blk, "LastModified").map(|s| s.trim().to_string()),
            });
        }
        rest = &after[end + 11..];
    }
    let next = (extract_tag(xml, "IsTruncated") == Some("true"))
        .then(|| extract_tag(xml, "NextContinuationToken").map(xml_unescape))
        .flatten();
    (out, next)
}

pub fn parse_create_multipart_xml(xml: &str) -> Option<String> {
    extract_tag(xml, "UploadId").map(|s| xml_unescape(s.trim()))
}

pub fn parse_complete_multipart_xml(xml: &str) -> Option<String> {
    extract_tag(xml, "ETag").map(|s| xml_unescape(s.trim()).trim_matches('"').to_string())
}

pub fn parse_list_multipart_uploads_xml(xml: &str) -> Vec<MultipartUpload> {
    let (mut out, mut rest) = (Vec::new(), xml);
    while let Some(start) = rest.find("<Upload>") {
        let after = &rest[start + 8..];
        let Some(end) = after.find("</Upload>") else {
            break;
        };
        let blk = &after[..end];
        if let (Some(k), Some(id)) = (extract_tag(blk, "Key"), extract_tag(blk, "UploadId")) {
            out.push(MultipartUpload {
                key: xml_unescape(k.trim()),
                upload_id: xml_unescape(id.trim()),
            });
        }
        rest = &after[end + 9..];
    }
    out
}

pub fn parse_list_parts_xml(xml: &str) -> (Vec<UploadedPart>, Option<u32>) {
    let (mut out, mut rest) = (Vec::new(), xml);
    while let Some(start) = rest.find("<Part>") {
        let after = &rest[start + 6..];
        let Some(end) = after.find("</Part>") else {
            break;
        };
        let blk = &after[..end];
        if let (Some(num), Some(sz)) = (extract_tag(blk, "PartNumber"), extract_tag(blk, "Size")) {
            if let Ok(part_number) = num.trim().parse::<u32>() {
                out.push(UploadedPart {
                    part_number,
                    size: sz.trim().parse().unwrap_or(0),
                    etag: extract_tag(blk, "ETag")
                        .map(|s| xml_unescape(s.trim()).trim_matches('"').to_string())
                        .unwrap_or_default(),
                    last_modified: extract_tag(blk, "LastModified").map(|s| s.trim().to_string()),
                });
            }
        }
        rest = &after[end + 7..];
    }
    let next = (extract_tag(xml, "IsTruncated") == Some("true"))
        .then(|| {
            extract_tag(xml, "NextPartNumberMarker").and_then(|s| s.trim().parse::<u32>().ok())
        })
        .flatten();
    (out, next)
}

/// Parse an S3 RFC3339 UTC timestamp (`YYYY-MM-DDTHH:MM:SS[.fff]Z`) into Unix epoch seconds.
pub fn parse_rfc3339_utc_secs(ts: &str) -> Option<i64> {
    let clean = ts.trim().strip_suffix('Z')?;
    let (date, time_raw) = clean.split_once('T')?;
    let time = time_raw.split('.').next()?;
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    let mut t = time.split(':');
    let hour: i64 = t.next()?.parse().ok()?;
    let min: i64 = t.next()?.parse().ok()?;
    let sec: i64 = t.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + day as u64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe as i64 - 719_468;
    Some(days * 86_400 + hour * 3600 + min * 60 + sec)
}

pub fn md5_hex(data: &[u8]) -> String {
    hex::encode(Md5::digest(data))
}

pub fn multipart_etag(data: &[u8], part_size: usize) -> String {
    let mut joined = Md5::new();
    let mut parts = 0usize;
    for chunk in data.chunks(part_size.max(1)) {
        joined.update(Md5::digest(chunk));
        parts += 1;
    }
    format!("{}-{parts}", hex::encode(joined.finalize()))
}

/// Verify `local_bytes` against an R2 ETag (single-part MD5 or multipart `<md5>-<parts>`).
pub fn verify_etag(local_bytes: &[u8], etag: &str, part_size: usize) -> bool {
    let clean = etag.trim().trim_matches('"');
    if clean.is_empty() || clean.ends_with('-') {
        return false;
    }
    if clean.contains('-') {
        multipart_etag(local_bytes, part_size).eq_ignore_ascii_case(clean)
    } else {
        md5_hex(local_bytes).eq_ignore_ascii_case(clean)
    }
}

/// Stream a file from disk to verify size + single-part/multipart ETag without loading it into RAM.
pub fn verify_file_etag(
    path: &Path,
    expected_size: u64,
    etag: &str,
    part_size: usize,
) -> std::io::Result<bool> {
    if std::fs::metadata(path)?.len() != expected_size {
        return Ok(false);
    }
    let clean = etag.trim().trim_matches('"');
    if clean.is_empty() || clean.ends_with('-') {
        return Ok(false);
    }
    let mut file = std::fs::File::open(path)?;
    if clean.contains('-') {
        let chunk_size = part_size.max(1);
        let (mut buf, mut joined, mut parts) = (vec![0u8; chunk_size], Md5::new(), 0usize);
        loop {
            let mut filled = 0;
            while filled < chunk_size {
                let n = file.read(&mut buf[filled..])?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            if filled == 0 {
                break;
            }
            joined.update(Md5::digest(&buf[..filled]));
            parts += 1;
        }
        Ok(format!("{}-{parts}", hex::encode(joined.finalize())).eq_ignore_ascii_case(clean))
    } else {
        let (mut hasher, mut buf) = (Md5::new(), vec![0u8; 4 * 1024 * 1024]);
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hex::encode(hasher.finalize()).eq_ignore_ascii_case(clean))
    }
}
