//! Quick start: the README shows this program, and CI builds and runs it.

use laravel_rust_mmdb::{Reader, Value};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let reader = Reader::from_bytes(sample_mmdb())?;
    let meta = reader.metadata()?;
    println!(
        "Database: {} (IPv{}, {}-bit records)",
        meta.database_type, meta.ip_version, meta.record_size
    );

    let (record, prefix_len) = reader.get_with_prefix_len("192.0.2.10")?;
    if let Some(value) = record {
        let city = value
            .get_field("city")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let iso = value
            .get_field("country_iso")
            .and_then(Value::as_str)
            .unwrap_or("--");
        println!("192.0.2.10/{prefix_len} -> {city} ({iso})");
    }

    reader.close()?;
    Ok(())
}

/// Builds a tiny synthetic 1-node IPv4 `.mmdb` buffer for the self-contained quick start.
fn sample_mmdb() -> Vec<u8> {
    fn enc_str(s: &str) -> Vec<u8> {
        let mut out = vec![(2u8 << 5) | (s.len() as u8)];
        out.extend_from_slice(s.as_bytes());
        out
    }
    fn enc_u16(v: u16) -> Vec<u8> {
        if v == 0 {
            vec![5u8 << 5]
        } else if v <= 0xFF {
            vec![(5u8 << 5) | 1, v as u8]
        } else {
            let b = v.to_be_bytes();
            vec![(5u8 << 5) | 2, b[0], b[1]]
        }
    }
    fn enc_map(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut out = vec![(7u8 << 5) | (entries.len() as u8)];
        for (k, v) in entries {
            out.extend_from_slice(&enc_str(k));
            out.extend_from_slice(v);
        }
        out
    }

    let mut buf = Vec::new();
    // 1 search-tree node (24-bit records): left = empty (1), right = data offset 0 (1 + 16 = 17).
    buf.extend_from_slice(&[0x00, 0x00, 0x01, 0x00, 0x00, 0x11]);
    // 16-byte separator.
    buf.extend_from_slice(&[0u8; 16]);
    // Data section at offset 0.
    buf.extend_from_slice(&enc_map(&[
        ("city", enc_str("Aurelia")),
        ("country_iso", enc_str("XA")),
    ]));
    // Metadata marker and map.
    buf.extend_from_slice(b"\xAB\xCD\xEFMaxMind.com");
    buf.extend_from_slice(&enc_map(&[
        ("binary_format_major_version", enc_u16(2)),
        ("binary_format_minor_version", enc_u16(0)),
        ("build_epoch", vec![0x04, 0x02, 0x69, 0x40, 0x99, 0x00]),
        ("database_type", enc_str("Synthetic-City")),
        ("ip_version", enc_u16(4)),
        ("node_count", vec![(6u8 << 5) | 1, 1]),
        ("record_size", enc_u16(24)),
    ]));
    buf
}
