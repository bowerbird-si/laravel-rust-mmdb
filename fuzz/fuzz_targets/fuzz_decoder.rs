#![no_main]

use laravel_rust_mmdb_core::{ReaderOptions, decode_data_value};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let options = ReaderOptions::default();
    let _ = decode_data_value(data, 0, &options);
});
