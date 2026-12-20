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
| `ValueError` from `inet_pton()` (a NUL byte in the address) | `MmdbError::InvalidIpAddress(String)`, like any other malformed address |

## Deliberate differences from PHP

Every deliberate difference is a `diverged` row in [`parity.toml`](../parity.toml). The [troubleshooting page](troubleshooting.md) names the error you get for each. Code that relied on PHP being lenient needs a change; code that reads a well-formed database, such as one written by the official writer, behaves the same.

1. **Concurrent and reentrant lookups (`reader.reentrancy`):** PHP uses a shared mutable file stream cursor and throws `\BadMethodCallException` if a lookup is re-entered on the same `Reader`. Rust backs `Reader` with an immutable `Arc<[u8]>` buffer and per-call stack-local decode budgets, so `Reader` is `Send + Sync` and concurrent lookups succeed safely instead of failing.
2. **File size cap (`reader.max_file_size`):** `Reader::open` refuses a file larger than `max_file_size` (512 MiB by default, configurable via `ReaderOptions::with_max_file_size` or `MMDB_MAX_FILE_SIZE`) with `LimitExceeded`. PHP opens a file of any size.
3. **Metadata field types (`metadata.field_types`):** the database is refused on open when a format version does not fit 16 bits, `node_count` 32 bits or `build_epoch` 64 bits, when `database_type` or a `description` value is not a `utf8_string`, when `languages` is not an array or when `description` is not a map. PHP accepts all of these.
4. **Search tree checked on open (`metadata.layout_check`):** a database whose search tree and separator run past the metadata marker is refused on open. PHP opens it and every lookup throws `InvalidDatabaseException`.
5. **Repeated metadata keys (`metadata.duplicate_keys`):** refused on open. PHP keeps the last value.
6. **String types (`decoder.string_types`):** a `utf8_string` that is not valid UTF-8, or a map key that is not a `utf8_string` (including `bytes`), fails the lookup with `InvalidDatabase`. PHP returns the bytes unchanged and accepts the key.
7. **Integer and boolean widths (`decoder.scalar_widths`):** an integer wider than its type (`uint16` up to 2 bytes, `uint32` 4, `int32` 4, `uint64` 8, `uint128` 16) or a boolean of a size other than 0 or 1 fails the lookup. PHP decodes the integer from up to 16 bytes and reads the boolean as true.
8. **Data section bounds (`decoder.section_bounds`):** a record cut off at the end of the data section, or a pointer aiming past it, fails the lookup. PHP reads on into the separator and the metadata.
9. **Native unsigned 64-bit and 128-bit integers:** `Value::Uint64(u64)` and `Value::Uint128(u128)` (plus `Metadata.build_epoch: u64`) are stored natively instead of switching to decimal strings above `PHP_INT_MAX` or requiring `ext-gmp`.

## Migration traps

- **Empty PHP associative arrays vs Rust maps:** In PHP, an empty MMDB map and an empty MMDB array are both `[]`. In Rust they remain distinct: `Value::Map(BTreeMap::new())` vs `Value::Array(Vec::new())`.
- **Float32 precision:** MMDB type 15 (`float`) decodes to `Value::Float(f32)` rather than widening to `f64` automatically. Cast with `f64::from(v)` when matching PHP's widened `float`.
- **IPv4-mapped IPv6 addresses:** Passing `"::ffff:192.0.2.1"` to an IPv4-only database returns `Err(MmdbError::Ipv6InIpv4Database(_))` in both PHP and Rust.
