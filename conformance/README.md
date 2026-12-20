# Conformance

PHP is the oracle. The pinned PHP project in `php/` builds deterministic synthetic `.mmdb` databases from
scratch (`php/build_mmdbs.php`) using the public MaxMind DB File Format Specification v2.0, runs every case
in `cases/` through `maxmind-db/reader` (`v1.15.0`, `Apache-2.0`) via its public API only, and writes the
observed outputs plus the synthetic `.mmdb` files to `fixtures/`. Both `laravel-rust-mmdb` (fixture owner)
and `laravel-go-mmdb` (follower via `scripts/kit parity sync`) test against these fixtures.

```text
conformance/
├── cases/       inputs, one case per call or scenario, each with a stable id and ability id
├── php/         the Composer project pinning maxmind-db/reader v1.15.0 and the synthetic MMDB writer
├── fixtures/    PHP's observed output and synthetic .mmdb files, generated and committed (format_version 1)
└── generate.sh  the regeneration command named in parity.toml
```

## Fixture count rule

`[fixtures] count` in `parity.toml` is the total number of case entries summed across all group JSON
files in `conformance/fixtures/` (equal to `total_cases` in `conformance/fixtures/manifest.json`).

## Cases where the port is stricter

`cases/differences.json` holds inputs that PHP v1.15.0 accepts, or answers by reading past the end of the
data section, and that the ports refuse. Its fixtures record PHP's answer. Each port's tests do not
compare against that answer: they assert the port's own refusal, and fail when a case is added to the
group without a recorded port behaviour, or when PHP starts refusing an input that is listed as a
difference. Every case belongs to a `diverged` row in `parity.toml`; `design/SPEC.md` section 7 lists
them with what PHP does.

## Independent implementation boundary

- Every `.mmdb` file in `conformance/fixtures/dbs/` is synthesized programmatically from the public MaxMind
  DB File Format Specification v2.0 by `conformance/php/build_mmdbs.php`, using only RFC 5737 / RFC 3849
  documentation IP ranges (`192.0.2.0/24`, `198.51.100.0/24`, `203.0.113.0/24`, `2001:db8::/32`) and
  invented place names and payloads. No MaxMind, GeoLite2, DB-IP, IPinfo, or real-world databases are used.
- `conformance/php/generate.php` calls only `maxmind-db/reader`'s public API as a black box.
- Implementers MUST NOT inspect `conformance/php/vendor/` or upstream PHP source.

## Regenerate and check

Regenerate in the pinned Docker image (`[environment] image` in `parity.toml`), then verify zero diff:

```sh
scripts/kit parity regenerate
scripts/kit parity check     # fails if committed fixtures differ from what PHP generates
```

Never edit a fixture by hand. See `design/SPEC.md` and the `php-parity` skill.

## Hosts whose containers cannot resolve names

`scripts/kit parity regenerate` runs the image on Docker's default bridge network. On a host where
that network cannot resolve public names, run the same commands with host networking and hand the
files back to your user:

```sh
docker run --rm --network host -v "$PWD:/work" -w /work -e COMPOSER_ALLOW_SUPERUSER=1 \
  --entrypoint sh "$(grep '^image' parity.toml | cut -d'"' -f2)" \
  -c 'install-php-extensions gmp @composer >/dev/null && conformance/generate.sh; rc=$?; chown -R '"$(id -u):$(id -g)"' /work/conformance; exit $rc'
```

The result is the same; the pinned image and the lock file decide the output.
