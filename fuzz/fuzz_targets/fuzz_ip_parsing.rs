#![no_main]

use std::sync::OnceLock;

use laravel_rust_mmdb_core::Reader;
use libfuzzer_sys::fuzz_target;

static SYNTH_IPV4: &[u8] = include_bytes!("../../conformance/fixtures/dbs/synth_ipv4_24.mmdb");
static SYNTH_IPV6: &[u8] = include_bytes!("../../conformance/fixtures/dbs/synth_ipv6_24.mmdb");

fn readers() -> (&'static Reader, &'static Reader) {
    static READERS: OnceLock<(Reader, Reader)> = OnceLock::new();
    let (v4, v6) = READERS.get_or_init(|| {
        let r4 = Reader::from_bytes(SYNTH_IPV4).expect("synthetic IPv4 fixture must open");
        let r6 = Reader::from_bytes(SYNTH_IPV6).expect("synthetic IPv6 fixture must open");
        (r4, r6)
    });
    (v4, v6)
}

fuzz_target!(|data: &[u8]| {
    if let Ok(ip) = std::str::from_utf8(data) {
        let (v4, v6) = readers();
        let _ = v4.get(ip);
        let _ = v4.get_with_prefix_len(ip);
        let _ = v6.get(ip);
        let _ = v6.get_with_prefix_len(ip);
    }
});
