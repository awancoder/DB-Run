//! Mengenali server database yang masih hidup dari sesi DB Run sebelumnya.
//!
//! Jika DB Run mati mendadak (misalnya Ctrl+C di terminal), server database tetap berjalan
//! sebagai proses yatim. Tanpa ini sesi baru menganggap database mati dan gagal dijalankan
//! karena port sudah terpakai.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use super::config::EngineId;

/// Nama file server tiap engine; proses pendamping (admin, cli) sengaja tidak ikut.
fn server_names(id: EngineId) -> &'static [&'static str] {
    match id {
        EngineId::Qdrant => &["qdrant"],
        EngineId::Postgres => &["postgres"],
        EngineId::MariaDb => &["mysqld", "mariadbd"],
        EngineId::MongoDb => &["mongod"],
        EngineId::MySql => &["mysqld"],
        EngineId::ClickHouse => &["clickhouse"],
        EngineId::Dolt => &["dolt"],
        EngineId::Dragonfly => &["dragonfly-x86_64", "dragonfly-aarch64"],
        // Server Java memakai JRE bawaannya; hanya yang berada di folder binary engine ini yang dihitung.
        EngineId::H2 | EngineId::Hsqldb | EngineId::Neo4j => &["java"],
        EngineId::InfluxDb => &["influxd"],
        EngineId::Meilisearch => &["meilisearch"],
        EngineId::Nats => &["nats-server"],
        EngineId::Rqlite => &["rqlited"],
        EngineId::SurrealDb => &["surreal"],
        EngineId::Typesense => &["typesense-server"],
        EngineId::VictoriaMetrics => &[
            "victoria-metrics-prod",
            "victoria-metrics-windows-amd64-prod",
        ],
        EngineId::Weaviate => &["weaviate"],
        EngineId::Redis => &["redis-server"],
        // JDK bawaan paketnya; hanya yang berada di folder binary engine ini yang dihitung.
        EngineId::Elasticsearch => &["java"],
    }
}

fn normalize(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    text.strip_prefix("//?/").unwrap_or(&text).to_lowercase()
}

fn is_server(id: EngineId, exe: &Path) -> bool {
    let Some(stem) = exe
        .file_stem()
        .map(|stem| stem.to_string_lossy().to_lowercase())
    else {
        return false;
    };
    server_names(id).contains(&stem.as_str())
}

/// Cari proses server per engine yang file programnya ada di salah satu folder binary.
/// Untuk server multi-proses (PostgreSQL) yang dikembalikan adalah proses induknya.
pub fn find(targets: &[(EngineId, Vec<PathBuf>)]) -> BTreeMap<EngineId, u32> {
    let Ok(mut system) = System::new() else {
        return BTreeMap::new();
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );

    let mut found = BTreeMap::new();
    for (id, directories) in targets {
        let roots = directories
            .iter()
            .map(|directory| {
                let mut root = normalize(directory);
                if !root.ends_with('/') {
                    root.push('/');
                }
                root
            })
            .collect::<Vec<_>>();
        let matched = system
            .processes()
            .iter()
            .filter(|(_, process)| {
                process.exe().is_some_and(|exe| {
                    is_server(*id, exe) && {
                        let exe = normalize(exe);
                        roots.iter().any(|root| exe.starts_with(root.as_str()))
                    }
                })
            })
            .map(|(pid, process)| (*pid, process.parent()))
            .collect::<Vec<_>>();
        let pids = matched.iter().map(|(pid, _)| *pid).collect::<BTreeSet<_>>();
        let root = matched
            .iter()
            .filter(|(_, parent)| parent.is_none_or(|parent| !pids.contains(&parent)))
            .map(|(pid, _)| pid.as_u32())
            .min();
        if let Some(pid) = root {
            found.insert(*id, pid);
        }
    }
    found
}

pub fn is_alive(pid: u32) -> bool {
    let Ok(mut system) = System::new() else {
        // Tidak bisa memeriksa: anggap masih hidup agar tidak membuang status yang benar.
        return true;
    };
    let pid = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    system.process(pid).is_some()
}

/// Hentikan paksa; dipakai hanya setelah permintaan berhenti baik-baik tidak berhasil.
pub fn kill(pid: u32) {
    let Ok(mut system) = System::new() else {
        return;
    };
    let pid = Pid::from_u32(pid);
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    if let Some(process) = system.process(pid) {
        process.kill();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_windows_paths() {
        assert_eq!(
            normalize(Path::new(r"\\?\C:\Data\Bin\Redis-Server.exe")),
            "c:/data/bin/redis-server.exe"
        );
    }

    #[test]
    fn only_server_binaries_match() {
        assert!(is_server(EngineId::MariaDb, Path::new("x/bin/mysqld.exe")));
        assert!(is_server(EngineId::Redis, Path::new("x/redis-server.exe")));
        assert!(!is_server(EngineId::Redis, Path::new("x/redis-cli.exe")));
        assert!(!is_server(
            EngineId::MariaDb,
            Path::new("x/bin/mariadb-admin.exe")
        ));
    }

    #[test]
    fn unrelated_pid_is_not_alive() {
        assert!(!is_alive(u32::MAX - 1));
    }
}
