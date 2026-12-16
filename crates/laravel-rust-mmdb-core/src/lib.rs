//! Independent Rust implementation of the behaviour of `maxmind-db/reader`:
//! framework-free MaxMind DB (`.mmdb`) binary database reader.
//!
//! Reads MaxMind DB v2 files in memory with zero `unsafe` code, full IPv4 and IPv6
//! search-tree traversal (24-, 28-, and 32-bit records), prefix-length reporting,
//! complete data-section decoding, and configurable resource limits defending against
//! pointer amplification, deep nesting, oversized files, and corrupt trees.
//!
//! Upstream behaviour reference: <https://github.com/maxmind/MaxMind-DB-Reader-php>
//! (v1.15.0, Apache-2.0). This crate is an independent MIT implementation written from
//! public specifications and black-box parity fixtures.
//!
//! ```
//! use laravel_rust_mmdb_core::{MmdbError, Reader, ReaderOptions};
//!
//! let opts = ReaderOptions::new().with_max_depth(512);
//! let err = Reader::from_bytes_with_options(b"invalid".as_slice(), opts).unwrap_err();
//! assert!(matches!(err, MmdbError::InvalidDatabase(_)));
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod decoder;
mod error;
mod metadata;
mod options;
mod reader;
mod tree;
mod value;

pub use decoder::decode_data_value;
pub use error::{LimitKind, MmdbError};
pub use metadata::Metadata;
pub use options::{
    DEFAULT_MAX_DEPTH, DEFAULT_MAX_FILE_SIZE, DEFAULT_MAX_PAYLOAD_BYTES, DEFAULT_MAX_VALUES, ReaderOptions,
};
pub use reader::Reader;
pub use value::Value;

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_mmdb_core::version().is_empty());
/// ```
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
