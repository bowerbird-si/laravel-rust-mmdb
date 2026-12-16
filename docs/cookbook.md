# Cookbook

Task-oriented recipes for querying city records, sharing one reader across threads, hot-reloading databases in Laravel, and bounding untrusted uploads.

Every recipe below is compiled and verified in [`crates/laravel-rust-mmdb/tests/cookbook.rs`](../crates/laravel-rust-mmdb/tests/cookbook.rs).

## Extract city and country fields with prefix length

**Goal:** Query an IP address, extract nested UTF-8 fields without manual pattern matching, and return the matching CIDR prefix length.

**Complete code:**

```rust
use laravel_rust_mmdb::{MmdbError, Reader, Value};

struct GeoSummary {
    city: Option<String>,
    country_iso: Option<String>,
    prefix_len: u8,
}

fn lookup_geo(reader: &Reader, ip: &str) -> Result<Option<GeoSummary>, MmdbError> {
    let (record, prefix_len) = reader.get_with_prefix_len(ip)?;
    let Some(value) = record else {
        return Ok(None);
    };
    Ok(Some(GeoSummary {
        city: value
            .get_path(&["city", "names", "en"])
            .and_then(Value::as_str)
            .map(str::to_owned),
        country_iso: value
            .get_path(&["country", "iso_code"])
            .and_then(Value::as_str)
            .map(str::to_owned),
        prefix_len,
    }))
}
```

**How it works and pitfalls:** `Value::get_path` walks nested `Value::Map` entries and returns `None` if any intermediate key is missing or not a map. For IPv4 lookups inside an IPv6 database, `prefix_len` is always in `0..=32` (never `96 + bits`). If the IPv6 database has no `::/96` IPv4 subtree and a broader prefix such as `::/64` matches, `prefix_len` is `0`.

## Share one `Reader` across worker threads

**Goal:** Open a database once at startup and run concurrent IPv4 and IPv6 lookups from multiple threads with zero locking on the decode path.

**Complete code:**

```rust
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::thread;
use laravel_rust_mmdb::Reader;

fn concurrent_lookups(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let reader = Arc::new(Reader::open(path)?);
    let mut workers = Vec::new();

    for ip in [
        IpAddr::V4(Ipv4Addr::new(192, 0, 2, 55)),
        "2001:db8:1:2::42".parse()?,
    ] {
        let shared = Arc::clone(&reader);
        workers.push(thread::spawn(move || shared.get_ip_with_prefix_len(ip)));
    }

    for handle in workers {
        let (_record, prefix_len) = handle.join().expect("worker finished")?;
        println!("matched /{prefix_len}");
    }
    Ok(())
}
```

**How it works and pitfalls:** `Reader` holds an immutable `Arc<[u8]>` buffer and allocates per-lookup decode budgets on the stack. Passing parsed `IpAddr` values to `get_ip` / `get_ip_with_prefix_len` avoids reparsing IP strings in hot loops. Note that an IPv4-mapped IPv6 address (`::ffff:192.0.2.1`) is an `IpAddr::V6` and returns `Err(MmdbError::Ipv6InIpv4Database(_))` on an IPv4-only database.

## Register `MmdbServiceProvider` and reload after a file update

**Goal:** Serve lookups from a Laravel singleton and pick up a refreshed `.mmdb` file on disk without restarting the server or risking `SIGBUS`.

**Complete code:**

```rust
use std::fs;
use std::path::PathBuf;
use laravel::Application;
use laravel_rust_mmdb::{MmdbConfig, MmdbService, MmdbServiceProvider};

async fn reload_after_update(db_path: PathBuf, next_file: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    let cfg_path = db_path.clone();
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(MmdbServiceProvider::new());
        })
        .with_config(move |config, _| {
            let mmdb = config.section_mut::<MmdbConfig>();
            mmdb.database_path = Some(cfg_path);
            mmdb.max_file_size = 64 * 1024 * 1024;
        })
        .create();

    let service = app.resolve::<MmdbService>().await;
    println!("before: {}", service.metadata()?.database_type);

    // Replace the file atomically, then swap the in-memory Reader.
    fs::rename(&next_file, &db_path)?;
    service.reload()?;
    println!("after: {}", service.metadata()?.database_type);
    Ok(())
}
```

**How it works and pitfalls:** Because `Reader` reads the file into memory instead of using `mmap`, replacing the file on disk never crashes active requests. `service.reload()` validates the new file before acquiring the write lock, so a corrupt replacement file leaves the previously loaded reader active and returns an error to the updater.

## Inspect an untrusted `.mmdb` upload with strict limits

**Goal:** Parse a user-supplied or third-party `.mmdb` buffer with tighter bounds than the 512 MiB / 2 MiB defaults and distinguish limit hits from syntax corruption.

**Complete code:**

```rust
use laravel_rust_mmdb::{LimitKind, MmdbError, Reader, ReaderOptions};

fn inspect_untrusted(bytes: Vec<u8>, ip: &str) -> Result<(), MmdbError> {
    let opts = ReaderOptions::new()
        .with_max_file_size(1024 * 1024)
        .with_max_depth(128)
        .with_max_values(1_024)
        .with_max_payload_bytes(64 * 1024);

    let reader = Reader::from_bytes_with_options(bytes, opts)?;
    match reader.get(ip) {
        Ok(Some(val)) => println!("record: {val:?}"),
        Ok(None) => println!("not found"),
        Err(MmdbError::LimitExceeded { kind: LimitKind::MaxValues, limit }) => {
            println!("rejected amplification bomb at {limit} values");
        }
        Err(err) => return Err(err),
    }
    Ok(())
}
```

**How it works and pitfalls:** All four limits are enforced during both metadata decoding (on open) and data-section decoding (on lookup). Every lookup starts with a fresh budget, so a failed over-limit lookup never poisons subsequent queries on the same `Reader`.
