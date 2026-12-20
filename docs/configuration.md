# Configuration

Configure file size caps, decoder resource limits, and Laravel environment variables for `ReaderOptions`, `MmdbConfig`, and `MmdbServiceProvider`.

## Why limits are configured up front

MaxMind DB files contain binary search trees and pointer-linked data sections. A small crafted `.mmdb` file can encode exponential pointer fan-out or deep container chains. Both `ReaderOptions` (core) and `MmdbConfig` (Laravel) apply the MaxMind DB v2 recommended bounds by default so untrusted files cannot exhaust CPU or memory.

## Core options (`ReaderOptions`)

Build a `ReaderOptions` value and pass it to `Reader::open_with_options` or `Reader::from_bytes_with_options`:

| Builder method | Default | Purpose |
| --- | --- | --- |
| `with_max_file_size(bytes)` | `536_870_912` (512 MiB) | Rejects files or byte buffers larger than this cap before full allocation. |
| `with_max_depth(depth)` | `512` | Maximum nesting depth across maps, arrays, and pointer hops. |
| `with_max_values(values)` | `65_536` | Maximum decoded values per lookup or metadata decode under the flat rule. |
| `with_max_payload_bytes(bytes)` | `2_097_152` (2 MiB) | Maximum cumulative UTF-8 string and `bytes` payload per decode operation. |

```rust
use laravel_rust_mmdb::{Reader, ReaderOptions};

let options = ReaderOptions::new()
    .with_max_file_size(64 * 1024 * 1024)
    .with_max_depth(128)
    .with_max_values(8_192)
    .with_max_payload_bytes(256 * 1024);

let _reader = Reader::open_with_options("geo.mmdb", options);
```

Exceeding any bound returns `Err(MmdbError::LimitExceeded { kind, limit })`, where `kind` is a `LimitKind` variant (`MaxFileSize`, `MaxDepth`, `MaxValues`, or `MaxPayloadBytes`).

## Laravel environment variables (`MmdbConfig`)

`MmdbServiceProvider` populates `MmdbConfig` from these environment variables during `config()`:

| Environment variable | Struct field | Default | Notes |
| --- | --- | --- | --- |
| `MMDB_DATABASE_PATH` | `database_path` | `None` | Optional path to the default `.mmdb` file. Empty values are ignored. |
| `MMDB_MAX_FILE_SIZE` | `max_file_size` | `536_870_912` | In-memory file cap in bytes. |
| `MMDB_MAX_DEPTH` | `max_depth` | `512` | Max container and pointer depth. |
| `MMDB_MAX_VALUES` | `max_values` | `65_536` | Max decoded values per lookup. |
| `MMDB_MAX_PAYLOAD_BYTES` | `max_payload_bytes` | `2_097_152` | Max decoded string/bytes payload in bytes. |
| `MMDB_LAZY_LOAD` | `lazy_load` | `false` | When `true`, defers opening `database_path` until the first query or `reload()`. |

You can override any field programmatically inside `Application::configure().with_config(|config, _| { ... })` via `config.section_mut::<MmdbConfig>()`.

## Error behaviour when `database_path` is unset

If `database_path` is `None`, `MmdbServiceProvider` still registers `MmdbService` cleanly. Calling `service.get(...)` or `service.metadata()` returns `Err(MmdbError::Io(...))` (`ErrorKind::NotFound`), while `service.open_path(path)` and `service.open_bytes(bytes)` open arbitrary databases using the service's configured `ReaderOptions`.

## Closing the service

`MmdbService::close()` releases the loaded reader and closes the service. After it, `get`, `metadata` and `reload` return `MmdbError::Closed`, and a lazy service does not open `database_path` again: build a new `MmdbService` to read the database once more. The first `close()` returns `Ok(())`; later calls return `MmdbError::Closed`.
