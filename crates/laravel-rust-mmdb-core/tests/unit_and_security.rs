//! Targeted unit, edge-case, concurrency, and ADR 0002 security tests for
//! `laravel-rust-mmdb-core`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use laravel_rust_mmdb_core::{
    DEFAULT_MAX_DEPTH, DEFAULT_MAX_FILE_SIZE, DEFAULT_MAX_PAYLOAD_BYTES, DEFAULT_MAX_VALUES, LimitKind,
    Metadata, MmdbError, Reader, ReaderOptions, Value, decode_data_value,
};

const METADATA_MARKER: &[u8] = b"\xAB\xCD\xEFMaxMind.com";

fn fixture_db(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("conformance")
        .join("fixtures")
        .join("dbs")
        .join(name)
}

fn ctrl(ty: u8, size: usize) -> Vec<u8> {
    let (size_bits, extra): (u8, Vec<u8>) = if size < 29 {
        (size as u8, Vec::new())
    } else if size < 285 {
        (29, vec![(size - 29) as u8])
    } else if size < 65_821 {
        let v = (size - 285) as u16;
        (30, v.to_be_bytes().to_vec())
    } else {
        let v = (size - 65_821) as u32;
        let b = v.to_be_bytes();
        (31, vec![b[1], b[2], b[3]])
    };

    let mut out = Vec::new();
    if ty < 8 {
        out.push((ty << 5) | size_bits);
    } else {
        out.push(size_bits);
        out.push(ty - 7);
    }
    out.extend_from_slice(&extra);
    out
}

fn enc_str(s: &str) -> Vec<u8> {
    let mut out = ctrl(2, s.len());
    out.extend_from_slice(s.as_bytes());
    out
}

fn enc_bytes(b: &[u8]) -> Vec<u8> {
    let mut out = ctrl(4, b.len());
    out.extend_from_slice(b);
    out
}

fn enc_u16(v: u16) -> Vec<u8> {
    if v == 0 {
        ctrl(5, 0)
    } else if v <= 0xFF {
        let mut out = ctrl(5, 1);
        out.push(v as u8);
        out
    } else {
        let mut out = ctrl(5, 2);
        out.extend_from_slice(&v.to_be_bytes());
        out
    }
}

fn enc_u32(v: u32) -> Vec<u8> {
    if v == 0 {
        ctrl(6, 0)
    } else {
        let b = v.to_be_bytes();
        let start = b.iter().position(|&x| x != 0).unwrap();
        let mut out = ctrl(6, 4 - start);
        out.extend_from_slice(&b[start..]);
        out
    }
}

fn enc_u64(v: u64) -> Vec<u8> {
    if v == 0 {
        ctrl(9, 0)
    } else {
        let b = v.to_be_bytes();
        let start = b.iter().position(|&x| x != 0).unwrap();
        let mut out = ctrl(9, 8 - start);
        out.extend_from_slice(&b[start..]);
        out
    }
}

fn enc_map(pairs: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = ctrl(7, pairs.len());
    for (k, v) in pairs {
        out.extend_from_slice(&enc_str(k));
        out.extend_from_slice(v);
    }
    out
}

/// Builds a minimal valid single-node IPv4 24-bit MMDB where every IPv4 resolves to data offset 0.
fn build_minimal_db(data_section: &[u8], raw_metadata: Option<&[u8]>) -> Vec<u8> {
    let mut buf = Vec::new();
    // 1 node (6 bytes): left = 17 (node_count + 16 + 0), right = 17.
    let record: u32 = 1 + 16;
    let r = record.to_be_bytes();
    buf.extend_from_slice(&r[1..4]);
    buf.extend_from_slice(&r[1..4]);
    // 16-byte separator
    buf.extend_from_slice(&[0u8; 16]);
    // data section
    buf.extend_from_slice(data_section);
    // metadata marker
    buf.extend_from_slice(METADATA_MARKER);
    if let Some(meta) = raw_metadata {
        buf.extend_from_slice(meta);
    } else {
        let meta = enc_map(&[
            ("binary_format_major_version", enc_u16(2)),
            ("binary_format_minor_version", enc_u16(0)),
            ("build_epoch", enc_u64(1_765_843_200)),
            ("database_type", enc_str("Synthetic-Unit")),
            ("ip_version", enc_u16(4)),
            ("node_count", enc_u32(1)),
            ("record_size", enc_u16(24)),
        ]);
        buf.extend_from_slice(&meta);
    }
    buf
}

#[test]
fn default_limits_match_the_documentation() {
    // The README, the guide and the Go twin name these numbers.
    assert_eq!(DEFAULT_MAX_FILE_SIZE, 512 * 1024 * 1024);
    assert_eq!(DEFAULT_MAX_DEPTH, 512);
    assert_eq!(DEFAULT_MAX_VALUES, 65_536);
    assert_eq!(DEFAULT_MAX_PAYLOAD_BYTES, 2 * 1024 * 1024);
    assert_eq!(ReaderOptions::new(), ReaderOptions::default());
    assert_eq!(ReaderOptions::default().max_file_size(), 512 * 1024 * 1024);
    assert_eq!(ReaderOptions::default().max_depth(), 512);
    assert_eq!(ReaderOptions::default().max_values(), 65_536);
    assert_eq!(ReaderOptions::default().max_payload_bytes(), 2 * 1024 * 1024);
}

#[test]
fn types_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Reader>();
    assert_send_sync::<Metadata>();
    assert_send_sync::<Value>();
    assert_send_sync::<ReaderOptions>();
    assert_send_sync::<MmdbError>();
}

#[test]
fn reader_open_file_and_from_bytes_enforce_max_file_size() {
    let path = fixture_db("synth_ipv4_24.mmdb");
    let raw = fs::read(&path).unwrap();
    let too_small = ReaderOptions::new().with_max_file_size(raw.len() - 1);

    let err_file = Reader::open_with_options(&path, too_small).unwrap_err();
    assert!(matches!(
        err_file,
        MmdbError::LimitExceeded {
            kind: LimitKind::MaxFileSize,
            limit
        } if limit == raw.len() - 1
    ));

    let err_bytes = Reader::from_bytes_with_options(raw.clone(), too_small).unwrap_err();
    assert!(matches!(
        err_bytes,
        MmdbError::LimitExceeded {
            kind: LimitKind::MaxFileSize,
            limit
        } if limit == raw.len() - 1
    ));

    let exact = ReaderOptions::new().with_max_file_size(raw.len());
    let reader = Reader::open_with_options(&path, exact).unwrap();
    assert_eq!(reader.metadata().unwrap().database_type, "Synthetic-City");
}

#[test]
fn reader_refuses_non_regular_files_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("db.mmdb");
    let status = std::process::Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(status.success());

    // No writer ever opens the pipe, so opening it would block until one does.
    let (tx, rx) = std::sync::mpsc::channel();
    let path = fifo.clone();
    let opener = thread::spawn(move || {
        let result = Reader::open(&path);
        tx.send(()).unwrap();
        result
    });
    rx.recv_timeout(Duration::from_secs(10))
        .expect("open must not block on a named pipe");
    let err = opener.join().unwrap().unwrap_err();
    assert!(err.is_invalid_database(), "got {err:?}");
}

#[test]
fn reader_refuses_a_device_file() {
    // /dev/null is a character device: opened for reading without blocking, but not a database.
    let err = Reader::open("/dev/null").unwrap_err();
    assert!(err.is_invalid_database(), "got {err:?}");
}

#[test]
fn reader_lifecycle_close_and_reopen_state() {
    let reader = Reader::open(fixture_db("synth_ipv4_24.mmdb")).unwrap();
    assert!(!reader.is_closed());
    assert!(reader.metadata().is_ok());
    assert!(reader.get("192.0.2.10").unwrap().is_some());

    reader.close().unwrap();
    assert!(reader.is_closed());
    assert!(reader.close().unwrap_err().is_closed());
    assert!(reader.metadata().unwrap_err().is_closed());
    assert!(reader.get("192.0.2.10").unwrap_err().is_closed());
    assert!(
        reader
            .get_ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)))
            .unwrap_err()
            .is_closed()
    );
    assert!(reader.get_with_prefix_len("192.0.2.10").unwrap_err().is_closed());
    assert!(
        reader
            .get_ip_with_prefix_len(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)))
            .unwrap_err()
            .is_closed()
    );
}

#[test]
fn reader_concurrent_lookups_reentrancy_safe() {
    let reader = Arc::new(Reader::open(fixture_db("synth_ipv6_24.mmdb")).unwrap());
    let mut handles = Vec::new();
    for t in 0..8u8 {
        let shared = Arc::clone(&reader);
        handles.push(thread::spawn(move || {
            for i in 0..200u16 {
                let (rec, prefix) = if (i + u16::from(t)) % 2 == 0 {
                    shared.get_with_prefix_len("192.0.2.55").unwrap()
                } else {
                    shared.get_with_prefix_len("2001:db8:1:2::42").unwrap()
                };
                assert!(rec.is_some());
                assert!(prefix == 24 || prefix == 128);
            }
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    assert_eq!(reader.metadata().unwrap().ip_version, 6);
}

#[test]
fn metadata_duplicate_keys_rejected() {
    let dup_top = enc_map(&[
        ("binary_format_major_version", enc_u16(2)),
        ("binary_format_minor_version", enc_u16(0)),
        ("build_epoch", enc_u64(1)),
        ("database_type", enc_str("A")),
        ("database_type", enc_str("B")),
        ("ip_version", enc_u16(4)),
        ("node_count", enc_u32(1)),
        ("record_size", enc_u16(24)),
    ]);
    let db = build_minimal_db(&enc_u16(1), Some(&dup_top));
    let err = Reader::from_bytes(db).unwrap_err();
    assert!(err.is_invalid_database());

    let dup_desc = enc_map(&[
        ("binary_format_major_version", enc_u16(2)),
        ("binary_format_minor_version", enc_u16(0)),
        ("build_epoch", enc_u64(1)),
        ("database_type", enc_str("Synthetic-DupDesc")),
        (
            "description",
            enc_map(&[("en", enc_str("first")), ("en", enc_str("second"))]),
        ),
        ("ip_version", enc_u16(4)),
        ("node_count", enc_u32(1)),
        ("record_size", enc_u16(24)),
    ]);
    let db2 = build_minimal_db(&enc_u16(1), Some(&dup_desc));
    let err2 = Reader::from_bytes(db2).unwrap_err();
    assert!(err2.is_invalid_database());
}

#[test]
fn metadata_unknown_extra_keys_and_bad_description_validation() {
    let extra_meta = enc_map(&[
        ("binary_format_major_version", enc_u16(2)),
        ("binary_format_minor_version", enc_u16(5)),
        ("build_epoch", enc_u64(42)),
        ("database_type", enc_str("Synthetic-Extra")),
        ("future_flag", ctrl(14, 1)),
        ("ip_version", enc_u16(4)),
        ("node_count", enc_u32(1)),
        ("record_size", enc_u16(24)),
    ]);
    let reader = Reader::from_bytes(build_minimal_db(&enc_u16(1), Some(&extra_meta))).unwrap();
    let meta = reader.metadata().unwrap();
    assert_eq!(meta.binary_format_major_version, 2);
    assert_eq!(meta.binary_format_minor_version, 5);
    assert_eq!(meta.build_epoch, 42);
    assert_eq!(meta.database_type, "Synthetic-Extra");

    let bad_desc = enc_map(&[
        ("binary_format_major_version", enc_u16(2)),
        ("binary_format_minor_version", enc_u16(0)),
        ("build_epoch", enc_u64(1)),
        ("database_type", enc_str("Synthetic-BadDesc")),
        ("description", enc_map(&[("en", enc_u16(123))])),
        ("ip_version", enc_u16(4)),
        ("node_count", enc_u32(1)),
        ("record_size", enc_u16(24)),
    ]);
    assert!(
        Reader::from_bytes(build_minimal_db(&enc_u16(1), Some(&bad_desc)))
            .unwrap_err()
            .is_invalid_database()
    );
}

#[test]
fn metadata_truncated_search_tree_rejected_eagerly() {
    // Declare 100 nodes (600 bytes) in a tiny buffer whose metadata marker is at byte 22.
    let meta = enc_map(&[
        ("binary_format_major_version", enc_u16(2)),
        ("binary_format_minor_version", enc_u16(0)),
        ("build_epoch", enc_u64(1)),
        ("database_type", enc_str("TruncatedTree")),
        ("ip_version", enc_u16(4)),
        ("node_count", enc_u32(100)),
        ("record_size", enc_u16(24)),
    ]);
    let db = build_minimal_db(&enc_u16(1), Some(&meta));
    let err = Reader::from_bytes(db).unwrap_err();
    assert!(err.is_invalid_database());
}

#[test]
fn lookup_typed_ip_and_invalid_ip_formats() {
    let v4_reader = Reader::open(fixture_db("synth_ipv4_24.mmdb")).unwrap();
    let v6_reader = Reader::open(fixture_db("synth_ipv6_24.mmdb")).unwrap();

    let (rec, prefix) = v4_reader
        .get_ip_with_prefix_len(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 129)))
        .unwrap();
    assert_eq!(prefix, 32);
    assert_eq!(
        rec.as_ref()
            .and_then(|v| v.get_path(&["city", "names", "en"]))
            .and_then(Value::as_str),
        Some("Aurelia Harbor")
    );

    let err_v6 = v4_reader
        .get_ip(IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)))
        .unwrap_err();
    assert!(matches!(err_v6, MmdbError::Ipv6InIpv4Database(_)));

    let v4_mapped: IpAddr = "::ffff:192.0.2.1".parse().unwrap();
    assert!(matches!(
        v4_reader.get_ip(v4_mapped).unwrap_err(),
        MmdbError::Ipv6InIpv4Database(_)
    ));

    let (rec_v6, prefix_v6) = v6_reader
        .get_ip_with_prefix_len(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 55)))
        .unwrap();
    assert_eq!(prefix_v6, 24);
    assert_eq!(
        rec_v6
            .as_ref()
            .and_then(|v| v.get_field("zone"))
            .and_then(Value::as_str),
        Some("doc-v4-a")
    );

    for bad in [
        "",
        "not_an_ip",
        "192.0.2.1/24",
        "[2001:db8::1]",
        "192.0.2.1:80",
        "fe80::1%eth0",
        " 192.0.2.1",
        "192.0.2.1 ",
    ] {
        assert!(
            matches!(v6_reader.get(bad), Err(MmdbError::InvalidIpAddress(_))),
            "expected InvalidIpAddress for {bad:?}"
        );
        assert!(
            matches!(
                v6_reader.get_with_prefix_len(bad),
                Err(MmdbError::InvalidIpAddress(_))
            ),
            "expected InvalidIpAddress for {bad:?}"
        );
    }
}

#[test]
fn decoder_strict_utf8_boolean_and_integer_widths() {
    let opts = ReaderOptions::new();

    // Invalid UTF-8 bytes in type 2 (UTF-8 string) MUST fail (ADR 0002).
    let mut bad_utf8 = ctrl(2, 2);
    bad_utf8.extend_from_slice(&[0xFF, 0xFE]);
    assert!(
        decode_data_value(&bad_utf8, 0, &opts)
            .unwrap_err()
            .is_invalid_database()
    );

    // Boolean with size > 1 MUST fail (ADR 0002).
    let bad_bool = ctrl(14, 2);
    assert!(
        decode_data_value(&bad_bool, 0, &opts)
            .unwrap_err()
            .is_invalid_database()
    );
    assert_eq!(
        decode_data_value(&ctrl(14, 0), 0, &opts).unwrap().0,
        Value::Bool(false)
    );
    assert_eq!(
        decode_data_value(&ctrl(14, 1), 0, &opts).unwrap().0,
        Value::Bool(true)
    );

    // Integer widths exceeding type maximum MUST fail before reading payload.
    assert!(
        decode_data_value(&ctrl(5, 3), 0, &opts)
            .unwrap_err()
            .is_invalid_database()
    );
    assert!(
        decode_data_value(&ctrl(6, 5), 0, &opts)
            .unwrap_err()
            .is_invalid_database()
    );
    assert!(
        decode_data_value(&ctrl(8, 5), 0, &opts)
            .unwrap_err()
            .is_invalid_database()
    );
    assert!(
        decode_data_value(&ctrl(9, 9), 0, &opts)
            .unwrap_err()
            .is_invalid_database()
    );
    assert!(
        decode_data_value(&ctrl(10, 17), 0, &opts)
            .unwrap_err()
            .is_invalid_database()
    );

    // The width is refused on its own, not because the payload is missing: every byte is present here.
    for (ty, width) in [(5u8, 3usize), (6, 5), (8, 5), (9, 9), (10, 17)] {
        let mut field = ctrl(ty, width);
        field.extend(std::iter::repeat_n(0xAB, width));
        assert!(
            decode_data_value(&field, 0, &opts)
                .unwrap_err()
                .is_invalid_database(),
            "type {ty} with {width} bytes must be refused"
        );
    }

    // Valid raw bytes with non-UTF-8 sequences MUST succeed.
    let raw_bytes = enc_bytes(&[0x00, 0xFF, 0xFE, 0x80]);
    assert_eq!(
        decode_data_value(&raw_bytes, 0, &opts).unwrap().0,
        Value::Bytes(vec![0x00, 0xFF, 0xFE, 0x80])
    );
}

#[test]
fn decoder_float_and_double_preserve_nan_and_negative_zero() {
    let opts = ReaderOptions::new();

    let mut d_neg_zero = ctrl(3, 8);
    d_neg_zero.extend_from_slice(&(-0.0f64).to_be_bytes());
    let v = decode_data_value(&d_neg_zero, 0, &opts).unwrap().0;
    assert_eq!(v.as_f64().unwrap().to_bits(), (-0.0f64).to_bits());

    let mut d_nan = ctrl(3, 8);
    d_nan.extend_from_slice(&f64::NAN.to_be_bytes());
    assert!(
        decode_data_value(&d_nan, 0, &opts)
            .unwrap()
            .0
            .as_f64()
            .unwrap()
            .is_nan()
    );

    let mut f_neg_zero = ctrl(15, 4);
    f_neg_zero.extend_from_slice(&(-0.0f32).to_be_bytes());
    let vf = decode_data_value(&f_neg_zero, 0, &opts).unwrap().0;
    assert_eq!(vf.as_f32().unwrap().to_bits(), (-0.0f32).to_bits());

    let mut f_nan = ctrl(15, 4);
    f_nan.extend_from_slice(&f32::NAN.to_be_bytes());
    assert!(
        decode_data_value(&f_nan, 0, &opts)
            .unwrap()
            .0
            .as_f32()
            .unwrap()
            .is_nan()
    );
}

#[test]
fn decoder_map_semantics_and_bytes_key_rejection() {
    let opts = ReaderOptions::new();

    // Duplicate keys in data section: later value overwrites earlier value.
    let dup_data_map = enc_map(&[("k", enc_u16(1)), ("k", enc_u16(2))]);
    let (val, _) = decode_data_value(&dup_data_map, 0, &opts).unwrap();
    assert_eq!(val.get_field("k").and_then(Value::as_u16), Some(2));

    // Direct bytes key (type 4) rejected.
    let mut bytes_key_map = ctrl(7, 1);
    bytes_key_map.extend_from_slice(&enc_bytes(b"key"));
    bytes_key_map.extend_from_slice(&enc_u16(1));
    assert!(
        decode_data_value(&bytes_key_map, 0, &opts)
            .unwrap_err()
            .is_invalid_database()
    );

    // Pointer to bytes key rejected.
    let mut ptr_bytes_key = enc_bytes(b"key");
    let map_off = ptr_bytes_key.len();
    ptr_bytes_key.extend_from_slice(&ctrl(7, 1));
    ptr_bytes_key.extend_from_slice(&[0x20, 0x00]); // SS=0 pointer to offset 0 (bytes)
    ptr_bytes_key.extend_from_slice(&enc_u16(1));
    assert!(
        decode_data_value(&ptr_bytes_key, map_off, &opts)
            .unwrap_err()
            .is_invalid_database()
    );
}

#[test]
fn security_custom_decoder_limits_and_section_isolation() {
    // Custom max_depth = 2
    let mut nested3 = enc_u16(1);
    for _ in 0..3 {
        let mut arr = ctrl(11, 1);
        arr.extend_from_slice(&nested3);
        nested3 = arr;
    }
    let err = decode_data_value(&nested3, 0, &ReaderOptions::new().with_max_depth(2)).unwrap_err();
    assert!(matches!(
        err,
        MmdbError::LimitExceeded {
            kind: LimitKind::MaxDepth,
            limit: 2
        }
    ));
    assert!(decode_data_value(&nested3, 0, &ReaderOptions::new().with_max_depth(3)).is_ok());

    // Custom max_values = 3 (root + 2 elements ok, root + 3 elements fails)
    let mut arr3 = ctrl(11, 3);
    arr3.extend_from_slice(&enc_u16(1));
    arr3.extend_from_slice(&enc_u16(2));
    arr3.extend_from_slice(&enc_u16(3));
    let err_v = decode_data_value(&arr3, 0, &ReaderOptions::new().with_max_values(3)).unwrap_err();
    assert!(matches!(
        err_v,
        MmdbError::LimitExceeded {
            kind: LimitKind::MaxValues,
            limit: 3
        }
    ));
    assert!(decode_data_value(&arr3, 0, &ReaderOptions::new().with_max_values(4)).is_ok());

    // Custom max_payload_bytes = 4
    let s5 = enc_str("hello");
    let err_p = decode_data_value(&s5, 0, &ReaderOptions::new().with_max_payload_bytes(4)).unwrap_err();
    assert!(matches!(
        err_p,
        MmdbError::LimitExceeded {
            kind: LimitKind::MaxPayloadBytes,
            limit: 4
        }
    ));
    assert!(decode_data_value(&s5, 0, &ReaderOptions::new().with_max_payload_bytes(5)).is_ok());

    // Section isolation: data pointer landing inside the metadata marker/section MUST fail!
    // Data section is only 2 bytes ([0x20, 0x05] = pointer to offset 5, past data_section len 2).
    let db = build_minimal_db(&[0x20, 0x05], None);
    let reader = Reader::from_bytes(db).unwrap();
    assert!(reader.get("192.0.2.1").unwrap_err().is_invalid_database());
}

/// A one-node IPv4 database with `record_size`-bit records whose two leaves point at two strings
/// placed `left_offset` bytes into the data section. The left record is `0x0023_4561` or
/// `0x0123_4561` and the right one six more, so every byte of a node differs from its neighbours.
fn two_leaf_database(record_size: u16, left_offset: u32) -> (Vec<u8>, u32, u32) {
    let left = 1 + 16 + left_offset;
    let right = left + 6;

    let mut data_section = vec![0u8; left_offset as usize];
    data_section.extend_from_slice(&enc_str("left!"));
    data_section.extend_from_slice(&enc_str("right"));

    let mut buf = Vec::new();
    let (lb, rb) = (left.to_be_bytes(), right.to_be_bytes());
    match record_size {
        24 => {
            buf.extend_from_slice(&lb[1..4]);
            buf.extend_from_slice(&rb[1..4]);
        }
        28 => {
            buf.extend_from_slice(&lb[1..4]);
            // The left record's high nibble sits in the top four bits of the middle byte, the
            // right record's in the bottom four.
            buf.push((((left >> 20) & 0xF0) | ((right >> 24) & 0x0F)) as u8);
            buf.extend_from_slice(&rb[1..4]);
        }
        _ => {
            buf.extend_from_slice(&lb);
            buf.extend_from_slice(&rb);
        }
    }
    buf.extend_from_slice(&[0u8; 16]);
    buf.extend_from_slice(&data_section);
    buf.extend_from_slice(METADATA_MARKER);
    buf.extend_from_slice(&enc_map(&[
        ("binary_format_major_version", enc_u16(2)),
        ("binary_format_minor_version", enc_u16(0)),
        ("build_epoch", enc_u64(1)),
        ("database_type", enc_str("Synthetic-RecordBytes")),
        ("ip_version", enc_u16(4)),
        ("node_count", enc_u32(1)),
        ("record_size", enc_u16(record_size)),
    ]));
    (buf, left, right)
}

#[test]
fn lookup_reads_every_byte_of_a_record() {
    // 24-bit records hold three bytes each; 28-bit records add a high nibble per record in the
    // middle byte; 32-bit records hold four bytes each. 0.0.0.1 takes the left branch and 192.0.2.1
    // the right one.
    for (record_size, left_offset) in [(24, 0x0023_4550), (28, 0x0123_4550), (32, 0x0123_4550)] {
        let (buf, left, right) = two_leaf_database(record_size, left_offset);
        assert_eq!((left & 0xFF, right - left), (0x61, 6));
        let reader = Reader::from_bytes(buf).unwrap();
        assert_eq!(reader.metadata().unwrap().record_size, record_size);
        for (ip, want) in [("0.0.0.1", "left!"), ("192.0.2.1", "right")] {
            assert_eq!(
                reader.get(ip).unwrap(),
                Some(Value::Utf8String(want.to_owned())),
                "record size {record_size}, {ip}"
            );
        }
    }
}

#[test]
fn pointer_27_bit_uses_every_value_bit() {
    // Size class 2 carries three value bits in the control byte and 24 more in three bytes after
    // it. The target here needs all of them: it sits 2^24 + 66,051 bytes past the class's base.
    let target = 526_336 + (1 << 24) + 0x01_0203;
    let mut data = vec![0u8; target + 4];
    data[0] = 0xE1; // map of one pair
    data[1..3].copy_from_slice(&[0x41, b'p']); // key "p"
    data[3..7].copy_from_slice(&[0x20 | (2 << 3) | 1, 0x01, 0x02, 0x03]); // pointer, class 2
    data[target..].copy_from_slice(&[0x43, b'f', b'a', b'r']); // UTF-8 string "far"

    let (val, next) = decode_data_value(&data, 0, &ReaderOptions::new()).unwrap();
    assert_eq!(next, 7);
    assert_eq!(val.get_field("p").and_then(Value::as_str), Some("far"));
}

#[test]
fn extended_size_uses_every_size_byte() {
    // Size bits 29, 30 and 31 add one, two and three bytes to 29, 285 and 65,821. Each byte of the
    // three-byte form matters.
    let opts = ReaderOptions::new();
    for (size, header_len) in [(29 + 0x7F, 2), (285 + 0x0102, 3), (65_821 + 0x01_0203, 4)] {
        let mut field = ctrl(2, size);
        field.extend(std::iter::repeat_n(b'x', size));
        let (val, next) = decode_data_value(&field, 0, &opts).unwrap();
        assert_eq!(val.as_str().map(str::len), Some(size));
        assert_eq!(next, header_len + size);
    }
}

#[test]
fn verify_tree() {
    let mut bytes = fs::read(fixture_db("synth_ipv4_24.mmdb")).unwrap();
    Reader::from_bytes(bytes.clone()).unwrap().verify().unwrap();
    bytes[..3].fill(0);
    assert!(Reader::from_bytes(bytes).unwrap().verify().is_err());
}
