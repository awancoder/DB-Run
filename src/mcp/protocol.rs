//! Protokol MCP di atas JSON-RPC 2.0: `initialize`, `ping`, `tools/list`, `tools/call`.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use crate::core::config::McpConfig;

use super::{shared::Shared, tools};

/// Versi protokol yang dipahami, dari yang terbaru. Klien yang meminta versi lain diberi yang terbaru.
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Local databases managed by DB Run (PostgreSQL, MariaDB, MySQL, MongoDB, Redis, Qdrant, Elasticsearch). \
Start with list_databases: it shows what is installed and running and which permissions the user granted. \
Explore with list_containers, list_objects, describe_object and read_rows, run statements with run_query, and check \
health with get_resource_usage and get_logs. Data changes (including DDL) and management actions \
(start/stop, install, create/drop database, backups, configuration, passwords) only work when the user allowed \
them in DB Run Settings; if a call is refused for that reason, tell the user which switch to turn on instead of \
retrying. Ask the user before destructive actions. Only running engines can be queried; start one with \
control_engine when management is allowed.";

pub fn error_reply(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn result_reply(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Tangani satu pesan JSON-RPC atau satu batch. `None` = tidak ada balasan (notifikasi).
pub async fn handle_message(
    shared: &Arc<Shared>,
    mcp: &McpConfig,
    message: Value,
) -> Option<Value> {
    match message {
        Value::Array(batch) => {
            if batch.is_empty() {
                return Some(error_reply(Value::Null, -32600, "Invalid Request"));
            }
            let mut replies = Vec::new();
            for item in &batch {
                if let Some(reply) = handle_one(shared, mcp, item).await {
                    replies.push(reply);
                }
            }
            (!replies.is_empty()).then_some(Value::Array(replies))
        }
        single => handle_one(shared, mcp, &single).await,
    }
}

async fn handle_one(shared: &Arc<Shared>, mcp: &McpConfig, message: &Value) -> Option<Value> {
    let Some(object) = message.as_object() else {
        return Some(error_reply(Value::Null, -32600, "Invalid Request"));
    };
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        // Balasan dari klien (mis. atas permintaan server): tidak ada yang perlu dilakukan.
        let is_reply = object.contains_key("result") || object.contains_key("error");
        return (!is_reply).then(|| error_reply(Value::Null, -32600, "Invalid Request"));
    };
    // Tanpa `id` ini notifikasi: tidak dijawab, apa pun isinya.
    let id = object.get("id").cloned()?;
    if !(id.is_string() || id.is_number()) {
        return Some(error_reply(Value::Null, -32600, "Invalid Request"));
    }
    let params = object.get("params").and_then(Value::as_object);
    Some(match method {
        "initialize" => result_reply(id, initialize(params)),
        "ping" => result_reply(id, json!({})),
        "tools/list" => result_reply(id, json!({ "tools": tools::definitions(mcp.allow_write) })),
        "tools/call" => call(shared, mcp, id, params).await,
        // Tidak menawarkan resource atau prompt, tetapi sebagian klien menanyakannya.
        "resources/list" => result_reply(id, json!({ "resources": [] })),
        "resources/templates/list" => result_reply(id, json!({ "resourceTemplates": [] })),
        "prompts/list" => result_reply(id, json!({ "prompts": [] })),
        _ => error_reply(id, -32601, "Method not found"),
    })
}

fn initialize(params: Option<&Map<String, Value>>) -> Value {
    let requested = params
        .and_then(|params| params.get("protocolVersion"))
        .and_then(Value::as_str);
    let version = requested
        .filter(|version| PROTOCOL_VERSIONS.contains(version))
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "dbrun", "title": "DB Run", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

async fn call(
    shared: &Arc<Shared>,
    mcp: &McpConfig,
    id: Value,
    params: Option<&Map<String, Value>>,
) -> Value {
    let Some(name) = params
        .and_then(|params| params.get("name"))
        .and_then(Value::as_str)
    else {
        return error_reply(id, -32602, "Missing tool name");
    };
    if !tools::exists(name) {
        return error_reply(id, -32602, &format!("Unknown tool: {name}"));
    }
    let empty = Map::new();
    let arguments = match params.and_then(|params| params.get("arguments")) {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(arguments)) => arguments,
        Some(_) => return error_reply(id, -32602, "Tool arguments must be an object"),
    };
    // Kegagalan alat dikembalikan sebagai hasil `isError` (bukan galat protokol) supaya model
    // membaca pesannya dan memperbaiki panggilannya.
    let (text, is_error) = match tools::run(shared, mcp, name, arguments).await {
        Ok(text) => (text, false),
        Err(message) => (message, true),
    };
    result_reply(
        id,
        json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }),
    )
}
