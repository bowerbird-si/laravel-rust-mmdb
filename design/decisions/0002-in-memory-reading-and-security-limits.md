# ADR 0002: In-Memory Reading, Security Limits, and Strict Spec Validation

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

MaxMind DB files are parsed from untrusted binary bytes, and geolocation databases on servers are frequently replaced on disk by background updaters. Several implementation choices—memory mapping vs. in-memory buffers, file size caps, and strict adherence to the MaxMind DB File Format Specification v2.0 on malformed encodings—need explicit agreement so Rust and Go behave consistently.

## Decisions

1. **In-memory reading by default (no `mmap`):**
   - `Reader::open` / `Open` checks that the target is a regular file and its size does not exceed `max_file_size` (default **512 MiB** = `536,870,912` bytes, matching `laravel-rust-location` and `laravel-go-location`), then reads the file into an owned immutable buffer (`Arc<[u8]>` in Rust, `[]byte` in Go) using a bounded reader (`take(max_file_size + 1)` / `io.LimitReader`).
   - This keeps Rust 100% `#![forbid(unsafe_code)]`, prevents `SIGBUS` crashes when external updaters overwrite or truncate a `.mmdb` file in place, and guarantees lock-free concurrent lookups.
2. **Decoder resource limits (matching MaxMind DB Spec v2.0):**
   - `max_depth = 512` (incremented on entering a map, entering an array, or following a pointer).
   - `max_values = 65,536` (flat rule: root = 1, array charges `size` up front, map charges `2 * size` up front, pointer charges 0 extra while pointed-to containers recharge children).
   - `max_payload_bytes = 2,097,152` (2 MiB cumulative UTF-8 string + bytes payload per decode operation, checked before reading/allocating, recharged on each pointer follow).
   - All four limits (`max_file_size`, `max_depth`, `max_values`, `max_payload_bytes`) are configurable via reader options while defaulting to the safe values above.
3. **Eager search-tree and section-boundary validation on open:**
   - Validate with checked arithmetic that `search_tree_size + 16 <= metadata_marker_offset` before returning an open `Reader`.
   - Isolate data-section reads strictly to `[search_tree_size + 16, metadata_marker_offset)` and metadata reads strictly to `[metadata_start, file_size)`.
   - Reject search-tree record values in `[node_count + 1, node_count + 15]` explicitly.
4. **Strict MaxMind DB Spec v2.0 validation on malformed data fields:**
   - **Duplicate metadata keys:** Reject duplicate keys in the top-level metadata map and its `description` map, as required by MaxMind DB Spec "Database Metadata".
   - **UTF-8 strings:** Validate that type `2` (UTF-8 string) payloads contain valid UTF-8 (RFC 3629), returning `InvalidDatabase` on invalid UTF-8 sequences.
   - **Map keys:** Require map keys (directly or via pointer) to have type `2` (UTF-8 string); reject `bytes` (type `4`) and all other non-string types as map keys.
   - **Per-type integer byte widths:** Enforce `uint16 <= 2`, `uint32 <= 4`, `int32 <= 4`, `uint64 <= 8`, `uint128 <= 16` bytes BEFORE reading payload bytes.
   - **Boolean control size:** Enforce `size == 0` (`false`) or `size == 1` (`true`) per MaxMind DB Spec "boolean - 14"; reject `size > 1` with `InvalidDatabase`.
   - **Major format version:** Accept any valid unsigned 16-bit integer (`0..=65535`) for `binary_format_major_version` and `binary_format_minor_version` (including `binary_format_major_version != 2`), matching PHP's observable behaviour of validating only that both fields are non-negative integers and exposing their decoded values on `Metadata`. Reject missing, negative, non-integer, or out-of-range values with `InvalidDatabase`. All structural invariants (`record_size` in `{24, 28, 32}`, `ip_version` in `{4, 6}`, search-tree bounds, data-section type tags, and decoder resource limits) remain strictly enforced regardless of the declared major version.
5. **Typed limit errors:**
   - Rust may expose `MmdbError::LimitExceeded { kind, limit }` alongside `MmdbError::InvalidDatabase`; Go exposes `ErrLimitExceeded` (wrapping or matched alongside `ErrInvalidDatabase` as appropriate, documented in Go doc comments). Both satisfy conformance assertions checking that over-limit inputs fail cleanly.

## Consequences

- Both Rust and Go ports enforce identical defence-in-depth bounds, zero `unsafe` memory mapping, and strict MaxMind DB Spec v2.0 validation.
- Malformed inputs cannot cause panics, `SIGBUS`, out-of-bounds reads, or memory/CPU exhaustion.
