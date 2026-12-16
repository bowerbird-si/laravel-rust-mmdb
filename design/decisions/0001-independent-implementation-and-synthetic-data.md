# ADR 0001: Independent Implementation and Synthetic Conformance Data

- **Status:** Accepted
- **Date:** 2026-12-16

## Context

`maxmind-db/reader` v1.15.0 is licensed under `Apache-2.0`. Both `laravel-rust-mmdb` and `laravel-go-mmdb` ship under the `MIT` licence. Under our package standards (`STANDARDS.md` §2), no code, comments, tests, or test databases may be copied, translated, or adapted from an Apache-2.0 upstream. In addition, real-world geolocation databases (such as GeoLite2, DB-IP, or IPinfo) carry separate data licences and real IP assignments.

## Decision

1. **Two-session separation:** A spec writer reads the upstream PHP library solely to inventory its public abilities (`parity.toml`), write a no-code behaviour specification (`design/SPEC.md`), and build a black-box PHP conformance fixture generator. Separate implementer sessions write the Rust and Go packages exclusively from `design/SPEC.md`, the public MaxMind DB File Format Specification v2.0 (`https://maxmind.github.io/MaxMind-DB/`), and the recorded JSON conformance fixtures, never reading upstream source, tests, or `conformance/php/vendor/`.
2. **Synthetic `.mmdb` databases only:** Every `.mmdb` file in `conformance/fixtures/dbs/` is generated from scratch by our own MaxMind DB v2 binary writer (`conformance/php/build_mmdbs.php`) authored from the public format specification.
3. **Documentation IP ranges and invented data only:** All IP addresses in conformance databases come exclusively from RFC 5737 (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`) and RFC 3849 (`2001:db8::/32`), plus well-known unspecified/loopback/alias boundary prefixes (`::/64`, `::ffff:0:0/96`, `2002::/16`) pointing to documentation IPv4 ranges. All place names, descriptions, and record payloads are invented synthetic strings.

## Consequences

- Both packages remain cleanly `MIT`-licensed with zero third-party data licences or copied upstream assets.
- Both Rust and Go implementers test against identical, deterministic, self-contained binary `.mmdb` fixtures verified by PHP 8.4 running `maxmind-db/reader` v1.15.0.
