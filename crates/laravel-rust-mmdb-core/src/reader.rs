//! Thread-safe in-memory MaxMind DB reader.

use std::fs::File;
use std::io::Read;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, RwLock};

use crate::decoder::{decode_data_value, decode_metadata_value};
use crate::error::{LimitKind, MmdbError};
use crate::metadata::Metadata;
use crate::options::{MAX_METADATA_SEARCH_BYTES, METADATA_MARKER, ReaderOptions};
use crate::tree::{RecordSize, compute_ipv4_start, lookup_bits};
use crate::value::Value;

const DATA_SECTION_SEPARATOR_LEN: usize = 16;
const MAX_INITIAL_FILE_CAPACITY: usize = 16 * 1024 * 1024;

#[derive(Debug)]
struct ReaderInner {
    bytes: Arc<[u8]>,
    metadata: Metadata,
    record_size: RecordSize,
    search_tree_len: usize,
    data_section_start: usize,
    data_section_end: usize,
    ipv4_start: u32,
    options: ReaderOptions,
}

/// Read-only, thread-safe MaxMind DB (`.mmdb`) reader backed by an immutable in-memory buffer.
///
/// Concurrent lookups across threads are safe (`Send + Sync`) without shared mutable stream
/// cursors. Calling [`Reader::close`] releases the backing buffer and causes subsequent calls
/// to return [`MmdbError::Closed`].
///
/// PHP equivalent: `MaxMind\Db\Reader`.
///
/// ```
/// use laravel_rust_mmdb_core::{MmdbError, Reader};
///
/// let err = Reader::from_bytes(b"not a database".as_slice()).unwrap_err();
/// assert!(matches!(err, MmdbError::InvalidDatabase(_)));
/// ```
#[derive(Debug)]
pub struct Reader {
    inner: RwLock<Option<Arc<ReaderInner>>>,
}

impl Reader {
    /// Opens a MaxMind DB file from disk using the default [`ReaderOptions`].
    ///
    /// Rejects non-regular files (such as directories) with [`MmdbError::InvalidDatabase`],
    /// missing or unreadable files with [`MmdbError::Io`], and files larger than
    /// `max_file_size` (default 512 MiB) with [`MmdbError::LimitExceeded`].
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::__construct(string $database)`.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{MmdbError, Reader};
    ///
    /// let err = Reader::open("nonexistent-synthetic.mmdb").unwrap_err();
    /// assert!(matches!(err, MmdbError::Io(_)));
    /// ```
    pub fn open(path: impl AsRef<Path>) -> Result<Self, MmdbError> {
        Self::open_with_options(path, ReaderOptions::default())
    }

    /// Opens a MaxMind DB file from disk with custom [`ReaderOptions`].
    ///
    /// Only regular files are read. On Unix the file is opened with `O_NONBLOCK`, so a named pipe
    /// never waits for a writer, and the opened file must be a regular file or the path is refused.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::__construct(string $database)` with custom limits.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{MmdbError, Reader, ReaderOptions};
    ///
    /// let opts = ReaderOptions::new().with_max_file_size(1024);
    /// let err = Reader::open_with_options("nonexistent-synthetic.mmdb", opts).unwrap_err();
    /// assert!(matches!(err, MmdbError::Io(_)));
    /// ```
    pub fn open_with_options(path: impl AsRef<Path>, options: ReaderOptions) -> Result<Self, MmdbError> {
        let file = open_regular(path.as_ref())?;
        let file_meta = file.metadata()?;

        let max_file_size = options.max_file_size();
        let max_u64 = u64::try_from(max_file_size).unwrap_or(u64::MAX);
        if file_meta.len() > max_u64 {
            return Err(MmdbError::LimitExceeded {
                kind: LimitKind::MaxFileSize,
                limit: max_file_size,
            });
        }

        let mut buf = file_buffer(usize::try_from(file_meta.len()).unwrap_or(0), max_file_size);
        let mut limited = file.take(max_u64.saturating_add(1));
        limited.read_to_end(&mut buf)?;

        if buf.len() > max_file_size {
            return Err(MmdbError::LimitExceeded {
                kind: LimitKind::MaxFileSize,
                limit: max_file_size,
            });
        }

        Self::from_bytes_with_options(buf, options)
    }

    /// Opens a MaxMind DB reader directly from an in-memory byte buffer using default options.
    ///
    /// PHP equivalent: in-memory equivalent of `MaxMind\Db\Reader::__construct`.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{MmdbError, Reader};
    ///
    /// let err = Reader::from_bytes(Vec::new()).unwrap_err();
    /// assert!(matches!(err, MmdbError::InvalidDatabase(_)));
    /// ```
    pub fn from_bytes(bytes: impl Into<Arc<[u8]>>) -> Result<Self, MmdbError> {
        Self::from_bytes_with_options(bytes, ReaderOptions::default())
    }

    /// Opens a MaxMind DB reader directly from an in-memory byte buffer with custom options.
    ///
    /// PHP equivalent: in-memory equivalent of `MaxMind\Db\Reader::__construct` with custom limits.
    ///
    /// ```
    /// use laravel_rust_mmdb_core::{LimitKind, MmdbError, Reader, ReaderOptions};
    ///
    /// let opts = ReaderOptions::new().with_max_file_size(8);
    /// let err = Reader::from_bytes_with_options(vec![0u8; 9], opts).unwrap_err();
    /// assert!(matches!(
    ///     err,
    ///     MmdbError::LimitExceeded { kind: LimitKind::MaxFileSize, limit: 8 }
    /// ));
    /// ```
    pub fn from_bytes_with_options(
        bytes: impl Into<Arc<[u8]>>,
        options: ReaderOptions,
    ) -> Result<Self, MmdbError> {
        let bytes: Arc<[u8]> = bytes.into();
        if bytes.len() > options.max_file_size() {
            return Err(MmdbError::LimitExceeded {
                kind: LimitKind::MaxFileSize,
                limit: options.max_file_size(),
            });
        }

        let marker_offset = find_metadata_marker(&bytes).ok_or_else(|| {
            MmdbError::InvalidDatabase(
                "could not find MaxMind DB metadata marker in trailing 128 KiB".to_owned(),
            )
        })?;
        let metadata_start = marker_offset + METADATA_MARKER.len();
        let metadata_slice = bytes
            .get(metadata_start..)
            .ok_or_else(|| MmdbError::InvalidDatabase("metadata start offset out of bounds".to_owned()))?;

        let (raw_metadata, _) = decode_metadata_value(metadata_slice, &options)?;
        let metadata = Metadata::from_value(raw_metadata)?;
        let record_size = RecordSize::from_u16(metadata.record_size)?;

        let search_tree_len = usize::try_from(metadata.search_tree_size)
            .map_err(|_| MmdbError::InvalidDatabase("search tree size exceeds platform usize".to_owned()))?;
        let data_section_start = search_tree_len
            .checked_add(DATA_SECTION_SEPARATOR_LEN)
            .ok_or_else(|| MmdbError::InvalidDatabase("data section start offset overflow".to_owned()))?;

        if data_section_start > marker_offset {
            return Err(MmdbError::InvalidDatabase(
                "search tree and separator extend past the metadata marker".to_owned(),
            ));
        }

        let tree_slice = bytes
            .get(..search_tree_len)
            .ok_or_else(|| MmdbError::InvalidDatabase("search tree truncated".to_owned()))?;

        let ipv4_start = if metadata.ip_version == 6 {
            compute_ipv4_start(tree_slice, metadata.node_count, record_size)?
        } else {
            0
        };

        let inner = ReaderInner {
            bytes,
            metadata,
            record_size,
            search_tree_len,
            data_section_start,
            data_section_end: marker_offset,
            ipv4_start,
            options,
        };

        Ok(Self {
            inner: RwLock::new(Some(Arc::new(inner))),
        })
    }

    /// Checks the separator, tree depth and every distinct reachable record before installation.
    /// This extends the checks in the PHP reader constructor.
    ///
    /// # Errors
    ///
    /// Returns an error for a closed reader, an invalid database or a decoding limit.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb_core::Reader;
    /// Reader::open("database.mmdb")?.verify()?;
    /// # Ok::<(), laravel_rust_mmdb_core::MmdbError>(())
    /// ```
    pub fn verify(&self) -> Result<(), MmdbError> {
        let inner = self.load_inner()?;
        if inner.bytes[inner.search_tree_len..inner.data_section_start]
            .iter()
            .any(|&b| b != 0)
        {
            return Err(MmdbError::InvalidDatabase("invalid data separator".to_owned()));
        }
        let limit = if inner.metadata.ip_version == 4 { 32 } else { 128 };
        let mut heights = vec![0; inner.metadata.node_count as usize];
        let mut seen = vec![0; (inner.data_section_end - inner.data_section_start).div_ceil(8)];
        inner.verify_node(0, limit, &mut heights, &mut seen)?;
        Ok(())
    }

    /// Returns a cloned copy of the database [`Metadata`].
    ///
    /// Returns [`MmdbError::Closed`] if the reader has been closed.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::metadata(): Metadata`.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb_core::Reader;
    ///
    /// let reader = Reader::open("database.mmdb")?;
    /// let meta = reader.metadata()?;
    /// println!("{} ({} nodes)", meta.database_type, meta.node_count);
    /// # Ok::<(), laravel_rust_mmdb_core::MmdbError>(())
    /// ```
    pub fn metadata(&self) -> Result<Metadata, MmdbError> {
        let inner = self.load_inner()?;
        Ok(inner.metadata.clone())
    }

    /// Looks up the record for an IPv4 or IPv6 address string.
    ///
    /// Returns `Ok(None)` when the address is not present in the database,
    /// [`MmdbError::InvalidIpAddress`] for malformed IP strings,
    /// [`MmdbError::Ipv6InIpv4Database`] when looking up IPv6 in an IPv4-only database,
    /// and [`MmdbError::Closed`] after [`Reader::close`].
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::get(string $ipAddress)`.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb_core::Reader;
    ///
    /// let reader = Reader::open("database.mmdb")?;
    /// if let Some(record) = reader.get("192.0.2.10")? {
    ///     println!("{record:?}");
    /// }
    /// # Ok::<(), laravel_rust_mmdb_core::MmdbError>(())
    /// ```
    pub fn get(&self, ip_address: &str) -> Result<Option<Value>, MmdbError> {
        let (record, _) = self.get_with_prefix_len(ip_address)?;
        Ok(record)
    }

    /// Looks up the record for a parsed [`IpAddr`].
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::get(string $ipAddress)` with a typed IP value.
    ///
    /// ```no_run
    /// use std::net::{IpAddr, Ipv4Addr};
    /// use laravel_rust_mmdb_core::Reader;
    ///
    /// let reader = Reader::open("database.mmdb")?;
    /// let ip = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
    /// let _record = reader.get_ip(ip)?;
    /// # Ok::<(), laravel_rust_mmdb_core::MmdbError>(())
    /// ```
    pub fn get_ip(&self, ip_address: IpAddr) -> Result<Option<Value>, MmdbError> {
        let (record, _) = self.get_ip_with_prefix_len(ip_address)?;
        Ok(record)
    }

    /// Looks up the record and matching network prefix length for an IP address string.
    ///
    /// For IPv4 addresses (in either an IPv4 or IPv6 database), `prefix_len` is in `0..=32`.
    /// For IPv6 addresses, `prefix_len` is in `0..=128`.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::getWithPrefixLen(string $ipAddress): array`.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb_core::Reader;
    ///
    /// let reader = Reader::open("database.mmdb")?;
    /// let (record, prefix_len) = reader.get_with_prefix_len("192.0.2.10")?;
    /// println!("prefix /{prefix_len}: {record:?}");
    /// # Ok::<(), laravel_rust_mmdb_core::MmdbError>(())
    /// ```
    pub fn get_with_prefix_len(&self, ip_address: &str) -> Result<(Option<Value>, u8), MmdbError> {
        let inner = self.load_inner()?;
        let parsed: IpAddr = ip_address
            .parse()
            .map_err(|_| MmdbError::InvalidIpAddress(ip_address.to_owned()))?;
        lookup_with_inner(&inner, parsed, Some(ip_address))
    }

    /// Looks up the record and matching network prefix length for a parsed [`IpAddr`].
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::getWithPrefixLen(string $ipAddress): array`
    /// with a typed IP value.
    ///
    /// ```no_run
    /// use std::net::{IpAddr, Ipv4Addr};
    /// use laravel_rust_mmdb_core::Reader;
    ///
    /// let reader = Reader::open("database.mmdb")?;
    /// let ip = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
    /// let (_record, _prefix_len) = reader.get_ip_with_prefix_len(ip)?;
    /// # Ok::<(), laravel_rust_mmdb_core::MmdbError>(())
    /// ```
    pub fn get_ip_with_prefix_len(&self, ip_address: IpAddr) -> Result<(Option<Value>, u8), MmdbError> {
        let inner = self.load_inner()?;
        lookup_with_inner(&inner, ip_address, None)
    }

    /// Explicitly closes this reader and releases its in-memory database buffer.
    ///
    /// Calling `close()` on an already-closed reader returns [`MmdbError::Closed`].
    /// Subsequent calls to `get*()` or `metadata()` also return [`MmdbError::Closed`].
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::close(): void`.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb_core::{MmdbError, Reader};
    ///
    /// let reader = Reader::open("database.mmdb")?;
    /// reader.close()?;
    /// assert!(matches!(reader.close(), Err(MmdbError::Closed)));
    /// # Ok::<(), laravel_rust_mmdb_core::MmdbError>(())
    /// ```
    pub fn close(&self) -> Result<(), MmdbError> {
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.take().is_none() {
            return Err(MmdbError::Closed);
        }
        Ok(())
    }

    /// Returns `true` if [`Reader::close`] has been called on this reader.
    ///
    /// PHP equivalent: closed state checked by `MaxMind\Db\Reader` methods.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb_core::Reader;
    ///
    /// let reader = Reader::open("database.mmdb")?;
    /// assert!(!reader.is_closed());
    /// reader.close()?;
    /// assert!(reader.is_closed());
    /// # Ok::<(), laravel_rust_mmdb_core::MmdbError>(())
    /// ```
    #[must_use]
    pub fn is_closed(&self) -> bool {
        let guard = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.is_none()
    }

    fn load_inner(&self) -> Result<Arc<ReaderInner>, MmdbError> {
        let guard = self
            .inner
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.clone().ok_or(MmdbError::Closed)
    }
}

fn lookup_with_inner(
    inner: &ReaderInner,
    ip: IpAddr,
    raw_str: Option<&str>,
) -> Result<(Option<Value>, u8), MmdbError> {
    let node_count = inner.metadata.node_count;
    let tree = inner
        .bytes
        .get(..inner.search_tree_len)
        .ok_or_else(|| MmdbError::InvalidDatabase("search tree slice out of bounds".to_owned()))?;

    let (record, prefix_len) = match ip {
        IpAddr::V4(v4) => {
            let start = if inner.metadata.ip_version == 6 {
                inner.ipv4_start
            } else {
                0
            };
            let octets = v4.octets();
            lookup_bits(tree, node_count, inner.record_size, start, &octets)?
        }
        IpAddr::V6(v6) => {
            if inner.metadata.ip_version == 4 {
                let display = raw_str.map_or_else(|| v6.to_string(), str::to_owned);
                return Err(MmdbError::Ipv6InIpv4Database(display));
            }
            let octets = v6.octets();
            lookup_bits(tree, node_count, inner.record_size, 0, &octets)?
        }
    };

    if record == node_count {
        return Ok((None, prefix_len));
    }

    let node_count_u64 = u64::from(node_count);
    let record_u64 = u64::from(record);
    let data_base = node_count_u64 + (DATA_SECTION_SEPARATOR_LEN as u64);

    if record_u64 < data_base {
        return Err(MmdbError::InvalidDatabase(
            "search tree record points into the 16-byte data section separator".to_owned(),
        ));
    }

    let data_offset = usize::try_from(record_u64 - data_base)
        .map_err(|_| MmdbError::InvalidDatabase("data section offset exceeds platform usize".to_owned()))?;

    let data_section = inner
        .bytes
        .get(inner.data_section_start..inner.data_section_end)
        .ok_or_else(|| MmdbError::InvalidDatabase("data section slice out of bounds".to_owned()))?;

    if data_offset >= data_section.len() {
        return Err(MmdbError::InvalidDatabase(
            "search tree data pointer is outside the data section".to_owned(),
        ));
    }

    let (value, _) = decode_data_value(data_section, data_offset, &inner.options)?;
    Ok((Some(value), prefix_len))
}

/// Opens `path` for reading and requires a regular file.
///
/// Opening a named pipe for reading blocks until a writer connects. On Unix the file is opened
/// non-blocking, so a pipe, a device or a socket is refused with [`MmdbError::InvalidDatabase`] at once.
fn open_regular(path: &Path) -> Result<File, MmdbError> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(MmdbError::InvalidDatabase(
            "database path is not a regular file".to_owned(),
        ));
    }
    Ok(file)
}

fn find_metadata_marker(bytes: &[u8]) -> Option<usize> {
    let window_start = bytes.len().saturating_sub(MAX_METADATA_SEARCH_BYTES);
    let window = bytes.get(window_start..)?;
    if window.len() < METADATA_MARKER.len() {
        return None;
    }
    window
        .windows(METADATA_MARKER.len())
        .rposition(|candidate| candidate == METADATA_MARKER)
        .map(|rel| window_start + rel)
}

fn file_buffer(size: usize, available: usize) -> Vec<u8> {
    Vec::with_capacity(size.min(MAX_INITIAL_FILE_CAPACITY).min(available))
}

#[test]
fn initial_file_capacity() {
    assert_eq!(file_buffer(17, 100).capacity(), 17);
    assert_eq!(file_buffer(100, 17).capacity(), 17);
    assert_eq!(file_buffer(usize::MAX, usize::MAX).capacity(), 16 * 1024 * 1024);
}

impl ReaderInner {
    // Shared subtrees may occur at different depths. Cache their height, not just a visited bit.
    fn verify_node(
        &self,
        node: u32,
        remaining: u8,
        heights: &mut [u8],
        seen: &mut [u8],
    ) -> Result<u8, MmdbError> {
        let count = self.metadata.node_count;
        if node == count {
            return Ok(0);
        }
        if node > count {
            let data = &self.bytes[self.data_section_start..self.data_section_end];
            let offset = ((node - count) as usize)
                .checked_sub(DATA_SECTION_SEPARATOR_LEN)
                .filter(|&n| n < data.len())
                .ok_or_else(|| MmdbError::InvalidDatabase("invalid data offset".to_owned()))?;
            let mask = 1 << (offset % 8);
            if seen[offset / 8] & mask == 0 {
                decode_data_value(data, offset, &self.options)?;
                seen[offset / 8] |= mask;
            }
            return Ok(0);
        }
        let known = heights[node as usize];
        if remaining == 0 || known > remaining {
            return Err(MmdbError::InvalidDatabase("invalid tree depth".to_owned()));
        }
        if known != 0 {
            return Ok(known);
        }
        let mut height = 0;
        for bit in 0..2 {
            let child =
                crate::tree::read_record(&self.bytes[..self.search_tree_len], node, bit, self.record_size)?;
            height = height.max(1 + self.verify_node(child, remaining - 1, heights, seen)?);
        }
        heights[node as usize] = height;
        Ok(height)
    }
}
