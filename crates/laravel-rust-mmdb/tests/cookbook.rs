//! Compiled and executed recipes matching `docs/cookbook.md`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use laravel::Application;
use laravel_rust_mmdb::{
    LimitKind, MmdbConfig, MmdbError, MmdbService, MmdbServiceProvider, Reader, ReaderOptions, Value,
};

fn fixture_db(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../conformance/fixtures/dbs")
        .join(name)
}

// Recipe 1: Extract city and country fields with prefix length.
struct GeoSummary {
    city: Option<String>,
    country_iso: Option<String>,
    prefix_len: u8,
}

fn lookup_geo(reader: &Reader, ip: &str) -> Result<Option<GeoSummary>, MmdbError> {
    let (record, prefix_len) = reader.get_with_prefix_len(ip)?;
    let Some(value) = record else {
        return Ok(None);
    };
    Ok(Some(GeoSummary {
        city: value
            .get_path(&["city", "names", "en"])
            .and_then(Value::as_str)
            .map(str::to_owned),
        country_iso: value
            .get_path(&["country", "iso_code"])
            .and_then(Value::as_str)
            .map(str::to_owned),
        prefix_len,
    }))
}

#[test]
fn recipe_1_city_and_country_lookup() {
    let reader = Reader::open(fixture_db("synth_ipv4_24.mmdb")).unwrap();
    let summary = lookup_geo(&reader, "192.0.2.10").unwrap().unwrap();
    assert_eq!(summary.city.as_deref(), Some("Aurelia"));
    assert_eq!(summary.country_iso.as_deref(), Some("XA"));
    assert_eq!(summary.prefix_len, 25);
    assert!(lookup_geo(&reader, "198.51.100.200").unwrap().is_none());
}

// Recipe 2: Share one Reader safely across worker threads.
#[test]
fn recipe_2_concurrent_lookups() {
    let reader = Arc::new(Reader::open(fixture_db("synth_ipv6_24.mmdb")).unwrap());
    let mut workers = Vec::new();
    for ip in [
        IpAddr::V4(Ipv4Addr::new(192, 0, 2, 55)),
        "2001:db8:1:2::42".parse().unwrap(),
    ] {
        let shared = Arc::clone(&reader);
        workers.push(thread::spawn(move || shared.get_ip_with_prefix_len(ip)));
    }
    let results: Vec<_> = workers.into_iter().map(|h| h.join().unwrap().unwrap()).collect();
    assert_eq!(results[0].1, 24);
    assert_eq!(results[1].1, 128);
}

// Recipe 3: Register MmdbServiceProvider and hot-reload after atomic file replacement.
#[tokio::test]
async fn recipe_3_laravel_provider_and_reload() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("geo.mmdb");
    fs::copy(fixture_db("synth_ipv4_24.mmdb"), &db_path).unwrap();

    let cfg_path = db_path.clone();
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(MmdbServiceProvider::new());
        })
        .with_config(move |config, _| {
            let mmdb = config.section_mut::<MmdbConfig>();
            mmdb.database_path = Some(cfg_path);
            mmdb.max_file_size = 64 * 1024 * 1024;
        })
        .create();

    let service = app.resolve::<MmdbService>().await;
    assert_eq!(service.metadata().unwrap().database_type, "Synthetic-City");

    // Atomic replacement via write-then-rename followed by service.reload().
    let staging = dir.path().join("geo.mmdb.next");
    fs::copy(fixture_db("synth_ipv6_24.mmdb"), &staging).unwrap();
    fs::rename(&staging, &db_path).unwrap();
    service.reload().unwrap();

    assert_eq!(service.metadata().unwrap().database_type, "Synthetic-DualStack");
}

// docs/getting-started.md and docs/home.toml: the guide's two snippets, as the guide shows them.
fn lookup_example(path: &str) -> Result<(), MmdbError> {
    let reader = Reader::open(path)?;
    let meta = reader.metadata()?;
    println!(
        "{} (IPv{}, {}-bit records)",
        meta.database_type, meta.ip_version, meta.record_size
    );

    let (record, prefix_len) = reader.get_with_prefix_len("192.0.2.10")?;
    if let Some(value) = record {
        let city = value
            .get_path(&["city", "names", "en"])
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        println!("192.0.2.10/{prefix_len} -> {city}");
    }

    reader.close()?;
    Ok(())
}

async fn boot_example(path: std::path::PathBuf) {
    let app = Application::configure()
        .with_providers(|providers| {
            providers.add(MmdbServiceProvider::new());
        })
        .with_config(move |config, _| {
            config.section_mut::<MmdbConfig>().database_path = Some(path);
        })
        .create();

    let service = app.resolve::<MmdbService>().await;
    let _record = service.get("192.0.2.10");
}

#[tokio::test]
async fn guide_snippets_run() {
    let path = fixture_db("synth_ipv4_24.mmdb");
    lookup_example(path.to_str().unwrap()).unwrap();
    boot_example(path).await;
}

// Recipe 4: Open an untrusted .mmdb upload with tight bounds and typed error matching.
#[test]
fn recipe_4_tight_limits_for_untrusted_upload() {
    let raw = fs::read(fixture_db("broken_value_limit_fanout.mmdb")).unwrap();
    let opts = ReaderOptions::new()
        .with_max_file_size(1024 * 1024)
        .with_max_depth(128)
        .with_max_values(1024)
        .with_max_payload_bytes(64 * 1024);

    let reader = Reader::from_bytes_with_options(raw, opts).unwrap();
    let err = reader.get("192.0.2.1").unwrap_err();
    assert!(matches!(
        err,
        MmdbError::LimitExceeded {
            kind: LimitKind::MaxValues,
            limit: 1024
        }
    ));
}
