# MaxMind DB Reader Behaviour Specification

This document specifies the observable behaviour of [`maxmind-db/reader`](https://github.com/maxmind/MaxMind-DB-Reader-php) (`v1.15.0`, commit `135915ad1ce99520fccfebb8f4ce53cf848dcc78`, licensed under `Apache-2.0`) for independent MIT implementations in Rust (`laravel-rust-mmdb-core` and `laravel-rust-mmdb`) and Go (`github.com/bowerbird-si/laravel-go-mmdb`), produced under the two-session separation process for non-notice-only upstreams.

## 1. Boundary and Provenance

`maxmind-db/reader` is licensed under `Apache-2.0`. Both `laravel-rust-mmdb` (core and Laravel adapter crates) and `laravel-go-mmdb` are licensed under `MIT`.

- **Implementers MUST NOT read `maxmind-db/reader`'s PHP source code, C extension source code, PHP tests, or upstream test databases.**
- Implement exclusively from this specification, the public MaxMind DB File Format Specification v2.0 cited in Section 2, and the black-box PHP parity fixtures in `conformance/fixtures/` (or `testdata/conformance/` in Go).
- Every `.mmdb` file used for conformance testing is synthesized from scratch by our own writer script built from the public format specification, using only RFC 5737 / RFC 3849 documentation IP ranges (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`, `2001:db8::/32`) and invented place names and values. No MaxMind, GeoLite2, DB-IP, IPinfo, or other real-world or third-party databases are ever used.
- `README.md` MUST keep its `## Provenance` section stating that the package is an independent implementation containing no code from `maxmind-db/reader`, and `NOTICE` MUST keep the notice disclaiming ported code.
- **Scope:** Read-only MaxMind DB (`.mmdb`) v2 binary format reader: opening from a filesystem path or in-memory byte slice, metadata parsing and validation, IPv4 and IPv6 binary search tree traversal across 24-, 28-, and 32-bit record sizes (including IPv4 lookups in an IPv6 tree), prefix-length reporting (`getWithPrefixLen`), full data-section decoding (pointers, UTF-8 strings, IEEE-754 doubles and floats, raw bytes, `uint16`/`uint32`/`uint64`/`uint128`, `int32`, maps, arrays, booleans, extended types and sizes), error behaviour for invalid databases, invalid IP addresses, and closed readers, plus Laravel adapters exposing a configured reader and lookup service usable by `laravel-rust-location` and `laravel-go-location`.
- **Out of scope:** Writing or modifying `.mmdb` files, GeoIP2 web-service HTTP calls, database download/update scheduling (handled by the `location` packages), and C extension bindings.

---

## 2. Public Standards and Primary References

Implementers MUST derive all binary layout, bit-packing, type-tag, pointer-offset, and resource-limit rules from public specifications:

1. **MaxMind DB File Format Specification v2.0** (`https://maxmind.github.io/MaxMind-DB/`, CC BY-SA 3.0):
   - **Version:** Separate `binary_format_major_version` and `binary_format_minor_version` (major version `2`, minor version `0`; minor additions should not break readers).
   - **Overview:** Three consecutive file sections: Binary Search Tree, 16-byte Data Section Separator, Output Data Section, followed by Database Metadata.
   - **Database Metadata:** Located by scanning backward from EOF for the **last** occurrence of the 14-byte marker `\xAB\xCD\xEFMaxMind.com` within the trailing **128 KiB** (`131,072` bytes, inclusive of the marker). Metadata is a data-section map whose internal pointers are relative to the first byte immediately after the marker. Required keys: `node_count`, `record_size`, `ip_version`, `database_type`, `binary_format_major_version`, `binary_format_minor_version`, `build_epoch`. Optional keys: `languages`, `description`. Duplicate keys in the metadata map or `description` map are invalid.
   - **Calculating the Search Tree Section Size:** `node_byte_size = (record_size * 2) / 8 = record_size / 4`; `search_tree_size = node_byte_size * node_count`.
   - **Binary Search Tree Section — Node Layout:** Node `0` starts at byte offset `0`. Big-endian unsigned records:
     - **24-bit** (`node_byte_size = 6`): left = 3 bytes `[0..3]`, right = 3 bytes `[3..6]`.
     - **28-bit** (`node_byte_size = 7`): middle byte `b[3]` stores high 4 bits of left in `b[3] >> 4` and high 4 bits of right in `b[3] & 0x0F`; left = `((b[3] & 0xF0) << 20) | u24_be(b[0..3])`, right = `((b[3] & 0x0F) << 24) | u24_be(b[4..7])`.
     - **32-bit** (`node_byte_size = 8`): left = 4 bytes `[0..4]`, right = 4 bytes `[4..8]`.
   - **Search Lookup Algorithm:** Convert IP to big-endian bits (32 bits for IPv4, 128 bits for IPv6). Bit `0` picks left record; bit `1` picks right record.
     - `record < node_count`: continue to node `record`.
     - `record == node_count`: address not found (empty leaf).
     - `record >= node_count + 16`: data pointer; data section offset is `(record - node_count) - 16`, so file offset is `(record - node_count) + search_tree_size`.
     - `node_count < record < node_count + 16`: invalid (falls inside the 16-byte separator).
   - **IPv4 addresses in an IPv6 tree:** Stored under `::/96` (96 leading zero bits followed by the 32 IPv4 bits). Databases may also alias `::ffff:0:0/96` (IPv4-mapped IPv6) or `2002::/16` (6to4) in the tree itself; the reader traverses whatever tree structure is present without rewriting IPv6 addresses.
   - **Data Section Separator:** 16 zero bytes between the search tree and the output data section; data section begins at `search_tree_size + 16`.
   - **Output Data Section & Data Field Format:** Control byte `TTTSSSSS` (top 3 bits = type `1..=7`, or `0` for extended type where the next byte `E` gives `type = E + 7` for `E >= 1`).
     - Type numbers: `1` pointer, `2` UTF-8 string, `3` double (8-byte IEEE-754 binary64 BE), `4` bytes, `5` uint16 (0..=2 bytes BE), `6` uint32 (0..=4 bytes BE), `7` map, `8` int32 (0..=4 bytes BE two's complement), `9` uint64 (0..=8 bytes BE), `10` uint128 (0..=16 bytes BE), `11` array, `12` data cache container (deprecated), `13` end marker (deprecated), `14` boolean (size `0` or `1`, no payload), `15` float (4-byte IEEE-754 binary32 BE).
     - Payload / container size (bottom 5 bits `S`): `0..=28` direct; `29` = `29 + u8`; `30` = `285 + u16_be`; `31` = `65,821 + u24_be` (max `16,843,036`).
     - Pointers (`001SSVVV`): `SS = 0` -> 11-bit `((VVV << 8) | b0)`; `SS = 1` -> 19-bit `((VVV << 16) | u16_be) + 2048`; `SS = 2` -> 27-bit `((VVV << 24) | u24_be) + 526,336`; `SS = 3` -> 32-bit `u32_be` (`VVV` ignored). Added to section base (`search_tree_size + 16` for data section, metadata start offset for metadata). Pointer-to-pointer is illegal.
   - **Reader Resource Limits:** Recommended bounds: maximum nesting depth `512` (maps, arrays, and pointer hops), maximum decoded values `65,536` per operation under the flat accounting rule, and bounded materialized string/bytes payload (`2 MiB` per decode operation).
2. **RFC 4291 / RFC 5952** (IPv6 addressing and canonical text representation) and **RFC 791** (IPv4 addressing).
3. **IEEE 754-2008** (binary32 and binary64 floating-point representation).
4. **RFC 3629** (UTF-8 encoding).

---

## 3. Observable Behaviour Specification (All 45 Abilities)

Every ability below corresponds one-to-one with a row in `parity.toml`. Section 4 specifies the security bounds that apply across opening, search-tree traversal, and data decoding.

> Section 7 records the inputs on which PHP v1.15.0 is more lenient than this section states, as observed by running it as a black box. The ports keep the rules written here and list each such input as a `diverged` row in `parity.toml`.

### 3.1 Reader Lifecycle & Opening (`reader.*`)

| Ability ID | PHP Equivalent | Core | Observable Behaviour |
| --- | --- | --- | --- |
| `reader.open_file` | `Reader::__construct(string $database)` | Yes | Open a `.mmdb` file from a filesystem path. Reject directories (`InvalidDatabase`), missing or unreadable files (`Io` / `FileNotFound` — `\InvalidArgumentException` in PHP), and non-MMDB files lacking the metadata marker within the last 128 KiB (`InvalidDatabase`). Validate metadata and precompute the IPv4 start node (for IPv6 trees). Enforce configurable `max_file_size` before reading into memory (ADR 0002). |
| `reader.open_bytes` | In-memory constructor (`from_bytes` / `OpenBytes`) | Yes | Open a reader directly from an in-memory byte buffer without filesystem access, running the exact same metadata marker search, metadata validation, structural bounds validation, and IPv4 start node computation as `reader.open_file`. |
| `reader.metadata` | `Reader::metadata(): Metadata` | Yes | Return a copy/clone (or immutable view) of the parsed `Metadata` for an open reader. If the reader has been closed, return a `Closed` error (PHP: `\BadMethodCallException` `"Attempt to read from a closed MaxMind DB."`). |
| `reader.close` | `Reader::close(): void` | Yes | Explicitly close the reader and release its backing storage/state. Calling `close()` on an already-closed reader returns a `Closed` error (PHP: `\BadMethodCallException` `"Attempt to close a closed MaxMind DB."`). Subsequent calls to `get()`, `get_with_prefix_len()`, or `metadata()` return a `Closed` error (PHP: `\BadMethodCallException` `"Attempt to read from a closed MaxMind DB."`). Dropping a Rust `Reader` without calling `close()` frees resources normally. |
| `reader.reentrancy` | `Reader` concurrent / reentrant lookup guard | No | PHP rejects nested/reentrant lookups on one reader because it shares a mutable file stream cursor (`\BadMethodCallException` `"A lookup is already in progress..."`). In Rust and Go, readers backed by immutable memory (or stateless positional reads) have no shared mutable cursor and are safely concurrent (`Send + Sync` in Rust, goroutine-safe in Go); see ADR 0003. |

---

### 3.2 Metadata (`metadata.*`)

| Ability ID | PHP Equivalent | Core | Observable Behaviour |
| --- | --- | --- | --- |
| `metadata.format_version` | `Metadata::$binaryFormatMajorVersion`, `$binaryFormatMinorVersion` | Yes | Required unsigned 16-bit integers (`binary_format_major_version`, `binary_format_minor_version`) decoded from the metadata map. Reject missing, negative, or non-integer values with `InvalidDatabase`. Accept any valid unsigned 16-bit integer (`0..=65535`) for both major and minor versions (including `binary_format_major_version != 2`), matching PHP's observable behaviour while continuing to enforce all structural, search-tree, decoder, and resource-limit invariants (ADR 0002). |
| `metadata.database_type` | `Metadata::$databaseType` | Yes | Required UTF-8 string (`database_type`) from the metadata map. Reject missing or non-string values with `InvalidDatabase`. |
| `metadata.ip_version` | `Metadata::$ipVersion` | Yes | Required unsigned 16-bit integer (`ip_version`). MUST be `4` or `6`; any other value or type returns `InvalidDatabase`. |
| `metadata.record_size` | `Metadata::$recordSize` | Yes | Required unsigned 16-bit integer (`record_size`). MUST be `24`, `28`, or `32`; any other value or type returns `InvalidDatabase`. |
| `metadata.node_count` | `Metadata::$nodeCount` | Yes | Required unsigned 32-bit integer (`node_count`). `0` is valid (empty tree; every valid IP lookup returns not-found with prefix length `0`). Negative, string, or non-integer values return `InvalidDatabase`; counts whose search tree would overflow platform offset limits return `InvalidDatabase` / `UnsupportedPlatform`. |
| `metadata.build_epoch` | `Metadata::$buildEpoch` | Yes | Required unsigned 64-bit integer (`build_epoch`) representing Unix epoch seconds, stored natively as `u64` / `uint64` (in PHP, returned as `int` up to `PHP_INT_MAX` and decimal `string` above `PHP_INT_MAX`). Missing, negative, or non-integer values return `InvalidDatabase`. |
| `metadata.languages` | `Metadata::$languages` | Yes | Optional array of UTF-8 strings (`languages`). Defaults to an empty list `[]` when omitted. If present, MUST be an array whose every element is a UTF-8 string; otherwise return `InvalidDatabase`. |
| `metadata.description` | `Metadata::$description` | Yes | Optional map of locale code strings to UTF-8 description strings (`description`). Defaults to an empty map `{}` when omitted. If present, MUST be a map whose every value is a UTF-8 string (and no duplicate locale keys); otherwise return `InvalidDatabase`. |
| `metadata.derived_sizes` | `Metadata::$nodeByteSize`, `$searchTreeSize` | Yes | Computed deterministically with checked arithmetic: `node_byte_size = record_size / 4` (`6` for 24-bit, `7` for 28-bit, `8` for 32-bit) and `search_tree_size = node_count * node_byte_size`. Reject databases where `search_tree_size + 16` overflows or exceeds the byte offset of the metadata start marker (ADR 0002). |
| `metadata.pointers` | Pointers within the metadata map | Yes | Pointers inside the metadata section resolve relative to `metadata_start` (the byte immediately following the 14-byte `\xAB\xCD\xEFMaxMind.com` marker). Applies to metadata keys, description keys/values, language entries, and `database_type`. |
| `metadata.validation` | `Metadata::__construct()` & marker search | Yes | Locate the **last** occurrence of `\xAB\xCD\xEFMaxMind.com` in `[max(0, file_size - 131072), file_size]`. Require the decoded metadata root to be a map. Reject missing marker, non-map root, missing required fields, wrong field types, duplicate keys in the metadata map or `description` map (per MaxMind DB Spec "Database Metadata"), or metadata exceeding decoder depth/value/payload limits. Unknown extra metadata keys are allowed (forward compatibility for minor format versions). |

---

### 3.3 Search Tree & IP Lookups (`lookup.*`)

| Ability ID | PHP Equivalent | Core | Observable Behaviour |
| --- | --- | --- | --- |
| `lookup.get` | `Reader::get(string $ipAddress)` | Yes | Look up an IP address and return the decoded value (`Some(Value)` / `Value, true`), or `None` / `nil, false` (`null` in PHP) when the tree terminates at `node_count`. Accepts both string IP addresses and native `IpAddr` / `netip.Addr` via idiomatic methods. |
| `lookup.get_with_prefix_len` | `Reader::getWithPrefixLen(string $ipAddress)` | Yes | Return `(Option<Value>, u8)` / `(Value, int, error)` where `prefix_len` is the number of search-tree bit steps consumed before hitting either `node_count` (not found) or a data pointer (`> node_count`). For IPv4 lookups (in either an IPv4 or IPv6 database), `prefix_len` is in `0..=32`. For IPv6 lookups, `prefix_len` is in `0..=128`. |
| `lookup.record_size_24` | 24-bit tree traversal | Yes | Each node is 6 bytes: left record = `u24_be(node[0..3])`, right record = `u24_be(node[3..6])`. |
| `lookup.record_size_28` | 28-bit tree traversal | Yes | Each node is 7 bytes: left record = `((node[3] & 0xF0) << 20) \| u24_be(node[0..3])`, right record = `((node[3] & 0x0F) << 24) \| u24_be(node[4..7])`. Notice the high nibble of `node[3]` belongs to the **left** record and the low nibble of `node[3]` belongs to the **right** record. |
| `lookup.record_size_32` | 32-bit tree traversal | Yes | Each node is 8 bytes: left record = `u32_be(node[0..4])`, right record = `u32_be(node[4..8])`. |
| `lookup.ipv4_in_ipv4_tree` | IPv4 lookup on `ip_version = 4` | Yes | Start at node `0`, walk up to 32 big-endian bits of the IPv4 address (MSB first: bit 0 of byte 0 is the root decision). Stop as soon as `node >= node_count`; `prefix_len` equals the number of bits traversed (`0..=32`). |
| `lookup.ipv6_in_ipv6_tree` | IPv6 lookup on `ip_version = 6` | Yes | Start at node `0`, walk up to 128 big-endian bits of the IPv6 address (MSB first). Stop as soon as `node >= node_count`; `prefix_len` equals the number of bits traversed (`0..=128`). Supports full, compressed (`::`), and IPv4-embedded IPv6 syntax (`::192.0.2.1`, `::ffff:192.0.2.1`, `2001:db8::1`), traversing any `::ffff:0:0/96` or `2002::/16` tree aliases encoded in the database. |
| `lookup.ipv4_in_ipv6_tree` | IPv4 lookup on `ip_version = 6` | Yes | Precompute `ipv4_start` on open by starting at node `0` and taking left (bit `0`) up to 96 times while `node < node_count`. On an IPv4 lookup, start at `node = ipv4_start` and walk up to 32 bits of the IPv4 address. **Critical edge case (no IPv4 search tree):** If the IPv6 tree terminated before 96 zero-bits (for example a `::/64` record covering all of `::/96`), `ipv4_start` is already `>= node_count`, so the 32-bit loop performs `0` steps and returns `(record_or_none, 0)` (prefix length `0`). When `ipv4_start < node_count`, `prefix_len` is the number of IPv4 bits traversed (`1..=32`), NOT `96 + bits`. By contrast, looking up `::192.0.2.1` or `::ffff:192.0.2.1` as an IPv6 address traverses all 128 bits and returns an IPv6 prefix length (`0..=128`, e.g. `120` for a `/24` inside `::/96` or `::ffff:0:0/96`). |
| `lookup.ipv6_in_ipv4_error` | IPv6 lookup on `ip_version = 4` | Yes | Looking up an IPv6 address against an `ip_version = 4` database MUST fail with `Ipv6InIpv4Database` / `ErrIPv6InIPv4Database` (PHP: `\InvalidArgumentException` `"Error looking up <ip>. You attempted to look up an IPv6 address in an IPv4-only database."`). Note: in Go, `netip.Addr` representing an IPv4-mapped IPv6 address (`::ffff:192.0.2.1`, where `addr.Is4In6()` is true and `addr.Is6()` is true) is an IPv6 address and MUST be rejected on an IPv4-only database, matching PHP `inet_pton` returning 16 bytes. |
| `lookup.invalid_ip_error` | Invalid IP string passed to `get` / `getWithPrefixLen` | Yes | Reject empty strings, hostnames, CIDR strings (`"192.0.2.1/24"`), bracketed addresses (`"[2001:db8::1]"`), port suffixes (`"192.0.2.1:80"`), zone IDs (`"fe80::1%eth0"`), and leading/trailing whitespace with `InvalidIpAddress` / `ErrInvalidIP` (PHP: `\InvalidArgumentException` `"The value \"<ip>\" is not a valid IP address."`). |

---

### 3.4 Data Section Decoder (`decoder.*`)

| Ability ID | MMDB Type # | Core | Observable Behaviour |
| --- | --- | --- | --- |
| `decoder.pointer` | `1` (`001SSVVV`) | Yes | Decode pointer target offset relative to `pointer_base` (`search_tree_size + 16` in the data section; `metadata_start` in metadata): `SS=0` -> `((VVV << 8) \| b0)`; `SS=1` -> `(((VVV << 16) \| u16_be) + 2048)`; `SS=2` -> `(((VVV << 24) \| u24_be) + 526336)`; `SS=3` -> `u32_be` (ignoring `VVV`). Follow the pointer to decode the target value, then resume sequential decoding immediately after the pointer's own bytes. Pointers are valid in root values, array elements, map values, and map keys. Direct pointer-to-pointer (a pointer whose target byte has type `1`) is illegal and MUST fail with `InvalidDatabase`. |
| `decoder.utf8_string` | `2` | Yes | Read `size` bytes after the control/size header (checking payload byte budget first). Empty string (`""`) when `size == 0`. Validate UTF-8 per MaxMind DB Spec ("contains valid utf8"; see ADR 0002). |
| `decoder.double` | `3` | Yes | Require `size == 8` (reject any other size with `InvalidDatabase`). Decode 8 big-endian bytes as IEEE-754 binary64 (`f64` / `float64`), preserving `-0.0`, `±Inf`, and `NaN` bit patterns. |
| `decoder.bytes` | `4` | Yes | Read `size` raw bytes after the control/size header (checking payload byte budget first). Empty byte slice when `size == 0`. Arbitrary binary bytes (including NULs and non-UTF-8 sequences) are preserved losslessly. |
| `decoder.uint16` | `5` | Yes | Big-endian unsigned integer of `0..=2` bytes (`size == 0` -> `0`). Left-pad shorter lengths with leading zero bytes. Reject `size > 2` with `InvalidDatabase` before reading (ADR 0002). |
| `decoder.uint32` | `6` | Yes | Big-endian unsigned integer of `0..=4` bytes (`size == 0` -> `0`). Left-pad shorter lengths with leading zero bytes. Reject `size > 4` with `InvalidDatabase` before reading (ADR 0002). |
| `decoder.map` | `7` | Yes | `size` is the count of key/value pairs (NOT byte length). `size == 0` is an empty map. Check depth and charge `2 * size` against the value budget before decoding any entry. For each pair, decode the key (which may be a direct UTF-8 string or a pointer resolving to a UTF-8 string; reject any non-UTF-8-string key with `InvalidDatabase`), then decode the value. If a map in the data section repeats a key, the later value overwrites the earlier value (matching PHP associative arrays); in the metadata section and its `description` map, duplicate keys MUST be rejected per MaxMind DB Spec "Database Metadata" (ADR 0002). |
| `decoder.int32` | `8` (ext `1`) | Yes | Big-endian signed 32-bit two's complement integer of `0..=4` bytes. Per MaxMind DB Spec "integer formats": `size == 0` -> `0`; `size` in `1..=3` is zero-extended on the left (always positive, e.g. `1` byte `0xFF` -> `+255`, NOT `-1`); `size == 4` is interpreted as signed 32-bit two's complement (`0x80000000` -> `-2147483648`, `0xFFFFFFFF` -> `-1`). Reject `size > 4` with `InvalidDatabase` before reading. |
| `decoder.uint64` | `9` (ext `2`) | Yes | Big-endian unsigned 64-bit integer of `0..=8` bytes (`size == 0` -> `0`, up to `2^64 - 1 = 18446744073709551615`). Stored natively as `u64` / `uint64` (no string fallback needed on 64-bit or 32-bit targets). Reject `size > 8` with `InvalidDatabase` before reading (ADR 0002). |
| `decoder.uint128` | `10` (ext `3`) | Yes | Big-endian unsigned 128-bit integer of `0..=16` bytes (`size == 0` -> `0`, up to `2^128 - 1 = 340282366920938463463374607431768211455`). Stored natively as `u128` in Rust and a 128-bit unsigned value type (e.g. `Uint128` wrapping `[16]byte` with decimal/hex formatting and `*big.Int` conversion) in Go. Reject `size > 16` with `InvalidDatabase` before reading. |
| `decoder.array` | `11` (ext `4`) | Yes | `size` is the count of ordered elements (NOT byte length). `size == 0` is an empty array. Check depth and charge `size` against the value budget before decoding any element. Elements may be any valid data type including nested containers and pointers. |
| `decoder.boolean` | `14` (ext `7`) | Yes | Zero payload bytes. Per MaxMind DB Spec "boolean - 14": `size == 0` -> `false`, `size == 1` -> `true`. Reject `size > 1` with `InvalidDatabase` (ADR 0002). |
| `decoder.float` | `15` (ext `8`) | Yes | Require `size == 4` (reject any other size with `InvalidDatabase`). Decode 4 big-endian bytes as IEEE-754 binary32 (`f32` / `float32`). Note: in PHP, `unpack('G', ...)` widens binary32 to PHP `float` (IEEE-754 binary64), so e.g. `1.1f32` becomes `1.100000023841858` when cast to `f64`. |
| `decoder.extended_size` | All non-pointer types | Yes | Bottom 5 bits `s = ctrl & 0x1F`: if `s < 29`, `size = s`; if `s == 29`, read 1 byte `b0` and `size = 29 + b0` (`29..=284`); if `s == 30`, read 2 bytes BE `u16` and `size = 285 + u16` (`285..=65,820`); if `s == 31`, read 3 bytes BE `u24` and `size = 65,821 + u24` (`65,821..=16,843,036`). Truncated size bytes return `InvalidDatabase`. |
| `decoder.invalid_types_and_sizes` | `0`, `12`, `13`, `>= 16`, bad widths | Yes | Reject extended type byte `0` (`0 + 7 = 7 < 8`), deprecated types `12` (data cache container) and `13` (end marker), unknown types `>= 16`, `double` with `size != 8`, `float` with `size != 4`, integers exceeding their type width (`uint16 > 2`, `uint32 > 4`, `int32 > 4`, `uint64 > 8`, `uint128 > 16`), `boolean` with `size > 1`, and any read extending past the valid section boundary. |

---

### 3.5 Resource Limits & Corrupt Database Defence (`security.*`)

| Ability ID | Spec Reference / PHP Equivalent | Core | Observable Behaviour |
| --- | --- | --- | --- |
| `security.max_depth` | MaxMind DB Spec "Maximum Data Structure Depth" (`512`) | Yes | Maintain nesting depth starting at `0` for the root decode. Entering a map, entering an array, or following a pointer increments depth by `1`. If `depth >= max_depth` (default `512`) when attempting to enter a container or follow a pointer, abort immediately with `MaxDepthExceeded` / `InvalidDatabase` (PHP: `"The MaxMind DB file exceeds the maximum depth"`). Boundary: 512 nested arrays containing a leaf scalar (or 256 arrays chained via 256 pointers) MUST succeed; 513 nested arrays (or 257 chained arrays) MUST fail. Also stops indirect pointer cycles through containers (e.g. an array containing a pointer to itself). |
| `security.max_values` | MaxMind DB Spec "Maximum Decoded Value Count" (`65,536`) | Yes | Per-operation value budget starting at `max_values` (default `65,536`). Charge `1` for the root value; when entering an array of length `N`, check `N <= remaining` and subtract `N` BEFORE reading or allocating any elements; when entering a map of length `N`, check `N <= remaining / 2` and subtract `2 * N` BEFORE reading or allocating any entries. Following a pointer charges `0` extra values (its slot was already charged by its container or as root), while entering a pointed-to container recharges its children on every visit — bounding exponential pointer DAG fan-out (`2^k` decodes from a tiny file). Boundary: a 65,535-element array of scalars (total 65,536 values including root) MUST succeed; 65,536 elements (65,537 values) MUST fail before reading any element (even on a truncated header). Budget resets cleanly on every new lookup, including after a failed lookup. |
| `security.max_payload_bytes` | MaxMind DB Spec "Bounding Expanded Payload" (`2 MiB`) | Yes | Per-operation cumulative payload byte budget starting at `max_payload_bytes` (default `2,097,152` = `2 MiB`) across all UTF-8 strings and `bytes` values decoded in one lookup or metadata decode. Check `size <= remaining_bytes` BEFORE reading or allocating, then subtract `size`. Re-decoding a pointed-to string or bytes target charges its `size` again on every visit (stopping payload amplification from arrays of pointers to one large value). Boundary: total payload of exactly `2,097,152` bytes MUST succeed; `2,097,153` bytes MUST fail before reading the payload (even on a truncated header). Budget resets cleanly on every new lookup, including after a failed lookup. |
| `security.corrupt_tree_and_pointers` | Search tree & pointer integrity | Yes | Reject with `InvalidDatabase`: (1) truncated search tree or `search_tree_size + 16 > metadata_marker_offset`; (2) search-tree record in `[node_count + 1, node_count + 15]` (separator range); (3) search-tree data pointer resolving outside `[data_section_start, metadata_marker_offset)`; (4) walking all 32 (IPv4) or 128 (IPv6) bits without ever reaching `node >= node_count` (tree cycle / missing leaf); (5) direct pointer-to-pointer chains (PHP: `"The MaxMind DB file contains a pointer to another pointer"`); (6) self-pointing pointers; (7) data-section pointers resolving outside `[data_section_start, metadata_marker_offset)` or metadata pointers resolving outside `[metadata_start, file_size)`. |

---

### 3.6 Error Behaviour Summary

All errors MUST be typed (`#[non_exhaustive]` error enum in Rust; sentinel errors and/or typed errors compatible with `errors.Is` / `errors.As` in Go) and MUST NEVER panic on any input byte sequence.

| Condition | Observable PHP Error | Recommended Rust Variant | Recommended Go Sentinel |
| --- | --- | --- | --- |
| Missing or unreadable file path | `\InvalidArgumentException` (`The file "..." does not exist or is not readable.`) | `MmdbError::Io` | wraps `os.ErrNotExist` / `os.ErrPermission` / `ErrIo` |
| Path is a directory or non-regular file | `InvalidDatabaseException` (`Error opening database file (...). Is this a valid MaxMind DB file?`) | `MmdbError::InvalidDatabase` | `ErrInvalidDatabase` |
| Missing metadata marker in trailing 128 KiB | `InvalidDatabaseException` (`Error opening database file (...). Is this a valid MaxMind DB file?`) | `MmdbError::InvalidDatabase` | `ErrInvalidDatabase` |
| File exceeds `max_file_size` limit | *(our security guard)* | `MmdbError::LimitExceeded` | `ErrLimitExceeded` |
| Invalid or corrupt metadata / duplicate metadata key | `InvalidDatabaseException` | `MmdbError::InvalidDatabase` | `ErrInvalidDatabase` |
| Invalid IP address string | `\InvalidArgumentException` (`The value "..." is not a valid IP address.`) | `MmdbError::InvalidIpAddress` | `ErrInvalidIP` |
| IPv6 address looked up in IPv4-only DB | `\InvalidArgumentException` (`Error looking up ... You attempted to look up an IPv6 address in an IPv4-only database.`) | `MmdbError::Ipv6InIpv4Database` | `ErrIPv6InIPv4Database` |
| Lookup or `metadata()` on closed reader | `\BadMethodCallException` (`Attempt to read from a closed MaxMind DB.`) | `MmdbError::Closed` | `ErrClosed` |
| Second `close()` on closed reader | `\BadMethodCallException` (`Attempt to close a closed MaxMind DB.`) | `MmdbError::Closed` | `ErrClosed` |
| Corrupt search tree, out-of-range pointer, truncated data, bad type/size, pointer-to-pointer, non-string map key | `InvalidDatabaseException` | `MmdbError::InvalidDatabase` | `ErrInvalidDatabase` |
| Max depth / max values / max payload bytes exceeded | `InvalidDatabaseException` (`exceeds the maximum depth` / `number of values` / `payload size`) | `MmdbError::LimitExceeded` (or `InvalidDatabase` subtype) | `ErrLimitExceeded` (matching `errors.Is(err, ErrInvalidDatabase)` or distinct sentinel — see ADR 0002) |
| Search tree / offset exceeds platform integer range | `UnsupportedPlatformException` | `MmdbError::InvalidDatabase` / `LimitExceeded` | `ErrInvalidDatabase` / `ErrLimitExceeded` |

---

## 4. Security Requirements for Implementers

`.mmdb` files can arrive from untrusted uploads, third-party feeds, or compromised mirrors. Both packages set `security_sensitive = true` in `kit.toml` and MUST defend against malicious binary databases without panicking, hanging, leaking memory, or triggering undefined behaviour. See `design/threat-model.md` and `design/decisions/0002-in-memory-reading-and-security-limits.md`.

### 4.1 Memory-Mapped vs. In-Memory Reading

- **Default to in-memory reading (NOT `mmap`):**
  - **Rust:** `#![forbid(unsafe_code)]` is mandatory in every library crate (`STANDARDS.md` §8). Memory-mapping a file (`mmap`) requires `unsafe` and is fundamentally unsound in safe Rust if another process (such as a background GeoIP database updater or `laravel-rust-location` storage sync) truncates or modifies the file in place, which triggers `SIGBUS` or violates Rust's immutable-reference aliasing guarantees. Reading a regular file (after checking `metadata.is_file()` and `len <= max_file_size`) into an owned `Arc<[u8]>` / `Vec<u8>` is 100% safe, zero-`unsafe`, immune to `SIGBUS` on concurrent replacement, and naturally `Send + Sync`.
  - **Go:** Likewise, reading a regular file (checking `info.Mode().IsRegular()` and `info.Size() <= maxFileSize`) into an immutable `[]byte` avoids platform-specific `syscall.Mmap` `SIGBUS` crashes when databases are overwritten on disk, avoids `unsafe`, and makes concurrent lookups from multiple goroutines lock-free and race-free.
  - **File size bound (`max_file_size`):** Default to **512 MiB** (`536,870,912` bytes, matching `laravel-rust-location` / `laravel-go-location`'s `DEFAULT_MAX_DATABASE_BYTES`), configurable via reader options. Reject files larger than `max_file_size` before allocating the buffer, and bound reads with `io::Read::take(max_file_size + 1)` / `io.LimitReader` so a file growing between `stat` and `read` cannot exhaust memory.

### 4.2 Search Tree & Section Boundary Validation

1. **Metadata marker search bound:** Scan at most the trailing `131,072` bytes (128 KiB) for the **last** occurrence of `\xAB\xCD\xEFMaxMind.com`. Never scan a multi-hundred-megabyte file from offset `0`.
2. **Eager section-layout validation on open:**
   - Compute `search_tree_size = node_count.checked_mul(node_byte_size)` and `data_section_start = search_tree_size.checked_add(16)`.
   - Reject immediately if either overflows OR if `data_section_start > metadata_marker_offset` (where `metadata_marker_offset = metadata_start - 14`). This prevents truncated trees from silently reading past the tree into the data section or metadata.
3. **Strict data-section slice isolation:**
   - The data-section decoder MUST only read within `[data_section_start, metadata_marker_offset)` (never across the 16-byte separator and never into the metadata section or past EOF).
   - The metadata decoder MUST only read within `[metadata_start, file_size)`.
4. **Search-tree bounds on every hop:**
   - Reject `node_count < record < node_count + 16` explicitly before computing the data offset.
   - Reject any tree traversal that finishes all 32 (IPv4) or 128 (IPv6) bits with `node < node_count` (tree cycle or missing leaf). Because the loop runs at most 32 or 128 iterations (and at most 96 iterations for `ipv4_start`), search-tree cycles are guaranteed to terminate in $O(1)$ bounded time!

### 4.3 Data-Section Decoder Limits & Anti-Amplification

1. **Depth limit (`max_depth`, default `512`):** Increment on entering a map, entering an array, or following a pointer. Reject at `depth >= max_depth`. Also prefer an explicit heap stack or verify stack frame size so 512 nested levels cannot overflow a small thread/goroutine stack.
2. **Direct pointer-to-pointer ban:** Track a boolean `allow_pointer` (`true` normally, `false` immediately after following a pointer). If the target of a pointer is itself type `1` (pointer), reject immediately with `InvalidDatabase`.
3. **Decoded value budget (`max_values`, default `65,536`):** Root costs `1`; array of `N` charges `N` up front BEFORE allocating `Vec::with_capacity` / `make([]Value, 0, cap)`; map of `N` charges `2 * N` up front BEFORE allocating! Never pass untrusted declared `size` directly to `Vec::with_capacity(size)` or `make(..., size)` — cap initial allocation (e.g. `min(size, 1024)` or `min(size, remaining_budget_and_remaining_bytes)`) so a truncated header claiming 65,000 elements does not allocate megabytes of empty slots before hitting EOF!
4. **Expanded payload byte budget (`max_payload_bytes`, default `2,097,152` = 2 MiB):** Charge every UTF-8 string and `bytes` payload BEFORE reading or allocating, including re-charging every time a pointer to a string/bytes target is followed.
5. **Fixed-width scalar width checks before reading:** Check `uint16 <= 2`, `uint32 <= 4`, `int32 <= 4`, `uint64 <= 8`, `uint128 <= 16`, `float == 4`, `double == 8`, `boolean <= 1` BEFORE reading any payload bytes.
6. **Panic-free malformed input handling:**
   - Rust: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, deny `clippy::unwrap_used` and `clippy::expect_used`. Use `slice::get`, `checked_add`/`checked_mul`/`checked_sub`, and `TryFrom` everywhere.
   - Go: explicit bounds checks before every slice index (`offset < 0 || length < 0 || offset > len(buf) || length > len(buf)-offset`), overflow-safe integer math (especially under `GOARCH=386` where `int` is 32-bit!).

### 4.4 Mandatory Fuzzing Targets

Both repositories MUST ship committed fuzz targets (with seed corpora derived solely from our synthetic `.mmdb` fixtures) before release:

1. **`fuzz_open_and_lookup`** (Rust `cargo-fuzz` / Go `FuzzOpenAndLookup`): feeds arbitrary bytes into `Reader::from_bytes` / `OpenBytes` (with tight limits, e.g. `max_file_size = 4 MiB`), and on success exercises `metadata()` plus `get` and `get_with_prefix_len` for IPv4 (`192.0.2.1`, `0.0.0.0`, `255.255.255.255`) and IPv6 (`2001:db8::1`, `::192.0.2.1`, `::ffff:192.0.2.1`, `::`).
2. **`fuzz_decoder`** (`FuzzDecoder`): feeds arbitrary byte slices directly into the data-section decoder at offset `0` with default resource limits, verifying panic-freedom and bounded time/memory.
3. **`fuzz_ip_parsing`** (`FuzzIPParsing`): feeds arbitrary strings into `get` / `get_with_prefix_len` against a valid synthetic IPv4 and IPv6 database, verifying malformed IP inputs return `InvalidIpAddress` / `ErrInvalidIP` cleanly.

---

## 5. Idiomatic Language Architecture & Laravel Adapters

### 5.1 Rust (`laravel-rust-mmdb`)

- **Two-crate workspace** (released in lockstep at the same version):
  - `laravel-rust-mmdb-core` (`crates/laravel-rust-mmdb-core`): framework-free pure-Rust MaxMind DB reader. `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, `clippy::unwrap_used` and `clippy::expect_used` denied, edition 2024, MSRV 1.99, `license = "MIT"`, zero heavy dependencies (standard library only for the core reader; optional `serde` feature if desired for typed record deserialization).
    - Core types: `Reader` (`open`, `open_with_options`, `from_bytes`, `from_bytes_with_options`, `get`, `get_ip`, `get_with_prefix_len`, `get_ip_with_prefix_len`, `metadata`, `close`, `is_closed`), `ReaderOptions` (builder with `max_file_size`, `max_depth`, `max_values`, `max_payload_bytes`), `Metadata`, `Value` (`#[non_exhaustive]` enum: `Utf8String(String)`, `Double(f64)`, `Float(f32)`, `Bytes(Vec<u8>)`, `Uint16(u16)`, `Uint32(u32)`, `Int32(i32)`, `Uint64(u64)`, `Uint128(u128)`, `Bool(bool)`, `Array(Vec<Value>)`, `Map(BTreeMap<String, Value>)`, with ergonomic typed accessor helpers like `as_map()`, `get_field(key)`, `as_str()`, `as_u16()`, `as_f64()`, `as_array()`, `as_bytes()`), and `MmdbError` (`#[non_exhaustive]`).
    - Thread-safety: `Reader` is `Send + Sync` (using e.g. `Arc<ReaderInner>` or `RwLock<Option<ReaderInner>>` / `AtomicBool` to support `close()` cleanly while allowing lock-free concurrent reads).
  - `laravel-rust-mmdb` (`crates/laravel-rust-mmdb`): thin Laravel for Rust adapter depending on `laravel-rust-mmdb-core` and `laravel-rust = { version = "0.3", default-features = false }`, re-exporting core types and providing:
    - `MmdbConfig` loaded from Laravel config / environment (`MMDB_DATABASE_PATH`, `MMDB_MAX_FILE_SIZE`, `MMDB_MAX_DEPTH`, `MMDB_MAX_VALUES`, `MMDB_MAX_PAYLOAD_BYTES`, `MMDB_LAZY_LOAD` or optional path so apps without a local DB configured can still boot cleanly and fail or open on demand).
    - `MmdbServiceProvider` registering `MmdbConfig` and a singleton `MmdbService` (lookup service holding the configured `Reader` or opening from configured path, exposing `get`, `get_ip`, `get_with_prefix_len`, `get_ip_with_prefix_len`, `metadata`, and `open_path` / `reload` so `laravel-rust-location` can delegate local `.mmdb` lookups directly to it).

### 5.2 Go (`laravel-go-mmdb`)

- **Single module** `github.com/bowerbird-si/laravel-go-mmdb`:
  - Root package `mmdb`: zero external dependencies beyond the Go standard library (`net/netip`, `math`, `math/big`, `encoding/binary`, `os`, `io`, `sync/atomic`, `unicode/utf8`).
    - Core types: `Reader` (`Open(path, opts...)`, `OpenBytes(data, opts...)`, `Get(ip string)`, `GetAddr(ip netip.Addr)`, `GetWithPrefixLen(ip string)`, `GetAddrWithPrefixLen(ip netip.Addr)`, `Metadata() (Metadata, error)`, `Close() error`), `Option` functional options (`WithMaxFileSize`, `WithMaxDepth`, `WithMaxValues`, `WithMaxPayloadBytes`), `Metadata`, `Value` (and/or `Uint128` type with `Bytes()`, `String()`, `Hex()`, `BigInt()` plus ergonomic map/slice/scalar helpers and optional `Decode(dst any)` / `Lookup` helper usable by `laravel-go-location`).
    - Exported sentinel errors (`ErrInvalidDatabase`, `ErrInvalidIP`, `ErrIPv6InIPv4Database`, `ErrClosed`, `ErrLimitExceeded`) usable with `errors.Is`.
    - Safe for concurrent goroutine calls after `Open`/`OpenBytes`.
  - Thin Laravel for Go adapter subpackage `laravelmmdb` (depending on `go.laravel.com v0.3.0`):
    - `Config` (`DatabasePath`, `MaxFileSize`, `MaxDepth`, `MaxValues`, `MaxPayloadBytes`) loaded from `MMDB_*` environment/config keys.
    - `Service` / `Provider` exposing the configured `*mmdb.Reader` and lookup methods (`Get`, `GetAddr`, `GetWithPrefixLen`, `Metadata`, `OpenPath`) usable directly by `laravel-go-location`.
    - Note for 32-bit CI (`GOARCH=386`): if `go.laravel.com@v0.3.0` does not build on 32-bit `386`, exclude `./laravelmmdb/...` in `kit.toml` (`test_386_exclude`) while keeping root package `mmdb` 100% 32-bit clean.

---

## 6. Black-Box PHP Conformance Fixtures

`laravel-rust-mmdb` owns the shared PHP parity fixtures in `conformance/fixtures/`. `laravel-go-mmdb` pins the owner's commit and syncs them via `scripts/kit parity sync` into `testdata/conformance/`.

- **Synthetic `.mmdb` databases only:** `conformance/php/build_mmdbs.php` implements an original MaxMind DB v2 binary writer derived exclusively from the public MaxMind DB File Format Specification v2.0. It synthesizes every test `.mmdb` file from scratch using only documentation IP ranges (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`, `2001:db8::/32`) and invented names/values. No upstream or real-world databases are ever used.
- **Oracle execution:** `conformance/php/generate.php` runs `maxmind-db/reader` `v1.15.0` exclusively through its public API (`Reader::__construct`, `get`, `getWithPrefixLen`, `metadata`, `close`, and `Metadata` public properties) inside the pinned PHP 8.4 FrankenPHP Docker image (`[environment] image` in `parity.toml`, with `gmp` enabled for 128-bit/64-bit unsigned integer decoding) and writes deterministic JSON fixtures plus the synthetic `.mmdb` files to `conformance/fixtures/`.
- **Fixture format (`format_version: 1`):**
  - `conformance/fixtures/manifest.json`: `format_version`, `generated_by` (`format_version`, `generator`, `php`, `packages`, `extensions`), `files` (case count per fixture group), and `total_cases`.
  - Group files (`metadata.json`, `lookup_ipv4.json`, `lookup_ipv6.json`, `data_types.json`, `pointers.json`, `errors_and_limits.json`): each contains `generated_by`, `group`, and `cases` where each case has `id`, `ability`, `op`, `db` (filename under `conformance/fixtures/dbs/` or special sentinel like missing file / directory), optional `ip`, `expected` (`status`: `"ok"` or `"error"`, typed value encoding or error category/message), and `notes`.
  - **Typed JSON value encoding in fixtures:** Because JSON cannot distinguish `bytes` from `utf8_string`, `float32` from `float64`, `int32` from `uint16`/`uint32`/`uint64`/`uint128`, or non-finite IEEE-754 values (`±Inf`, `NaN`), fixture outputs encode records cleanly: non-UTF-8/binary `bytes` are hex-encoded under a `{"$bytes_hex": "..."}` marker (when listed in the case's `bytes_fields`), non-finite floats use `{"$float": "Inf" | "-Inf" | "NaN"}`, large unsigned integers exceeding signed 64-bit max use decimal strings matching PHP `gmp` output, empty PHP associative arrays (`map` with 0 entries) serialize as JSON `[]`, and maps preserve deterministic sorted key order.
  - Synthetic `.mmdb` files are written deterministically by `conformance/generate.sh` into `conformance/fixtures/dbs/` so both Rust and Go conformance tests load the exact same binary files alongside their expected outputs.
- **Fixture count rule:** `[fixtures] count` in `parity.toml` equals `total_cases` in `conformance/fixtures/manifest.json` (the sum of case entries across all group JSON files).

---

## 7. Release Review: Where PHP Is More Lenient (20 Dec 2026)

The release review ran the PHP package as a black box in the pinned image, on synthetic databases built by `conformance/php/build_mmdbs.php`. For each input below, PHP does something other than §3 and §4 ask of the ports. The ports keep their rules (ADR 0002). Each input is a `diverged` row in `parity.toml`, a case in `conformance/cases/differences.json`, and its fixture holds PHP's answer.

| Input | PHP v1.15.0 | The ports |
| --- | --- | --- |
| `binary_format_major_version` 70000, encoded as `uint32` | Opens; exposes 70000 | `InvalidDatabase` on open (`metadata.field_types`) |
| `build_epoch` 2^64 + 5, encoded as `uint128` | Opens; exposes a decimal string | `InvalidDatabase` on open (`metadata.field_types`) |
| `node_count` 2^32, encoded as `uint64` | Opens; every lookup throws "The MaxMind DB file contains bad data" | `InvalidDatabase` on open (`metadata.field_types`) |
| `node_count` 100 in a one-node file | Opens; every lookup throws "The MaxMind DB file's search tree is corrupt" | `InvalidDatabase` on open (`metadata.layout_check`) |
| `languages` as a map of strings; `description` as an array of strings | Opens | `InvalidDatabase` on open (`metadata.field_types`) |
| `database_type` as `bytes` or holding invalid UTF-8; a `description` value as `bytes` | Opens | `InvalidDatabase` on open (`metadata.field_types`) |
| A repeated key in the metadata map or in `description` | Opens; keeps the last value | `InvalidDatabase` on open (`metadata.duplicate_keys`) |
| A `utf8_string` that is not valid UTF-8 | Returns the bytes unchanged | The lookup fails (`decoder.string_types`) |
| A map key of type `bytes`, direct or through a pointer | Accepted | The lookup fails (`decoder.string_types`) |
| A boolean of size 2 or 65,821 | `true` | The lookup fails (`decoder.scalar_widths`) |
| `uint16` of 3 or 8 bytes, `uint32` of 5 bytes, `uint64` of 16 bytes | Decoded as an integer of that width: 66051, 2, 2 and `"5"` | The lookup fails (`decoder.scalar_widths`) |
| An `int32` of 8 bytes; an integer of 17 bytes | Throws "The MaxMind DB file's data section contains bad data" | The lookup fails too |
| A record cut off at the end of the data section | Reads on into the 16-byte separator and the metadata and returns what it finds; a `uint16` of 2 bytes with 1 present gives 427 | The lookup fails (`decoder.section_bounds`) |
| A pointer aiming past the data section, into the metadata | Returns the metadata map as the value | The lookup fails (`decoder.section_bounds`) |
| An IP address containing a NUL byte | `ValueError` from `inet_pton()`, an `Error` and not the reader's `InvalidArgumentException` | The invalid-IP error |

PHP and the ports agree on these inputs, which now have fixtures too: an octet with a leading zero, whitespace other than a space (a tab, a newline), three octets, a hexadecimal octet, a trailing dot, a leading plus, a percent-encoded zone, a 300-digit octet, an IPv4-mapped address in hexadecimal form on an IPv4 database, an empty file, a file holding only the metadata marker, and a missing metadata field.

One difference is not about a malformed file: PHP shares one stream handle per reader and refuses a second lookup while one is in progress (`reader.reentrancy`).

## 8. Session and Handover Log

| Role | Date | Scope and boundary |
| --- | --- | --- |
| Release reviewer (Rust + Go) | 2026-12-20 | Finished both packages for their first release: Laravel 0.4 and kit v0.3.31; read every commit from the first as a reviewer; ran PHP as a black box for §7 and took the fixtures from 103 to 146; fixed the search-tree offset check for 32-bit platforms, the open of a named pipe (non-blocking on Unix), and `MmdbService::close`, which re-opened the database on the next lookup. Three Rust doc comments named an internal class of the upstream (`Decoder::decode`); no code follows it, and they name the public method now. Fuzz targets: 90 seconds each under an 8 GiB memory cap, no crash. Mutation run over the reader's source: 242 compiled mutants, 212 killed; every survivor changes an error message or a preallocation size. Did not read the upstream source or tests.
| Spec writer (Rust + Go, fixture owner) | 2026-12-16 | Session `319fc2ad-064f-4cb9-81c3-805e302c6155`: read `maxmind-db/reader` `v1.15.0` (`135915ad1ce99520fccfebb8f4ce53cf848dcc78`) source, docs, and tests to inventory all 45 public abilities; wrote this no-code behaviour specification, `design/threat-model.md`, `design/decisions/`, `parity.toml`, the synthetic `.mmdb` writer from the public MaxMind DB File Format Specification v2.0, and the black-box PHP conformance fixture generator; generated fixtures in the pinned PHP 8.4 image; deleted the local upstream checkout. Read the upstream source; wrote no implementation code in any language. |
| Spec handover | 2026-12-16 | Clarified `metadata.format_version` in §3.2 and ADR 0002: accept any valid unsigned 16-bit `binary_format_major_version` and `binary_format_minor_version` (including major version != 2) while enforcing all structural and decoder invariants, backed by synthetic fixture `synth_major_v3.mmdb` (`metadata-major-version-non-2` and `metadata-major-version-non-2-lookup`). |
| Rust implementer (`laravel-rust-mmdb-core`, `laravel-rust-mmdb`) | 2026-12-16 | Session `9da40268-0a36-4f72-b549-9fa3da6817c7`: implemented `laravel-rust-mmdb-core`, `laravel-rust-mmdb`, conformance tests, fuzz targets, and documentation exclusively from this specification, the public MaxMind DB File Format Specification v2.0, and the black-box PHP conformance fixtures. Did not read the upstream source, upstream tests, or `conformance/php/vendor/`. |
