//! Alat MCP yang mengelola database. Semuanya membutuhkan izin pengelolaan (diperiksa di
//! `tools::run`) dan membangunkan `Shared::changed` supaya antarmuka memuat ulang tampilannya.
//! Tindakan yang tidak bisa dibatalkan juga meminta `confirm` berisi nama sasarannya.

use std::{num::NonZeroU16, sync::Arc, time::Duration};

use serde_json::{Map, Value, json};
use tokio::net::TcpStream;

use crate::{
    core::{
        config::EngineId,
        config_edit::{self, Kind},
        engine::{EngineStatus, latest_stable},
    },
    engines,
};

use super::{
    shared::{Install, Shared},
    tools::{boolean, confirmed, failure, number, required, text},
};

/// Berapa lama menunggu port menerima sambungan setelah engine dijalankan.
const READY_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_CONFIG_CHARS: usize = 60_000;

fn done(shared: &Shared, message: impl Into<String>) -> Value {
    shared.changed.notify_one();
    json!({ "ok": true, "message": message.into() })
}

// ---- Menjalankan dan menghentikan ---------------------------------------------------------

async fn is_running(shared: &Shared, id: EngineId) -> bool {
    matches!(
        shared.manager.status(id).await,
        Ok(EngineStatus::Running { .. })
    )
}

/// Jalankan engine lalu tunggu port menerima sambungan. Mengembalikan (pid, port, siap).
async fn start_and_wait(shared: &Shared, id: EngineId) -> Result<(u32, u16, bool), String> {
    let manager = &shared.manager;
    let status = manager.start(id).await.map_err(failure)?;
    let EngineStatus::Running { pid } = status else {
        return Err(format!(
            "{} stopped while starting. Check get_logs for the reason.",
            id.display_name()
        ));
    };
    let port = manager
        .configuration()
        .await
        .databases
        .get(&id)
        .map_or(0, |database| database.port.get());
    let deadline = tokio::time::Instant::now() + READY_TIMEOUT;
    while tokio::time::Instant::now() < deadline {
        if TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            // Server SQL baru menerima kueri sesaat setelah port terbuka.
            tokio::time::sleep(Duration::from_millis(700)).await;
            return Ok((pid, port, true));
        }
        if !is_running(shared, id).await {
            return Err(format!(
                "{} stopped while starting. Check get_logs for the reason.",
                id.display_name()
            ));
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    Ok((pid, port, false))
}

pub async fn control_engine(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let action = required(args, "action")?;
    let manager = &shared.manager;
    let result = match action {
        "start" | "restart" => {
            if action == "restart" && is_running(shared, id).await {
                manager.stop(id).await.map_err(failure)?;
            }
            let (pid, port, ready) = start_and_wait(shared, id).await?;
            json!({
                "ok": true, "status": "running", "pid": pid, "port": port, "accepting_connections": ready,
                "message": if ready {
                    format!("{} is running and accepting connections.", id.display_name())
                } else {
                    format!("{} was started but is not accepting connections yet. Try again shortly or check get_logs.", id.display_name())
                },
            })
        }
        "stop" => {
            manager.stop(id).await.map_err(failure)?;
            json!({ "ok": true, "status": "stopped", "message": format!("{} stopped.", id.display_name()) })
        }
        other => {
            return Err(format!(
                "`action` must be start, stop or restart, not `{other}`"
            ));
        }
    };
    shared.changed.notify_one();
    Ok(result)
}

// ---- Versi --------------------------------------------------------------------------------

pub async fn manage_version(
    shared: &Arc<Shared>,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let manager = &shared.manager;
    match required(args, "action")? {
        "install" => {
            if !engines::supported(id) {
                return Err(format!(
                    "{} is not available on this computer.",
                    id.display_name()
                ));
            }
            let releases = engines::releases(id);
            let version = match text(args, "version").filter(|version| !version.is_empty()) {
                Some(version) => version.to_owned(),
                None => latest_stable(releases)
                    .map(|release| release.version.to_owned())
                    .ok_or_else(|| "The catalog is empty".to_owned())?,
            };
            if !releases.iter().any(|release| release.version == version) {
                let known: Vec<&str> = releases.iter().map(|release| release.version).collect();
                return Err(format!(
                    "{} {version} is not in the catalog. Available: {}",
                    id.display_name(),
                    known.join(", ")
                ));
            }
            if !shared.begin_install(id, &version) {
                return Err(format!(
                    "{} is already being installed. Follow `installation` in list_databases.",
                    id.display_name()
                ));
            }
            let task = Arc::clone(shared);
            let target = version.clone();
            tokio::spawn(async move {
                let progress = Arc::clone(&task);
                let version_for_progress = target.clone();
                let result = task
                    .manager
                    .install(id, &target, &move |step| {
                        progress.set_install(
                            id,
                            Install::Running {
                                version: version_for_progress.clone(),
                                progress: step,
                            },
                        );
                    })
                    .await;
                task.set_install(
                    id,
                    match result {
                        Ok(_) => Install::Done { version: target },
                        Err(error) => Install::Failed {
                            version: target,
                            error: error.to_string(),
                        },
                    },
                );
                task.changed.notify_one();
            });
            shared.changed.notify_one();
            Ok(json!({
                "ok": true,
                "message": format!(
                    "Installing {} {version} in the background. Follow `installation` in list_databases; it can take a few minutes.",
                    id.display_name()
                ),
            }))
        }
        "uninstall" => {
            let version = required(args, "version")?;
            confirmed(args, version, "uninstall")?;
            manager.uninstall(id, version).await.map_err(failure)?;
            Ok(done(
                shared,
                format!(
                    "{} {version} removed. Data was not deleted.",
                    id.display_name()
                ),
            ))
        }
        "activate" => {
            let version = required(args, "version")?;
            manager.set_active(id, version).await.map_err(failure)?;
            Ok(done(
                shared,
                format!("{} {version} is now the active version.", id.display_name()),
            ))
        }
        other => Err(format!(
            "`action` must be install, uninstall or activate, not `{other}`"
        )),
    }
}

// ---- Pengaturan engine --------------------------------------------------------------------

pub async fn configure_engine(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let manager = &shared.manager;
    let port = number(args, "port")?;
    let auto_start = boolean(args, "auto_start")?;
    if port.is_none() && auto_start.is_none() {
        return Err("Give `port` and/or `auto_start`".to_owned());
    }
    let mut changes = Vec::new();
    if let Some(port) = port {
        let port = u16::try_from(port)
            .ok()
            .and_then(NonZeroU16::new)
            .ok_or_else(|| "`port` must be between 1 and 65535".to_owned())?;
        manager.set_port(id, port).await.map_err(failure)?;
        changes.push(format!("port {port}"));
    }
    if let Some(enabled) = auto_start {
        manager.set_auto_start(id, enabled).await.map_err(failure)?;
        changes.push(format!("auto-start {}", if enabled { "on" } else { "off" }));
    }
    Ok(done(
        shared,
        format!("{}: {}.", id.display_name(), changes.join(", ")),
    ))
}

// ---- Database, kata sandi, ekstensi -------------------------------------------------------

pub async fn manage_database(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let manager = &shared.manager;
    let name = required(args, "name")?;
    match required(args, "action")? {
        "create" => {
            manager.create_database(id, name).await.map_err(failure)?;
            Ok(done(shared, format!("Database {name} created.")))
        }
        "drop" => {
            confirmed(args, name, "database drop")?;
            manager.drop_database(id, name).await.map_err(failure)?;
            Ok(done(shared, format!("Database {name} deleted.")))
        }
        other => Err(format!("`action` must be create or drop, not `{other}`")),
    }
}

pub async fn set_admin_password(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let password = required(args, "password")?;
    if let Some(problem) = engines::password_problem(password) {
        return Err(problem.to_owned());
    }
    shared
        .manager
        .set_password(id, password)
        .await
        .map_err(failure)?;
    Ok(done(
        shared,
        format!("{} password changed.", id.display_name()),
    ))
}

pub async fn set_extension(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let database = required(args, "database")?;
    let name = required(args, "name")?;
    let enabled = boolean(args, "enabled")?.ok_or_else(|| "`enabled` is required".to_owned())?;
    shared
        .manager
        .set_extension(id, database, name, enabled)
        .await
        .map_err(failure)?;
    Ok(done(
        shared,
        format!(
            "Extension {name} {} in {database}.",
            if enabled { "enabled" } else { "disabled" }
        ),
    ))
}

// ---- Cadangan -----------------------------------------------------------------------------

pub async fn manage_backup(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let manager = &shared.manager;
    let action = required(args, "action")?;
    match action {
        "create" => {
            let was_running = is_running(shared, id).await;
            if was_running {
                manager.stop(id).await.map_err(failure)?;
            }
            let result = manager.create_backup(id).await;
            let restart = if was_running {
                start_and_wait(shared, id).await.map(|_| ())
            } else {
                Ok(())
            };
            let info = result.map_err(failure)?;
            restart?;
            Ok(done(
                shared,
                format!(
                    "Backup {} created ({}).{}",
                    info.name,
                    super::tools::human_bytes(info.size),
                    if was_running {
                        " The engine is running again."
                    } else {
                        ""
                    }
                ),
            ))
        }
        "restore" => {
            let file = required(args, "file")?;
            confirmed(args, file, "restore (it replaces the current data)")?;
            let was_running = is_running(shared, id).await;
            if was_running {
                manager.stop(id).await.map_err(failure)?;
            }
            let result = manager.restore_backup(id, file).await;
            let restart = if was_running && result.is_ok() {
                start_and_wait(shared, id).await.map(|_| ())
            } else {
                Ok(())
            };
            if let Err(error) = result {
                let note = if was_running {
                    format!(
                        " {} was stopped for the restore and is still stopped; start it with control_engine.",
                        id.display_name()
                    )
                } else {
                    String::new()
                };
                shared.changed.notify_one();
                return Err(format!(
                    "{error}.{note}",
                    error = failure(error).trim_end_matches('.')
                ));
            }
            restart?;
            Ok(done(
                shared,
                format!(
                    "{} restored from {file}. The previous data was saved as a safety backup.",
                    id.display_name()
                ),
            ))
        }
        "delete" => {
            let file = required(args, "file")?;
            confirmed(args, file, "backup deletion")?;
            manager.delete_backup(id, file).await.map_err(failure)?;
            Ok(done(shared, "Backup deleted."))
        }
        other => Err(format!(
            "`action` must be create, restore or delete, not `{other}`"
        )),
    }
}

// ---- Konfigurasi --------------------------------------------------------------------------

fn kind_json(kind: Kind) -> Value {
    match kind {
        Kind::Text | Kind::QuotedText => json!({ "type": "text" }),
        Kind::Number { min, max, integer } => {
            json!({ "type": "number", "min": min, "max": max, "integer": integer })
        }
        Kind::Toggle { on, off } => json!({ "type": "toggle", "values": [on, off] }),
        Kind::Choice(options) => json!({ "type": "choice", "values": options }),
    }
}

pub async fn get_config(shared: &Shared, id: EngineId) -> Result<Value, String> {
    let manager = &shared.manager;
    let doc = manager.read_config(id).await.map_err(failure)?;
    let capabilities = manager.capabilities(id).map_err(failure)?;
    let settings: Vec<Value> = match capabilities.syntax {
        Some(syntax) => capabilities
            .fields
            .iter()
            .map(|field| {
                json!({
                    "key": field.key,
                    "description": field.tip,
                    "value": config_edit::get(syntax, &doc.content, field),
                    "default": field.default,
                    "type": kind_json(field.kind),
                })
            })
            .collect(),
        None => Vec::new(),
    };
    let truncated = doc.content.chars().count() > MAX_CONFIG_CHARS;
    let content: String = doc.content.chars().take(MAX_CONFIG_CHARS).collect();
    Ok(json!({
        "engine": id.as_str(),
        "path": doc.path.display().to_string(),
        "running": is_running(shared, id).await,
        "settings": settings,
        "content": content,
        "content_truncated": truncated,
        "note": doc.hint,
    }))
}

pub async fn update_config(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let manager = &shared.manager;
    let settings = args.get("settings").filter(|value| !value.is_null());
    let content = text(args, "content");
    let reset = boolean(args, "reset")?.unwrap_or(false);
    if usize::from(settings.is_some()) + usize::from(content.is_some()) + usize::from(reset) != 1 {
        return Err("Give exactly one of `settings`, `content` or `reset`".to_owned());
    }
    let summary = if reset {
        confirmed(args, id.as_str(), "configuration reset")?;
        manager.reset_config(id).await.map_err(failure)?;
        "Configuration reset to the default.".to_owned()
    } else if let Some(content) = content {
        manager.write_config(id, content).await.map_err(failure)?;
        "Configuration file replaced.".to_owned()
    } else {
        let Some(Value::Object(changes)) = settings else {
            return Err("`settings` must be an object of key -> value".to_owned());
        };
        let capabilities = manager.capabilities(id).map_err(failure)?;
        let syntax = capabilities.syntax.ok_or_else(|| {
            format!(
                "{} has no common settings; use `content` instead.",
                id.display_name()
            )
        })?;
        let mut text = manager.read_config(id).await.map_err(failure)?.content;
        for (key, value) in changes {
            let field = capabilities
                .fields
                .iter()
                .find(|field| field.key.eq_ignore_ascii_case(key))
                .ok_or_else(|| {
                    let known: Vec<&str> =
                        capabilities.fields.iter().map(|field| field.key).collect();
                    format!("Unknown setting `{key}`. Known: {}", known.join(", "))
                })?;
            let value = match value {
                Value::String(value) => value.clone(),
                Value::Number(value) => value.to_string(),
                Value::Bool(value) => value.to_string(),
                Value::Null => String::new(),
                _ => {
                    return Err(format!(
                        "The value of `{key}` must be a string, number or boolean"
                    ));
                }
            };
            if !field.accepts(&value) {
                return Err(format!(
                    "`{value}` is not an allowed value for `{key}`. See get_config for the allowed values."
                ));
            }
            text = config_edit::set(syntax, &text, field, &value);
        }
        manager.write_config(id, &text).await.map_err(failure)?;
        format!("{} setting(s) updated.", changes.len())
    };
    let restart = if is_running(shared, id).await {
        format!(
            " Restart {} (control_engine) to apply the change.",
            id.display_name()
        )
    } else {
        String::new()
    };
    Ok(done(shared, format!("{summary}{restart}")))
}

// ---- Data ---------------------------------------------------------------------------------

pub async fn reset_data(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    confirmed(args, id.as_str(), "data deletion")?;
    shared.manager.reset_data(id).await.map_err(failure)?;
    Ok(done(shared, format!("{} data deleted.", id.display_name())))
}
