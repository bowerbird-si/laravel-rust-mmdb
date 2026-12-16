# Migrating from PHP

Map `maxmind-db/reader` PHP calls, `Metadata` properties, exception classes, and deliberate differences directly to `laravel-rust-mmdb`.

## Before and after

PHP (`maxmind-db/reader` v1.15.0):

```php
<?php

use MaxMind\Db\Reader;

$reader = new Reader('/var/lib/geo/city.mmdb');
$meta = $reader->metadata();
[$record, $prefixLen] = $reader->getWithPrefixLen('192.0.2.10');
$city = $record['city']['names']['en'] ?? null;
$reader->close();
```

Rust (`laravel-rust-mmdb`):

```rust
use laravel_rust_mmdb::{Reader, Value};

let reader = Reader::open("/var/lib/geo/city.mmdb")?;
let meta = reader.metadata()?;
let (record, prefix_len) = reader.get_with_prefix_len("192.0.2.10")?;
let city = record
    .as_ref()
    .and_then(|v| v.get_path(&["city", "names", "en"]))
    .and_then(Value::as_str);
reader.close()?;
```

## API mapping

| PHP (`maxmind-db/reader`) | Rust (`laravel-rust-mmdb`) |
| --- | --- |
| `new Reader($path)` | `Reader::open(path)` or `Reader::open_with_options(path, opts)` |
| *(in-memory buffer)* | `Reader::from_bytes(bytes)` or `Reader::from_bytes_with_options(bytes, opts)` |
| `$reader->get($ip)` | `reader.get(ip)` or `reader.get_ip(ip_addr)` |
| `$reader->getWithPrefixLen($ip)` | `reader.get_with_prefix_len(ip)` or `reader.get_ip_with_prefix_len(ip_addr)` |
| `$reader->metadata()` | `reader.metadata()` |
| `$reader->close()` | `reader.close()` |
| `$meta->binaryFormatMajorVersion` | `meta.binary_format_major_version` (`u16`) |
| `$meta->binaryFormatMinorVersion` | `meta.binary_format_minor_version` (`u16`) |
| `$meta->buildEpoch` | `meta.build_epoch` (`u64`) |
| `$meta->databaseType` | `meta.database_type` (`String`) |
| `$meta->description` | `meta.description` (`BTreeMap<String, String>`) |
| `$meta->ipVersion` | `meta.ip_version` (`u16`) |
| `$meta->languages` | `meta.languages` (`Vec<String>`) |
| `$meta->nodeByteSize` | `meta.node_byte_size` (`usize`) |
| `$meta->nodeCount` | `meta.node_count` (`u32`) |
| `$meta->recordSize` | `meta.record_size` (`u16`) |
| `$meta->searchTreeSize` | `meta.search_tree_size` (`u64`) |

## Error mapping

| PHP Exception | Rust `MmdbError` variant |
| --- | --- |
| `\InvalidArgumentException` (missing/unreadable file) | `MmdbError::Io(std::io::Error)` |
| `\InvalidArgumentException` (invalid IP string) | `MmdbError::InvalidIpAddress(String)` |
| `\InvalidArgumentException` (IPv6 on IPv4-only DB) | `MmdbError::Ipv6InIpv4Database(String)` |
| `\BadMethodCallException` (read/close on closed reader) | `MmdbError::Closed` |
| `InvalidDatabaseException` (corrupt file, bad metadata/tree/types) | `MmdbError::InvalidDatabase(String)` |
| `InvalidDatabaseException` (depth, value count, or payload limit) | `MmdbError::LimitExceeded { kind, limit }` |

## Deliberate differences from PHP

Every deliberate difference is recorded in [`parity.toml`](../parity.toml) and [`design/decisions/`](../design/decisions/):

1. **Concurrent and reentrant lookups (`reader.reentrancy`):** PHP uses a shared mutable file stream cursor and throws `\BadMethodCallException` if a lookup is re-entered on the same `Reader`. Rust backs `Reader` with an immutable `Arc<[u8]>` buffer and per-call stack-local decode budgets, so `Reader` is `Send + Sync` and concurrent lookups succeed safely instead of failing.
2. **In-memory file size cap (`max_file_size`):** `Reader::open` enforces a default 512 MiB cap (configurable via `ReaderOptions::with_max_file_size` or `MMDB_MAX_FILE_SIZE`) before loading the file into memory.
3. **Native unsigned 64-bit and 128-bit integers:** `Value::Uint64(u64)` and `Value::Uint128(u128)` (plus `Metadata.build_epoch: u64`) are stored natively instead of switching to decimal strings above `PHP_INT_MAX` or requiring `ext-gmp`.
4. **Strict MaxMind DB v2 format validation (ADR 0002):** Rejects duplicate keys in the metadata map and its `description` map, rejects invalid UTF-8 bytes in type 2 strings, rejects non-string map keys (including `bytes`), rejects oversized integer widths before reading, and rejects booleans with control size `> 1`.

## Migration traps

- **Empty PHP associative arrays vs Rust maps:** In PHP, an empty MMDB map and an empty MMDB array are both `[]`. In Rust they remain distinct: `Value::Map(BTreeMap::new())` vs `Value::Array(Vec::new())`.
- **Float32 precision:** MMDB type 15 (`float`) decodes to `Value::Float(f32)` rather than widening to `f64` automatically. Cast with `f64::from(v)` when matching PHP's widened `float`.
- **IPv4-mapped IPv6 addresses:** Passing `"::ffff:192.0.2.1"` to an IPv4-only database returns `Err(MmdbError::Ipv6InIpv4Database(_))` in both PHP and Rust.
