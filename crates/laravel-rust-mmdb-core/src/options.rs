//! Reader configuration and security resource limit options.

/// Default maximum `.mmdb` file or byte-buffer size (512 MiB).
pub const DEFAULT_MAX_FILE_SIZE: usize = 512 * 1024 * 1024;

/// Default maximum data-section nesting and pointer chain depth (`512`).
pub const DEFAULT_MAX_DEPTH: usize = 512;

/// Default maximum decoded values per lookup or metadata decode (`65,536`).
pub const DEFAULT_MAX_VALUES: usize = 65_536;

/// Default maximum cumulative UTF-8 string and raw bytes payload per decode (2 MiB).
pub const DEFAULT_MAX_PAYLOAD_BYTES: usize = 2 * 1024 * 1024;

/// Maximum trailing window scanned backward from EOF for the metadata marker (128 KiB).
pub(crate) const MAX_METADATA_SEARCH_BYTES: usize = 128 * 1024;

/// 14-byte metadata section start marker (`\xAB\xCD\xEFMaxMind.com`).
pub(crate) const METADATA_MARKER: &[u8] = b"\xAB\xCD\xEFMaxMind.com";

/// Resource limits controlling file loading and data-section decoding.
///
/// Defaults follow the MaxMind DB File Format Specification v2.0 recommended
/// resource limits (`max_depth = 512`, `max_values = 65,536`, `max_payload_bytes = 2 MiB`)
/// plus a 512 MiB in-memory file size guard.
///
/// PHP equivalent: the limits `MaxMind\Db\Reader` applies to nesting, decoded values and payload
/// size while decoding a record, made configurable here alongside `max_file_size`.
///
/// ```
/// use laravel_rust_mmdb_core::{
///     DEFAULT_MAX_DEPTH, DEFAULT_MAX_FILE_SIZE, DEFAULT_MAX_PAYLOAD_BYTES, DEFAULT_MAX_VALUES,
///     ReaderOptions,
/// };
///
/// let opts = ReaderOptions::new()
///     .with_max_file_size(16 * 1024 * 1024)
///     .with_max_depth(256);
/// assert_eq!(opts.max_file_size(), 16 * 1024 * 1024);
/// assert_eq!(opts.max_depth(), 256);
/// assert_eq!(opts.max_values(), DEFAULT_MAX_VALUES);
/// assert_eq!(opts.max_payload_bytes(), DEFAULT_MAX_PAYLOAD_BYTES);
/// assert_eq!(ReaderOptions::default().max_file_size(), DEFAULT_MAX_FILE_SIZE);
/// assert_eq!(ReaderOptions::default().max_depth(), DEFAULT_MAX_DEPTH);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderOptions {
    max_file_size: usize,
    max_depth: usize,
    max_values: usize,
    max_payload_bytes: usize,
}

impl Default for ReaderOptions {
    fn default() -> Self {
        Self {
            max_file_size: DEFAULT_MAX_FILE_SIZE,
            max_depth: DEFAULT_MAX_DEPTH,
            max_values: DEFAULT_MAX_VALUES,
            max_payload_bytes: DEFAULT_MAX_PAYLOAD_BYTES,
        }
    }
}

impl ReaderOptions {
    /// Creates a new [`ReaderOptions`] with the default security limits.
    ///
    /// PHP equivalent: default limits used by `MaxMind\Db\Reader::__construct`.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::ReaderOptions;
    ///
    /// let opts = ReaderOptions::new();
    /// assert_eq!(opts.max_depth(), 512);
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the maximum accepted database size in bytes (default: 512 MiB).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::ReaderOptions;
    ///
    /// let opts = ReaderOptions::new().with_max_file_size(1024 * 1024);
    /// assert_eq!(opts.max_file_size(), 1024 * 1024);
    /// ```
    #[must_use]
    pub fn with_max_file_size(mut self, bytes: usize) -> Self {
        self.max_file_size = bytes;
        self
    }

    /// Sets the maximum nesting depth across maps, arrays, and pointer hops (default: `512`).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::ReaderOptions;
    ///
    /// let opts = ReaderOptions::new().with_max_depth(64);
    /// assert_eq!(opts.max_depth(), 64);
    /// ```
    #[must_use]
    pub fn with_max_depth(mut self, depth: usize) -> Self {
        self.max_depth = depth;
        self
    }

    /// Sets the maximum decoded value count per lookup or metadata decode (default: `65,536`).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::ReaderOptions;
    ///
    /// let opts = ReaderOptions::new().with_max_values(4096);
    /// assert_eq!(opts.max_values(), 4096);
    /// ```
    #[must_use]
    pub fn with_max_values(mut self, values: usize) -> Self {
        self.max_values = values;
        self
    }

    /// Sets the maximum cumulative decoded UTF-8 string and bytes payload per decode (default: 2 MiB).
    ///
    /// ```
    /// use laravel_rust_mmdb_core::ReaderOptions;
    ///
    /// let opts = ReaderOptions::new().with_max_payload_bytes(65_536);
    /// assert_eq!(opts.max_payload_bytes(), 65_536);
    /// ```
    #[must_use]
    pub fn with_max_payload_bytes(mut self, bytes: usize) -> Self {
        self.max_payload_bytes = bytes;
        self
    }

    /// Returns the configured maximum database file or buffer size in bytes.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{DEFAULT_MAX_FILE_SIZE, ReaderOptions};
    ///
    /// assert_eq!(ReaderOptions::new().max_file_size(), DEFAULT_MAX_FILE_SIZE);
    /// ```
    #[must_use]
    pub fn max_file_size(&self) -> usize {
        self.max_file_size
    }

    /// Returns the configured maximum nesting and pointer depth.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{DEFAULT_MAX_DEPTH, ReaderOptions};
    ///
    /// assert_eq!(ReaderOptions::new().max_depth(), DEFAULT_MAX_DEPTH);
    /// ```
    #[must_use]
    pub fn max_depth(&self) -> usize {
        self.max_depth
    }

    /// Returns the configured maximum decoded value count per operation.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{DEFAULT_MAX_VALUES, ReaderOptions};
    ///
    /// assert_eq!(ReaderOptions::new().max_values(), DEFAULT_MAX_VALUES);
    /// ```
    #[must_use]
    pub fn max_values(&self) -> usize {
        self.max_values
    }

    /// Returns the configured maximum cumulative decoded string/bytes payload in bytes.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{DEFAULT_MAX_PAYLOAD_BYTES, ReaderOptions};
    ///
    /// assert_eq!(ReaderOptions::new().max_payload_bytes(), DEFAULT_MAX_PAYLOAD_BYTES);
    /// ```
    #[must_use]
    pub fn max_payload_bytes(&self) -> usize {
        self.max_payload_bytes
    }
}
