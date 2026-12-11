//! Alat MCP yang hanya melihat: pemakaian sumber daya, koneksi, versi, log, cadangan, ekstensi.

use std::time::SystemTime;

use serde_json::{Map, Value, json};

use crate::{
    core::{
        config::{EngineId, McpConfig},
        engine::{Channel, EngineStatus},
        manager::{DatabaseManager, LogSource, read_log_tail},
        usage::{self, directory_size},
    },
    engines,
};

use super::tools::{failure, human_bytes, number, text};

pub const MAX_LOG_LINES: u64 = 500;
const DEFAULT_LOG_LINES: u64 = 100;
const LOG_FILE_BYTES: u64 = 512 * 1024;

fn unix_seconds(time: SystemTime) -> Option<u64> {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .ok()
        .map(|elapsed| elapsed.as_secs())
}

// ---- Pemakaian sumber daya ------------------------------------------------------------------

pub async fn resource_usage(
    manager: &DatabaseManager,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let wanted = match text(args, "engine") {
        Some(_) => vec![super::tools::engine(args)?],
        None => EngineId::ALL.to_vec(),
    };
    let config = manager.configuration().await;
    let mut roots = Vec::new();
    for &id in &wanted {
        if let Ok(EngineStatus::Running { pid }) = manager.status(id).await {
            roots.push((id, pid));
        }
    }
    let (usage, machine) = usage::sample(roots).await;

    let mut engines = Vec::new();
    let mut total_memory = 0u64;
    for id in wanted {
        let Some(database) = config.databases.get(&id) else {
            engines.push(json!({ "engine": id.as_str(), "name": id.display_name(), "installed": false, "running": false }));
            continue;
        };
        let instance = database.instance();
        let sizes = tokio::task::spawn_blocking(move || {
            (
                directory_size(&instance.data_dir),
                directory_size(&instance.binary_dir),
            )
        })
        .await
        .unwrap_or_default();
        let mut entry = json!({
            "engine": id.as_str(),
            "name": id.display_name(),
            "installed": true,
            "running": usage.contains_key(&id),
            "data_size": human_bytes(sizes.0),
            "data_size_bytes": sizes.0,
            "binary_size": human_bytes(sizes.1),
            "binary_size_bytes": sizes.1,
        });
        if let (Some(used), Some(fields)) = (usage.get(&id), entry.as_object_mut()) {
            total_memory += used.memory_bytes;
            fields.extend([
                ("pid".to_owned(), json!(used.pid)),
                ("processes".to_owned(), json!(used.processes)),
                ("memory".to_owned(), json!(human_bytes(used.memory_bytes))),
                ("memory_bytes".to_owned(), json!(used.memory_bytes)),
                (
                    "cpu_percent".to_owned(),
                    json!((f64::from(used.cpu_percent) * 10.0).round() / 10.0),
                ),
                ("uptime_seconds".to_owned(), json!(used.uptime_secs)),
                (
                    "disk_read_per_second".to_owned(),
                    json!(human_bytes(used.read_bps)),
                ),
                (
                    "disk_write_per_second".to_owned(),
                    json!(human_bytes(used.write_bps)),
                ),
            ]);
        }
        engines.push(entry);
    }
    Ok(json!({
        "engines": engines,
        "databases_memory": human_bytes(total_memory),
        "databases_memory_bytes": total_memory,
        "machine": {
            "total_memory": human_bytes(machine.total_memory),
            "available_memory": human_bytes(machine.available_memory),
            "total_memory_bytes": machine.total_memory,
            "available_memory_bytes": machine.available_memory,
        },
    }))
}

// ---- Koneksi ------------------------------------------------------------------------------

/// Hilangkan kata sandi dari `skema://pengguna:sandi@host/...`; tanpa kredensial tidak berubah.
/// Kata sandi boleh memuat `@` atau `:`, jadi pemisahnya adalah `@` TERAKHIR sebelum jalur.
fn redact_password(connection: &str) -> String {
    let Some((scheme, rest)) = connection.split_once("://") else {
        return connection.to_owned();
    };
    let (authority, tail) = match rest.find('/') {
        Some(index) => rest.split_at(index),
        None => (rest, ""),
    };
    let Some((userinfo, host)) = authority.rsplit_once('@') else {
        return connection.to_owned();
    };
    match userinfo.split_once(':') {
        Some((user, _)) => format!("{scheme}://{user}:<password>@{host}{tail}"),
        None => connection.to_owned(),
    }
}

pub async fn connection_info(
    manager: &DatabaseManager,
    mcp: &McpConfig,
    id: EngineId,
) -> Result<Value, String> {
    let info = manager.connection_info(id).await.map_err(failure)?;
    let tools = manager.client_tools(id).await.unwrap_or_default();
    let running = matches!(manager.status(id).await, Ok(EngineStatus::Running { .. }));
    let mut result = json!({
        "engine": id.as_str(),
        "running": running,
        "host": info.host.to_string(),
        "port": info.port.get(),
        "username": info.username,
        "jdbc_url": info.jdbc_url,
        "web_dashboard": tools.web_url,
    });
    if let Some(fields) = result.as_object_mut() {
        if mcp.allow_manage {
            fields.insert("password".into(), json!(info.password));
            fields.insert("connection_string".into(), json!(info.connection_string));
        } else {
            fields.insert("password".into(), Value::Null);
            fields.insert(
                "connection_string".into(),
                json!(redact_password(&info.connection_string)),
            );
            fields.insert(
                "note".into(),
                json!("The password is hidden. The user can allow management in DB Run Settings to reveal it."),
            );
        }
    }
    Ok(result)
}

// ---- Versi --------------------------------------------------------------------------------

pub async fn versions(manager: &DatabaseManager, id: EngineId) -> Result<Value, String> {
    let config = manager.configuration().await;
    let database = config.databases.get(&id);
    let list: Vec<Value> = engines::releases(id)
        .iter()
        .map(|release| {
            json!({
                "version": release.version,
                "channel": match release.channel {
                    Channel::Stable => "stable",
                    Channel::Lts => "lts",
                    Channel::Candidate => "release-candidate",
                },
                "download_size_mib": release.size_mib,
                "installed": database.is_some_and(|database| database.is_installed(release.version)),
                "active": database.is_some_and(|database| database.active == release.version),
            })
        })
        .collect();
    Ok(
        json!({ "engine": id.as_str(), "supported_on_this_computer": engines::supported(id), "versions": list }),
    )
}

// ---- Log ----------------------------------------------------------------------------------

pub async fn logs(
    manager: &DatabaseManager,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let wanted = number(args, "lines")?
        .unwrap_or(DEFAULT_LOG_LINES)
        .clamp(1, MAX_LOG_LINES) as usize;
    let contains = text(args, "contains")
        .map(str::to_lowercase)
        .filter(|needle| !needle.is_empty());
    let source = text(args, "source").unwrap_or("live");
    let files = manager.log_files(id).await.map_err(failure)?;
    let sources: Vec<&str> = std::iter::once("live")
        .chain(files.iter().map(|file| file.label))
        .collect();

    let mut lines: Vec<String> = if source.eq_ignore_ascii_case("live") {
        let history = manager.subscribe_logs(id).map_err(failure)?.history;
        let now = SystemTime::now();
        history
            .iter()
            .map(|entry| {
                let label = match entry.source {
                    LogSource::Stdout => "stdout",
                    LogSource::Stderr => "stderr",
                    LogSource::Manager => "dbrun",
                };
                let age = now
                    .duration_since(entry.timestamp)
                    .map_or(0, |elapsed| elapsed.as_secs());
                format!("[{age}s ago] [{label}] {}", entry.message)
            })
            .collect()
    } else {
        let file = files
            .iter()
            .find(|file| file.label.eq_ignore_ascii_case(source))
            .ok_or_else(|| {
                format!(
                    "Unknown log source `{source}`. Available: {}",
                    sources.join(", ")
                )
            })?;
        let path = file.path.clone();
        let mut newest_first =
            tokio::task::spawn_blocking(move || read_log_tail(&path, LOG_FILE_BYTES, wanted * 4))
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())?;
        newest_first.reverse();
        newest_first
    };
    if let Some(needle) = contains {
        lines.retain(|line| line.to_lowercase().contains(&needle));
    }
    let skipped = lines.len().saturating_sub(wanted);
    lines.drain(..skipped);
    Ok(
        json!({ "engine": id.as_str(), "source": source, "available_sources": sources, "lines": lines }),
    )
}

// ---- Cadangan dan ekstensi ----------------------------------------------------------------

pub async fn backups(manager: &DatabaseManager, id: EngineId) -> Result<Value, String> {
    let list = manager.list_backups(id).await.map_err(failure)?;
    let backups: Vec<Value> = list
        .into_iter()
        .map(|backup| {
            json!({
                "file": backup.name,
                "size": human_bytes(backup.size),
                "size_bytes": backup.size,
                "created_unix": unix_seconds(backup.modified),
                "compatible_with_active_version": backup.compatible,
                "automatic_safety_backup": backup.safety,
            })
        })
        .collect();
    Ok(json!({ "engine": id.as_str(), "backups": backups }))
}

pub async fn extensions(
    manager: &DatabaseManager,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let database = text(args, "database")
        .filter(|name| !name.is_empty())
        .unwrap_or("postgres");
    let list = manager
        .list_extensions(id, database)
        .await
        .map_err(failure)?;
    let extensions: Vec<Value> = list
        .into_iter()
        .map(|extension| {
            json!({
                "name": extension.name,
                "version": extension.version,
                "enabled": extension.installed,
                "description": extension.comment,
            })
        })
        .collect();
    Ok(json!({ "engine": id.as_str(), "database": database, "extensions": extensions }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_removed_from_connection_strings() {
        assert_eq!(
            redact_password("postgresql://postgres:s3cret@127.0.0.1:5432/postgres"),
            "postgresql://postgres:<password>@127.0.0.1:5432/postgres"
        );
        assert_eq!(
            redact_password("redis://default:p%40ss@127.0.0.1:6379/0"),
            "redis://default:<password>@127.0.0.1:6379/0"
        );
        assert_eq!(
            redact_password("mongodb://127.0.0.1:27017/"),
            "mongodb://127.0.0.1:27017/"
        );
        assert_eq!(
            redact_password("http://127.0.0.1:6333/x?e=a@b"),
            "http://127.0.0.1:6333/x?e=a@b"
        );
        assert!(!redact_password("mysql://root:a:b@h/db").contains("a:b"));
        assert_eq!(
            redact_password("redis://default:p@ss@127.0.0.1:6379/0"),
            "redis://default:<password>@127.0.0.1:6379/0"
        );
    }
}
