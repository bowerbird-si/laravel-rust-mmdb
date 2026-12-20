//! Integration tests for the Laravel for Rust 0.4 `MmdbServiceProvider`, `MmdbConfig`,
//! and `MmdbService` adapter.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};

use laravel::Application;
use laravel_rust_mmdb::{MmdbConfig, MmdbError, MmdbService, MmdbServiceProvider, Reader, Value};

fn fixture_db(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("conformance")
        .join("fixtures")
        .join("dbs")
        .join(name)
}

#[tokio::test]
async fn service_provider_boots_without_configured_path_and_opens_on_demand() {
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(MmdbServiceProvider::new());
        })
        .create();

    let service = app.resolve::<MmdbService>().await;
    assert!(service.config().database_path.is_none());
    assert!(matches!(service.get("192.0.2.10"), Err(MmdbError::Io(_))));

    let reader = service.open_path(fixture_db("synth_ipv4_24.mmdb")).unwrap();
    let (record, prefix_len) = reader.get_with_prefix_len("192.0.2.10").unwrap();
    assert_eq!(prefix_len, 25);
    assert_eq!(
        record
            .as_ref()
            .and_then(|v| v.get_path(&["city", "names", "en"]))
            .and_then(Value::as_str),
        Some("Aurelia")
    );
}

#[tokio::test]
async fn service_provider_resolves_configured_database_and_supports_reload() {
    let dir = tempfile::tempdir().unwrap();
    let live_path = dir.path().join("live.mmdb");
    fs::copy(fixture_db("synth_ipv4_24.mmdb"), &live_path).unwrap();

    let live_for_cfg = live_path.clone();
    let app = Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(MmdbServiceProvider::new());
        })
        .with_config(move |config, _| {
            let section = config.section_mut::<MmdbConfig>();
            section.database_path = Some(live_for_cfg);
            section.max_depth = 512;
        })
        .create();

    let service = app.resolve::<MmdbService>().await;
    assert_eq!(service.metadata().unwrap().database_type, "Synthetic-City");

    let rec = service
        .get_ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 129)))
        .unwrap()
        .unwrap();
    assert_eq!(
        rec.get_path(&["city", "names", "en"]).and_then(Value::as_str),
        Some("Aurelia Harbor")
    );

    // Replace file on disk with a different synthetic database and reload cleanly.
    fs::copy(fixture_db("synth_ipv6_24.mmdb"), &live_path).unwrap();
    service.reload().unwrap();
    assert_eq!(service.metadata().unwrap().database_type, "Synthetic-DualStack");
    let (v6_rec, prefix) = service.get_with_prefix_len("2001:db8:1:2::42").unwrap();
    assert_eq!(prefix, 128);
    assert_eq!(
        v6_rec
            .as_ref()
            .and_then(|v| v.get_field("zone"))
            .and_then(Value::as_str),
        Some("doc-v6-host")
    );

    service.close().unwrap();
    assert!(matches!(service.close(), Err(MmdbError::Closed)));
}

#[test]
fn service_stays_closed_after_close() {
    let mut cfg = MmdbConfig::new();
    cfg.database_path = Some(fixture_db("synth_ipv4_24.mmdb"));
    cfg.lazy_load = true;
    let service = MmdbService::from_config(cfg).unwrap();

    // A lazy service without a reader closes cleanly the first time, like one with a reader.
    service.close().unwrap();
    assert!(service.is_closed());
    assert!(matches!(service.close(), Err(MmdbError::Closed)));
    assert!(matches!(service.get("192.0.2.10"), Err(MmdbError::Closed)));
    assert!(matches!(
        service.get_ip(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10))),
        Err(MmdbError::Closed)
    ));
    assert!(matches!(
        service.get_with_prefix_len("192.0.2.10"),
        Err(MmdbError::Closed)
    ));
    assert!(matches!(service.metadata(), Err(MmdbError::Closed)));
    // The database is not opened again, not even by an explicit reload.
    assert!(matches!(service.reload(), Err(MmdbError::Closed)));

    // The service opens nothing more, not even another database.
    assert!(matches!(
        service.open_path(fixture_db("synth_ipv6_24.mmdb")),
        Err(MmdbError::Closed)
    ));
    assert!(matches!(service.open_bytes(Vec::new()), Err(MmdbError::Closed)));
    assert!(matches!(
        service.get_ip_with_prefix_len(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10))),
        Err(MmdbError::Closed)
    ));
}

#[test]
fn service_lazy_load_and_from_reader() {
    let mut cfg = MmdbConfig::new();
    cfg.database_path = Some(fixture_db("synth_ipv4_24.mmdb"));
    cfg.lazy_load = true;

    let service = MmdbService::from_config(cfg).unwrap();
    assert_eq!(service.metadata().unwrap().ip_version, 4);
    assert!(service.get("192.0.2.10").unwrap().is_some());

    let raw = fs::read(fixture_db("synth_ipv4_24.mmdb")).unwrap();
    let reader = Reader::from_bytes(raw).unwrap();
    let mem_service = MmdbService::from_reader(reader, MmdbConfig::new());
    assert_eq!(mem_service.metadata().unwrap().record_size, 24);
}
