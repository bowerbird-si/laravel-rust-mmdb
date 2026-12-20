# Getting started

Install `laravel-rust-mmdb`, open a MaxMind DB file from disk or memory, inspect its metadata, and query IPv4 or IPv6 addresses in a few minutes.

## Prerequisites

- Rust 1.99 or newer (edition 2024).
- A MaxMind DB v2 (`.mmdb`) file on disk or in memory.
- For framework integration: `laravel-rust` 0.4. If you do not use Laravel for Rust, depend on `laravel-rust-mmdb-core` instead.

## Installation

Add `laravel-rust-mmdb` to `Cargo.toml`:

```toml
[dependencies]
laravel-rust-mmdb = { git = "https://github.com/bowerbird-si/laravel-rust-mmdb" }
```

For the framework-free core reader (it depends only on `libc`, on Unix):

```toml
[dependencies]
laravel-rust-mmdb-core = { git = "https://github.com/bowerbird-si/laravel-rust-mmdb" }
```

## Minimal lookup

Open a `.mmdb` database with `Reader::open` (or `Reader::from_bytes` for an in-memory buffer), read `metadata()`, and look up an IP address with `get_with_prefix_len`:

```rust
use laravel_rust_mmdb::{MmdbError, Reader, Value};

fn lookup_example(path: &str) -> Result<(), MmdbError> {
    let reader = Reader::open(path)?;
    let meta = reader.metadata()?;
    println!("{} (IPv{}, {}-bit records)", meta.database_type, meta.ip_version, meta.record_size);

    let (record, prefix_len) = reader.get_with_prefix_len("192.0.2.10")?;
    if let Some(value) = record {
        let city = value
            .get_path(&["city", "names", "en"])
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        println!("192.0.2.10/{prefix_len} -> {city}");
    }

    reader.close()?;
    Ok(())
}
```

If an IP address is absent from the search tree, `get` returns `Ok(None)` and `get_with_prefix_len` returns `Ok((None, prefix_len))`. Calling `close()` releases the in-memory buffer; subsequent calls return `Err(MmdbError::Closed)`. Dropping a `Reader` without calling `close()` frees its buffer automatically.

## Laravel for Rust setup

Register `MmdbServiceProvider` during application bootstrap to load `MmdbConfig` from `MMDB_*` environment variables and bind a singleton `MmdbService`:

```rust
use laravel::Application;
use laravel_rust_mmdb::{MmdbConfig, MmdbService, MmdbServiceProvider};

async fn boot_example(path: std::path::PathBuf) {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(MmdbServiceProvider::new());
        })
        .with_config(move |config, _| {
            config.section_mut::<MmdbConfig>().database_path = Some(path);
        })
        .create();

    let service = app.resolve::<MmdbService>().await;
    let _record = service.get("192.0.2.10");
}
```

When `MMDB_DATABASE_PATH` is unset, the application still boots and callers can open individual `.mmdb` files on demand with `service.open_path(path)`.

## Next steps

- Tune resource bounds and environment keys in [Configuration](configuration.md).
- Browse complete usage patterns in the [Cookbook](cookbook.md).
- Compare PHP and Rust calls in [Migrating from PHP](migrating-from-php.md).
