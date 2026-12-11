use std::{num::NonZeroU16, time::Duration};

use async_trait::async_trait;
use serde_json::{Value, json};
use tokio::{fs, process::Child};

use crate::core::{
    browse::{
        BrowseFeatures, BrowseKind, BrowseObject, Container, Grid, MAX_GRID_ROWS, RowRequest,
    },
    config::{EngineId, InstanceConfig},
    config_edit::{Field, Kind, Syntax},
    downloader::ArchiveFormat,
    engine::{
        Channel, ConnectionInfo, DbEngine, EngineResult, InstallProgress, Release, engine_command,
        major_minor,
    },
};

use crate::i18n::t;

use super::{portable, process};

/// Dari yang terbaru. Qdrant hanya mendukung upgrade satu seri minor sekali jalan.
pub(super) const RELEASES: &[Release] = &[
    Release::new(
        "1.20.3",
        Channel::Stable,
        31,
        "209ccb4f18e78d3b04f8b180658a6b9977261f4745a0f2bafc1425fe400c99b5",
    ),
    Release::new(
        "1.19.2",
        Channel::Stable,
        29,
        "7d86596f16c6e85d45a50312f5e16ccb51e059b62e3d7308110cb65b4c799a4d",
    ),
    Release::new(
        "1.18.3",
        Channel::Stable,
        27,
        "984619bbd4032ace578656174c465c5d6b71d1267ecad5b7b4c21cc6549ca833",
    ),
    Release::new(
        "1.17.1",
        Channel::Stable,
        27,
        "fe28df5993a9f9830b1e7290e2e341becf3c91366941b73b4322a05e4f91585c",
    ),
    Release::new(
        "1.16.3",
        Channel::Stable,
        26,
        "a1159282922776a05bdeaad9e90c85d8d1ca0bc90d9e5e4add56133e15748753",
    ),
    Release::new(
        "1.15.5",
        Channel::Stable,
        28,
        "feaeb25c1d2a17fb787f9053de0fa9732bab74ff7e580135fd49e796a889ab91",
    ),
];
const SETTINGS_FILE: &str = "dbrun-qdrant.yaml";
const SETTINGS: &str = "\
# Qdrant configuration managed by DB Run.
# The HTTP port is set by DB Run through the environment and overrides this file.
# Restart Qdrant to apply changes.
storage:
  storage_path: ./storage
  snapshots_path: ./snapshots
service:
  host: 127.0.0.1
  grpc_port: null
  enable_cors: false
cluster:
  enabled: false
telemetry_disabled: true
";

pub struct Qdrant;

const FIELDS: &[Field] = &[
    Field {
        key: "log_level",
        label: "Log level",
        tip: "How much Qdrant writes to its log.",
        kind: Kind::Choice(&["TRACE", "DEBUG", "INFO", "WARN", "ERROR"]),
        default: "INFO",
    },
    Field {
        key: "service.max_request_size_mb",
        label: "Max request size (MB)",
        tip: "Largest HTTP request body Qdrant accepts.",
        kind: Kind::Number {
            min: 1.0,
            max: 4096.0,
            integer: true,
        },
        default: "32",
    },
    Field {
        key: "service.max_workers",
        label: "Worker threads",
        tip: "Number of HTTP worker threads. Empty uses the number of CPU cores.",
        kind: Kind::Number {
            min: 1.0,
            max: 256.0,
            integer: true,
        },
        default: "",
    },
    Field {
        key: "service.enable_cors",
        label: "Allow CORS",
        tip: "Let web pages from other origins call Qdrant directly.",
        kind: Kind::Toggle {
            on: "true",
            off: "false",
        },
        default: "true",
    },
    Field {
        key: "storage.performance.max_search_threads",
        label: "Search threads",
        tip: "Threads used for a single search. 0 chooses automatically.",
        kind: Kind::Number {
            min: 0.0,
            max: 256.0,
            integer: true,
        },
        default: "0",
    },
    Field {
        key: "telemetry_disabled",
        label: "Disable telemetry",
        tip: "Stop Qdrant from sending anonymous usage statistics.",
        kind: Kind::Toggle {
            on: "true",
            off: "false",
        },
        default: "false",
    },
];

#[async_trait]
impl DbEngine for Qdrant {
    fn id(&self) -> EngineId {
        EngineId::Qdrant
    }

    fn default_port(&self) -> NonZeroU16 {
        NonZeroU16::new(6333).expect("Qdrant's HTTP port is nonzero")
    }

    fn releases(&self) -> &'static [Release] {
        RELEASES
    }

    /// Penyimpanan Qdrant tidak dapat di-downgrade dan upgrade hanya per seri minor.
    fn data_key(&self, version: &str) -> String {
        major_minor(version)
    }

    async fn install(
        &self,
        config: &InstanceConfig,
        release: &Release,
        progress: &(dyn Fn(InstallProgress) + Send + Sync),
    ) -> EngineResult<()> {
        let (asset, format, executable) = release_asset()?;
        let url = format!(
            "https://github.com/qdrant/qdrant/releases/download/v{}/{asset}",
            release.version
        );
        // Hanya paket Windows x64 yang checksum-nya disematkan di katalog.
        let sha256 = cfg!(all(windows, target_arch = "x86_64")).then_some(release.sha256);
        portable::install(
            &config.binary_dir,
            &url,
            format,
            sha256,
            &[executable],
            progress,
        )
        .await
    }

    async fn init(&self, config: &InstanceConfig) -> EngineResult<()> {
        fs::create_dir_all(&config.data_dir).await?;
        Ok(())
    }

    fn config_file(&self, config: &InstanceConfig) -> Option<std::path::PathBuf> {
        Some(config.data_dir.join(SETTINGS_FILE))
    }

    async fn default_config(&self, _config: &InstanceConfig) -> EngineResult<String> {
        Ok(SETTINGS.to_owned())
    }

    fn config_hint(&self) -> Option<&'static str> {
        Some("The HTTP port is set by DB Run and overrides this file.")
    }

    async fn start(&self, config: &InstanceConfig) -> EngineResult<Child> {
        let (_, _, executable) = release_asset()?;
        let executable = fs::canonicalize(config.binary_dir.join(executable)).await?;
        self.init(config).await?;
        let data_dir = fs::canonicalize(&config.data_dir).await?;
        // Hanya dibuat bila belum ada, supaya perubahan pengguna tidak tertimpa tiap start.
        portable::write_if_missing(&data_dir.join(SETTINGS_FILE), SETTINGS).await?;

        let mut command = engine_command(executable);
        // Qdrant gives environment variables priority over its settings file.
        for (name, _) in std::env::vars_os() {
            let key = name.to_string_lossy().to_ascii_uppercase();
            if key.starts_with("QDRANT__") || key == "QDRANT_INIT_FILE_PATH" {
                command.env_remove(name);
            }
        }

        command
            .current_dir(data_dir)
            .args(["--config-path", SETTINGS_FILE])
            .env("QDRANT__SERVICE__HTTP_PORT", config.port.to_string());

        // The foreground DB Run session handles Ctrl+C and sends SIGTERM itself.
        #[cfg(unix)]
        command.process_group(0);

        Ok(process::spawn_server(&mut command)?)
    }

    async fn stop(&self, _config: &InstanceConfig, pid: u32) -> EngineResult<()> {
        process::terminate(pid).await
    }

    fn config_syntax(&self) -> Option<Syntax> {
        Some(Syntax::Yaml)
    }

    fn config_fields(&self) -> &'static [Field] {
        FIELDS
    }

    fn web_url(&self, config: &InstanceConfig) -> Option<String> {
        Some(format!("http://127.0.0.1:{}/dashboard", config.port))
    }

    fn client_command(&self, config: &InstanceConfig) -> Option<String> {
        Some(format!("curl http://127.0.0.1:{}/collections", config.port))
    }

    fn connection_info(&self, config: &InstanceConfig) -> EngineResult<ConnectionInfo> {
        Ok(portable::connection(config, "http", None, ""))
    }

    fn browse_features(&self) -> Option<BrowseFeatures> {
        Some(BrowseFeatures {
            kind: BrowseKind::Qdrant,
            console: false,
            containers: false,
            where_filter: false,
            sorting: false,
        })
    }

    async fn browse_containers(&self, _config: &InstanceConfig) -> EngineResult<Vec<Container>> {
        Ok(vec![Container {
            name: String::new(),
            detail: None,
        }])
    }

    async fn browse_objects(
        &self,
        config: &InstanceConfig,
        _container: &str,
        _search: &str,
    ) -> EngineResult<Vec<BrowseObject>> {
        collections(&Api::new(config)?).await
    }

    async fn browse_rows(
        &self,
        config: &InstanceConfig,
        _container: &str,
        object: &BrowseObject,
        request: &RowRequest,
    ) -> EngineResult<Grid> {
        points(&Api::new(config)?, &object.name, request).await
    }

    async fn browse_structure(
        &self,
        config: &InstanceConfig,
        _container: &str,
        object: &BrowseObject,
    ) -> EngineResult<Grid> {
        let info = Api::new(config)?
            .get(&collection_path(&object.name))
            .await?;
        Ok(Grid {
            columns: vec![t("Property").to_owned(), t("Value").to_owned()],
            rows: structure_rows(&info)
                .into_iter()
                .map(|(name, value)| vec![Some(name), Some(value)])
                .collect(),
            ..Grid::default()
        })
    }
}

pub(super) fn supported() -> bool {
    release_asset().is_ok()
}

fn release_asset() -> EngineResult<(&'static str, ArchiveFormat, &'static str)> {
    use std::env::consts::{ARCH, OS};

    let asset = match (OS, ARCH) {
        ("windows", "x86_64") => {
            return Ok((
                "qdrant-x86_64-pc-windows-msvc.zip",
                ArchiveFormat::Zip,
                "qdrant.exe",
            ));
        }
        ("linux", "x86_64") => "qdrant-x86_64-unknown-linux-musl.tar.gz",
        ("linux", "aarch64") => "qdrant-aarch64-unknown-linux-musl.tar.gz",
        ("macos", "x86_64") => "qdrant-x86_64-apple-darwin.tar.gz",
        ("macos", "aarch64") => "qdrant-aarch64-apple-darwin.tar.gz",
        _ => {
            return Err(crate::tf!(
                "The Qdrant package is not available for {os} {arch}",
                os = OS,
                arch = ARCH
            )
            .into());
        }
    };

    Ok((asset, ArchiveFormat::TarGz, "qdrant"))
}

// ---- Klien data bawaan (REST) ---------------------------------------------------------------

const HTTP_TIMEOUT: Duration = Duration::from_secs(10);
/// Paling banyak koleksi yang dicantumkan.
const MAX_COLLECTIONS: usize = 200;
/// Titik yang dibaca per panggilan scroll saat melewati `offset`.
const WALK_PAGE: u64 = 1000;
/// Paling banyak titik yang boleh dilewati untuk mencapai sebuah halaman.
const MAX_WALK_POINTS: u64 = 200_000;
/// Batas teks payload dalam satu sel.
const MAX_CELL_BYTES: usize = 64 * 1024;

struct Api {
    client: reqwest::Client,
    base: String,
    key: Option<String>,
}

/// Nilai `api_key` di bawah `service:` pada berkas konfigurasi YAML, bila diisi.
fn api_key_from_yaml(yaml: &str) -> Option<String> {
    let value = yaml
        .lines()
        .map(str::trim_start)
        .filter(|line| !line.starts_with('#'))
        .find_map(|line| line.strip_prefix("api_key:"))?;
    let value = value.trim();
    let value = match value.chars().next() {
        Some(quote @ ('"' | '\'')) => value[1..].split(quote).next().unwrap_or_default(),
        _ => value.split(" #").next().unwrap_or_default().trim(),
    };
    (!value.is_empty() && value != "null" && value != "~").then(|| value.to_owned())
}

/// Percent-encode satu segmen path URL.
fn path_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn collection_path(name: &str) -> String {
    format!("/collections/{}", path_segment(name))
}

impl Api {
    fn new(config: &InstanceConfig) -> EngineResult<Self> {
        let key = std::fs::read_to_string(config.data_dir.join(SETTINGS_FILE))
            .ok()
            .and_then(|yaml| api_key_from_yaml(&yaml));
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(HTTP_TIMEOUT)
            .build()?;
        Ok(Self {
            client,
            base: format!("http://127.0.0.1:{}", config.port),
            key,
        })
    }

    async fn get(&self, path: &str) -> EngineResult<Value> {
        self.send(self.client.get(format!("{}{path}", self.base)))
            .await
    }

    async fn post(&self, path: &str, body: &Value) -> EngineResult<Value> {
        let request = self
            .client
            .post(format!("{}{path}", self.base))
            .header("content-type", "application/json")
            .body(body.to_string());
        self.send(request).await
    }

    async fn send(&self, mut request: reqwest::RequestBuilder) -> EngineResult<Value> {
        if let Some(key) = &self.key {
            request = request.header("api-key", key);
        }
        let response = request.send().await?;
        let status = response.status();
        let body = response.text().await?;
        let parsed: Option<Value> = serde_json::from_str(&body).ok();
        if !status.is_success() {
            let message = parsed
                .as_ref()
                .and_then(|json| json["status"]["error"].as_str())
                .map_or_else(|| body.trim().chars().take(300).collect(), str::to_owned);
            return Err(crate::tf!(
                "Qdrant answered {status}: {message}",
                status = status.as_u16(),
                message = message
            )
            .into());
        }
        parsed.ok_or_else(|| t("Invalid reply from Qdrant").into())
    }
}

async fn collections(api: &Api) -> EngineResult<Vec<BrowseObject>> {
    let list = api.get("/collections").await?;
    let mut names: Vec<String> = list["result"]["collections"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["name"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names.truncate(MAX_COLLECTIONS);
    let mut objects = Vec::with_capacity(names.len());
    for name in names {
        let rows = api
            .get(&collection_path(&name))
            .await
            .ok()
            .and_then(|info| info["result"]["points_count"].as_u64());
        objects.push(BrowseObject {
            schema: None,
            name,
            kind: "collection".to_owned(),
            rows,
        });
    }
    Ok(objects)
}

/// Berapa titik dilewati pada panggilan scroll berikutnya.
fn skip_step(skipped: u64, offset: u64) -> u64 {
    offset.saturating_sub(skipped).min(WALK_PAGE)
}

fn id_text(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn clip(mut text: String) -> (String, bool) {
    if text.len() <= MAX_CELL_BYTES {
        return (text, false);
    }
    let mut cut = MAX_CELL_BYTES;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    (text, true)
}

fn scroll_body(limit: u64, cursor: &Value, payload: bool) -> Value {
    let mut body = json!({ "limit": limit, "with_payload": payload, "with_vector": false });
    if !cursor.is_null() {
        body["offset"] = cursor.clone();
    }
    body
}

async fn points(api: &Api, name: &str, request: &RowRequest) -> EngineResult<Grid> {
    let path = collection_path(name);
    let limit = request.limit.clamp(1, MAX_GRID_ROWS as u64);
    let offset = request.offset;
    if offset > MAX_WALK_POINTS {
        return Err(crate::tf!(
            "Qdrant pages by point id, so reaching offset {offset} is too slow; use an offset up to {max}",
            offset = offset,
            max = MAX_WALK_POINTS
        )
        .into());
    }
    let total = api.get(&path).await?["result"]["points_count"].as_u64();
    let columns = vec![t("ID").to_owned(), t("Payload").to_owned()];
    let empty = |total| Grid {
        columns: columns.clone(),
        total,
        ..Grid::default()
    };

    // Offset Qdrant adalah id titik, bukan angka: lewati `offset` titik dengan menelusuri halaman.
    let mut cursor = Value::Null;
    let mut skipped = 0u64;
    while skipped < offset {
        let step = skip_step(skipped, offset);
        let reply = api
            .post(
                &format!("{path}/points/scroll"),
                &scroll_body(step, &cursor, false),
            )
            .await?;
        let received = reply["result"]["points"]
            .as_array()
            .map_or(0, |points| points.len() as u64);
        skipped += received;
        cursor = reply["result"]["next_page_offset"].clone();
        if cursor.is_null() || received == 0 {
            return Ok(empty(total));
        }
    }

    let reply = api
        .post(
            &format!("{path}/points/scroll"),
            &scroll_body(limit, &cursor, true),
        )
        .await?;
    let mut truncated = false;
    let rows = reply["result"]["points"]
        .as_array()
        .map(|points| {
            points
                .iter()
                .map(|point| {
                    let payload = if point["payload"].is_null() {
                        "{}".to_owned()
                    } else {
                        point["payload"].to_string()
                    };
                    let (payload, clipped) = clip(payload);
                    truncated |= clipped;
                    vec![Some(id_text(&point["id"])), Some(payload)]
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Grid {
        columns,
        rows,
        truncated,
        total,
        message: None,
    })
}

/// Teks satu nilai JSON: string apa adanya, lainnya JSON ringkas.
fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// `m=16, ef_construct=100`: pasangan skalar sebuah objek.
fn scalar_pairs(object: &Value) -> String {
    object
        .as_object()
        .map(|map| {
            map.iter()
                .filter(|(_, value)| !value.is_null() && !value.is_object() && !value.is_array())
                .map(|(key, value)| format!("{key}={}", value_text(value)))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

fn vector_text(config: &Value) -> String {
    let size = config["size"]
        .as_u64()
        .map_or_else(|| "?".to_owned(), |size| size.to_string());
    let distance = config["distance"].as_str().unwrap_or("?");
    let mut text = crate::tf!("size {size}, {distance}", size = size, distance = distance);
    if config["on_disk"].as_bool() == Some(true) {
        text.push_str(", on_disk");
    }
    text
}

/// Baris [properti, nilai] dari jawaban `GET /collections/{name}`.
fn structure_rows(info: &Value) -> Vec<(String, String)> {
    let result = &info["result"];
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut add = |name: &str, value: Option<String>| {
        if let Some(value) = value {
            rows.push((name.to_owned(), value));
        }
    };
    add(t("Status"), result["status"].as_str().map(str::to_owned));
    let optimizer = &result["optimizer_status"];
    add(
        t("Optimizer status"),
        match optimizer {
            Value::Null => None,
            Value::String(text) => Some(text.clone()),
            other => Some(
                other["error"]
                    .as_str()
                    .map_or_else(|| other.to_string(), str::to_owned),
            ),
        },
    );
    for (label, field) in [
        (t("Points"), "points_count"),
        (t("Indexed vectors"), "indexed_vectors_count"),
        (t("Segments"), "segments_count"),
    ] {
        add(label, result[field].as_u64().map(|count| count.to_string()));
    }
    let params = &result["config"]["params"];
    for (label, field) in [
        (t("Shards"), "shard_number"),
        (t("Replication factor"), "replication_factor"),
        (t("Payload on disk"), "on_disk_payload"),
    ] {
        if !params[field].is_null() {
            add(label, Some(value_text(&params[field])));
        }
    }

    let vectors = &params["vectors"];
    if vectors["size"].is_number() {
        add(t("Vector"), Some(vector_text(vectors)));
    } else if let Some(named) = vectors.as_object() {
        for (name, config) in named {
            add(
                &crate::tf!("Vector {name}", name = name),
                Some(vector_text(config)),
            );
        }
    }
    if let Some(sparse) = params["sparse_vectors"].as_object() {
        for (name, config) in sparse {
            let detail = scalar_pairs(&config["index"]);
            let detail = if detail.is_empty() {
                t("sparse").to_owned()
            } else {
                detail
            };
            add(
                &crate::tf!("Sparse vector {name}", name = name),
                Some(detail),
            );
        }
    }

    let hnsw = scalar_pairs(&result["config"]["hnsw_config"]);
    add(t("HNSW"), (!hnsw.is_empty()).then_some(hnsw));

    if let Some(schema) = result["payload_schema"].as_object() {
        for (field, entry) in schema {
            let kind = entry["data_type"].as_str().unwrap_or("?");
            let text = match entry["points"].as_u64() {
                Some(count) => crate::tf!("{kind} ({count} points)", kind = kind, count = count),
                None => kind.to_owned(),
            };
            add(
                &crate::tf!("Payload index {field}", field = field),
                Some(text),
            );
        }
    }
    rows
}

#[cfg(test)]
mod browse_tests {
    use super::*;

    #[test]
    fn api_key_is_read_from_the_service_section() {
        assert_eq!(
            api_key_from_yaml("service:\n  api_key: secret123\n"),
            Some("secret123".into())
        );
        assert_eq!(
            api_key_from_yaml("service:\n  api_key: \"a b\"  # c\n"),
            Some("a b".into())
        );
        assert_eq!(
            api_key_from_yaml("service:\n  api_key: 'k'\n"),
            Some("k".into())
        );
        assert_eq!(
            api_key_from_yaml("service:\n  # api_key: x\n  host: 127.0.0.1\n"),
            None
        );
        assert_eq!(api_key_from_yaml("service:\n  api_key: null\n"), None);
        assert_eq!(api_key_from_yaml("service:\n  api_key:\n"), None);
        assert_eq!(
            api_key_from_yaml("service:\n  read_only_api_key: x\n"),
            None
        );
        assert_eq!(api_key_from_yaml(SETTINGS), None);
    }

    #[test]
    fn collection_names_are_percent_encoded() {
        assert_eq!(collection_path("docs-v1_a.b"), "/collections/docs-v1_a.b");
        assert_eq!(
            collection_path("my docs/é"),
            "/collections/my%20docs%2F%C3%A9"
        );
    }

    #[test]
    fn scroll_skipping_is_paged_in_steps_of_a_thousand() {
        assert_eq!(skip_step(0, 0), 0);
        assert_eq!(skip_step(0, 2400), 1000);
        assert_eq!(skip_step(1000, 2400), 1000);
        assert_eq!(skip_step(2000, 2400), 400);
        assert_eq!(skip_step(2400, 2400), 0);
        let mut skipped = 0;
        let mut calls = 0;
        while skipped < MAX_WALK_POINTS {
            skipped += skip_step(skipped, MAX_WALK_POINTS);
            calls += 1;
        }
        assert_eq!(calls, 200);
    }

    #[test]
    fn scroll_body_omits_a_null_cursor() {
        let body = scroll_body(10, &Value::Null, true);
        assert!(body.get("offset").is_none());
        assert_eq!(body["with_payload"], true);
        assert_eq!(body["with_vector"], false);
        assert_eq!(scroll_body(10, &json!(42), false)["offset"], 42);
        assert_eq!(scroll_body(10, &json!("uuid"), false)["offset"], "uuid");
    }

    #[test]
    fn ids_render_as_numbers_or_uuids() {
        assert_eq!(id_text(&json!(7)), "7");
        assert_eq!(id_text(&json!("abc-def")), "abc-def");
    }

    #[test]
    fn long_payloads_are_clipped() {
        let (text, clipped) = clip("é".repeat(MAX_CELL_BYTES));
        assert!(clipped && text.len() <= MAX_CELL_BYTES);
        assert_eq!(clip("{}".into()), ("{}".to_owned(), false));
    }

    #[test]
    fn structure_covers_vectors_hnsw_and_payload_schema() {
        let info = json!({"result": {
            "status": "green",
            "optimizer_status": "ok",
            "points_count": 2500,
            "indexed_vectors_count": 0,
            "segments_count": 8,
            "config": {
                "params": {"vectors": {"size": 4, "distance": "Cosine"}, "shard_number": 1},
                "hnsw_config": {"m": 16, "ef_construct": 100, "payload_m": null}
            },
            "payload_schema": {"city": {"data_type": "keyword", "points": 2500}}
        }});
        let rows: std::collections::HashMap<_, _> = structure_rows(&info).into_iter().collect();
        assert_eq!(rows["Status"], "green");
        assert_eq!(rows["Points"], "2500");
        assert_eq!(rows["Segments"], "8");
        assert_eq!(rows["Vector"], "size 4, Cosine");
        assert!(
            rows["HNSW"].contains("m=16")
                && rows["HNSW"].contains("ef_construct=100")
                && !rows["HNSW"].contains("payload_m")
        );
        assert_eq!(rows["Payload index city"], "keyword (2500 points)");
        assert_eq!(rows["Shards"], "1");

        let named = json!({"result": {"config": {"params": {"vectors": {
            "text": {"size": 8, "distance": "Dot", "on_disk": true},
            "image": {"size": 16, "distance": "Euclid"}
        }}}}});
        let rows: std::collections::HashMap<_, _> = structure_rows(&named).into_iter().collect();
        assert_eq!(rows["Vector text"], "size 8, Dot, on_disk");
        assert_eq!(rows["Vector image"], "size 16, Euclid");
    }
}
