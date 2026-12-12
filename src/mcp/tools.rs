//! Alat MCP. Tiga tingkat izin, semuanya diatur pengguna di Pengaturan DB Run:
//!
//! * selalu: melihat (status, pemakaian RAM/CPU, log, versi, cadangan, objek, isi data) dan
//!   `run_query` baca-saja;
//! * "Izinkan perubahan data": `run_query` boleh menulis (DML dan DDL);
//! * "Izinkan pengelolaan": menjalankan/menghentikan, memasang/menghapus versi, membuat/menghapus
//!   database, cadangan, konfigurasi, kata sandi, dan membaca kredensial.
//!
//! Izin dibaca dari konfigurasi pada setiap permintaan, jadi mematikannya langsung berlaku.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::core::{
    browse::{BrowseKind, BrowseObject, Grid, RowRequest},
    config::{EngineId, McpConfig},
    engine::EngineStatus,
};

use super::{
    admin, ops,
    shared::{Install, Shared},
};

/// Batas baris per halaman `read_rows` dan jumlah objek pada `list_objects`.
const MAX_ROWS: u64 = 500;
const DEFAULT_ROWS: u64 = 50;
const MAX_OBJECTS: usize = 500;
/// Batas baris dan ukuran total jawaban `run_query`, supaya konteks model tidak penuh.
const QUERY_ROWS: usize = 200;
const MAX_OUTPUT_CHARS: usize = 100_000;
const MAX_CELL_CHARS: usize = 2_000;
const MAX_QUERY_CHARS: usize = 100_000;

/// Semua alat: (nama, perlu izin pengelolaan).
pub const TOOLS: [(&str, bool); 22] = [
    ("list_databases", false),
    ("get_resource_usage", false),
    ("get_connection_info", false),
    ("list_versions", false),
    ("get_logs", false),
    ("list_containers", false),
    ("list_objects", false),
    ("describe_object", false),
    ("read_rows", false),
    ("run_query", false),
    ("list_backups", false),
    ("list_extensions", false),
    ("control_engine", true),
    ("manage_version", true),
    ("configure_engine", true),
    ("manage_database", true),
    ("set_admin_password", true),
    ("set_extension", true),
    ("manage_backup", true),
    ("get_config", true),
    ("update_config", true),
    ("reset_data", true),
];

pub fn exists(name: &str) -> bool {
    TOOLS.iter().any(|(tool, _)| *tool == name)
}

// ---- Definisi -----------------------------------------------------------------------------

fn engine_property() -> Value {
    json!({
        "type": "string",
        "enum": EngineId::ALL.map(EngineId::as_str),
        "description": "Which database engine."
    })
}

fn container_property() -> Value {
    json!({
        "type": "string",
        "description": "Database name (PostgreSQL, MariaDB, MySQL, MongoDB) or db index such as \"0\" (Redis). Omit for Qdrant and Elasticsearch. See list_containers."
    })
}

fn object_properties(extra: Value) -> Value {
    let mut properties = json!({
        "engine": engine_property(),
        "container": container_property(),
        "name": { "type": "string", "description": "Table, collection or key name." },
        "schema": { "type": "string", "description": "PostgreSQL schema when it is not public." }
    });
    if let (Some(base), Some(extra)) = (properties.as_object_mut(), extra.as_object()) {
        base.extend(extra.clone());
    }
    properties
}

fn engine_only() -> Value {
    json!({ "engine": engine_property() })
}

fn tool(
    name: &str,
    description: &str,
    properties: Value,
    required: &[&str],
    read_only: bool,
) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required },
        "annotations": { "readOnlyHint": read_only, "destructiveHint": !read_only }
    })
}

const MANAGE: &str = "[Needs \"Allow management\" in DB Run Settings] ";

pub fn definitions(allow_write: bool) -> Vec<Value> {
    let query_description = if allow_write {
        "Run a statement on a running engine: SQL (PostgreSQL, MariaDB, MySQL), a Redis command, a MongoDB command \
         (JSON such as {\"find\": \"users\"} or shell style db.users.find({...}), show collections), or an \
         Elasticsearch REST request (first line METHOD /path, then a JSON body, e.g. POST /logs/_search). \
         DATA CHANGES ARE ENABLED: INSERT/UPDATE/DELETE and DDL (CREATE/ALTER/DROP) will modify the user's real \
         data. Prefer read statements unless the user asked for a change."
    } else {
        "Run a READ-ONLY statement on a running engine: SQL SELECT/WITH/SHOW/EXPLAIN (PostgreSQL, MariaDB, MySQL), a Redis \
         read command (GET, HGETALL, SCAN, LRANGE, ...), a MongoDB read command (JSON such as {\"find\": \"users\"} \
         or shell style db.users.find({...}), show collections), or an Elasticsearch GET or search request \
         (GET /_cat/indices, POST /logs/_search with a JSON body). Anything that changes data (including DDL) is \
         rejected; the user can allow changes in DB Run Settings. Qdrant has no query console."
    };
    let manage = |text: &str| format!("{MANAGE}{text}");
    let mut tools = vec![
        tool(
            "list_databases",
            "Overview of the local engines managed by DB Run (PostgreSQL, MariaDB, MySQL, MongoDB, Redis, Qdrant, Elasticsearch): installed, \
             running, version, port, installation progress, and the permissions the user granted. Call this first.",
            json!({}),
            &[],
            true,
        ),
        tool(
            "get_resource_usage",
            "RAM, CPU, process count, uptime, disk read/write rate and data/binary size on disk of running engines, \
             plus total and available memory of the machine. Takes about half a second.",
            json!({ "engine": engine_property() }),
            &[],
            true,
        ),
        tool(
            "get_connection_info",
            "Host, port, user and connection string of an engine for external clients. The password is only included \
             when management is allowed; otherwise it is hidden.",
            engine_only(),
            &["engine"],
            true,
        ),
        tool(
            "list_versions",
            "Versions DB Run can install for an engine, with which are installed and which is active.",
            engine_only(),
            &["engine"],
            true,
        ),
        tool(
            "get_logs",
            "Recent log lines of an engine: its live server output, or one of its log files (see `available_sources`).",
            json!({
                "engine": engine_property(),
                "source": { "type": "string", "description": "\"live\" (default) or a log file label." },
                "lines": { "type": "integer", "minimum": 1, "maximum": ops::MAX_LOG_LINES, "description": "How many recent lines (default 100)." },
                "contains": { "type": "string", "description": "Only lines containing this text (case-insensitive)." }
            }),
            &["engine"],
            true,
        ),
        tool(
            "list_containers",
            "List containers of a running engine: databases (PostgreSQL, MariaDB, MySQL, MongoDB) or numbered db indexes (Redis). Qdrant and Elasticsearch have none.",
            engine_only(),
            &["engine"],
            true,
        ),
        tool(
            "list_objects",
            "List tables and views (PostgreSQL, MariaDB, MySQL), collections (MongoDB, Qdrant), indices (Elasticsearch) or keys (Redis) in a container. \
             `search` filters by name (Redis: a SCAN glob pattern). The list is capped.",
            json!({
                "engine": engine_property(),
                "container": container_property(),
                "search": { "type": "string", "description": "Optional name filter." }
            }),
            &["engine"],
            true,
        ),
        tool(
            "describe_object",
            "Show the structure of one object: columns, types and keys of a table; type, TTL and size of a Redis key; \
             sampled field types and indexes of a MongoDB collection; configuration of a Qdrant collection; field mapping of an Elasticsearch index.",
            object_properties(json!({})),
            &["engine", "name"],
            true,
        ),
        tool(
            "read_rows",
            "Read one page of rows (tables), documents (MongoDB, Elasticsearch), elements (Redis key) or points (Qdrant). \
             `filter` is the text after WHERE for SQL, a filter document such as {\"age\": {\"$gt\": 18}} for MongoDB, or a query string such as status:active AND age:>30 for Elasticsearch.",
            object_properties(json!({
                "limit": { "type": "integer", "minimum": 1, "maximum": MAX_ROWS, "description": "Rows per page (default 50)." },
                "offset": { "type": "integer", "minimum": 0, "description": "Rows to skip." },
                "filter": { "type": "string", "description": "Optional row filter (SQL, MongoDB)." },
                "order_by": { "type": "string", "description": "Column or field to sort by (SQL, MongoDB)." },
                "descending": { "type": "boolean", "description": "Sort descending." }
            })),
            &["engine", "name"],
            true,
        ),
        tool(
            "run_query",
            query_description,
            json!({
                "engine": engine_property(),
                "container": container_property(),
                "query": { "type": "string", "description": "The statement or command to run." }
            }),
            &["engine", "query"],
            !allow_write,
        ),
        tool(
            "list_backups",
            "List the backups of an engine.",
            engine_only(),
            &["engine"],
            true,
        ),
        tool(
            "list_extensions",
            "List the extensions of a PostgreSQL database and whether each is enabled.",
            json!({
                "engine": engine_property(),
                "database": { "type": "string", "description": "Database name (default postgres)." }
            }),
            &["engine"],
            true,
        ),
    ];
    let action = |options: &[&str], description: &str| json!({ "type": "string", "enum": options, "description": description });
    tools.extend([
        tool(
            "control_engine",
            &manage("Start, stop or restart an engine. Start waits until the port accepts connections."),
            json!({ "engine": engine_property(), "action": action(&["start", "stop", "restart"], "What to do.") }),
            &["engine", "action"],
            false,
        ),
        tool(
            "manage_version",
            &manage(
                "Install, remove or activate a version. `install` downloads in the background (a few minutes): it returns \
                 at once, then follow `installation` in list_databases. `uninstall` removes the binary only (data is kept) \
                 and needs `confirm` equal to the version.",
            ),
            json!({
                "engine": engine_property(),
                "action": action(&["install", "uninstall", "activate"], "What to do."),
                "version": { "type": "string", "description": "Version number (install: latest stable if omitted). See list_versions." },
                "confirm": { "type": "string", "description": "uninstall only: repeat the version to confirm." }
            }),
            &["engine", "action"],
            false,
        ),
        tool(
            "configure_engine",
            &manage("Change the port and/or the auto-start flag of an installed engine. The engine must be stopped to change its port."),
            json!({
                "engine": engine_property(),
                "port": { "type": "integer", "minimum": 1, "maximum": 65535 },
                "auto_start": { "type": "boolean", "description": "Start with DB Run." }
            }),
            &["engine"],
            false,
        ),
        tool(
            "manage_database",
            &manage(
                "Create or drop a database on a running PostgreSQL, MariaDB or MySQL server. `drop` deletes all its data and \
                 needs `confirm` equal to the name.",
            ),
            json!({
                "engine": engine_property(),
                "action": action(&["create", "drop"], "What to do."),
                "name": { "type": "string", "description": "Database name." },
                "confirm": { "type": "string", "description": "drop only: repeat the name to confirm." }
            }),
            &["engine", "action", "name"],
            false,
        ),
        tool(
            "set_admin_password",
            &manage("Change the administrator password of an engine (PostgreSQL, MariaDB, MySQL, Redis). It is stored for DB Run too."),
            json!({ "engine": engine_property(), "password": { "type": "string", "description": "The new password." } }),
            &["engine", "password"],
            false,
        ),
        tool(
            "set_extension",
            &manage("Enable or disable a PostgreSQL extension in a database."),
            json!({
                "engine": engine_property(),
                "database": { "type": "string", "description": "Database name." },
                "name": { "type": "string", "description": "Extension name. See list_extensions." },
                "enabled": { "type": "boolean" }
            }),
            &["engine", "database", "name", "enabled"],
            false,
        ),
        tool(
            "manage_backup",
            &manage(
                "Create, restore or delete a backup. `create` and `restore` briefly stop a running engine and start it \
                 again. `restore` replaces the current data (a safety backup is made first); `restore` and `delete` need \
                 `confirm` equal to the backup file name (see list_backups).",
            ),
            json!({
                "engine": engine_property(),
                "action": action(&["create", "restore", "delete"], "What to do."),
                "file": { "type": "string", "description": "Backup file name (restore, delete)." },
                "confirm": { "type": "string", "description": "restore/delete: repeat the file name to confirm." }
            }),
            &["engine", "action"],
            false,
        ),
        tool(
            "get_config",
            &manage(
                "Read the configuration file of an engine and its common settings (key, current value, default, allowed values).",
            ),
            engine_only(),
            &["engine"],
            true,
        ),
        tool(
            "update_config",
            &manage(
                "Change an engine's configuration file. Use `settings` (key -> value, empty value disables the line; keys \
                 from get_config), or `content` to replace the whole file, or `reset` to restore the default file (needs \
                 `confirm` equal to the engine). A running engine must be restarted to apply changes.",
            ),
            json!({
                "engine": engine_property(),
                "settings": { "type": "object", "description": "Common settings to change, e.g. {\"max_connections\": \"200\"}." },
                "content": { "type": "string", "description": "Full new file content." },
                "reset": { "type": "boolean", "description": "Restore the default configuration." },
                "confirm": { "type": "string", "description": "reset only: repeat the engine id." }
            }),
            &["engine"],
            false,
        ),
        tool(
            "reset_data",
            &manage(
                "DELETE ALL DATA of a stopped engine and start fresh. Irreversible (create a backup first). Needs \
                 `confirm` equal to the engine id.",
            ),
            json!({ "engine": engine_property(), "confirm": { "type": "string", "description": "Repeat the engine id." } }),
            &["engine", "confirm"],
            false,
        ),
    ]);
    tools
}

/// Jalankan alat. `Err` berisi pesan untuk model, bukan galat protokol.
pub async fn run(
    shared: &Arc<Shared>,
    mcp: &McpConfig,
    name: &str,
    args: &Map<String, Value>,
) -> Result<String, String> {
    if TOOLS.iter().any(|(tool, manage)| *tool == name && *manage) {
        require_manage(mcp)?;
    }
    let manager = &shared.manager;
    let output = match name {
        "list_databases" => list_databases(shared, mcp).await,
        "get_resource_usage" => ops::resource_usage(manager, args).await?,
        "get_connection_info" => ops::connection_info(manager, mcp, engine(args)?).await?,
        "list_versions" => ops::versions(manager, engine(args)?).await?,
        "get_logs" => ops::logs(manager, engine(args)?, args).await?,
        "list_containers" => list_containers(shared, engine(args)?).await?,
        "list_objects" => list_objects(shared, engine(args)?, args).await?,
        "describe_object" => describe_object(shared, engine(args)?, args).await?,
        "read_rows" => read_rows(shared, engine(args)?, args).await?,
        "run_query" => run_query(shared, mcp, engine(args)?, args).await?,
        "list_backups" => ops::backups(manager, engine(args)?).await?,
        "list_extensions" => ops::extensions(manager, engine(args)?, args).await?,
        "control_engine" => admin::control_engine(shared, engine(args)?, args).await?,
        "manage_version" => admin::manage_version(shared, engine(args)?, args).await?,
        "configure_engine" => admin::configure_engine(shared, engine(args)?, args).await?,
        "manage_database" => admin::manage_database(shared, engine(args)?, args).await?,
        "set_admin_password" => admin::set_admin_password(shared, engine(args)?, args).await?,
        "set_extension" => admin::set_extension(shared, engine(args)?, args).await?,
        "manage_backup" => admin::manage_backup(shared, engine(args)?, args).await?,
        "get_config" => admin::get_config(shared, engine(args)?).await?,
        "update_config" => admin::update_config(shared, engine(args)?, args).await?,
        "reset_data" => admin::reset_data(shared, engine(args)?, args).await?,
        _ => return Err(format!("Unknown tool: {name}")),
    };
    Ok(output.to_string())
}

// ---- Izin dan argumen (dipakai juga oleh `ops` dan `admin`) ---------------------------------

pub(super) fn require_manage(mcp: &McpConfig) -> Result<(), String> {
    if mcp.allow_manage {
        Ok(())
    } else {
        Err(
            "This action needs \"Allow management\" turned on in the MCP page of DB Run. \
             Ask the user to enable it if they want you to do this."
                .to_owned(),
        )
    }
}

pub(super) fn engine(args: &Map<String, Value>) -> Result<EngineId, String> {
    let name = args
        .get("engine")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("`engine` is required: one of {}", engine_names()))?;
    EngineId::ALL
        .into_iter()
        .find(|id| id.as_str().eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("Unknown engine `{name}`: use one of {}", engine_names()))
}

fn engine_names() -> String {
    EngineId::ALL.map(EngineId::as_str).join(", ")
}

pub(super) fn text<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

pub(super) fn required<'a>(args: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    text(args, key)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("`{key}` is required"))
}

pub(super) fn number(args: &Map<String, Value>, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be a non-negative integer")),
    }
}

pub(super) fn boolean(args: &Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("`{key}` must be true or false")),
    }
}

/// Tindakan merusak harus mengulang nama sasarannya di `confirm`.
pub(super) fn confirmed(
    args: &Map<String, Value>,
    expected: &str,
    what: &str,
) -> Result<(), String> {
    if text(args, "confirm") == Some(expected) {
        Ok(())
    } else {
        Err(format!(
            "This {what} is destructive and cannot be undone. Ask the user to approve it, then repeat the call with \
             `confirm` set to \"{expected}\"."
        ))
    }
}

pub(super) fn failure(error: Box<dyn std::error::Error + Send + Sync>) -> String {
    error.to_string()
}

pub(super) fn human_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Container yang diminta; kosong untuk engine tanpa container (Qdrant).
fn container<'a>(shared: &Shared, id: EngineId, args: &'a Map<String, Value>) -> &'a str {
    if shared
        .manager
        .browse_features(id)
        .is_some_and(|features| features.containers)
    {
        text(args, "container").unwrap_or("").trim()
    } else {
        ""
    }
}

fn object(args: &Map<String, Value>) -> Result<BrowseObject, String> {
    Ok(BrowseObject {
        schema: text(args, "schema")
            .filter(|schema| !schema.is_empty())
            .map(str::to_owned),
        name: required(args, "name")?.to_owned(),
        kind: String::new(),
        rows: None,
    })
}

fn kind_name(kind: BrowseKind) -> &'static str {
    match kind {
        BrowseKind::Sql => "sql",
        BrowseKind::Redis => "redis",
        BrowseKind::Qdrant => "qdrant",
        BrowseKind::Mongo => "mongodb",
        BrowseKind::Elastic => "elasticsearch",
    }
}

// ---- Ikhtisar -----------------------------------------------------------------------------

fn installation_json(state: Option<Install>) -> Value {
    use crate::core::engine::InstallProgress;
    match state {
        None => Value::Null,
        Some(Install::Running { version, progress }) => {
            let (phase, percent) = match progress {
                InstallProgress::Downloading {
                    received_bytes,
                    total_bytes: Some(total),
                } if total > 0 => ("downloading", Some(received_bytes * 100 / total)),
                InstallProgress::Downloading { .. } => ("downloading", None),
                InstallProgress::Preparing => ("preparing", None),
                InstallProgress::Ready => ("finishing", None),
            };
            json!({ "state": "installing", "version": version, "phase": phase, "percent": percent })
        }
        Some(Install::Done { version }) => json!({ "state": "done", "version": version }),
        Some(Install::Failed { version, error }) => {
            json!({ "state": "failed", "version": version, "error": error })
        }
    }
}

async fn list_databases(shared: &Shared, mcp: &McpConfig) -> Value {
    let manager = &shared.manager;
    let config = manager.configuration().await;
    let mut engines = Vec::new();
    for id in EngineId::ALL {
        let installation = installation_json(shared.install_state(id));
        let Some(database) = config.databases.get(&id) else {
            engines.push(json!({
                "engine": id.as_str(), "name": id.display_name(), "installed": false, "running": false,
                "supported_on_this_computer": crate::engines::supported(id), "installation": installation,
            }));
            continue;
        };
        let running = matches!(manager.status(id).await, Ok(EngineStatus::Running { .. }));
        let features = manager.browse_features(id);
        engines.push(json!({
            "engine": id.as_str(),
            "name": id.display_name(),
            "installed": true,
            "running": running,
            "version": database.active,
            "installed_versions": database.versions.keys().collect::<Vec<_>>(),
            "port": database.port.get(),
            "auto_start": database.auto_start,
            "kind": features.map(|features| kind_name(features.kind)),
            "has_containers": features.is_some_and(|features| features.containers),
            "can_run_query": features.is_some_and(|features| features.console),
            "installation": installation,
        }));
    }
    json!({
        "engines": engines,
        "permissions": { "data_changes": mcp.allow_write, "management": mcp.allow_manage },
    })
}

// ---- Jelajah data -------------------------------------------------------------------------

async fn list_containers(shared: &Shared, id: EngineId) -> Result<Value, String> {
    let manager = &shared.manager;
    let features = manager
        .browse_features(id)
        .ok_or_else(|| format!("{} has no data client", id.display_name()))?;
    if !features.containers {
        return Ok(
            json!({ "containers": [], "note": format!("{} has no containers; omit `container`.", id.display_name()) }),
        );
    }
    let containers = manager.browse_containers(id).await.map_err(failure)?;
    let list: Vec<Value> = containers
        .into_iter()
        .map(|container| json!({ "name": container.name, "detail": container.detail }))
        .collect();
    Ok(json!({ "containers": list }))
}

async fn list_objects(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let container = container(shared, id, args);
    let search = text(args, "search").unwrap_or("").trim();
    let mut objects = shared
        .manager
        .browse_objects(id, container, search)
        .await
        .map_err(failure)?;
    let truncated = objects.len() > MAX_OBJECTS;
    objects.truncate(MAX_OBJECTS);
    let list: Vec<Value> = objects
        .into_iter()
        .map(|object| {
            json!({ "schema": object.schema, "name": object.name, "kind": object.kind, "rows": object.rows })
        })
        .collect();
    Ok(json!({ "objects": list, "truncated": truncated }))
}

async fn describe_object(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let container = container(shared, id, args);
    let grid = shared
        .manager
        .browse_structure(id, container, &object(args)?)
        .await
        .map_err(failure)?;
    Ok(grid_json(&grid, QUERY_ROWS))
}

async fn read_rows(
    shared: &Shared,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let container = container(shared, id, args);
    let order = text(args, "order_by")
        .filter(|column| !column.is_empty())
        .map(|column| {
            (
                column.to_owned(),
                boolean(args, "descending").ok().flatten().unwrap_or(false),
            )
        });
    let request = RowRequest {
        offset: number(args, "offset")?.unwrap_or(0),
        limit: number(args, "limit")?
            .unwrap_or(DEFAULT_ROWS)
            .clamp(1, MAX_ROWS),
        filter: text(args, "filter").unwrap_or("").to_owned(),
        order,
    };
    let grid = shared
        .manager
        .browse_rows(id, container, &object(args)?, &request)
        .await
        .map_err(failure)?;
    Ok(grid_json(&grid, MAX_ROWS as usize))
}

async fn run_query(
    shared: &Shared,
    mcp: &McpConfig,
    id: EngineId,
    args: &Map<String, Value>,
) -> Result<Value, String> {
    let manager = &shared.manager;
    let features = manager
        .browse_features(id)
        .ok_or_else(|| format!("{} has no data client", id.display_name()))?;
    if !features.console {
        return Err(format!(
            "{} has no query console. Use list_objects, describe_object and read_rows instead.",
            id.display_name()
        ));
    }
    let query = required(args, "query")?;
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(format!(
            "`query` is longer than {MAX_QUERY_CHARS} characters"
        ));
    }
    let container = container(shared, id, args);
    // `mcp` dibaca dari konfigurasi saat permintaan ini tiba, jadi mematikan izin tulis langsung berlaku.
    let grid = if mcp.allow_write {
        manager.run_console(id, container, query).await
    } else {
        manager.run_console_read_only(id, container, query).await
    }
    .map_err(failure)?;
    if mcp.allow_write {
        // DDL mengubah daftar tabel/koleksi/key yang ditampilkan antarmuka.
        shared.changed.notify_one();
    }
    Ok(grid_json(&grid, QUERY_ROWS))
}

// ---- Hasil --------------------------------------------------------------------------------

fn clip(value: &str) -> String {
    let mut chars = value.chars();
    let head: String = chars.by_ref().take(MAX_CELL_CHARS).collect();
    let rest = chars.count();
    if rest == 0 {
        head
    } else {
        format!("{head}… [{rest} more characters]")
    }
}

/// Tabel -> JSON padat. Baris dan ukuran total dibatasi; yang terpotong ditandai `truncated`.
pub fn grid_json(grid: &Grid, max_rows: usize) -> Value {
    let mut truncated = grid.truncated;
    let mut used = grid.columns.iter().map(String::len).sum::<usize>();
    let mut rows = Vec::new();
    for row in &grid.rows {
        let cells: Vec<Value> = row
            .iter()
            .map(|cell| {
                cell.as_deref()
                    .map_or(Value::Null, |text| Value::String(clip(text)))
            })
            .collect();
        used += cells
            .iter()
            .map(|cell| cell.as_str().map_or(4, str::len) + 3)
            .sum::<usize>();
        if rows.len() >= max_rows || used > MAX_OUTPUT_CHARS {
            truncated = true;
            break;
        }
        rows.push(Value::Array(cells));
    }
    let mut result = Map::new();
    result.insert("columns".into(), json!(grid.columns));
    result.insert("row_count".into(), json!(rows.len()));
    result.insert("rows".into(), Value::Array(rows));
    result.insert("truncated".into(), json!(truncated));
    if let Some(total) = grid.total {
        result.insert("total".into(), json!(total));
    }
    if let Some(message) = &grid.message {
        result.insert("message".into(), json!(message));
    }
    Value::Object(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grids_are_capped_by_rows_and_size() {
        let grid = Grid {
            columns: vec!["a".into()],
            rows: (0..10).map(|i| vec![Some(i.to_string())]).collect(),
            ..Grid::default()
        };
        let capped = grid_json(&grid, 3);
        assert_eq!(capped["row_count"], 3);
        assert_eq!(capped["truncated"], true);
        assert_eq!(grid_json(&grid, 10)["truncated"], false);

        let wide = Grid {
            columns: vec!["a".into()],
            rows: (0..200).map(|_| vec![Some("x".repeat(1500))]).collect(),
            ..Grid::default()
        };
        let output = grid_json(&wide, 500);
        assert!(output["row_count"].as_u64().unwrap() < 200);
        assert_eq!(output["truncated"], true);
    }

    #[test]
    fn long_cells_are_clipped_and_nulls_kept() {
        let grid = Grid {
            columns: vec!["a".into(), "b".into()],
            rows: vec![vec![Some("y".repeat(MAX_CELL_CHARS + 5)), None]],
            ..Grid::default()
        };
        let output = grid_json(&grid, 10);
        assert!(
            output["rows"][0][0]
                .as_str()
                .unwrap()
                .ends_with("[5 more characters]")
        );
        assert!(output["rows"][0][1].is_null());
    }

    #[test]
    fn every_tool_has_a_definition_with_a_matching_permission_flag() {
        for write in [false, true] {
            let definitions = definitions(write);
            let names: Vec<&str> = definitions
                .iter()
                .map(|tool| tool["name"].as_str().unwrap())
                .collect();
            assert_eq!(names, TOOLS.map(|(name, _)| name));
            for (definition, (_, manage)) in definitions.iter().zip(TOOLS) {
                let described = definition["description"]
                    .as_str()
                    .unwrap()
                    .starts_with(MANAGE);
                assert_eq!(described, manage, "{}", definition["name"]);
            }
        }
    }

    #[test]
    fn engine_argument_is_validated() {
        let args = |value: Value| value.as_object().unwrap().clone();
        assert_eq!(
            engine(&args(json!({ "engine": "Postgres" }))).unwrap(),
            EngineId::Postgres
        );
        assert!(
            engine(&args(json!({ "engine": "oracle" })))
                .unwrap_err()
                .contains("redis")
        );
        assert!(engine(&args(json!({}))).is_err());
    }

    #[test]
    fn destructive_actions_need_the_exact_target() {
        let args = |value: Value| value.as_object().unwrap().clone();
        assert!(confirmed(&args(json!({})), "app", "drop").is_err());
        assert!(confirmed(&args(json!({ "confirm": "App" })), "app", "drop").is_err());
        assert!(confirmed(&args(json!({ "confirm": "app" })), "app", "drop").is_ok());
    }

    #[test]
    fn management_tools_are_refused_without_permission() {
        let mut mcp = McpConfig::default();
        assert!(
            require_manage(&mcp)
                .unwrap_err()
                .contains("Allow management")
        );
        mcp.allow_manage = true;
        assert!(require_manage(&mcp).is_ok());
    }

    #[test]
    fn byte_sizes_are_readable() {
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1536), "1.5 KiB");
        assert_eq!(human_bytes(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }
}
