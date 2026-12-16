//! Error types for MaxMind DB reading and decoding.

use std::fmt;

/// The kind of resource limit exceeded while opening or decoding a MaxMind DB file.
///
/// PHP equivalent: decoder resource limit checks in `MaxMind\Db\Reader\Decoder`
/// (which raise `MaxMind\Db\Reader\InvalidDatabaseException`), plus `max_file_size`
/// protection on file opening.
///
/// ```
/// use laravel_rust_mmdb_core::LimitKind;
///
/// assert_eq!(LimitKind::MaxDepth.to_string(), "maximum nesting depth");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum LimitKind {
    /// Input database file or buffer exceeded `max_file_size`.
    MaxFileSize,
    /// Data structure nesting or pointer chain depth exceeded `max_depth`.
    MaxDepth,
    /// Number of decoded values in a single operation exceeded `max_values`.
    MaxValues,
    /// Cumulative decoded UTF-8 string and bytes payload exceeded `max_payload_bytes`.
    MaxPayloadBytes,
}

impl fmt::Display for LimitKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxFileSize => f.write_str("maximum file size"),
            Self::MaxDepth => f.write_str("maximum nesting depth"),
            Self::MaxValues => f.write_str("maximum decoded value count"),
            Self::MaxPayloadBytes => f.write_str("maximum payload size"),
        }
    }
}

/// Errors returned when opening, inspecting, or querying a MaxMind DB database.
///
/// PHP equivalent: `MaxMind\Db\Reader\InvalidDatabaseException`,
/// `\InvalidArgumentException`, and `\BadMethodCallException`.
///
/// ```
/// use laravel_rust_mmdb_core::{MmdbError, Reader};
///
/// let err = Reader::from_bytes(b"not an mmdb".as_slice()).unwrap_err();
/// assert!(matches!(err, MmdbError::InvalidDatabase(_)));
/// ```
#[derive(Debug)]
#[non_exhaustive]
pub enum MmdbError {
    /// An I/O error occurred while opening or reading the database file.
    ///
    /// PHP equivalent: `\InvalidArgumentException` for missing or unreadable paths.
    Io(std::io::Error),
    /// The database file or data section is corrupt, truncated, or violates the format spec.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader\InvalidDatabaseException`.
    InvalidDatabase(String),
    /// The supplied IP address string could not be parsed as an IPv4 or IPv6 address.
    ///
    /// PHP equivalent: `\InvalidArgumentException` from `Reader::get` / `Reader::getWithPrefixLen`.
    InvalidIpAddress(String),
    /// An IPv6 address was looked up in an IPv4-only (`ip_version == 4`) database.
    ///
    /// PHP equivalent: `\InvalidArgumentException` from `Reader::get` / `Reader::getWithPrefixLen`.
    Ipv6InIpv4Database(String),
    /// An operation was attempted on a [`Reader`](crate::Reader) that has already been closed.
    ///
    /// PHP equivalent: `\BadMethodCallException` from `Reader::get`, `metadata`, or `close`.
    Closed,
    /// A configured file-size or decoder resource limit was exceeded.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader\InvalidDatabaseException` for decoder limits.
    LimitExceeded {
        /// Which resource limit was hit.
        kind: LimitKind,
        /// The configured bound that was exceeded.
        limit: usize,
    },
}

impl MmdbError {
    /// Returns `true` when this error indicates a malformed or corrupt database.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::Reader;
    ///
    /// let err = Reader::from_bytes(b"invalid".as_slice()).unwrap_err();
    /// assert!(err.is_invalid_database());
    /// ```
    #[must_use]
    pub fn is_invalid_database(&self) -> bool {
        matches!(self, Self::InvalidDatabase(_))
    }

    /// Returns `true` when this error was caused by exceeding a configured resource limit.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{Reader, ReaderOptions};
    ///
    /// let opts = ReaderOptions::new().with_max_file_size(4);
    /// let err = Reader::from_bytes_with_options(b"12345".as_slice(), opts).unwrap_err();
    /// assert!(err.is_limit_exceeded());
    /// ```
    #[must_use]
    pub fn is_limit_exceeded(&self) -> bool {
        matches!(self, Self::LimitExceeded { .. })
    }

    /// Returns `true` when this error was caused by calling a method on a closed reader.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::MmdbError;
    ///
    /// assert!(MmdbError::Closed.is_closed());
    /// ```
    #[must_use]
    pub fn is_closed(&self) -> bool {
        matches!(self, Self::Closed)
    }
}

impl fmt::Display for MmdbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "I/O error reading MaxMind DB file: {err}"),
            Self::InvalidDatabase(msg) => write!(f, "invalid MaxMind DB database: {msg}"),
            Self::InvalidIpAddress(ip) => {
                write!(f, "the value \"{ip}\" is not a valid IP address")
            }
            Self::Ipv6InIpv4Database(ip) => {
                write!(
                    f,
                    "error looking up {ip}: cannot look up an IPv6 address in an IPv4-only database"
                )
            }
            Self::Closed => f.write_str("attempted operation on a closed MaxMind DB reader"),
            Self::LimitExceeded { kind, limit } => {
                write!(f, "MaxMind DB {kind} exceeded (limit: {limit})")
            }
        }
    }
}

impl std::error::Error for MmdbError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<std::io::Error> for MmdbError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}
