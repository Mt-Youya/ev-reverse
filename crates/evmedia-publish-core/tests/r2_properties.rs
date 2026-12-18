//! Property-based tests for R2 SigV4 signing and single/multipart ETag verification.

use evmedia_publish_core::r2::{
    hmac_sha256, md5_hex, multipart_etag, sigv4_headers, verify_etag, DEFAULT_PART_SIZE,
};
use std::path::Path;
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
    // Case 1
    let key1 = [0x0bu8; 20];
    assert_eq!(
        hex::encode(hmac_sha256(&key1, b"Hi There")),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
    // Case 2
    assert_eq!(
        hex::encode(hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
    // Case 3
    let key3 = [0xaau8; 20];
    let data3 = [0xddu8; 50];
    assert_eq!(
        hex::encode(hmac_sha256(&key3, &data3)),
        "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe"
    );
    // Case 4
    let key4 = hex::decode("0102030405060708090a0b0c0d0e0f10111213141516171819").unwrap();
    let data4 = [0xcdu8; 50];
    assert_eq!(
        hex::encode(hmac_sha256(&key4, &data4)),
        "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b"
    );
    // Case 6 (key > 64 bytes)
    let key6 = [0xaau8; 131];
    assert_eq!(
        hex::encode(hmac_sha256(
            &key6,
            b"Test Using Larger Than Block-Size Key - Hash Key First"
        )),
        "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
    );
    // Case 7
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
    let _ = Path::new("ok");
}
