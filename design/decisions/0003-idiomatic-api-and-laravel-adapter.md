# ADR 0003: Idiomatic Rust and Go API Surface and Laravel Adapters

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

`maxmind-db/reader` exposes a single PHP `Reader` class backed by a mutable file stream handle and returns untyped PHP associative arrays, `int|string` for large unsigned integers, and `null` on missing records. Our Rust and Go packages also need to serve as clean building blocks for our existing `laravel-rust-location` and `laravel-go-location` packages, which open local `.mmdb` databases configured via Laravel config and perform concurrent IP lookups.

## Decisions

1. **Rust crate split (`laravel-rust-mmdb-core` + `laravel-rust-mmdb`):**
   - `laravel-rust-mmdb-core` (`crates/laravel-rust-mmdb-core`): framework-free pure-Rust MaxMind DB reader with zero framework dependencies. Exposes `Reader`, `ReaderOptions`, `Metadata`, `Value` (`#[non_exhaustive]`), and `MmdbError` (`#[non_exhaustive]`).
   - `laravel-rust-mmdb` (`crates/laravel-rust-mmdb`): thin Laravel for Rust adapter depending on `laravel-rust-mmdb-core` and `laravel-rust = { version = "0.3", default-features = false }`, re-exporting core types and providing:
     - `MmdbConfig` (config section / env keys `MMDB_DATABASE_PATH`, `MMDB_MAX_FILE_SIZE`, `MMDB_MAX_DEPTH`, `MMDB_MAX_VALUES`, `MMDB_MAX_PAYLOAD_BYTES`).
     - `MmdbServiceProvider` registering `MmdbConfig` and a singleton `MmdbService` (lookup service supporting `get`, `get_ip`, `get_with_prefix_len`, `get_ip_with_prefix_len`, `metadata`, and opening an alternate path via `open_path` for callers like `laravel-rust-location`).
2. **Go module layout (`github.com/bowerbird-si/laravel-go-mmdb`):**
   - Root package `mmdb`: zero external dependencies beyond the Go standard library. Exposes `Reader`, `Option` (`WithMaxFileSize`, `WithMaxDepth`, `WithMaxValues`, `WithMaxPayloadBytes`), `Metadata`, `Value`, `Uint128`, and sentinel errors (`ErrInvalidDatabase`, `ErrInvalidIP`, `ErrIPv6InIPv4Database`, `ErrClosed`, `ErrLimitExceeded`). Supports both `string` and `netip.Addr` lookups (`Get`, `GetAddr`, `GetWithPrefixLen`, `GetAddrWithPrefixLen`).
   - Adapter subpackage `laravelmmdb`: depends on `go.laravel.com v0.3.0`, providing `Config`, `Service`, and Laravel service-provider registration exposing the configured `*mmdb.Reader` and lookup service usable by `laravel-go-location`.
3. **Native unsigned 64-bit and 128-bit integers:**
   - Rust uses native `u64` and `u128` inside `Value`.
   - Go uses native `uint64` and a dedicated `Uint128` value type (offering big-endian bytes, decimal `String()`, `Hex()`, and `*big.Int` conversion) so 128-bit values require neither external libraries nor lossy float conversions.
4. **Concurrency & reentrancy (`reader.reentrancy`):**
   - Because our Rust and Go readers use immutable in-memory buffers with per-call stack-local decode budgets, concurrent and nested lookups on a single `Reader` are inherently safe (`Send + Sync` in Rust, goroutine-safe in Go). Unlike PHP's shared stream handle, concurrent/reentrant lookups succeed safely rather than failing; record `reader.reentrancy` as `diverged` with this rationale (or cover it cleanly per the parity review).

## Consequences

- Framework-free callers can depend directly on `laravel-rust-mmdb-core` or `github.com/bowerbird-si/laravel-go-mmdb` with zero Laravel overhead.
- `laravel-rust-location` and `laravel-go-location` can adopt the Laravel adapter lookup service or core reader directly with matching 512 MiB default file caps, metadata inspection (`database_type`), and thread-safe lookups.
