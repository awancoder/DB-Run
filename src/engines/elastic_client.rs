//! Klien data bawaan Elasticsearch lewat REST: daftar indeks, dokumen, mapping, dan konsol.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Map, Value, json};

use crate::core::{
    browse::{
        BrowseObject, ElasticRequest, Grid, MAX_GRID_ROWS, RowRequest, elastic_is_read_only,
        parse_elastic_request,
    },
    config::InstanceConfig,
    engine::EngineResult,
};
use crate::i18n::t;

const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
/// Batas `from + size` Elasticsearch (`index.max_result_window`) yang berlaku bawaan.
const MAX_WINDOW: u64 = 10_000;
/// Batas teks satu sel.
const MAX_CELL_BYTES: usize = 64 * 1024;
/// Paling banyak kolom dari kunci dokumen.
const MAX_COLUMNS: usize = 60;
/// Batas teks jawaban konsol yang ditampilkan.
const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

pub struct Api {
    client: reqwest::Client,
    base: String,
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

/// Jawaban mentah: kode status dan isi.
struct Reply {
    status: u16,
    body: String,
}

impl Reply {
    fn json(&self) -> Option<Value> {
        serde_json::from_str(&self.body).ok()
    }

    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

impl Api {
    pub fn new(config: &InstanceConfig) -> EngineResult<Self> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(HTTP_TIMEOUT)
            .build()?;
        Ok(Self {
            client,
            base: format!("http://127.0.0.1:{}", config.port),
        })
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<String>,
        ndjson: bool,
    ) -> EngineResult<Reply> {
        let mut request = self.client.request(method, format!("{}{path}", self.base));
        if let Some(body) = body {
            request = request
                .header(
                    "content-type",
                    if ndjson {
                        "application/x-ndjson"
                    } else {
                        "application/json"
                    },
                )
                .body(body);
        }
        let response = request.send().await?;
        let status = response.status().as_u16();
        let body = response.text().await?;
        Ok(Reply { status, body })
    }

    /// Jawaban JSON dari permintaan yang harus berhasil.
    async fn json(&self, method: Method, path: &str, body: Option<Value>) -> EngineResult<Value> {
        let reply = self
            .call(method, path, body.map(|value| value.to_string()), false)
            .await?;
        if !reply.ok() {
            return Err(failure(&reply).into());
        }
        reply
            .json()
            .ok_or_else(|| t("Invalid reply from Elasticsearch").into())
    }
}

/// Pesan galat dari jawaban gagal: alasan yang diberikan Elasticsearch bila ada.
fn failure(reply: &Reply) -> String {
    let message = reply
        .json()
        .and_then(|json| {
            let error = &json["error"];
            error["reason"]
                .as_str()
                .or_else(|| error.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| reply.body.trim().chars().take(300).collect());
    crate::tf!(
        "Elasticsearch answered {status}: {message}",
        status = reply.status,
        message = message
    )
}

pub async fn indices(api: &Api, search: &str) -> EngineResult<Vec<BrowseObject>> {
    let list = api
        .json(
            Method::GET,
            "/_cat/indices?format=json&h=index,docs.count&expand_wildcards=open",
            None,
        )
        .await?;
    let needle = search.trim().to_lowercase();
    let mut objects: Vec<BrowseObject> = list
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let name = item["index"].as_str()?;
                    (needle.is_empty() || name.to_lowercase().contains(&needle)).then(|| {
                        BrowseObject {
                            schema: None,
                            name: name.to_owned(),
                            kind: "index".to_owned(),
                            rows: item["docs.count"].as_str().and_then(|n| n.parse().ok()),
                        }
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    objects.sort_by(|a, b| a.name.cmp(&b.name));
    objects.truncate(MAX_GRID_ROWS);
    Ok(objects)
}

/// Teks satu nilai JSON untuk sel: string apa adanya, `null` jadi NULL, lainnya JSON ringkas.
fn cell(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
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

/// Tabel dari daftar `hits`: kolom `_id` (dan `_index` bila hasilnya dari beberapa indeks),
/// lalu kunci tingkat atas `_source` menurut urutan kemunculannya.
fn hits_grid(hits: &[Value], total: Option<u64>) -> Grid {
    let many = hits
        .iter()
        .filter_map(|hit| hit["_index"].as_str())
        .any(|index| Some(index) != hits[0]["_index"].as_str());
    let mut keys: Vec<&str> = Vec::new();
    for hit in hits {
        if let Some(source) = hit["_source"].as_object() {
            for key in source.keys() {
                if keys.len() < MAX_COLUMNS && !keys.contains(&key.as_str()) {
                    keys.push(key);
                }
            }
        }
    }

    let mut columns = Vec::new();
    if many {
        columns.push("_index".to_owned());
    }
    columns.push("_id".to_owned());
    columns.extend(keys.iter().map(|key| (*key).to_owned()));

    let mut truncated = false;
    let rows = hits
        .iter()
        .map(|hit| {
            let mut row = Vec::with_capacity(columns.len());
            if many {
                row.push(cell(&hit["_index"]));
            }
            row.push(cell(&hit["_id"]));
            for key in &keys {
                row.push(cell(&hit["_source"][*key]).map(|text| {
                    let (text, clipped) = clip(text);
                    truncated |= clipped;
                    text
                }));
            }
            row
        })
        .collect();
    Grid {
        columns,
        rows,
        truncated,
        total,
        message: None,
    }
}

fn total_hits(response: &Value) -> Option<u64> {
    let total = &response["hits"]["total"];
    total["value"].as_u64().or_else(|| total.as_u64())
}

pub async fn documents(api: &Api, index: &str, request: &RowRequest) -> EngineResult<Grid> {
    let size = request.limit.clamp(1, MAX_GRID_ROWS as u64);
    if request.offset + size > MAX_WINDOW {
        return Err(crate::tf!(
            "Elasticsearch pages up to {max} documents. Narrow the result with a filter.",
            max = MAX_WINDOW
        )
        .into());
    }
    let filter = request.filter.trim();
    let query = if filter.is_empty() {
        json!({ "match_all": {} })
    } else {
        json!({ "query_string": { "query": filter, "default_operator": "AND" } })
    };
    let response = api
        .json(
            Method::POST,
            &format!("/{}/_search", path_segment(index)),
            Some(json!({
                "from": request.offset,
                "size": size,
                "track_total_hits": true,
                "query": query,
            })),
        )
        .await?;
    let hits = response["hits"]["hits"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    Ok(hits_grid(hits, total_hits(&response)))
}

/// Baris (nama, tipe) dari `properties` sebuah mapping, termasuk objek bersarang dan sub-field.
fn flatten_mapping(properties: &Map<String, Value>, prefix: &str, out: &mut Vec<(String, String)>) {
    for (name, definition) in properties {
        let path = format!("{prefix}{name}");
        let nested = definition["properties"].as_object();
        let kind =
            definition["type"]
                .as_str()
                .unwrap_or(if nested.is_some() { "object" } else { "?" });
        out.push((path.clone(), kind.to_owned()));
        if let Some(fields) = definition["fields"].as_object() {
            for (sub, sub_definition) in fields {
                out.push((
                    format!("{path}.{sub}"),
                    sub_definition["type"].as_str().unwrap_or("?").to_owned(),
                ));
            }
        }
        if let Some(nested) = nested {
            flatten_mapping(nested, &format!("{path}."), out);
        }
    }
}

pub async fn structure(api: &Api, index: &str) -> EngineResult<Grid> {
    let mapping = api
        .json(
            Method::GET,
            &format!("/{}/_mapping", path_segment(index)),
            None,
        )
        .await?;
    let mut fields = Vec::new();
    // Alias bisa menunjuk beberapa indeks; yang pertama cukup untuk gambaran.
    if let Some(properties) = mapping
        .as_object()
        .and_then(|indices| indices.values().next())
        .and_then(|entry| entry["mappings"]["properties"].as_object())
    {
        flatten_mapping(properties, "", &mut fields);
    }
    Ok(Grid {
        columns: vec![t("Field").to_owned(), t("Type").to_owned()],
        rows: fields
            .into_iter()
            .map(|(name, kind)| vec![Some(name), Some(kind)])
            .collect(),
        message: None,
        ..Grid::default()
    })
}

/// Tabel dari jawaban `_sql`: `{"columns": [{"name": ..}], "rows": [[..]]}`.
fn sql_grid(response: &Value) -> Option<Grid> {
    let columns = response["columns"].as_array()?;
    let rows = response["rows"].as_array()?;
    let mut truncated = rows.len() > MAX_GRID_ROWS;
    Some(Grid {
        columns: columns
            .iter()
            .map(|column| column["name"].as_str().unwrap_or("?").to_owned())
            .collect(),
        rows: rows
            .iter()
            .take(MAX_GRID_ROWS)
            .map(|row| {
                row.as_array()
                    .map(|values| {
                        values
                            .iter()
                            .map(|value| {
                                cell(value).map(|text| {
                                    let (text, clipped) = clip(text);
                                    truncated |= clipped;
                                    text
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect(),
        truncated,
        total: Some(rows.len() as u64),
        message: None,
    })
}

fn is_bulk_path(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or_default();
    path.ends_with("/_bulk") || path.ends_with("/_msearch") || path.ends_with("/_msearch/template")
}

/// Hasil konsol: tabel untuk pencarian dan SQL, selain itu JSON atau teks apa adanya.
fn console_grid(reply: &Reply, request: &ElasticRequest) -> Grid {
    if request.method == "HEAD" {
        return Grid::message(format!("HTTP {}", reply.status));
    }
    if let Some(json) = reply.json() {
        if let Some(hits) = json["hits"]["hits"].as_array() {
            return hits_grid(hits, total_hits(&json));
        }
        if let Some(grid) = sql_grid(&json) {
            return grid;
        }
        let pretty = serde_json::to_string_pretty(&json).unwrap_or_else(|_| reply.body.clone());
        return message_grid(pretty);
    }
    message_grid(reply.body.clone())
}

fn message_grid(text: String) -> Grid {
    if text.len() <= MAX_MESSAGE_BYTES {
        return Grid::message(text);
    }
    let mut cut = MAX_MESSAGE_BYTES;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    Grid {
        truncated: true,
        ..Grid::message(text[..cut].to_owned())
    }
}

pub async fn console(api: &Api, input: &str, read_only: bool) -> EngineResult<Grid> {
    let Some(request) = parse_elastic_request(input) else {
        return Err(t("Write a request such as GET /_cluster/health").into());
    };
    if read_only && !elastic_is_read_only(&request.method, &request.path) {
        return Err(t(
            "Read-only access: only searches and GET requests are allowed on Elasticsearch",
        )
        .into());
    }
    let method = Method::from_bytes(request.method.as_bytes())?;
    let mut body = request.body.clone();
    let ndjson = is_bulk_path(&request.path);
    if ndjson && let Some(text) = body.as_mut() {
        text.push('\n');
    }
    let reply = api.call(method, &request.path, body, ndjson).await?;
    // HEAD /indeks menjawab 404 untuk "tidak ada"; itu hasil, bukan galat.
    if !reply.ok() && request.method != "HEAD" {
        return Err(failure(&reply).into());
    }
    Ok(console_grid(&reply, &request))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(index: &str, id: &str, source: Value) -> Value {
        json!({ "_index": index, "_id": id, "_source": source })
    }

    #[test]
    fn hits_become_columns_in_order_of_appearance() {
        let hits = vec![
            hit("logs", "1", json!({ "level": "info", "n": 3 })),
            hit(
                "logs",
                "2",
                json!({ "level": null, "extra": { "a": [1, 2] } }),
            ),
        ];
        let grid = hits_grid(&hits, Some(2));
        assert_eq!(grid.columns, ["_id", "level", "n", "extra"]);
        assert_eq!(
            grid.rows[0],
            [
                Some("1".into()),
                Some("info".into()),
                Some("3".into()),
                None
            ]
        );
        assert_eq!(
            grid.rows[1],
            [Some("2".into()), None, None, Some(r#"{"a":[1,2]}"#.into())]
        );
        assert_eq!(grid.total, Some(2));
    }

    #[test]
    fn hits_from_several_indices_show_the_index() {
        let hits = vec![
            hit("a", "1", json!({ "x": 1 })),
            hit("b", "1", json!({ "x": 2 })),
        ];
        let grid = hits_grid(&hits, None);
        assert_eq!(grid.columns, ["_index", "_id", "x"]);
        assert_eq!(grid.rows[1][0].as_deref(), Some("b"));
        assert!(hits_grid(&[], Some(0)).rows.is_empty());
    }

    #[test]
    fn long_cells_are_clipped_and_flagged() {
        let hits = vec![hit("a", "1", json!({ "x": "é".repeat(MAX_CELL_BYTES) }))];
        let grid = hits_grid(&hits, None);
        assert!(grid.truncated);
        assert!(grid.rows[0][1].as_ref().unwrap().len() <= MAX_CELL_BYTES);
    }

    #[test]
    fn mapping_is_flattened_with_nested_objects_and_multi_fields() {
        let mapping = json!({
            "title": { "type": "text", "fields": { "keyword": { "type": "keyword" } } },
            "user": { "properties": { "name": { "type": "keyword" } } },
            "when": { "type": "date" }
        });
        let mut out = Vec::new();
        flatten_mapping(mapping.as_object().unwrap(), "", &mut out);
        let text: Vec<String> = out.iter().map(|(a, b)| format!("{a}={b}")).collect();
        assert_eq!(
            text,
            [
                "title=text",
                "title.keyword=keyword",
                "user=object",
                "user.name=keyword",
                "when=date"
            ]
        );
    }

    #[test]
    fn sql_replies_become_tables() {
        let grid = sql_grid(&json!({
            "columns": [{ "name": "a", "type": "long" }, { "name": "b", "type": "text" }],
            "rows": [[1, "x"], [2, null]]
        }))
        .unwrap();
        assert_eq!(grid.columns, ["a", "b"]);
        assert_eq!(grid.rows[1], [Some("2".into()), None]);
        assert!(sql_grid(&json!({ "hits": {} })).is_none());
    }

    #[test]
    fn failures_carry_the_reason_elasticsearch_gives() {
        let reply = Reply {
            status: 404,
            body: r#"{"error":{"type":"index_not_found_exception","reason":"no such index [x]"},"status":404}"#
                .into(),
        };
        let text = failure(&reply);
        assert!(
            text.contains("404") && text.contains("no such index [x]"),
            "{text}"
        );
        let plain = Reply {
            status: 502,
            body: "bad gateway".into(),
        };
        assert!(failure(&plain).ends_with("bad gateway"));
    }

    #[test]
    fn bulk_style_paths_use_ndjson() {
        assert!(is_bulk_path("/_bulk"));
        assert!(is_bulk_path("/logs/_msearch?x=1"));
        assert!(!is_bulk_path("/logs/_search"));
    }

    #[test]
    fn index_names_are_encoded_in_paths() {
        assert_eq!(path_segment("logs-2026.01"), "logs-2026.01");
        assert_eq!(path_segment("a b/c"), "a%20b%2Fc");
    }
}
