# Security

Review the trust boundaries, memory safety guarantees, decoder anti-amplification limits, and fuzzing targets enforced by `laravel-rust-mmdb`.

For vulnerability reporting and supported versions, see [SECURITY.md](../SECURITY.md). The full threat model and design rationale live in [`design/threat-model.md`](../design/threat-model.md) and [`design/decisions/0002-in-memory-reading-and-security-limits.md`](../design/decisions/0002-in-memory-reading-and-security-limits.md).

## Trust boundaries

- **Untrusted binary input:** `.mmdb` files opened from disk (`Reader::open`) or byte buffers (`Reader::from_bytes`), including search-tree nodes, separator bytes, data-section records, pointers, and metadata.
- **Untrusted per-request input:** IP address strings passed to `get` and `get_with_prefix_len` (commonly extracted from peer sockets or HTTP proxy headers).
- **Trusted application configuration:** `ReaderOptions` / `MmdbConfig` limits and file paths supplied by the host application.

## What this package enforces

1. **Zero `unsafe` code and no `mmap`:** Both `laravel-rust-mmdb-core` and `laravel-rust-mmdb` compile with `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and denied `clippy::unwrap_used` / `clippy::expect_used`. Reading regular files into an owned immutable `Arc<[u8]>` prevents `SIGBUS` crashes when background updaters replace or truncate `.mmdb` files on disk.
2. **Bounded file loading:** `Reader::open` opens the file non-blocking on Unix (`O_NONBLOCK`), requires a regular file (a directory, device or named pipe is `InvalidDatabase` and a pipe never waits for a writer), and checks `len <= max_file_size` (default 512 MiB) before allocating. It then reads through `io::Read::take(max_file_size + 1)`, so a file growing between `metadata` and `read` cannot exhaust memory.
3. **Eager section isolation:** On open, the reader searches at most the trailing 128 KiB for the last metadata marker, validates `node_count * node_byte_size + 16 <= metadata_marker_offset` with checked arithmetic, isolates data-section reads to `[data_section_start, metadata_marker_offset)`, and isolates metadata reads to `[metadata_start, file_size)`.
4. **Bounded iterative data decoding:**
   - Explicit heap stack (`Vec<Frame>`) prevents call-stack overflow even at deep nesting.
   - `max_depth` (default `512`) bounds maps, arrays, and pointer hops, stopping indirect container-pointer cycles.
   - Direct pointer-to-pointer chains and self-pointing pointers fail immediately with `MmdbError::InvalidDatabase`.
   - `max_values` (default `65,536`) charges container sizes before allocating (and caps initial `Vec` preallocation), stopping header-only preallocation bombs and `2^N` pointer DAG fan-out.
   - `max_payload_bytes` (default 2 MiB) charges UTF-8 strings and `bytes` before reading and re-charges on every pointer revisit, stopping payload amplification.
5. **Strict format validation:** Rejects separator-range tree records (`node_count + 1 ..= node_count + 15`), search-tree cycles (exceeding 32 or 128 bits), duplicate keys in metadata and `description`, invalid UTF-8 strings, non-string map keys, oversized integer widths, deprecated/unknown types, and booleans with size `> 1`.

## What your application must still do

- **Validate file paths from configuration or uploads:** Do not pass user-controlled paths straight to `Reader::open` or `MmdbService::open_path`.
- **Replace databases atomically:** Write downloaded `.mmdb` files to a sibling temporary path and `rename` them before calling `MmdbService::reload()`.
- **Tighten limits for untrusted uploads:** If accepting external `.mmdb` files, lower `max_file_size`, `max_values`, and `max_payload_bytes` via `ReaderOptions`.
- **Validate proxy headers before IP lookup:** Only trust `X-Forwarded-For` or similar headers from verified proxies before passing extracted IPs into `get()`.

## Fuzzing coverage

Three `cargo-fuzz` targets with synthetic seed corpora live under [`fuzz/`](../fuzz/):

- `fuzz_open_and_lookup`: arbitrary bytes fed into `Reader::from_bytes_with_options` followed by `metadata()`, `get()`, and `get_with_prefix_len()` across IPv4 and IPv6 addresses.
- `fuzz_decoder`: arbitrary byte slices fed directly into `decode_data_value` at offset `0`.
- `fuzz_ip_parsing`: arbitrary strings fed into IPv4 and IPv6 readers to verify panic-free IP validation.
