//! Laravel for Rust service provider, configuration section, and lookup service for MaxMind DB.

use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

use laravel::config::{Config as LaravelConfig, Env};
use laravel::container::{Container, Registrar};
use laravel::foundation::ServiceProvider;
use laravel_rust_mmdb_core::{
    DEFAULT_MAX_DEPTH, DEFAULT_MAX_FILE_SIZE, DEFAULT_MAX_PAYLOAD_BYTES, DEFAULT_MAX_VALUES, Metadata,
    MmdbError, Reader, ReaderOptions, Value,
};

/// Laravel configuration section for the MaxMind DB reader (`mmdb.*`).
///
/// Populated from `MMDB_*` environment variables by [`MmdbServiceProvider`] and
/// overridable via `config.section_mut::<MmdbConfig>()` during application bootstrap.
///
/// PHP equivalent: configuration passed to `MaxMind\Db\Reader::__construct($database)`
/// alongside resource limits.
///
/// ```
/// use laravel_rust_mmdb::{DEFAULT_MAX_DEPTH, DEFAULT_MAX_FILE_SIZE, MmdbConfig};
///
/// let cfg = MmdbConfig::default();
/// assert!(cfg.database_path.is_none());
/// assert_eq!(cfg.max_file_size, DEFAULT_MAX_FILE_SIZE);
/// assert_eq!(cfg.max_depth, DEFAULT_MAX_DEPTH);
/// assert!(!cfg.lazy_load);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct MmdbConfig {
    /// Optional default `.mmdb` file path (`MMDB_DATABASE_PATH`).
    ///
    /// When `None`, the application boots cleanly and callers may still open
    /// databases on demand through [`MmdbService::open_path`] or [`MmdbService::open_bytes`].
    pub database_path: Option<PathBuf>,
    /// Maximum database file or buffer size in bytes (`MMDB_MAX_FILE_SIZE`, default 512 MiB).
    pub max_file_size: usize,
    /// Maximum nesting and pointer chain depth (`MMDB_MAX_DEPTH`, default `512`).
    pub max_depth: usize,
    /// Maximum decoded values per lookup or metadata decode (`MMDB_MAX_VALUES`, default `65,536`).
    pub max_values: usize,
    /// Maximum cumulative UTF-8 string and bytes payload per decode (`MMDB_MAX_PAYLOAD_BYTES`, default 2 MiB).
    pub max_payload_bytes: usize,
    /// Defer opening `database_path` until the first lookup or metadata call (`MMDB_LAZY_LOAD`, default `false`).
    pub lazy_load: bool,
}

impl Default for MmdbConfig {
    fn default() -> Self {
        Self {
            database_path: None,
            max_file_size: DEFAULT_MAX_FILE_SIZE,
            max_depth: DEFAULT_MAX_DEPTH,
            max_values: DEFAULT_MAX_VALUES,
            max_payload_bytes: DEFAULT_MAX_PAYLOAD_BYTES,
            lazy_load: false,
        }
    }
}

impl MmdbConfig {
    /// Creates a new [`MmdbConfig`] with default security limits and no configured path.
    ///
    /// ```
    /// use laravel_rust_mmdb::MmdbConfig;
    ///
    /// let cfg = MmdbConfig::new();
    /// assert!(cfg.database_path.is_none());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Converts this Laravel configuration section into core [`ReaderOptions`].
    ///
    /// ```
    /// use laravel_rust_mmdb::MmdbConfig;
    ///
    /// let mut cfg = MmdbConfig::new();
    /// cfg.max_depth = 128;
    /// assert_eq!(cfg.to_reader_options().max_depth(), 128);
    /// ```
    #[must_use]
    pub fn to_reader_options(&self) -> ReaderOptions {
        ReaderOptions::new()
            .with_max_file_size(self.max_file_size)
            .with_max_depth(self.max_depth)
            .with_max_values(self.max_values)
            .with_max_payload_bytes(self.max_payload_bytes)
    }
}

/// Thread-safe Laravel lookup service backed by a configured [`Reader`].
///
/// Registered as a singleton by [`MmdbServiceProvider`] and usable directly by
/// geolocation packages (such as `laravel-rust-location`) for concurrent IP lookups,
/// database reloads after file replacement, and opening alternate `.mmdb` files with
/// the application's configured resource limits.
///
/// Once [`MmdbService::close`] has been called, `get`, `metadata` and `reload` return
/// [`MmdbError::Closed`] and nothing opens the database again. Build a new service for that.
///
/// PHP equivalent: container-managed `MaxMind\Db\Reader` singleton.
///
/// ```
/// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
///
/// let service = MmdbService::from_config(MmdbConfig::default()).unwrap();
/// assert!(service.config().database_path.is_none());
/// ```
#[derive(Clone, Debug)]
pub struct MmdbService {
    config: Arc<MmdbConfig>,
    reader: Arc<RwLock<Option<Arc<Reader>>>>,
    closed: Arc<AtomicBool>,
}

impl MmdbService {
    /// Builds a service from [`MmdbConfig`].
    ///
    /// When `config.database_path` is set and `config.lazy_load` is `false`, opens
    /// the database immediately. Otherwise defers opening until the first query or
    /// [`MmdbService::reload`].
    ///
    /// ```
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let service = MmdbService::from_config(MmdbConfig::new()).unwrap();
    /// assert_eq!(service.options().max_depth(), 512);
    /// ```
    pub fn from_config(config: MmdbConfig) -> Result<Self, MmdbError> {
        let initial_reader = match (&config.database_path, config.lazy_load) {
            (Some(path), false) => Some(Arc::new(Reader::open_with_options(
                path,
                config.to_reader_options(),
            )?)),
            _ => None,
        };

        Ok(Self {
            config: Arc::new(config),
            reader: Arc::new(RwLock::new(initial_reader)),
            closed: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Builds a service wrapping an already-open [`Reader`] (useful for in-memory tests).
    ///
    /// ```no_run
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService, Reader};
    ///
    /// let reader = Reader::open("database.mmdb")?;
    /// let service = MmdbService::from_reader(reader, MmdbConfig::new());
    /// let _meta = service.metadata()?;
    /// # Ok::<(), laravel_rust_mmdb::MmdbError>(())
    /// ```
    #[must_use]
    pub fn from_reader(reader: Reader, config: MmdbConfig) -> Self {
        Self {
            config: Arc::new(config),
            reader: Arc::new(RwLock::new(Some(Arc::new(reader)))),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Returns the [`MmdbConfig`] attached to this service.
    ///
    /// ```
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let service = MmdbService::from_config(MmdbConfig::new()).unwrap();
    /// assert!(!service.config().lazy_load);
    /// ```
    #[must_use]
    pub fn config(&self) -> &MmdbConfig {
        &self.config
    }

    /// Returns the core [`ReaderOptions`] derived from this service's configuration.
    ///
    /// ```
    /// use laravel_rust_mmdb::{DEFAULT_MAX_VALUES, MmdbConfig, MmdbService};
    ///
    /// let service = MmdbService::from_config(MmdbConfig::new()).unwrap();
    /// assert_eq!(service.options().max_values(), DEFAULT_MAX_VALUES);
    /// ```
    #[must_use]
    pub fn options(&self) -> ReaderOptions {
        self.config.to_reader_options()
    }

    /// Opens an arbitrary `.mmdb` file path using this service's configured [`ReaderOptions`].
    ///
    /// PHP equivalent: constructing an additional `MaxMind\Db\Reader` for another database file.
    ///
    /// ```
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbError, MmdbService};
    ///
    /// let service = MmdbService::from_config(MmdbConfig::new()).unwrap();
    /// assert!(matches!(service.open_path("missing.mmdb"), Err(MmdbError::Io(_))));
    /// ```
    pub fn open_path(&self, path: impl AsRef<Path>) -> Result<Reader, MmdbError> {
        if self.is_closed() {
            return Err(MmdbError::Closed);
        }
        Reader::open_with_options(path, self.options())
    }

    /// Returns `true` once [`MmdbService::close`] has been called on this service.
    ///
    /// ```
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let service = MmdbService::from_config(MmdbConfig::new()).unwrap();
    /// assert!(!service.is_closed());
    /// service.close().unwrap();
    /// assert!(service.is_closed());
    /// ```
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Opens an in-memory `.mmdb` buffer using this service's configured [`ReaderOptions`].
    ///
    /// ```
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbError, MmdbService};
    ///
    /// let service = MmdbService::from_config(MmdbConfig::new()).unwrap();
    /// assert!(matches!(service.open_bytes(Vec::new()), Err(MmdbError::InvalidDatabase(_))));
    /// ```
    pub fn open_bytes(&self, bytes: impl Into<Arc<[u8]>>) -> Result<Reader, MmdbError> {
        if self.is_closed() {
            return Err(MmdbError::Closed);
        }
        Reader::from_bytes_with_options(bytes, self.options())
    }

    /// Looks up the record for an IP address string on the configured default database.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::get(string $ipAddress)`.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let mut cfg = MmdbConfig::new();
    /// cfg.database_path = Some("database.mmdb".into());
    /// let service = MmdbService::from_config(cfg)?;
    /// let _record = service.get("192.0.2.10")?;
    /// # Ok::<(), laravel_rust_mmdb::MmdbError>(())
    /// ```
    pub fn get(&self, ip_address: &str) -> Result<Option<Value>, MmdbError> {
        let reader = self.ensure_reader()?;
        reader.get(ip_address)
    }

    /// Looks up the record for a parsed [`IpAddr`] on the configured default database.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::get(string $ipAddress)`.
    ///
    /// ```no_run
    /// use std::net::{IpAddr, Ipv4Addr};
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let mut cfg = MmdbConfig::new();
    /// cfg.database_path = Some("database.mmdb".into());
    /// let service = MmdbService::from_config(cfg)?;
    /// let _record = service.get_ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)))?;
    /// # Ok::<(), laravel_rust_mmdb::MmdbError>(())
    /// ```
    pub fn get_ip(&self, ip_address: IpAddr) -> Result<Option<Value>, MmdbError> {
        let reader = self.ensure_reader()?;
        reader.get_ip(ip_address)
    }

    /// Looks up the record and network prefix length for an IP string on the configured default database.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::getWithPrefixLen(string $ipAddress)`.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let mut cfg = MmdbConfig::new();
    /// cfg.database_path = Some("database.mmdb".into());
    /// let service = MmdbService::from_config(cfg)?;
    /// let (_record, _prefix_len) = service.get_with_prefix_len("192.0.2.10")?;
    /// # Ok::<(), laravel_rust_mmdb::MmdbError>(())
    /// ```
    pub fn get_with_prefix_len(&self, ip_address: &str) -> Result<(Option<Value>, u8), MmdbError> {
        let reader = self.ensure_reader()?;
        reader.get_with_prefix_len(ip_address)
    }

    /// Looks up the record and network prefix length for a parsed [`IpAddr`] on the configured default database.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::getWithPrefixLen(string $ipAddress)`.
    ///
    /// ```no_run
    /// use std::net::{IpAddr, Ipv4Addr};
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let mut cfg = MmdbConfig::new();
    /// cfg.database_path = Some("database.mmdb".into());
    /// let service = MmdbService::from_config(cfg)?;
    /// let (_record, _prefix_len) =
    ///     service.get_ip_with_prefix_len(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10)))?;
    /// # Ok::<(), laravel_rust_mmdb::MmdbError>(())
    /// ```
    pub fn get_ip_with_prefix_len(&self, ip_address: IpAddr) -> Result<(Option<Value>, u8), MmdbError> {
        let reader = self.ensure_reader()?;
        reader.get_ip_with_prefix_len(ip_address)
    }

    /// Returns the [`Metadata`] of the configured default database.
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::metadata(): Metadata`.
    ///
    /// ```no_run
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let mut cfg = MmdbConfig::new();
    /// cfg.database_path = Some("database.mmdb".into());
    /// let service = MmdbService::from_config(cfg)?;
    /// let _meta = service.metadata()?;
    /// # Ok::<(), laravel_rust_mmdb::MmdbError>(())
    /// ```
    pub fn metadata(&self) -> Result<Metadata, MmdbError> {
        let reader = self.ensure_reader()?;
        reader.metadata()
    }

    /// Re-opens the configured `database_path` from disk and atomically swaps in the new reader.
    ///
    /// Safe to call while concurrent lookups are in progress; in-flight lookups finish against
    /// the previous immutable buffer while subsequent lookups use the newly loaded database.
    ///
    /// Returns [`MmdbError::Closed`] after [`MmdbService::close`].
    ///
    /// ```no_run
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbService};
    ///
    /// let mut cfg = MmdbConfig::new();
    /// cfg.database_path = Some("database.mmdb".into());
    /// let service = MmdbService::from_config(cfg)?;
    /// service.reload()?;
    /// # Ok::<(), laravel_rust_mmdb::MmdbError>(())
    /// ```
    pub fn reload(&self) -> Result<(), MmdbError> {
        if self.is_closed() {
            return Err(MmdbError::Closed);
        }
        let path = self.config.database_path.as_deref().ok_or_else(|| {
            MmdbError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "MMDB_DATABASE_PATH is not configured",
            ))
        })?;
        let fresh = Arc::new(Reader::open_with_options(path, self.options())?);
        let mut guard = self
            .reader
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(fresh);
        Ok(())
    }

    /// Closes the service: releases the loaded reader, if any, and stops every later `get`,
    /// `metadata` and `reload` call with [`MmdbError::Closed`]. The first call returns `Ok(())`
    /// whether or not a reader was loaded; later calls return [`MmdbError::Closed`].
    ///
    /// PHP equivalent: `MaxMind\Db\Reader::close(): void`.
    ///
    /// ```
    /// use laravel_rust_mmdb::{MmdbConfig, MmdbError, MmdbService};
    ///
    /// let service = MmdbService::from_config(MmdbConfig::new()).unwrap();
    /// service.close().unwrap();
    /// assert!(matches!(service.close(), Err(MmdbError::Closed)));
    /// ```
    pub fn close(&self) -> Result<(), MmdbError> {
        if self.closed.swap(true, Ordering::AcqRel) {
            return Err(MmdbError::Closed);
        }
        let reader = self
            .reader
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        match reader {
            Some(reader) => reader.close(),
            None => Ok(()),
        }
    }

    fn ensure_reader(&self) -> Result<Arc<Reader>, MmdbError> {
        if self.is_closed() {
            return Err(MmdbError::Closed);
        }
        {
            let guard = self
                .reader
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(reader) = guard.as_ref() {
                return Ok(Arc::clone(reader));
            }
        }

        let path = self.config.database_path.as_deref().ok_or_else(|| {
            MmdbError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                "MMDB_DATABASE_PATH is not configured",
            ))
        })?;

        let opened = Arc::new(Reader::open_with_options(path, self.options())?);
        let mut guard = self
            .reader
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // `close` may have run while the file was being read: don't load a reader into a closed service.
        if self.is_closed() {
            return Err(MmdbError::Closed);
        }
        if let Some(existing) = guard.as_ref() {
            return Ok(Arc::clone(existing));
        }
        *guard = Some(Arc::clone(&opened));
        Ok(opened)
    }
}

/// Registers [`MmdbConfig`] and binds a singleton [`MmdbService`] in the Laravel for Rust container.
///
/// Reads `MMDB_DATABASE_PATH`, `MMDB_MAX_FILE_SIZE`, `MMDB_MAX_DEPTH`, `MMDB_MAX_VALUES`,
/// `MMDB_MAX_PAYLOAD_BYTES`, and `MMDB_LAZY_LOAD` from the environment during `config()`.
///
/// ```
/// use laravel::Application;
/// use laravel_rust_mmdb::MmdbServiceProvider;
///
/// let _builder = Application::configure().with_providers(|providers| {
///     providers.add(MmdbServiceProvider::new());
/// });
/// ```
#[derive(Clone, Copy, Debug, Default)]
#[non_exhaustive]
pub struct MmdbServiceProvider;

impl MmdbServiceProvider {
    /// Creates a new [`MmdbServiceProvider`].
    ///
    /// ```
    /// use laravel_rust_mmdb::MmdbServiceProvider;
    ///
    /// let _provider = MmdbServiceProvider::new();
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl ServiceProvider for MmdbServiceProvider {
    fn config(&self, config: &mut LaravelConfig, env: &Env) {
        let mut section = MmdbConfig::default();
        if let Some(path) = env.get::<String>("MMDB_DATABASE_PATH")
            && !path.trim().is_empty()
        {
            section.database_path = Some(PathBuf::from(path));
        }
        if let Some(v) = env.get::<usize>("MMDB_MAX_FILE_SIZE") {
            section.max_file_size = v;
        }
        if let Some(v) = env.get::<usize>("MMDB_MAX_DEPTH") {
            section.max_depth = v;
        }
        if let Some(v) = env.get::<usize>("MMDB_MAX_VALUES") {
            section.max_values = v;
        }
        if let Some(v) = env.get::<usize>("MMDB_MAX_PAYLOAD_BYTES") {
            section.max_payload_bytes = v;
        }
        if let Some(v) = env.get::<bool>("MMDB_LAZY_LOAD") {
            section.lazy_load = v;
        }
        config.set(section);
    }

    fn register(&self, app: &mut Registrar) {
        app.singleton(|app: Container| async move {
            let section = app.config().get::<MmdbConfig>().cloned().unwrap_or_default();
            MmdbService::from_config(section).map_err(|err| laravel::abort_with(500, err.to_string()))
        });
    }
}
