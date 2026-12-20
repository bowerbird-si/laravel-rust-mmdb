# MaxMind DB Reader Threat Model

MaxMind DB (`.mmdb`) files are binary structures containing an IP binary search tree, a pointer-linked data section, and trailing metadata. When databases come from external feeds, user uploads, or untrusted storage, a crafted small `.mmdb` file can cause severe memory amplification, CPU exhaustion, stack overflow, out-of-bounds reads, or `SIGBUS` crashes if parsed without bounds.

## Trust Boundaries

- **Untrusted input:** Raw `.mmdb` file bytes opened from disk (`open`) or passed in memory (`from_bytes` / `OpenBytes`), including the search tree nodes, 16-byte separator, data-section records, internal pointers, and trailing metadata map.
- **Untrusted input (per request):** IP address strings passed to `get` / `get_with_prefix_len` (often derived from HTTP headers or peer addresses).
- **Trusted boundary:** Reader configuration limits (`max_file_size`, `max_depth`, `max_values`, `max_payload_bytes`) and database file paths supplied by the host application.
- **Output consumers:** Geolocation drivers (`laravel-rust-location`, `laravel-go-location`), access controls, logging pipelines, and HTTP handlers consuming decoded records, prefix lengths, or metadata.

## Threats and Mitigations

| Threat | Attack Vector | Mitigation Enforced by Package |
| --- | --- | --- |
| **Oversized file allocation** | Huge `.mmdb` file passed to the file opener, or a file growing while it is read. | Check `size <= max_file_size` (default 512 MiB) before allocating, and bound reads with `take(max_file_size + 1)` / `io.LimitReader`. |
| **Blocking or special file open** | Directory, device or named pipe passed to the file opener; opening a named pipe for reading waits until a writer connects. | Open non-blocking on Unix (`O_NONBLOCK`) and require a regular file (`is_file()` / `Mode().IsRegular()`), so the path is refused at once and never read. |
| **`SIGBUS` / UB from concurrent file replacement** | Database updater truncates or overwrites a memory-mapped `.mmdb` file in place while lookups are active. | Read into an owned immutable in-memory buffer (`Arc<[u8]>` / `[]byte`) rather than using `mmap`. Zero `unsafe` code (`#![forbid(unsafe_code)]` in Rust). |
| **Pointer DAG fan-out (CPU & memory DoS)** | Small data section where each level's array or map contains two pointers to the level below (`2^N` logical nodes from hundreds of bytes). | Enforce per-operation decoded value budget (`max_values`, default `65,536`) under the MaxMind DB Spec flat rule, recharging children on every visit to a pointed-to container. |
| **Payload amplification DoS** | Array of thousands of pointers referencing one large UTF-8 string or `bytes` value (low value count, multi-gigabyte materialized output). | Enforce per-operation materialized string/bytes byte budget (`max_payload_bytes`, default `2 MiB`) BEFORE reading/allocating, recharging shared targets on every visit. |
| **Pointer cycles & stack overflow** | Direct pointer-to-pointer chains, self-pointing pointers, container-pointer cycles (`array -> pointer -> array`), or deeply nested containers. | Reject direct pointer-to-pointer immediately; enforce `max_depth` (default `512`) across maps, arrays, and pointer hops; use bounded stack frames or iterative decoding. |
| **Header-only pre-allocation bomb** | Truncated array/map/string header claiming millions of entries or bytes with zero trailing payload. | Charge `max_values`, `max_payload_bytes`, and scalar max widths BEFORE reading or allocating; cap initial container capacity (never pass untrusted declared counts straight to `with_capacity` / `make`). |
| **Search-tree cycles & out-of-bounds reads** | Node index pointing back to an ancestor, truncated search tree, record value inside the 16-byte separator (`node_count + 1 ..= node_count + 15`), or pointer landing in metadata or past EOF. | Validate `node_count * node_byte_size + 16 <= metadata_marker_offset` eagerly on open; isolate data-section reads to `[data_section_start, metadata_marker_offset)` and metadata reads to `[metadata_start, file_size)`; reject separator-range pointers and loops exceeding 32/128 bits. |
| **Metadata confusion & oversized metadata** | Trailing garbage > 128 KiB, duplicate metadata keys causing parser disagreement, or crafted pointers inside metadata. | Scan at most the trailing 128 KiB for the last metadata marker; run metadata decode under the exact same depth/value/payload limits; reject duplicate keys in the metadata map and `description` map. |
| **Panics & integer overflow on 32-bit/64-bit** | Arithmetic overflow computing `node_count * node_byte_size + 16`, pointer offset addition, or malformed UTF-8 / float widths. | Checked arithmetic (`checked_mul`/`checked_add` in Rust; explicit overflow checks in Go tested under `GOARCH=386`), strict per-type byte widths, UTF-8 validation, no `unwrap`/`expect`, and no unchecked slice indexing. |
| **Malformed IP injection / parser confusion** | CIDR ranges, ports, zone IDs, whitespace, or non-IP strings passed as IP lookup arguments. | Strict IPv4/IPv6 address parsing returning `InvalidIpAddress` / `ErrInvalidIP`; reject IPv6 addresses on IPv4-only databases. |
| **Cross-request state leakage / races** | Concurrent lookups sharing a reader across web worker threads or goroutines. | Immutable backing buffer and per-call stack-local decode budgets; zero shared mutable cursor or global state. |

## Verification

- Unit, integration, and PHP conformance tests exercise every limit, boundary, and corrupt-file case using synthetic `.mmdb` databases.
- Committed fuzz targets (`fuzz_open_and_lookup`, `fuzz_decoder`, `fuzz_ip_parsing`) test arbitrary inputs for panics, hangs and excessive allocations when someone runs `cargo fuzz run <target>`; nothing schedules them. The release review of 20 Dec 2026 ran each for 90 seconds under an 8 GiB memory cap: 361,273, 2,359,189 and 12,893,862 executions, no crash, peak RSS under 560 MB.
- Vulnerability reports follow [SECURITY.md](../SECURITY.md).
