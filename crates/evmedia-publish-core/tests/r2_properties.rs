//! Property-based and end-to-end mock HTTP tests for R2 SigV4 signing, proxy routing,
//! XML parsers, single/multipart ETag verification, and streaming multipart upload.

use evmedia_publish_core::r2::{
    hmac_sha256, md5_hex, multipart_etag, parse_create_multipart_xml,
    parse_list_multipart_uploads_xml, parse_list_parts_xml, parse_list_xml, parse_rfc3339_utc_secs,
    resolve_r2_route, sigv4_headers, verify_etag, R2Client, R2Config, R2Route, DEFAULT_PART_SIZE,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next_u64() as u8).collect()
    }
}

/// RFC 4231 HMAC-SHA256 test vectors (Cases 1, 2, 3, 4, 6, 7) + SigV4 header determinism.
#[test]
fn prop_hmac_sha256_rfc4231_and_sigv4() {
    let key1 = [0x0bu8; 20];
    assert_eq!(
        hex::encode(hmac_sha256(&key1, b"Hi There")),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
    assert_eq!(
        hex::encode(hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    let key3 = [0xaau8; 20];
    let data3 = [0xddu8; 50];
    assert_eq!(
        hex::encode(hmac_sha256(&key3, &data3)),
        "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
    );
    let key4 = hex::decode("0102030405060708090a0b0c0d0e0f10111213141516171819").unwrap();
    let data4 = [0xcdu8; 50];
    assert_eq!(
        hex::encode(hmac_sha256(&key4, &data4)),
        "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b"
    );
    let key6 = [0xaau8; 131];
    assert_eq!(
        hex::encode(hmac_sha256(
            &key6,
            b"Test Using Larger Than Block-Size Key - Hash Key First"
        )),
        "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
    );
    assert_eq!(
        hex::encode(hmac_sha256(
            &key6,
            b"This is a test using a larger than block-size key and a larger than block-size data. The key needs to be hashed before being used by the HMAC algorithm."
        )),
        "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2"
    );

    let url =
        Url::parse("https://example.r2.cloudflarestorage.com/bucket/key?list-type=2").unwrap();
    let h1 = sigv4_headers(
        "GET",
        &url,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "20261218T000000Z",
        "auto",
        "s3",
        "AKID",
        "SECRET",
        &[],
    )
    .unwrap();
    let h2 = sigv4_headers(
        "GET",
        &url,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "20261218T000000Z",
        "auto",
        "s3",
        "AKID",
        "SECRET",
        &[],
    )
    .unwrap();
    assert_eq!(h1, h2);
    assert!(h1[0]
        .1
        .starts_with("AWS4-HMAC-SHA256 Credential=AKID/20261218/auto/s3/aws4_request,"));
}

/// R2 ETag verification for both single-part MD5 and multipart `<md5>-<parts>` ETags.
#[test]
fn prop_r2_etag_single_and_multipart() {
    let mut rng = Rng::new(0x5232_e7a6_1234_5678);
    for _ in 0..40 {
        let len = 1 + rng.usize(4096);
        let data = rng.bytes(len);
        let part_size = 64 + rng.usize(512);

        let single = md5_hex(&data);
        let multi = multipart_etag(&data, part_size);
        assert!(verify_etag(&data, &single, DEFAULT_PART_SIZE));
        assert!(verify_etag(
            &data,
            &format!("\"{single}\""),
            DEFAULT_PART_SIZE
        ));
        assert!(verify_etag(&data, &multi, part_size));
        assert!(verify_etag(&data, &format!("\"{multi}\""), part_size));
        assert!(!verify_etag(&data, "", part_size));
        assert!(!verify_etag(&data, "deadbeef-", part_size));

        let mut mutated = data.clone();
        mutated[0] ^= 0x01;
        assert!(!verify_etag(&mutated, &single, DEFAULT_PART_SIZE));
        assert!(!verify_etag(&mutated, &multi, part_size));
    }
}

#[test]
fn r2_route_resolution_and_xml_parsers() {
    assert_eq!(resolve_r2_route(Some("direct"), || true), R2Route::Direct);
    assert_eq!(
        resolve_r2_route(Some("http://127.0.0.1:9000"), || false),
        R2Route::Proxy("http://127.0.0.1:9000".to_string())
    );
    assert_eq!(
        resolve_r2_route(None, || true),
        R2Route::Proxy("http://127.0.0.1:7897".to_string())
    );
    assert_eq!(resolve_r2_route(None, || false), R2Route::Direct);

    let list_xml = r#"<ListBucketResult><Contents><Key>videos/a.mp4</Key><LastModified>2026-12-18T08:30:12.000Z</LastModified><ETag>&quot;abc&quot;</ETag><Size>42</Size></Contents></ListBucketResult>"#;
    let (objs, next) = parse_list_xml(list_xml);
    assert!(next.is_none());
    assert_eq!(objs.len(), 1);
    assert_eq!(
        objs[0].last_modified.as_deref(),
        Some("2026-12-18T08:30:12.000Z")
    );
    assert_eq!(parse_rfc3339_utc_secs("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(
        parse_rfc3339_utc_secs("2026-12-18T08:30:12.000Z"),
        Some(1_797_582_612)
    );

    assert_eq!(
        parse_create_multipart_xml("<InitiateMultipartUploadResult><UploadId>up-123</UploadId></InitiateMultipartUploadResult>"),
        Some("up-123".to_string())
    );
    let ups = parse_list_multipart_uploads_xml(
        "<ListMultipartUploadsResult><Upload><Key>videos/a.mp4</Key><UploadId>up-1</UploadId></Upload></ListMultipartUploadsResult>",
    );
    assert_eq!(ups.len(), 1);
    assert_eq!(ups[0].upload_id, "up-1");

    let (parts, marker) = parse_list_parts_xml(
        "<ListPartsResult><IsTruncated>false</IsTruncated><Part><PartNumber>1</PartNumber><LastModified>2026-12-18T08:00:00Z</LastModified><ETag>\"e1\"</ETag><Size>8388608</Size></Part></ListPartsResult>",
    );
    assert!(marker.is_none());
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].size, 8_388_608);
}

async fn read_http_request(stream: &mut tokio::net::TcpStream) -> (String, String, Vec<u8>) {
    let mut raw = Vec::new();
    let mut tmp = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut tmp).await.unwrap();
        if n == 0 {
            return (String::new(), String::new(), Vec::new());
        }
        raw.extend_from_slice(&tmp[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }
    let head = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let first = head.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("").to_string();
    let content_len: usize = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);
    while raw.len() < header_end + content_len {
        let n = stream.read(&mut tmp).await.unwrap();
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&tmp[..n]);
    }
    (
        method,
        target,
        raw[header_end..header_end + content_len].to_vec(),
    )
}

/// End-to-end streaming multipart upload against a local mock S3 HTTP server.
#[tokio::test]
async fn multipart_upload_streams_parts_and_completes_matching_etag() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let received_parts: Arc<Mutex<BTreeMap<u32, Vec<u8>>>> = Arc::new(Mutex::new(BTreeMap::new()));
    let parts_clone = Arc::clone(&received_parts);

    let server = tokio::spawn(async move {
        for _ in 0..5 {
            let (mut stream, _) = listener.accept().await.unwrap();
            let parts_map = Arc::clone(&parts_clone);
            tokio::spawn(async move {
                let (method, target, body) = read_http_request(&mut stream).await;
                let resp = if method == "POST" && target.contains("uploads=") {
                    let xml = "<InitiateMultipartUploadResult><UploadId>uid-42</UploadId></InitiateMultipartUploadResult>";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{xml}",
                        xml.len()
                    )
                } else if method == "PUT" && target.contains("partNumber=") {
                    let num: u32 = target
                        .split("partNumber=")
                        .nth(1)
                        .unwrap()
                        .split('&')
                        .next()
                        .unwrap()
                        .parse()
                        .unwrap();
                    let etag = md5_hex(&body);
                    parts_map.lock().unwrap().insert(num, body);
                    format!("HTTP/1.1 200 OK\r\nETag: \"{etag}\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                } else if method == "POST" && target.contains("uploadId=uid-42") {
                    let xml = "<CompleteMultipartUploadResult><ETag>\"final-3\"</ETag></CompleteMultipartUploadResult>";
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{xml}",
                        xml.len()
                    )
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                };
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    let dir = std::env::temp_dir().join(format!("evmedia_mpu_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let payload: Vec<u8> = (0..2500u32).map(|i| (i % 251) as u8).collect();
    let file_path = dir.join("lesson.mp4");
    std::fs::write(&file_path, &payload).unwrap();

    let client = R2Client::new(R2Config {
        endpoint: format!("http://{addr}"),
        access_key_id: "AK".to_string(),
        secret_access_key: "SK".to_string(),
        bucket: "test-bucket".to_string(),
        region: "auto".to_string(),
        max_concurrency: 2,
        route: R2Route::Direct,
    })
    .unwrap();

    let etag = client
        .upload_file(&file_path, "videos/test/lesson.mp4", 1024, 3)
        .await
        .unwrap();
    assert_eq!(etag, "final-3");
    let _ = server.await;

    let guard = received_parts.lock().unwrap();
    assert_eq!(guard.len(), 3);
    let mut reassembled = Vec::new();
    for part in guard.values() {
        reassembled.extend_from_slice(part);
    }
    assert_eq!(reassembled, payload);
    let _ = std::fs::remove_dir_all(&dir);
}
