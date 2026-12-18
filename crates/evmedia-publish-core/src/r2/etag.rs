//! S3/R2 XML listing parser and single/multipart MD5 ETag verification.

use super::R2Object;
use md5::{Digest, Md5};
use std::io::Read;
use std::path::Path;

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
            });
        }
        rest = &after[end + 11..];
    }
    let next = (extract_tag(xml, "IsTruncated") == Some("true"))
        .then(|| extract_tag(xml, "NextContinuationToken").map(xml_unescape))
        .flatten();
    (out, next)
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
