//! Independent Rust implementation of the behaviour of maxmind-db/reader: MaxMind DB (.mmdb) binary database reader for Laravel for Rust.
//!
//! Upstream: <https://github.com/maxmind/MaxMind-DB-Reader-php>
//!
//! ```
//! assert_eq!(laravel_rust_mmdb::version(), env!("CARGO_PKG_VERSION"));
//! ```
#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// The version of this crate.
///
/// ```
/// assert!(!laravel_rust_mmdb::version().is_empty());
/// ```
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
