#![no_main]

use laravel_rust_mmdb_core::{Reader, ReaderOptions};
use libfuzzer_sys::fuzz_target;

const PROBE_IPS: &[&str] = &[
    "192.0.2.1",
    "0.0.0.0",
    "255.255.255.255",
    "2001:db8::1",
    "::192.0.2.1",
    "::ffff:192.0.2.1",
    "::",
];

fuzz_target!(|data: &[u8]| {
    let options = ReaderOptions::new()
        .with_max_file_size(4 * 1024 * 1024)
        .with_max_depth(512)
        .with_max_values(65_536)
        .with_max_payload_bytes(2 * 1024 * 1024);

    if let Ok(reader) = Reader::from_bytes_with_options(data.to_vec(), options) {
        let _ = reader.metadata();
        for ip in PROBE_IPS {
            let _ = reader.get(ip);
            let _ = reader.get_with_prefix_len(ip);
        }
        let _ = reader.close();
    }
});
