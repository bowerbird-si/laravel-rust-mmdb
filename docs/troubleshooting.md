# Troubleshooting

Diagnose common `MmdbError` variants, prefix-length surprises, IPv6-in-IPv4 rejections, and resource-limit failures when working with `.mmdb` databases.

## `MmdbError::InvalidDatabase`: metadata marker not found

**Symptom:** `Reader::open` or `Reader::from_bytes` fails immediately with `could not find MaxMind DB metadata marker in trailing 128 KiB`.

**Cause:** The file is not a MaxMind DB v2 file, is still compressed (for example `.mmdb.gz` or `.tar.gz`), was truncated mid-download, or has more than 128 KiB of trailing data after the metadata marker.

**Fix:** Decompress `.tar.gz` archives before opening, write updates to a temporary file and atomically rename them into place, and verify the file ends with the MaxMind DB metadata section.

## `MmdbError::InvalidDatabase`: database path is not a regular file

**Symptom:** `Reader::open` returns `InvalidDatabase` when the path is a directory, a device such as `/dev/null`, or a named pipe.

**Cause:** `Reader::open` reads a database of up to `max_file_size` bytes into memory, so it accepts regular files only. On Unix it opens the file with `O_NONBLOCK`, because opening a named pipe for reading waits until a writer connects, and refuses anything that is not a regular file.

**Fix:** Pass the full path to the `.mmdb` file rather than its parent directory.

## `MmdbError::InvalidDatabase` on a database PHP opens

**Symptom:** A database that `maxmind-db/reader` for PHP reads without complaint fails here, on open or on the first lookup.

**Cause:** The port is stricter than PHP on malformed files: metadata field types and repeated keys, a search tree that runs past the metadata marker, invalid UTF-8 in a `utf8_string`, a map key that is not a `utf8_string`, an integer or boolean wider than its type, and a record or pointer that leaves the data section. Each is listed in [Differences from PHP](migrating-from-php.md#deliberate-differences-from-php), with a fixture that shows what PHP does.

**Fix:** Rewrite the database with a conforming writer. To check which rule a file breaks, decode its data section by hand against the MaxMind DB file format specification; `MmdbError::InvalidDatabase` names the rule in its message.

## `MmdbError::Ipv6InIpv4Database`

**Symptom:** Looking up `"2001:db8::1"` or `"::ffff:192.0.2.1"` returns `Err(MmdbError::Ipv6InIpv4Database(_))`.

**Cause:** The loaded database has `metadata.ip_version == 4`. IPv4-mapped IPv6 addresses (`::ffff:0:0/96`) are 128-bit IPv6 addresses and are rejected on IPv4-only databases, matching PHP.

**Fix:** Either load an IPv6 database (`ip_version == 6`, which supports both IPv4 and IPv6 lookups), or convert `Ipv6Addr::to_ipv4_mapped()` explicitly in your caller if your application wants IPv4 fallback on an IPv4-only database.

## `MmdbError::InvalidIpAddress`

**Symptom:** `get` or `get_with_prefix_len` rejects input strings such as `"192.0.2.1/24"`, `"192.0.2.1:8080"`, `"[2001:db8::1]"`, `"fe80::1%eth0"`, or `" 192.0.2.1 "`.

**Cause:** Lookups accept only bare RFC 791 IPv4 or RFC 4291 / RFC 5952 IPv6 addresses without CIDR suffixes, ports, brackets, zone IDs, or surrounding whitespace.

**Fix:** Strip proxy formatting (ports, brackets, whitespace) at the HTTP boundary and parse into `std::net::IpAddr` before calling `get_ip` or `get_ip_with_prefix_len`.

## `MmdbError::LimitExceeded`

**Symptom:** Opening a very large `.mmdb` fails with `LimitKind::MaxFileSize`, or decoding a record fails with `MaxDepth`, `MaxValues`, or `MaxPayloadBytes`.

**Cause:** The file or record exceeded the configured safety bound (`512 MiB` file size, `512` nesting depth, `65,536` values, `2 MiB` string/bytes payload).

**Fix:** For legitimately larger databases, raise the specific limit via `ReaderOptions` or `MMDB_MAX_*` environment variables. Do not raise limits arbitrarily for untrusted uploads; see [Security](security.md).

## Unexpected `prefix_len == 0` for an IPv4 lookup in an IPv6 database

**Symptom:** `reader.get_with_prefix_len("192.0.2.1")` returns `(Some(record), 0)` on an `ip_version == 6` database.

**Cause:** The IPv6 search tree terminated before bit 96 along the `::/96` zero-bit prefix (for example, a broad `::/64` record covers all of `::/96`), so no separate IPv4 subtree exists.

**Fix:** This matches the MaxMind DB specification and PHP `maxmind-db/reader`. If you need the IPv6 prefix length (`64`), query the IPv4-compatible IPv6 form (`::192.0.2.1`) as an IPv6 address.
