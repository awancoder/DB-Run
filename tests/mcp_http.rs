//! Uji server MCP lewat TCP sungguhan. Tidak membutuhkan database terpasang.

use std::sync::Arc;

use dbrun::{
    core::{
        config::{AppPaths, EngineId},
        manager::DatabaseManager,
    },
    engines,
    mcp::McpServer,
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

struct Reply {
    status: u16,
    headers: String,
    body: String,
}

async fn send(port: u16, method: &str, headers: &[(&str, &str)], body: &str) -> Reply {
    let mut request = format!("{method} /mcp HTTP/1.1\r\n");
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let raw = String::from_utf8(raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    Reply {
        status,
        headers: head.to_owned(),
        body: body.to_owned(),
    }
}

fn host(port: u16) -> String {
    format!("127.0.0.1:{port}")
}

async fn rpc(port: u16, token: &str, message: Value) -> Reply {
    let authorization = format!("Bearer {token}");
    send(
        port,
        "POST",
        &[
            ("Host", &host(port)),
            ("Authorization", &authorization),
            ("Content-Type", "application/json"),
        ],
        &message.to_string(),
    )
    .await
}

fn json_of(reply: &Reply) -> Value {
    serde_json::from_str(&reply.body).unwrap()
}

fn tool_text(reply: &Reply) -> (bool, Value) {
    let value = json_of(reply);
    let result = &value["result"];
    let text = result["content"][0]["text"].as_str().unwrap();
    (
        result["isError"].as_bool().unwrap(),
        serde_json::from_str(text).unwrap_or(Value::String(text.to_owned())),
    )
}

#[tokio::test]
async fn mcp_server_enforces_access_and_serves_tools() {
    let home = tempfile::tempdir().unwrap();
    let manager = Arc::new(
        DatabaseManager::load(AppPaths::in_dir(home.path()), engines::registered()).unwrap(),
    );
    manager.ensure_mcp_token().await.unwrap();
    let token = manager.configuration().await.mcp.token;
    assert!(token.starts_with("dbrun_") && token.len() > 40);
    let server = McpServer::start(
        Arc::clone(&manager),
        0,
        Arc::new(tokio::sync::Notify::new()),
    )
    .await
    .unwrap();
    let port = server.port();
    let initialize = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-03-26"}});

    // Tanpa token, token salah, Host asing, Origin asing: semuanya ditolak sebelum ke protokol.
    let anonymous = send(
        port,
        "POST",
        &[("Host", &host(port))],
        &initialize.to_string(),
    )
    .await;
    assert_eq!(anonymous.status, 401);
    assert!(anonymous.headers.contains("WWW-Authenticate: Bearer"));
    assert_eq!(rpc(port, "wrong", initialize.clone()).await.status, 401);
    let authorization = format!("Bearer {token}");
    let rebinding = send(
        port,
        "POST",
        &[("Host", "evil.example"), ("Authorization", &authorization)],
        &initialize.to_string(),
    )
    .await;
    assert_eq!(rebinding.status, 403);
    let origin = send(
        port,
        "POST",
        &[
            ("Host", &host(port)),
            ("Origin", "https://evil.example"),
            ("Authorization", &authorization),
        ],
        &initialize.to_string(),
    )
    .await;
    assert_eq!(origin.status, 403);
    let get = send(
        port,
        "GET",
        &[("Host", &host(port)), ("Authorization", &authorization)],
        "",
    )
    .await;
    assert_eq!(get.status, 405);

    // Protokol.
    let reply = rpc(port, &token, initialize).await;
    assert_eq!(reply.status, 200);
    let value = json_of(&reply);
    assert_eq!(value["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(value["result"]["serverInfo"]["name"], "dbrun");
    assert_eq!(value["id"], 1);
    let unknown_version =
        rpc(port, &token, json!({"jsonrpc": "2.0", "id": "a", "method": "initialize", "params": {"protocolVersion": "1999"}})).await;
    assert_eq!(
        json_of(&unknown_version)["result"]["protocolVersion"],
        "2025-06-18"
    );
    assert_eq!(
        rpc(
            port,
            &token,
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
        )
        .await
        .status,
        202
    );
    assert_eq!(
        json_of(
            &rpc(
                port,
                &token,
                json!({"jsonrpc": "2.0", "id": 2, "method": "ping"})
            )
            .await
        )["result"],
        json!({})
    );
    assert_eq!(
        json_of(
            &rpc(
                port,
                &token,
                json!({"jsonrpc": "2.0", "id": 3, "method": "nope"})
            )
            .await
        )["error"]["code"],
        -32601
    );
    let bad = send(
        port,
        "POST",
        &[("Host", &host(port)), ("Authorization", &authorization)],
        "{not json",
    )
    .await;
    assert_eq!(bad.status, 400);
    assert_eq!(json_of(&bad)["error"]["code"], -32700);
    let batch = rpc(
        port,
        &token,
        json!([{"jsonrpc": "2.0", "id": 1, "method": "ping"}, {"jsonrpc": "2.0", "method": "notifications/initialized"}]),
    )
    .await;
    assert_eq!(json_of(&batch).as_array().unwrap().len(), 1);

    // Alat.
    let list = json_of(
        &rpc(
            port,
            &token,
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}),
        )
        .await,
    );
    let tools = list["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 22);
    let query = tools
        .iter()
        .find(|tool| tool["name"] == "run_query")
        .unwrap();
    assert!(query["description"].as_str().unwrap().contains("READ-ONLY"));

    let call = |name: &str, arguments: Value| json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": name, "arguments": arguments}});
    let (is_error, databases) =
        tool_text(&rpc(port, &token, call("list_databases", json!({}))).await);
    assert!(!is_error);
    assert_eq!(
        databases["engines"].as_array().unwrap().len(),
        EngineId::ALL.len()
    );
    assert_eq!(databases["engines"][0]["installed"], false);
    assert_eq!(
        databases["permissions"],
        json!({ "data_changes": false, "management": false })
    );

    // Kegagalan alat adalah hasil `isError`, bukan galat protokol.
    let (is_error, message) = tool_text(
        &rpc(
            port,
            &token,
            call("run_query", json!({"engine": "qdrant", "query": "GET a"})),
        )
        .await,
    );
    assert!(is_error, "{message}");
    let (is_error, message) = tool_text(
        &rpc(
            port,
            &token,
            call("run_query", json!({"engine": "oracle", "query": "x"})),
        )
        .await,
    );
    assert!(is_error && message.as_str().unwrap().contains("postgres"));
    let (is_error, _) =
        tool_text(&rpc(port, &token, call("read_rows", json!({"engine": "qdrant"}))).await);
    assert!(is_error);
    let missing = json_of(&rpc(port, &token, call("drop_everything", json!({}))).await);
    assert_eq!(missing["error"]["code"], -32602);

    // Izin tulis berlaku seketika dan terlihat pada deskripsi alat.
    manager.set_mcp_write(true).await.unwrap();
    let list = json_of(
        &rpc(
            port,
            &token,
            json!({"jsonrpc": "2.0", "id": 6, "method": "tools/list"}),
        )
        .await,
    );
    let query = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "run_query")
        .unwrap()
        .clone();
    assert!(
        query["description"]
            .as_str()
            .unwrap()
            .contains("DATA CHANGES ARE ENABLED")
    );

    // Pengelolaan: ditolak tanpa izin, berjalan (atau gagal dengan alasan sebenarnya) setelah diizinkan.
    manager.set_mcp_write(false).await.unwrap();
    for (tool, arguments) in [
        (
            "control_engine",
            json!({"engine": "qdrant", "action": "start"}),
        ),
        (
            "manage_version",
            json!({"engine": "qdrant", "action": "install"}),
        ),
        (
            "manage_database",
            json!({"engine": "postgres", "action": "drop", "name": "x", "confirm": "x"}),
        ),
        ("get_config", json!({"engine": "qdrant"})),
        (
            "update_config",
            json!({"engine": "qdrant", "settings": {"port": "1"}}),
        ),
        (
            "manage_backup",
            json!({"engine": "qdrant", "action": "create"}),
        ),
        (
            "set_admin_password",
            json!({"engine": "qdrant", "password": "abcdef"}),
        ),
        (
            "reset_data",
            json!({"engine": "qdrant", "confirm": "qdrant"}),
        ),
    ] {
        let (is_error, message) = tool_text(&rpc(port, &token, call(tool, arguments)).await);
        assert!(
            is_error && message.as_str().unwrap().contains("Allow management"),
            "{tool}: {message}"
        );
    }
    // Yang bersifat melihat tetap boleh, dan koneksi tidak membocorkan kata sandi.
    let (is_error, usage) =
        tool_text(&rpc(port, &token, call("get_resource_usage", json!({}))).await);
    assert!(
        !is_error
            && usage["engines"].as_array().unwrap().len() == EngineId::ALL.len()
            && usage["machine"]["total_memory_bytes"].as_u64().unwrap() > 0
    );
    let (is_error, versions) = tool_text(
        &rpc(
            port,
            &token,
            // Qdrant has a package on every platform; Redis only on Windows.
            call("list_versions", json!({"engine": "qdrant"})),
        )
        .await,
    );
    assert!(!is_error && !versions["versions"].as_array().unwrap().is_empty());
    manager.set_mcp_manage(true).await.unwrap();
    let permissions = tool_text(&rpc(port, &token, call("list_databases", json!({}))).await).1;
    assert_eq!(
        permissions["permissions"],
        json!({ "data_changes": false, "management": true })
    );
    let reasons = [
        (
            "control_engine",
            json!({"engine": "qdrant", "action": "start"}),
            "not installed",
        ),
        (
            "control_engine",
            json!({"engine": "qdrant", "action": "explode"}),
            "start, stop or restart",
        ),
        (
            "manage_version",
            json!({"engine": "qdrant", "action": "install", "version": "0.0.1"}),
            "not in the catalog",
        ),
        (
            "manage_version",
            json!({"engine": "qdrant", "action": "uninstall", "version": "1.20.3"}),
            "confirm",
        ),
        (
            "manage_database",
            json!({"engine": "postgres", "action": "drop", "name": "x"}),
            "confirm",
        ),
        (
            "reset_data",
            json!({"engine": "qdrant", "confirm": "nope"}),
            "confirm",
        ),
        ("update_config", json!({"engine": "qdrant"}), "exactly one"),
        (
            "update_config",
            json!({"engine": "qdrant", "reset": true}),
            "confirm",
        ),
        ("configure_engine", json!({"engine": "qdrant"}), "port"),
        (
            "manage_backup",
            json!({"engine": "qdrant", "action": "restore", "file": "x.zip"}),
            "confirm",
        ),
    ];
    for (tool, arguments, expected) in reasons {
        let (is_error, message) =
            tool_text(&rpc(port, &token, call(tool, arguments.clone())).await);
        let message = message.as_str().unwrap_or_default().to_owned();
        assert!(
            is_error && message.to_lowercase().contains(expected),
            "{tool} {arguments}: {message}"
        );
    }

    // Token baru mencabut yang lama.
    manager.regenerate_mcp_token().await.unwrap();
    assert_eq!(
        rpc(
            port,
            &token,
            json!({"jsonrpc": "2.0", "id": 7, "method": "ping"})
        )
        .await
        .status,
        401
    );
    let fresh = manager.configuration().await.mcp.token;
    assert_ne!(fresh, token);
    assert_eq!(
        rpc(
            port,
            &fresh,
            json!({"jsonrpc": "2.0", "id": 8, "method": "ping"})
        )
        .await
        .status,
        200
    );

    // Berhenti melepas port.
    drop(server);
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
}

#[tokio::test]
async fn mcp_settings_persist_and_reject_engine_ports() {
    let home = tempfile::tempdir().unwrap();
    let paths = AppPaths::in_dir(home.path());
    let manager = DatabaseManager::load(paths.clone(), engines::registered()).unwrap();
    assert!(!manager.configuration().await.mcp.enabled);
    manager.set_mcp_enabled(true).await.unwrap();
    manager
        .set_mcp_port(std::num::NonZeroU16::new(7411).unwrap())
        .await
        .unwrap();
    let token = manager.configuration().await.mcp.token;
    assert!(!token.is_empty(), "enabling creates a token");

    let reloaded = DatabaseManager::load(paths, engines::registered()).unwrap();
    let config = reloaded.configuration().await.mcp;
    assert!(config.enabled && !config.allow_write);
    assert_eq!((config.port, config.token.as_str()), (7411, token.as_str()));
    assert_eq!(config.url(), "http://127.0.0.1:7411/mcp");
}

/// Mengunduh Qdrant (~30 MiB) ke folder sementara: dilewati secara bawaan.
/// `cargo test --test mcp_http -- --ignored`
#[tokio::test]
#[ignore = "downloads Qdrant"]
async fn mcp_installs_and_uninstalls_a_version_in_the_background() {
    let home = tempfile::tempdir().unwrap();
    let manager = Arc::new(
        DatabaseManager::load(AppPaths::in_dir(home.path()), engines::registered()).unwrap(),
    );
    manager.ensure_mcp_token().await.unwrap();
    manager.set_mcp_manage(true).await.unwrap();
    let token = manager.configuration().await.mcp.token;
    let changed = Arc::new(tokio::sync::Notify::new());
    let server = McpServer::start(Arc::clone(&manager), 0, Arc::clone(&changed))
        .await
        .unwrap();
    let port = server.port();
    let call = |name: &str, arguments: Value| json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": name, "arguments": arguments}});

    let started = std::time::Instant::now();
    let (is_error, reply) = tool_text(
        &rpc(
            port,
            &token,
            call(
                "manage_version",
                json!({"engine": "qdrant", "action": "install"}),
            ),
        )
        .await,
    );
    assert!(!is_error, "{reply}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "install must return at once"
    );
    let (is_error, _) = tool_text(
        &rpc(
            port,
            &token,
            call(
                "manage_version",
                json!({"engine": "qdrant", "action": "install"}),
            ),
        )
        .await,
    );
    assert!(
        is_error,
        "a second install of the same engine must be refused while one runs"
    );

    let mut state = Value::Null;
    for _ in 0..180 {
        let (_, overview) = tool_text(&rpc(port, &token, call("list_databases", json!({}))).await);
        let redis = overview["engines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["engine"] == "qdrant")
            .unwrap()
            .clone();
        state = redis["installation"].clone();
        if state["state"] != "installing" {
            assert_eq!(redis["installed"], true, "{redis}");
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    assert_eq!(state["state"], "done", "{state}");
    tokio::time::timeout(std::time::Duration::from_secs(1), changed.notified())
        .await
        .expect("the UI must be notified");

    let version = state["version"].as_str().unwrap().to_owned();
    let (is_error, _) = tool_text(
        &rpc(
            port,
            &token,
            call(
                "manage_version",
                json!({"engine": "qdrant", "action": "uninstall", "version": version}),
            ),
        )
        .await,
    );
    assert!(is_error, "uninstall needs confirm");
    let (is_error, reply) = tool_text(
        &rpc(port, &token, call("manage_version", json!({"engine": "qdrant", "action": "uninstall", "version": version, "confirm": version}))).await,
    );
    assert!(!is_error, "{reply}");
    let (_, overview) = tool_text(&rpc(port, &token, call("list_databases", json!({}))).await);
    assert!(
        overview["engines"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["engine"] == "qdrant" && e["installed"] == false)
    );
}
