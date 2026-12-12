//! Uji ujung ke ujung dengan database sungguhan: pengaturan umum, administrasi, kata sandi, dan
//! cadangan. Mengunduh dan menjalankan server, jadi dilewati secara bawaan.
//!
//! ```text
//! DBRUN_HOME=<folder uji> cargo test --test admin_e2e -- --ignored --nocapture
//! ```
//! Port memakai rentang 2xxxx supaya tidak bentrok dengan database lain. Folder `DBRUN_HOME` harus
//! folder uji sendiri, bukan data pengguna: uji ini mengubah kata sandi dan memulihkan data.

use std::{net::TcpStream, num::NonZeroU16, time::Duration};

use dbrun::{
    core::{
        config::{AppPaths, EngineId},
        config_edit,
        engine::{EngineStatus, latest_stable},
        manager::DatabaseManager,
    },
    engines,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

fn port_of(id: EngineId) -> u16 {
    match id {
        EngineId::Redis => 26379,
        EngineId::Postgres => 25432,
        EngineId::MariaDb => 23306,
        EngineId::MySql => 23307,
        EngineId::MongoDb => 27017,
        EngineId::Qdrant => 26333,
        EngineId::Elasticsearch => 29200,
        other => unreachable!("{other:?} has no admin test"),
    }
}

async fn wait_for_port(port: u16) -> bool {
    for _ in 0..90 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

async fn prepare(manager: &DatabaseManager, id: EngineId) -> Result<(), Error> {
    let release = latest_stable(engines::releases(id)).expect("catalog has a stable release");
    manager.install(id, release.version, &|_| {}).await?;
    manager
        .set_port(id, NonZeroU16::new(port_of(id)).unwrap())
        .await?;
    Ok(())
}

async fn start(manager: &DatabaseManager, id: EngineId) -> Result<(), Error> {
    let status = manager.start(id).await?;
    assert!(
        matches!(status, EngineStatus::Running { .. }),
        "{id:?} did not start"
    );
    if !wait_for_port(port_of(id)).await {
        // Show what the server said, so a failure on a CI machine can be diagnosed.
        if let Ok(logs) = manager.subscribe_logs(id) {
            for entry in logs.history {
                eprintln!("[{id:?} log] {}", entry.message);
            }
        }
        panic!("{id:?} is not listening");
    }
    Ok(())
}

async fn stop(manager: &DatabaseManager, id: EngineId) -> Result<(), Error> {
    manager.stop(id).await?;
    assert!(matches!(manager.status(id).await?, EngineStatus::Stopped));
    Ok(())
}

/// Ubah satu pengaturan lewat `config_edit`, simpan, dan pastikan terbaca kembali.
async fn edit_setting(
    manager: &DatabaseManager,
    id: EngineId,
    key: &str,
    value: &str,
) -> Result<(), Error> {
    let caps = manager.capabilities(id)?;
    let syntax = caps.syntax.expect("engine has a config syntax");
    let field = caps
        .fields
        .iter()
        .find(|field| field.key == key)
        .expect("field exists");
    assert!(field.accepts(value), "{key}={value} rejected");
    let doc = manager.read_config(id).await?;
    let updated = config_edit::set(syntax, &doc.content, field, value);
    let saved = manager.write_config(id, &updated).await?;
    assert_eq!(
        config_edit::get(syntax, &saved.content, field).as_deref(),
        Some(value),
        "{key}"
    );
    Ok(())
}

async fn manager() -> Result<DatabaseManager, Error> {
    assert!(
        std::env::var_os("DBRUN_HOME").is_some(),
        "set DBRUN_HOME to a scratch folder before running this test"
    );
    DatabaseManager::load(AppPaths::discover()?, engines::registered())
}

#[tokio::test]
#[ignore = "downloads and runs real database servers"]
async fn postgres_admin_and_backup() -> Result<(), Error> {
    let id = EngineId::Postgres;
    let manager = manager().await?;
    prepare(&manager, id).await?;

    // Pengaturan umum: server harus tetap bisa menyala dengan nilai yang diubah.
    edit_setting(&manager, id, "max_connections", "77").await?;
    edit_setting(&manager, id, "log_min_duration_statement", "250").await?;
    edit_setting(&manager, id, "timezone", "Asia/Jakarta").await?;
    start(&manager, id).await?;

    let databases = manager.list_databases(id).await?;
    assert!(
        databases
            .iter()
            .any(|entry| entry.name == "postgres" && entry.system)
    );
    manager.create_database(id, "dbrun_e2e").await?;
    assert!(
        manager
            .list_databases(id)
            .await?
            .iter()
            .any(|entry| entry.name == "dbrun_e2e")
    );
    assert!(manager.create_database(id, "bad name; drop").await.is_err());
    assert!(manager.drop_database(id, "postgres").await.is_err());

    // Ekstensi.
    let extensions = manager.list_extensions(id, "dbrun_e2e").await?;
    assert!(
        extensions
            .iter()
            .any(|extension| extension.name == "pg_trgm"),
        "contrib extensions missing"
    );
    manager
        .set_extension(id, "dbrun_e2e", "pg_trgm", true)
        .await?;
    let installed =
        |list: &[engines_ext::Extension]| list.iter().any(|e| e.name == "pg_trgm" && e.installed);
    assert!(installed(&manager.list_extensions(id, "dbrun_e2e").await?));
    manager
        .set_extension(id, "dbrun_e2e", "pg_trgm", false)
        .await?;
    assert!(!installed(&manager.list_extensions(id, "dbrun_e2e").await?));

    // Kata sandi: sesudah diganti, DB Run tetap bisa terhubung dan menghentikan server.
    assert!(manager.set_password(id, "short").await.is_err());
    assert!(manager.set_password(id, "has space in it").await.is_err());
    manager.set_password(id, "Changed_Pass-123").await?;
    assert_eq!(
        manager.connection_info(id).await?.password.as_deref(),
        Some("Changed_Pass-123")
    );
    assert!(
        manager
            .list_databases(id)
            .await?
            .iter()
            .any(|entry| entry.name == "dbrun_e2e")
    );

    // Cadangan dingin dan pemulihan.
    assert!(
        manager.create_backup(id).await.is_err(),
        "backup must require a stopped database"
    );
    stop(&manager, id).await?;
    let backup = manager.create_backup(id).await?;
    assert!(backup.size > 0 && backup.compatible);
    start(&manager, id).await?;
    manager.create_database(id, "dbrun_after_backup").await?;
    assert!(
        manager.restore_backup(id, &backup.name).await.is_err(),
        "restore must require a stopped database"
    );
    stop(&manager, id).await?;
    manager.restore_backup(id, &backup.name).await?;
    let listed = manager.list_backups(id).await?;
    assert!(
        listed.iter().any(|item| item.safety),
        "a safety backup is made before restoring"
    );
    start(&manager, id).await?;
    let names: Vec<_> = manager
        .list_databases(id)
        .await?
        .into_iter()
        .map(|entry| entry.name)
        .collect();
    assert!(names.contains(&"dbrun_e2e".to_owned()));
    assert!(
        !names.contains(&"dbrun_after_backup".to_owned()),
        "restore must undo later changes: {names:?}"
    );
    manager.drop_database(id, "dbrun_e2e").await?;
    stop(&manager, id).await?;
    for item in manager.list_backups(id).await? {
        manager.delete_backup(id, &item.name).await?;
    }
    Ok(())
}

#[tokio::test]
#[ignore = "downloads and runs real database servers"]
async fn mariadb_admin_and_settings() -> Result<(), Error> {
    mysql_family_admin_and_settings(EngineId::MariaDb).await
}

#[tokio::test]
#[ignore = "downloads and runs real database servers"]
async fn mysql_admin_and_settings() -> Result<(), Error> {
    mysql_family_admin_and_settings(EngineId::MySql).await
}

async fn mysql_family_admin_and_settings(id: EngineId) -> Result<(), Error> {
    let manager = manager().await?;
    prepare(&manager, id).await?;
    edit_setting(&manager, id, "max_connections", "88").await?;
    edit_setting(&manager, id, "long_query_time", "0.5").await?;
    edit_setting(&manager, id, "character_set_server", "utf8mb4").await?;
    start(&manager, id).await?;

    assert!(
        manager
            .list_databases(id)
            .await?
            .iter()
            .any(|entry| entry.name == "mysql" && entry.system)
    );
    manager.create_database(id, "dbrun_e2e").await?;
    assert!(
        manager
            .list_databases(id)
            .await?
            .iter()
            .any(|entry| entry.name == "dbrun_e2e")
    );
    assert!(manager.drop_database(id, "mysql").await.is_err());
    manager.drop_database(id, "dbrun_e2e").await?;

    manager.set_password(id, "Changed_Pass-123").await?;
    assert_eq!(
        manager.connection_info(id).await?.password.as_deref(),
        Some("Changed_Pass-123")
    );
    assert!(
        manager.list_databases(id).await.is_ok(),
        "the new password must work for DB Run"
    );

    // Log query lambat disiapkan di folder data.
    let files = manager.log_files(id).await?;
    assert_eq!(files.len(), 1);
    stop(&manager, id).await?;
    Ok(())
}

#[tokio::test]
#[ignore = "downloads and runs real database servers"]
async fn redis_settings_and_password() -> Result<(), Error> {
    let id = EngineId::Redis;
    let manager = manager().await?;
    prepare(&manager, id).await?;
    edit_setting(&manager, id, "maxclients", "500").await?;
    edit_setting(&manager, id, "maxmemory", "64mb").await?;
    edit_setting(&manager, id, "maxmemory-policy", "allkeys-lru").await?;
    start(&manager, id).await?;

    // Ganti saat berjalan: berlaku langsung, dan DB Run masih bisa menghentikan server.
    manager.set_password(id, "Changed_Pass-123").await?;
    assert_eq!(
        manager.connection_info(id).await?.password.as_deref(),
        Some("Changed_Pass-123")
    );
    let config = manager.read_config(id).await?;
    assert!(
        config.content.contains("requirepass Changed_Pass-123"),
        "{}",
        config.content
    );
    stop(&manager, id).await?;

    // Ganti saat berhenti: hanya berkas yang berubah, dan server menyala dengan sandi itu.
    manager.set_password(id, "Second_Pass-456").await?;
    start(&manager, id).await?;
    stop(&manager, id).await?;
    Ok(())
}

mod engines_ext {
    pub use dbrun::core::engine::Extension;
}
