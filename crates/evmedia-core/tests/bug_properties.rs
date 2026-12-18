//! Property-based tests derived from every historical bug fix and core algebraic invariant
//! in `evmedia-core`. Uses a deterministic xorshift64* PRNG with zero external dependencies.

use aes::{Aes128, Aes256};
use base64::{engine::general_purpose::STANDARD, Engine};
use ecb::cipher::{
    block_padding::{NoPadding, Pkcs7},
    BlockEncryptMut, KeyInit,
};
use evmedia_core::{
    crypto::{
        decrypt, hex_lower, is_hex32, key_from_hex, key_from_text, key_from_tk, mask_from_filename,
        md5_hex, schedule_to_key, HEAP_FILL,
    },
    decode::{decode_segment, EvSegment},
    evs_manifest::Descriptor,
    keyscan::{opens, PROBE_BYTES},
    playlist::{summarize, Playlist, PlaylistEntry},
    vod::Vod,
};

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
    fn hex32(&mut self) -> String {
        let mut bytes = [0u8; 16];
        for chunk in bytes.as_chunks_mut::<8>().0 {
            chunk.copy_from_slice(&self.next_u64().to_le_bytes());
        }
        hex::encode(bytes)
    }
    fn segment_name(&mut self) -> String {
        let account = 100_000 + self.usize(900_000);
        let h = self.hex32();
        format!(
            "{account}-{}-{}-{}-{}-{}.ts",
            &h[0..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..32]
        )
    }
}

fn make_ts(rng: &mut Rng, packets: usize) -> Vec<u8> {
    let mut plain = vec![0u8; packets * 188];
    for p in 0..packets {
        let base = p * 188;
        plain[base] = 0x47;
        plain[base + 1] = 0x40;
        plain[base + 2] = (p & 0x1f) as u8;
        // Valid adaptation_field_control in {1, 2, 3}
        let afc = ((rng.usize(3) + 1) as u8) << 4;
        plain[base + 3] = afc | (p as u8 & 0x0f);
        for b in &mut plain[base + 4..base + 188] {
            *b = rng.next_u64() as u8;
        }
    }
    plain
}

fn encrypt_ts(plain: &[u8], key: &[u8; 32], mask: &[u8; 16]) -> Vec<u8> {
    let pad = (16 - (plain.len() % 16)) % 16;
    let mut buf = Vec::with_capacity(plain.len() + pad);
    buf.extend_from_slice(plain);
    buf.resize(plain.len() + pad, b'#');
    ecb::Encryptor::<Aes256>::new_from_slice(key)
        .unwrap()
        .encrypt_padded_mut::<NoPadding>(&mut buf, plain.len() + pad)
        .unwrap();
    for (i, b) in buf.iter_mut().enumerate() {
        *b ^= mask[i % 16];
    }
    buf
}

fn xtime(v: u8) -> u8 {
    (v << 1) ^ if v & 0x80 != 0 { 0x1b } else { 0 }
}

fn mix_once(input: &[u8; 16]) -> [u8; 16] {
    let mut out = [0u8; 16];
    for base in (0..16).step_by(4) {
        let t = input[base] ^ input[base + 1] ^ input[base + 2] ^ input[base + 3];
        for i in 0..4 {
            out[base + i] =
                input[base + i] ^ t ^ xtime(input[base + i] ^ input[base + (i + 1) % 4]);
        }
    }
    out
}

/// Property (bug 0952798): AES-256-ECB + XOR mask + '#'-padding round-trips for arbitrary TS sizes,
/// and padded ciphertext length modulo 188 is ALWAYS in {0, 4, 8, 12}.
#[test]
fn prop_crypto_decrypt_roundtrip_and_mod188_theorem() {
    let mut rng = Rng::new(0x0952_7981);
    for _ in 0..200 {
        let packets = 1 + rng.usize(40);
        let plain = make_ts(&mut rng, packets);
        let key_text = rng.hex32();
        let key = key_from_text(&key_text).unwrap();
        let filename = rng.segment_name();
        let mask = mask_from_filename(&filename);
        let cipher = encrypt_ts(&plain, &key, &mask);

        assert_eq!(cipher.len() % 16, 0);
        assert!(matches!(cipher.len() % 188, 0 | 4 | 8 | 12));

        let decoded = decrypt(&cipher, &key, &mask, &filename).unwrap();
        assert_eq!(decoded, plain);

        // Equivalent manifest hex representation produces identical key bytes.
        assert_eq!(key_from_hex(&hex_lower(key_text.as_bytes())).unwrap(), key);

        // Non-16-byte-aligned truncations are always rejected.
        for bad_len in [1usize, 15, 17, 188, 376] {
            if bad_len < cipher.len() {
                assert!(decrypt(&cipher[..bad_len], &key, &mask, &filename).is_err());
            }
        }
    }
}

/// Property (bug 0952798): `keyscan::opens` accepts the real key on any >= PROBE_BYTES slice,
/// rejects slices < PROBE_BYTES (including 376), and rejects random wrong keys.
#[test]
fn prop_keyscan_opens_alignment_and_specificity() {
    let mut rng = Rng::new(0x0952_7982);
    for _ in 0..100 {
        let packets = 4 + rng.usize(8);
        let plain = make_ts(&mut rng, packets);
        let key_text = rng.hex32();
        let key = key_from_text(&key_text).unwrap();
        let filename = rng.segment_name();
        let mask = mask_from_filename(&filename);
        let cipher = encrypt_ts(&plain, &key, &mask);

        assert!(opens(&filename, &key_text, &cipher[..PROBE_BYTES]));
        assert!(!opens(&filename, &key_text, &cipher[..376]));
        assert!(!opens(&filename, &key_text, &cipher[..PROBE_BYTES - 1]));

        let wrong_key = rng.hex32();
        if wrong_key != key_text {
            assert!(!opens(&filename, &wrong_key, &cipher[..PROBE_BYTES]));
        }
    }
}

/// Property (bug 0952798): MixColumns has order 4 in GF(2^8), so `mix^3` is the exact inverse of
/// `mix`. Any 32-char hex key encoded as `[k[0..16], mix^3(k[16..32])]` is recovered identically
/// by `schedule_to_key`, while `HEAP_FILL` and all-zero slots return `None`.
#[test]
fn prop_schedule_to_key_exact_inverse() {
    let mut rng = Rng::new(0x0952_7983);
    assert_eq!(schedule_to_key(&[0u8; 32]), None);
    let mut heap = [0u8; 32];
    heap[..4].copy_from_slice(&HEAP_FILL);
    assert_eq!(schedule_to_key(&heap), None);

    for _ in 0..300 {
        let key_text = rng.hex32();
        let kb = key_text.as_bytes();
        let mut second = [0u8; 16];
        second.copy_from_slice(&kb[16..32]);
        // InvMixColumns = MixColumns^3
        let inv = mix_once(&mix_once(&mix_once(&second)));
        let mut schedule = [0u8; 32];
        schedule[..16].copy_from_slice(&kb[..16]);
        schedule[16..].copy_from_slice(&inv);

        assert_eq!(schedule_to_key(&schedule), Some(key_text));
    }
}

/// Property: `key_from_tk` is deterministic, produces 32-char lowercase hex, and rejects non-hex32.
#[test]
fn prop_key_from_tk_domain_and_codomain() {
    let mut rng = Rng::new(0x0952_7984);
    for _ in 0..200 {
        let tk = rng.hex32();
        let filename = rng.segment_name();
        let k1 = key_from_tk(&tk, &filename).unwrap();
        let k2 = key_from_tk(&tk, &filename).unwrap();
        assert_eq!(k1, k2);
        assert!(is_hex32(&k1));
        assert_eq!(k1, k1.to_lowercase());
        assert_eq!(k1, md5_hex(format!("{tk}{filename}20220507").as_bytes()));
    }
    for bad in [
        "",
        "abc",
        &"0".repeat(31),
        &"0".repeat(33),
        &format!("{}g", "a".repeat(31)),
    ] {
        assert!(key_from_tk(bad, "119354-test.ts").is_err());
    }
}

/// Property: `playlist::summarize` accepts iff `k_l` is non-empty and its `idx` values are a
/// permutation of `0..n`. `Playlist::keys` rejects duplicate filenames.
#[test]
fn prop_playlist_contiguity_and_unique_filenames() {
    let mut rng = Rng::new(0x87bf_db10);
    for _ in 0..150 {
        let n = 1 + rng.usize(25);
        let mut idxs: Vec<u32> = (0..n as u32).collect();
        // Fisher-Yates shuffle
        for i in (1..n).rev() {
            let j = rng.usize(i + 1);
            idxs.swap(i, j);
        }
        let entries: Vec<PlaylistEntry> = idxs
            .iter()
            .map(|&idx| PlaylistEntry {
                idx,
                sf: format!("/{}?sign=1", rng.segment_name()),
                tk: rng.hex32(),
            })
            .collect();
        let pl = Playlist {
            d_p: "https://cdn.example".into(),
            k_l: entries,
        };
        let summary = summarize(&pl).unwrap();
        assert_eq!(summary.segment_count, n);
        assert_eq!(summary.first_index, 0);
        assert_eq!(summary.last_index, (n - 1) as u32);
        assert_eq!(pl.keys().unwrap().len(), n);

        // Introduce a gap -> must fail summarize
        let mut gapped = pl;
        let bump = rng.usize(n);
        gapped.k_l[bump].idx = n as u32;
        assert!(summarize(&gapped).is_err());
    }

    // Duplicate filename -> keys() must fail
    let dup = Playlist {
        d_p: "https://cdn.example".into(),
        k_l: vec![
            PlaylistEntry {
                idx: 0,
                sf: "/same.ts?a=1".into(),
                tk: "a".repeat(32),
            },
            PlaylistEntry {
                idx: 1,
                sf: "/same.ts?a=2".into(),
                tk: "b".repeat(32),
            },
        ],
    };
    assert!(dup.keys().is_err());
}

/// Property: `Vod::parse` parses any valid generated M3U8 with exact count and duration sum,
/// and rejects missing ENDLIST, duplicate segments, non-zero media sequence, or invalid duration.
#[test]
fn prop_vod_parse_roundtrip_and_rejections() {
    let mut rng = Rng::new(0x10d0_0001);
    for _ in 0..100 {
        let n = 1 + rng.usize(20);
        let mut m3u8 = String::from("#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:0\n");
        let mut expected_sec = 0.0;
        let mut names = Vec::with_capacity(n);
        for _ in 0..n {
            let dur = (1 + rng.usize(1500)) as f64 / 100.0;
            let name = rng.segment_name();
            m3u8.push_str(&format!(
                "#EXTINF:{dur:.2},\nhttps://cdn.example/{name}?sig=ok\n"
            ));
            expected_sec += dur;
            names.push(name);
        }
        let without_end = m3u8.clone();
        m3u8.push_str("#EXT-X-ENDLIST\n");

        let vod = Vod::parse(&m3u8).unwrap();
        assert_eq!(vod.names, names);
        assert!((vod.seconds - expected_sec).abs() < 1e-6);

        assert!(Vod::parse(&without_end).is_err());
        assert!(Vod::parse(&m3u8.replace("MEDIA-SEQUENCE:0", "MEDIA-SEQUENCE:1")).is_err());
    }
}

/// Property: `Descriptor::open` + `Descriptor::manifest` round-trips generated VOD playlists,
/// and rejects path traversal or non-.evs filenames.
#[test]
fn prop_evs_descriptor_and_manifest_roundtrip() {
    let mut rng = Rng::new(0x3e50_0001);
    for _ in 0..60 {
        let base_key = rng.hex32();
        let desc_json = serde_json::json!({
            "host": "https://cdn.example",
            "req": "/req",
            "dkey": "dk",
            "dkey_ver": 1,
            "cache_key": "ck",
            "base_key": base_key,
        })
        .to_string();
        let mut enc_desc = desc_json.into_bytes();
        let msg_len = enc_desc.len();
        enc_desc.resize(msg_len + 16, 0);
        let ct_len = ecb::Encryptor::<Aes128>::new_from_slice(b"11585ec1b1f8f30e")
            .unwrap()
            .encrypt_padded_mut::<Pkcs7>(&mut enc_desc, msg_len)
            .unwrap()
            .len();
        enc_desc.truncate(ct_len);
        let tkey = STANDARD.encode(&enc_desc);
        let opened = Descriptor::open(&tkey).unwrap();
        assert_eq!(opened.base_key, base_key);

        let seg = rng.segment_name();
        let manifest_text = format!("#EXTM3U\n#EXTINF:5.0,\n{seg}\n#EXT-X-ENDLIST\n");
        let filename = format!("{}.evs", rng.hex32());
        let key = key_from_text(&base_key).unwrap();
        let mask = mask_from_filename(&filename);
        let cipher = encrypt_ts(manifest_text.as_bytes(), &key, &mask);

        let recovered = opened.manifest(&cipher, &filename).unwrap();
        assert_eq!(recovered, manifest_text);
        assert!(opened.manifest(&cipher, "../evil.evs").is_err());
        assert!(opened.manifest(&cipher, "not_evs.ts").is_err());
    }
}

/// Property: `decode_segment` rejects any bit flip in ciphertext (SHA-256 integrity) and
/// rejects adaptation_field_control == 0 even when SHA-256 and AES match.
#[test]
fn prop_decode_segment_integrity_and_strict_afc() {
    let mut rng = Rng::new(0xdec0_de01);
    for _ in 0..80 {
        let count = 1 + rng.usize(10);
        let mut plain = make_ts(&mut rng, count);
        let key_text = rng.hex32();
        let key = key_from_text(&key_text).unwrap();
        let filename = rng.segment_name();
        let mask = mask_from_filename(&filename);
        let cipher = encrypt_ts(&plain, &key, &mask);
        let seg = EvSegment {
            index: 0,
            file: filename.clone(),
            key_hex: hex_lower(key_text.as_bytes()),
            xor_mask_hex: hex_lower(&mask),
            encrypted_sha256: evmedia_core::crypto::sha256_hex(&cipher),
        };
        assert_eq!(decode_segment(&cipher, &seg).unwrap(), plain);

        // Single bit flip in ciphertext -> fingerprint mismatch
        let mut corrupted = cipher.clone();
        let pos = rng.usize(corrupted.len());
        corrupted[pos] ^= 1 << rng.usize(8);
        assert!(decode_segment(&corrupted, &seg).is_err());

        // Set adaptation_field_control = 0 on packet 0 -> strict decode_segment must reject
        plain[3] &= !0x30;
        let bad_afc_cipher = encrypt_ts(&plain, &key, &mask);
        let bad_afc_seg = EvSegment {
            encrypted_sha256: evmedia_core::crypto::sha256_hex(&bad_afc_cipher),
            ..seg
        };
        assert!(decode_segment(&bad_afc_cipher, &bad_afc_seg).is_err());
    }
}
