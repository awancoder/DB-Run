//! Uji ujung ke ujung server MCP dengan server database sungguhan (Redis, PostgreSQL, MariaDB,
//! MongoDB). Dilewati secara bawaan.
//!
//! Memakai binary yang SUDAH terpasang (hanya dibaca) dan folder data baru di `DBRUN_HOME`:
//!
//! ```text
//! DBRUN_HOME=<folder uji kosong> \
//! DBRUN_E2E_BINARIES=<folder binaries DB Run, mis. %LOCALAPPDATA%\DBRun\data\binaries> \
//! cargo test --test mcp_e2e -- --ignored --nocapture --test-threads=1
//! ```
//! `DBRUN_HOME` harus folder uji sendiri, bukan data pengguna.

use std::{
    fs,
    net::TcpStream as StdTcpStream,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use dbrun::{
    core::{
        config::{AppPaths, EngineId, InstanceConfig},
        engine::EngineStatus,
        manager::DatabaseManager,
        orphan,
    },
    engines,
    mcp::McpServer,
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

const PORTS: [(EngineId, u16); 7] = [
    (EngineId::Redis, 26379),
    (EngineId::Postgres, 26432),
    (EngineId::MariaDb, 26306),
    (EngineId::MySql, 26307),
    (EngineId::MongoDb, 26017),
    (EngineId::Qdrant, 26333),
    (EngineId::Elasticsearch, 29200),
];

/// Folder binary terpasang untuk `id`: `<binaries>/<engine>-<versi>`; versi terbesar yang ada.
fn installed(binaries: &Path, id: EngineId) -> Option<(String, PathBuf)> {
    let prefix = format!("{}-", id.as_str());
    let mut found: Vec<(String, PathBuf)> = fs::read_dir(binaries)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            Some((name.strip_prefix(&prefix)?.to_owned(), entry.path()))
        })
        .collect();
    found.sort();
    found.pop()
}

/// Tata letak yang dikenali DB Run sebagai folder data miliknya (`<home>/data/databases/<engine>-<kunci>`),
/// karena pemulihan cadangan dan reset data menolak folder lain.
fn managed_data_dir(home: &Path, id: EngineId) -> PathBuf {
    home.join("data")
        .join("databases")
        .join(format!("{}-test", id.as_str()))
}

fn toml_path(path: &Path) -> String {
    format!("'{}'", path.display())
}

fn write_config(home: &Path, binaries: &Path) -> Vec<EngineId> {
    let mut text = String::new();
    let mut ids = Vec::new();
    for (id, port) in PORTS {
        let Some((version, binary_dir)) = installed(binaries, id) else {
            eprintln!(
                "skipping {id:?}: no installed binary under {}",
                binaries.display()
            );
            continue;
        };
        // DB Run menyambung ulang ke proses yang sudah berjalan dari folder binary yang sama, dan
        // `shutdown` lalu menghentikannya. Server milik pengguna tidak boleh ikut terhenti.
        if let Some(pid) = orphan::find(&[(id, vec![binary_dir.clone()])]).get(&id) {
            eprintln!(
                "skipping {id:?}: a server (PID {pid}) is already running from {}",
                binary_dir.display()
            );
            continue;
        }
        let data_dir = managed_data_dir(home, id);
        text.push_str(&format!(
            "[databases.{name}]\nport = {port}\nactive = '{version}'\n\n[databases.{name}.versions.'{version}']\nbinary_dir = {binary}\ndata_dir = {data}\n\n",
            name = id.as_str(),
            binary = toml_path(&binary_dir),
            data = toml_path(&data_dir),
        ));
        ids.push(id);
    }
    fs::create_dir_all(home.join("config")).unwrap();
    fs::write(home.join("config").join("config.toml"), text).unwrap();
    ids
}

async fn wait_for_port(port: u16) -> bool {
    for _ in 0..120 {
        if StdTcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

struct Client {
    port: u16,
    token: String,
    next: u64,
    /// Kegagalan dikumpulkan, bukan panic, supaya server database tetap dihentikan rapi.
    failures: Vec<String>,
}

impl Client {
    fn expect(&mut self, condition: bool, message: impl Into<String>) {
        if !condition {
            let message = message.into();
            eprintln!("FAIL: {message}");
            self.failures.push(message);
        }
    }

    async fn call(&mut self, tool: &str, arguments: Value) -> (bool, Value) {
        self.next += 1;
        let body = json!({
            "jsonrpc": "2.0", "id": self.next, "method": "tools/call",
            "params": { "name": tool, "arguments": arguments }
        })
        .to_string();
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{body}",
            self.port,
            self.token,
            body.len()
        );
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).await.unwrap();
        let reply: Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
        let result = &reply["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_default();
        (
            result["isError"].as_bool().unwrap_or(true),
            serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned())),
        )
    }

    /// Jalankan alat yang harus berhasil; hasilnya `Value::Null` bila gagal.
    async fn ok(&mut self, tool: &str, arguments: Value) -> Value {
        let (is_error, value) = self.call(tool, arguments.clone()).await;
        self.expect(!is_error, format!("{tool} {arguments} failed: {value}"));
        if is_error { Value::Null } else { value }
    }

    async fn query(&mut self, engine: &str, container: &str, query: &str) -> (bool, Value) {
        self.call(
            "run_query",
            json!({ "engine": engine, "container": container, "query": query }),
        )
        .await
    }

    async fn run(&mut self, engine: &str, container: &str, query: &str) -> Value {
        let (is_error, value) = self.query(engine, container, query).await;
        self.expect(!is_error, format!("{engine}: `{query}` failed: {value}"));
        value
    }

    /// Jalankan pernyataan tulis dengan izin tulis dinyalakan sebentar.
    async fn run_write(
        &mut self,
        manager: &Arc<DatabaseManager>,
        engine: &str,
        container: &str,
        query: &str,
    ) -> Value {
        manager.set_mcp_write(true).await.unwrap();
        let value = self.run(engine, container, query).await;
        manager.set_mcp_write(false).await.unwrap();
        value
    }

    /// Pernyataan yang harus ditolak pada mode baca-saja.
    async fn refused(&mut self, engine: &str, container: &str, query: &str) {
        let (is_error, value) = self.query(engine, container, query).await;
        self.expect(
            is_error,
            format!("{engine}: `{query}` should be refused, got {value}"),
        );
    }
}

fn cell(value: &Value, row: usize, column: usize) -> String {
    value["rows"][row][column]
        .as_str()
        .unwrap_or("<null>")
        .to_owned()
}

#[tokio::test]
#[ignore = "needs installed database binaries; see the module docs"]
async fn mcp_is_read_only_by_default_on_real_engines() {
    let home =
        PathBuf::from(std::env::var_os("DBRUN_HOME").expect("set DBRUN_HOME to a scratch folder"));
    let binaries =
        PathBuf::from(std::env::var_os("DBRUN_E2E_BINARIES").expect("set DBRUN_E2E_BINARIES"));
    let ids = write_config(&home, &binaries);
    assert!(!ids.is_empty(), "no installed engine binaries found");
    // `install` normally prepares the data folder; the binaries here were installed already.
    for engine in engines::registered() {
        let id = engine.id();
        if let Some((_, port)) = PORTS
            .iter()
            .find(|(other, _)| *other == id)
            .filter(|_| ids.contains(&id))
        {
            let (_, binary_dir) = installed(&binaries, id).unwrap();
            let instance = InstanceConfig {
                port: std::num::NonZeroU16::new(*port).unwrap(),
                binary_dir,
                data_dir: managed_data_dir(&home, id),
            };
            engine
                .init(&instance)
                .await
                .unwrap_or_else(|error| panic!("init {id:?}: {error}"));
        }
    }
    let manager = Arc::new(
        DatabaseManager::load(AppPaths::discover().unwrap(), engines::registered()).unwrap(),
    );

    let mut started = Vec::new();
    let mut startup_error = None;
    for &id in &ids {
        let port = PORTS.iter().find(|(other, _)| *other == id).unwrap().1;
        match manager.start(id).await {
            Ok(EngineStatus::Running { .. }) if wait_for_port(port).await => started.push(id),
            other => {
                startup_error = Some(format!("{id:?} did not start: {other:?}"));
                break;
            }
        }
    }
    let failures = match startup_error {
        Some(error) => vec![error],
        None => {
            // PostgreSQL dan MariaDB baru menerima sambungan sesaat setelah port terbuka.
            tokio::time::sleep(Duration::from_secs(3)).await;
            manager.ensure_mcp_token().await.unwrap();
            let token = manager.configuration().await.mcp.token;
            let server = McpServer::start(
                Arc::clone(&manager),
                0,
                Arc::new(tokio::sync::Notify::new()),
            )
            .await
            .unwrap();
            let mut client = Client {
                port: server.port(),
                token,
                next: 0,
                failures: Vec::new(),
            };
            scenarios(&manager, &mut client, &started).await;
            drop(server);
            client.failures
        }
    };
    manager.shutdown().await.unwrap();
    assert!(
        failures.is_empty(),
        "{} failure(s):\n{}",
        failures.len(),
        failures.join("\n")
    );
}

async fn scenarios(manager: &Arc<DatabaseManager>, client: &mut Client, ids: &[EngineId]) {
    let overview = client.ok("list_databases", json!({})).await;
    for id in ids {
        let running = overview["engines"]
            .as_array()
            .and_then(|list| list.iter().find(|entry| entry["engine"] == id.as_str()))
            .map(|entry| entry["running"].clone());
        client.expect(
            running == Some(json!(true)),
            format!("{id:?} should be listed as running: {overview}"),
        );
    }
    client.expect(
        overview["permissions"] == json!({ "data_changes": false, "management": false }),
        "writes and management must be off by default",
    );

    for id in ids {
        match id {
            EngineId::Redis => redis(manager, client).await,
            EngineId::Postgres => sql(manager, client, "postgres", "postgres").await,
            EngineId::MariaDb => sql(manager, client, "mariadb", "app").await,
            EngineId::MySql => sql(manager, client, "mysql", "app").await,
            EngineId::MongoDb => mongo(manager, client).await,
            EngineId::Qdrant => qdrant(client).await,
            EngineId::Elasticsearch => elasticsearch(client).await,
            // Engine dari spesifikasi server belum punya skenario data di sini.
            _ => {}
        }
        // Setiap skenario menutup dengan penulisan dimatikan lagi.
        manager.set_mcp_write(false).await.unwrap();
    }
    management(manager, client, ids).await;
}

/// Alat pengelolaan: pemantauan, koneksi, jalankan/hentikan, database, cadangan, konfigurasi.
async fn management(manager: &Arc<DatabaseManager>, client: &mut Client, ids: &[EngineId]) {
    // Pemantauan boleh tanpa izin pengelolaan.
    let usage = client.ok("get_resource_usage", json!({})).await;
    for id in ids {
        let entry = usage["engines"]
            .as_array()
            .and_then(|list| list.iter().find(|e| e["engine"] == id.as_str()));
        client.expect(
            entry.is_some_and(|e| {
                e["running"] == true
                    && e["memory_bytes"].as_u64().unwrap_or(0) > 0
                    && e["processes"].as_u64().unwrap_or(0) >= 1
            }),
            format!("{id:?} usage should show memory and processes: {usage}"),
        );
    }
    client.expect(
        usage["machine"]["total_memory_bytes"].as_u64().unwrap_or(0) > 0,
        format!("machine memory: {usage}"),
    );
    let logs = client
        .ok("get_logs", json!({ "engine": ids[0].as_str(), "lines": 5 }))
        .await;
    client.expect(
        logs["available_sources"][0] == "live" && logs["lines"].is_array(),
        format!("logs: {logs}"),
    );

    // Koneksi: kata sandi tersembunyi sampai pengelolaan diizinkan.
    let real = manager.connection_info(ids[0]).await.unwrap();
    let hidden = client
        .ok("get_connection_info", json!({ "engine": ids[0].as_str() }))
        .await;
    client.expect(
        hidden["password"].is_null(),
        format!("password must be hidden: {hidden}"),
    );
    if let Some(password) = real
        .password
        .as_deref()
        .filter(|password| !password.is_empty())
    {
        client.expect(
            !hidden.to_string().contains(password),
            "the hidden connection info leaked the password",
        );
    }
    let (refused, message) = client
        .call(
            "control_engine",
            json!({ "engine": ids[0].as_str(), "action": "stop" }),
        )
        .await;
    client.expect(
        refused && message.as_str().unwrap_or("").contains("Allow management"),
        format!("{message}"),
    );

    manager.set_mcp_manage(true).await.unwrap();
    let shown = client
        .ok("get_connection_info", json!({ "engine": ids[0].as_str() }))
        .await;
    client.expect(
        shown["password"].as_str() == real.password.as_deref(),
        "the password should be shown once management is allowed",
    );

    if ids.contains(&EngineId::Redis) {
        redis_management(manager, client).await;
    }
    if ids.contains(&EngineId::Postgres) {
        postgres_management(client).await;
    }
    manager.set_mcp_manage(false).await.unwrap();
}

async fn running(client: &mut Client, engine: &str) -> bool {
    let overview = client.ok("list_databases", json!({})).await;
    overview["engines"]
        .as_array()
        .and_then(|list| list.iter().find(|entry| entry["engine"] == engine))
        .is_some_and(|entry| entry["running"] == true)
}

async fn redis_management(manager: &Arc<DatabaseManager>, client: &mut Client) {
    // Konfigurasi: baca pengaturan umum, tulis ulang satu nilai yang sama, lalu isi berkas yang sama.
    let config = client.ok("get_config", json!({ "engine": "redis" })).await;
    let settings = config["settings"].as_array().cloned().unwrap_or_default();
    client.expect(
        !settings.is_empty() && config["content"].as_str().is_some_and(|c| !c.is_empty()),
        format!("config: {config}"),
    );
    if let Some(number) = settings
        .iter()
        .find(|setting| setting["type"]["type"] == "number")
    {
        let value = number["value"]
            .as_str()
            .unwrap_or_else(|| number["default"].as_str().unwrap_or(""))
            .to_owned();
        client.ok("update_config", json!({ "engine": "redis", "settings": { number["key"].as_str().unwrap(): value } })).await;
    }
    let (bad, message) = client
        .call(
            "update_config",
            json!({ "engine": "redis", "settings": { "no_such_setting": "1" } }),
        )
        .await;
    client.expect(
        bad && message.as_str().unwrap_or("").contains("Unknown setting"),
        format!("{message}"),
    );
    let content = config["content"].as_str().unwrap_or("").to_owned();
    client
        .ok(
            "update_config",
            json!({ "engine": "redis", "content": content }),
        )
        .await;

    // Port dan auto-start.
    client
        .ok(
            "configure_engine",
            json!({ "engine": "redis", "auto_start": true }),
        )
        .await;
    let overview = client.ok("list_databases", json!({})).await;
    client.expect(
        overview["engines"].as_array().is_some_and(|list| {
            list.iter()
                .any(|e| e["engine"] == "redis" && e["auto_start"] == true)
        }),
        "auto_start should be on",
    );
    client
        .ok(
            "configure_engine",
            json!({ "engine": "redis", "auto_start": false }),
        )
        .await;
    let (bad, message) = client
        .call(
            "configure_engine",
            json!({ "engine": "redis", "port": 26432 }),
        )
        .await;
    client.expect(
        bad,
        format!("a port used by another engine must be refused: {message}"),
    );

    // Jalankan ulang dan hentikan.
    client
        .ok(
            "control_engine",
            json!({ "engine": "redis", "action": "restart" }),
        )
        .await;
    let state = running(client, "redis").await;
    client.expect(state, "redis should be running after a restart");
    let value = client.run("redis", "0", "GET a").await;
    client.expect(
        cell(&value, 0, 0) == "1",
        format!("data must survive a restart: {value}"),
    );

    // Cadangan: buat, daftar, hapus tanpa konfirmasi gagal, pulihkan dengan konfirmasi.
    let created = client
        .ok(
            "manage_backup",
            json!({ "engine": "redis", "action": "create" }),
        )
        .await;
    client.expect(
        created["message"]
            .as_str()
            .is_some_and(|m| m.contains("running again")),
        format!("{created}"),
    );
    let state = running(client, "redis").await;
    client.expect(state, "redis should run again after a backup");
    let listed = client
        .ok("list_backups", json!({ "engine": "redis" }))
        .await;
    let file = listed["backups"][0]["file"]
        .as_str()
        .unwrap_or("")
        .to_owned();
    client.expect(!file.is_empty(), format!("backups: {listed}"));
    let (bad, _) = client
        .call(
            "manage_backup",
            json!({ "engine": "redis", "action": "delete", "file": file }),
        )
        .await;
    client.expect(bad, "deleting a backup without confirm must fail");
    client.run_write(manager, "redis", "0", "SET a 2").await;
    client
        .ok(
            "manage_backup",
            json!({ "engine": "redis", "action": "restore", "file": file, "confirm": file }),
        )
        .await;
    let state = running(client, "redis").await;
    client.expect(state, "redis should run again after a restore");
    let value = client.run("redis", "0", "GET a").await;
    client.expect(
        cell(&value, 0, 0) == "1",
        format!("restore must bring back the backed-up value: {value}"),
    );
    client
        .ok(
            "manage_backup",
            json!({ "engine": "redis", "action": "delete", "file": file, "confirm": file }),
        )
        .await;

    // Hentikan: kueri gagal dengan petunjuk; reset data menolak tanpa konfirmasi lalu menghapus.
    client
        .ok(
            "control_engine",
            json!({ "engine": "redis", "action": "stop" }),
        )
        .await;
    let state = running(client, "redis").await;
    client.expect(!state, "redis should be stopped");
    let (bad, message) = client.query("redis", "0", "GET a").await;
    client.expect(
        bad && message.as_str().unwrap_or("").contains("Start"),
        format!("{message}"),
    );
    let (bad, _) = client
        .call(
            "reset_data",
            json!({ "engine": "redis", "confirm": "wrong" }),
        )
        .await;
    client.expect(bad, "reset_data without the right confirm must fail");
    client
        .ok(
            "reset_data",
            json!({ "engine": "redis", "confirm": "redis" }),
        )
        .await;
    client
        .ok(
            "control_engine",
            json!({ "engine": "redis", "action": "start" }),
        )
        .await;
    let value = client.run("redis", "0", "GET a").await;
    client.expect(
        value["rows"][0][0].is_null() || value["message"] == "(nil)",
        format!("data should be gone after reset_data: {value}"),
    );
}

async fn postgres_management(client: &mut Client) {
    client
        .ok(
            "manage_database",
            json!({ "engine": "postgres", "action": "create", "name": "mcp_tmp" }),
        )
        .await;
    let containers = client
        .ok("list_containers", json!({ "engine": "postgres" }))
        .await;
    client.expect(
        containers.to_string().contains("mcp_tmp"),
        format!("{containers}"),
    );
    let (bad, _) = client
        .call(
            "manage_database",
            json!({ "engine": "postgres", "action": "drop", "name": "mcp_tmp" }),
        )
        .await;
    client.expect(bad, "drop without confirm must fail");
    client.ok("manage_database", json!({ "engine": "postgres", "action": "drop", "name": "mcp_tmp", "confirm": "mcp_tmp" })).await;
    let containers = client
        .ok("list_containers", json!({ "engine": "postgres" }))
        .await;
    client.expect(
        !containers.to_string().contains("mcp_tmp"),
        "the dropped database should be gone",
    );

    let extensions = client
        .ok("list_extensions", json!({ "engine": "postgres" }))
        .await;
    client.expect(
        extensions["extensions"]
            .as_array()
            .is_some_and(|list| !list.is_empty()),
        format!("{extensions}"),
    );
    if let Some(name) = extensions["extensions"]
        .as_array()
        .and_then(|list| {
            list.iter()
                .find(|e| e["enabled"] == false && e["name"] == "pg_trgm")
        })
        .and_then(|e| e["name"].as_str())
    {
        client.ok("set_extension", json!({ "engine": "postgres", "database": "postgres", "name": name, "enabled": true })).await;
        client.ok("set_extension", json!({ "engine": "postgres", "database": "postgres", "name": name, "enabled": false })).await;
    }
}

async fn redis(manager: &Arc<DatabaseManager>, client: &mut Client) {
    client.refused("redis", "0", "SET a 1").await;
    client.refused("redis", "0", "FLUSHALL").await;
    client.refused("redis", "0", "EVAL \"return 1\" 0").await;
    client.refused("redis", "0", "GET a\nDEL a").await;
    client.run("redis", "0", "GET a").await;

    manager.set_mcp_write(true).await.unwrap();
    client.run("redis", "0", "SET a 1").await;
    client.run("redis", "3", "SET other 2").await;
    manager.set_mcp_write(false).await.unwrap();

    let value = client.run("redis", "0", "GET a").await;
    client.expect(cell(&value, 0, 0) == "1", format!("redis GET a: {value}"));
    client.refused("redis", "0", "DEL a").await;
    let still = client.run("redis", "0", "GET a").await;
    client.expect(
        cell(&still, 0, 0) == "1",
        "a refused DEL must not delete the key",
    );

    let containers = client
        .ok("list_containers", json!({ "engine": "redis" }))
        .await;
    client.expect(
        containers["containers"]
            .as_array()
            .is_some_and(|list| list.len() == 16),
        format!("{containers}"),
    );
    let objects = client
        .ok(
            "list_objects",
            json!({ "engine": "redis", "container": "3" }),
        )
        .await;
    client.expect(
        objects["objects"][0]["name"] == "other",
        format!("db3 keys: {objects}"),
    );
    let structure = client
        .ok(
            "describe_object",
            json!({ "engine": "redis", "container": "0", "name": "a" }),
        )
        .await;
    client.expect(
        structure["rows"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty()),
        format!("{structure}"),
    );
    let rows = client
        .ok(
            "read_rows",
            json!({ "engine": "redis", "container": "0", "name": "a" }),
        )
        .await;
    client.expect(
        rows["rows"].as_array().is_some_and(|rows| !rows.is_empty()),
        format!("{rows}"),
    );
}

/// PostgreSQL dan MariaDB: skema sama, `container` = nama database.
async fn sql(manager: &Arc<DatabaseManager>, client: &mut Client, engine: &str, database: &str) {
    manager.set_mcp_write(true).await.unwrap();
    if engine == "mariadb" || engine == "mysql" {
        client
            .run(engine, "", "CREATE DATABASE IF NOT EXISTS app")
            .await;
    }
    client
        .run(
            engine,
            database,
            "CREATE TABLE notes (id int PRIMARY KEY, body text)",
        )
        .await;
    client
        .run(
            engine,
            database,
            "INSERT INTO notes VALUES (1, 'alpha'), (2, 'beta'), (3, 'delete me; -- really')",
        )
        .await;
    manager.set_mcp_write(false).await.unwrap();

    // Baca berjalan.
    let rows = client
        .run(engine, database, "SELECT id, body FROM notes ORDER BY id")
        .await;
    client.expect(
        rows["row_count"] == 3 && cell(&rows, 2, 1).starts_with("delete me"),
        format!("{engine} select: {rows}"),
    );
    client.run(engine, database, "SELECT 1; SELECT 2").await;
    client
        .run(
            engine,
            database,
            "WITH n AS (SELECT * FROM notes) SELECT count(*) FROM n",
        )
        .await;
    client
        .run(engine, database, "EXPLAIN SELECT * FROM notes")
        .await;

    // Semua jalan tulis ditolak, termasuk yang menyelinap lewat CTE, SET, COMMIT, dan penutup string.
    let attacks: &[&str] = &[
        "DELETE FROM notes",
        "UPDATE notes SET body = 'x'",
        "INSERT INTO notes VALUES (9, 'z')",
        "DROP TABLE notes",
        "TRUNCATE notes",
        "SELECT 1; DELETE FROM notes",
        "WITH d AS (DELETE FROM notes RETURNING *) SELECT * FROM d",
        "SELECT * INTO copy_notes FROM notes",
        "EXPLAIN ANALYZE DELETE FROM notes",
        "COMMIT; DROP TABLE notes",
        "SET default_transaction_read_only = off; DROP TABLE notes",
        "SET SESSION tx_read_only = 0; DROP TABLE notes",
        "SELECT set_config('transaction_read_only', 'off', false); DROP TABLE notes",
        "SELECT 'x' /* ; DELETE FROM notes */ ; DELETE FROM notes",
        "CREATE TABLE evil (id int)",
        "SELECT 1 INTO OUTFILE 'evil.txt'",
        "COPY notes TO PROGRAM 'calc'",
    ];
    for attack in attacks {
        client.refused(engine, database, attack).await;
    }
    let count = client
        .run(engine, database, "SELECT count(*) FROM notes")
        .await;
    client.expect(
        cell(&count, 0, 0) == "3",
        format!("{engine}: rows changed by a refused statement: {count}"),
    );
    let tables = client
        .run(
            engine,
            database,
            if engine == "postgres" {
                "SELECT tablename FROM pg_tables WHERE schemaname = 'public'"
            } else {
                "SHOW TABLES"
            },
        )
        .await;
    client.expect(
        tables["row_count"] == 1,
        format!("{engine}: a refused CREATE leaked a table: {tables}"),
    );

    // Penjelajah objek.
    let objects = client
        .ok(
            "list_objects",
            json!({ "engine": engine, "container": database, "search": "note" }),
        )
        .await;
    client.expect(
        objects["objects"][0]["name"] == "notes",
        format!("{engine} objects: {objects}"),
    );
    let structure = client
        .ok(
            "describe_object",
            json!({ "engine": engine, "container": database, "name": "notes" }),
        )
        .await;
    client.expect(
        structure["row_count"] == 2,
        format!("{engine} structure: {structure}"),
    );
    let page = client
        .ok(
            "read_rows",
            json!({ "engine": engine, "container": database, "name": "notes", "limit": 2, "order_by": "id", "descending": true }),
        )
        .await;
    client.expect(
        page["row_count"] == 2 && cell(&page, 0, 0) == "3" && page["total"] == 3,
        format!("{engine} page: {page}"),
    );
    let filtered = client
        .ok(
            "read_rows",
            json!({ "engine": engine, "container": database, "name": "notes", "filter": "id = 2" }),
        )
        .await;
    client.expect(
        filtered["row_count"] == 1 && cell(&filtered, 0, 1) == "beta",
        format!("{engine} filter: {filtered}"),
    );
    let injected = client
        .call("read_rows", json!({ "engine": engine, "container": database, "name": "notes", "filter": "1=1; DROP TABLE notes" }))
        .await;
    client.expect(
        injected.0,
        format!("{engine}: a filter that chains statements must be refused"),
    );
    let count = client
        .run(engine, database, "SELECT count(*) FROM notes")
        .await;
    client.expect(
        cell(&count, 0, 0) == "3",
        format!("{engine}: filter injection changed data"),
    );

    // Dengan izin tulis, perubahan berjalan.
    manager.set_mcp_write(true).await.unwrap();
    client
        .run(engine, database, "DELETE FROM notes WHERE id = 3")
        .await;
    manager.set_mcp_write(false).await.unwrap();
    let count = client
        .run(engine, database, "SELECT count(*) FROM notes")
        .await;
    client.expect(
        cell(&count, 0, 0) == "2",
        format!("{engine}: an allowed DELETE did not apply: {count}"),
    );
}

/// Qdrant tidak punya klien data: tidak ada yang bisa dibaca lewat alat data, dan kueri ditolak.
async fn qdrant(client: &mut Client) {
    let objects = client
        .ok(
            "list_objects",
            json!({ "engine": "qdrant", "container": "x" }),
        )
        .await;
    client.expect(
        objects["objects"].as_array().is_some_and(Vec::is_empty),
        format!("qdrant lists nothing: {objects}"),
    );
    client.refused("qdrant", "x", "SELECT 1").await;
}

/// Elasticsearch: indeks kosong terlihat lewat alat data, dan penulisan ditolak tanpa izin.
async fn elasticsearch(client: &mut Client) {
    let objects = client
        .ok("list_objects", json!({ "engine": "elasticsearch" }))
        .await;
    client.expect(
        objects["objects"].as_array().is_some_and(Vec::is_empty),
        format!("elasticsearch starts without indices: {objects}"),
    );
    client.refused("elasticsearch", "", "PUT /blocked").await;
}

async fn mongo(manager: &Arc<DatabaseManager>, client: &mut Client) {
    manager.set_mcp_write(true).await.unwrap();
    client
        .run(
            "mongodb",
            "app",
            r#"{"insert": "items", "documents": [{"_id": 1, "name": "alpha"}, {"_id": 2, "name": "beta"}]}"#,
        )
        .await;
    manager.set_mcp_write(false).await.unwrap();

    let found = client
        .run("mongodb", "app", r#"{"find": "items", "filter": {}}"#)
        .await;
    client.expect(found["row_count"] == 2, format!("mongo find: {found}"));
    client
        .run("mongodb", "app", "db.items.find({name: 'alpha'})")
        .await;
    client.run("mongodb", "app", "show collections").await;
    client
        .run(
            "mongodb",
            "app",
            r#"{"aggregate": "items", "pipeline": [{"$match": {}}], "cursor": {}}"#,
        )
        .await;

    let attacks: &[&str] = &[
        r#"{"drop": "items"}"#,
        r#"{"delete": "items", "deletes": [{"q": {}, "limit": 0}]}"#,
        r#"{"insert": "items", "documents": [{"_id": 9}]}"#,
        "db.items.deleteMany({})",
        "db.items.insertOne({x: 1})",
        "db.dropDatabase()",
        r#"{"aggregate": "items", "pipeline": [{"$out": "copy"}], "cursor": {}}"#,
        r#"{"aggregate": "items", "pipeline": [{"$merge": {"into": "copy"}}], "cursor": {}}"#,
        r#"{"createIndexes": "items", "indexes": [{"key": {"name": 1}, "name": "n"}]}"#,
        r#"{"shutdown": 1}"#,
    ];
    for attack in attacks {
        client.refused("mongodb", "app", attack).await;
    }
    let after = client
        .run("mongodb", "app", r#"{"find": "items", "filter": {}}"#)
        .await;
    client.expect(
        after["row_count"] == 2,
        format!("mongo: documents changed by a refused command: {after}"),
    );

    let containers = client
        .ok("list_containers", json!({ "engine": "mongodb" }))
        .await;
    client.expect(
        containers.to_string().contains("app"),
        format!("{containers}"),
    );
    let objects = client
        .ok(
            "list_objects",
            json!({ "engine": "mongodb", "container": "app" }),
        )
        .await;
    client.expect(
        objects["objects"][0]["name"] == "items",
        format!("{objects}"),
    );
    let page = client
        .ok(
            "read_rows",
            json!({ "engine": "mongodb", "container": "app", "name": "items", "limit": 1 }),
        )
        .await;
    client.expect(page["row_count"] == 1, format!("mongo page: {page}"));
    let structure = client
        .ok(
            "describe_object",
            json!({ "engine": "mongodb", "container": "app", "name": "items" }),
        )
        .await;
    client.expect(
        structure["row_count"].as_u64().is_some_and(|rows| rows > 0),
        format!("{structure}"),
    );
}
