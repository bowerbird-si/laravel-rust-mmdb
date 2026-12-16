//! Independent Rust implementation of the behaviour of `maxmind-db/reader`:
//! MaxMind DB (`.mmdb`) binary database reader for Laravel for Rust.
//!
//! Re-exports the framework-free [`laravel_rust_mmdb_core`] reader alongside
//! [`MmdbConfig`], [`MmdbService`], and [`MmdbServiceProvider`] for Laravel for Rust 0.3
//! container integration.
//!
//! Upstream behaviour reference: <https://github.com/maxmind/MaxMind-DB-Reader-php>
//! (v1.15.0, Apache-2.0). This crate is an independent MIT implementation written from
//! public specifications and black-box parity fixtures.
//!
//! ```
//! use laravel_rust_mmdb::{MmdbConfig, MmdbService};
//!
//! let service = MmdbService::from_config(MmdbConfig::default()).unwrap();
//! assert_eq!(service.options().max_depth(), 512);
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod provider;

/// Framework-free MaxMind DB reader core crate.
pub use laravel_rust_mmdb_core as core;
pub use laravel_rust_mmdb_core::{
    DEFAULT_MAX_DEPTH, DEFAULT_MAX_FILE_SIZE, DEFAULT_MAX_PAYLOAD_BYTES, DEFAULT_MAX_VALUES, LimitKind,
    Metadata, MmdbError, Reader, ReaderOptions, Value, decode_data_value,
};
pub use provider::{MmdbConfig, MmdbService, MmdbServiceProvider};

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_mmdb::version().is_empty());
/// ```
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert_eq!(super::version(), env!("CARGO_PKG_VERSION"));
    }
}
