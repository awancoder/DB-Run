//! Tipe bersama untuk klien data bawaan: menjelajah isi database yang sedang berjalan.
//!
//! Setiap engine menerjemahkan modelnya ke bentuk generik berikut:
//!
//! | Engine      | Container       | Objek               | Konsol            |
//! |-------------|-----------------|---------------------|-------------------|
//! | PostgreSQL  | database        | tabel/view (schema) | SQL               |
//! | MariaDB     | database        | tabel/view          | SQL               |
//! | Redis       | db0..db15       | key                 | perintah Redis    |
//! | Qdrant      | (satu, kosong)  | koleksi             | (tidak ada)       |
//! | MongoDB     | database        | koleksi             | perintah JSON/shell |
//! | Elasticsearch | (satu, kosong) | indeks              | permintaan REST   |

/// Jenis klien yang tersedia untuk sebuah engine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrowseKind {
    Sql,
    Redis,
    Qdrant,
    Mongo,
    Elastic,
}

/// Kemampuan klien data sebuah engine; menentukan tampilan UI.
#[derive(Clone, Copy, Debug)]
pub struct BrowseFeatures {
    pub kind: BrowseKind,
    /// Ada konsol (editor SQL / baris perintah Redis).
    pub console: bool,
    /// Daftar objek punya level container (database / db index). Qdrant: tidak.
    pub containers: bool,
    /// Kolom filter `WHERE` mentah didukung untuk membaca baris.
    pub where_filter: bool,
    /// Pengurutan kolom didukung.
    pub sorting: bool,
}

/// Level pertama pohon: database (SQL) atau indeks db (Redis).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Container {
    pub name: String,
    /// Keterangan singkat, mis. jumlah key atau ukuran.
    pub detail: Option<String>,
}

/// Level kedua pohon: tabel, view, key, atau koleksi.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrowseObject {
    /// Schema (PostgreSQL); kosong untuk engine lain.
    pub schema: Option<String>,
    pub name: String,
    /// `table`, `view`, `string`, `hash`, `collection`, dan sebagainya.
    pub kind: String,
    /// Perkiraan jumlah baris/elemen/titik.
    pub rows: Option<u64>,
}

impl BrowseObject {
    /// Nama untuk ditampilkan: `schema.nama` bila ada schema selain bawaan.
    pub fn display(&self) -> String {
        match self.schema.as_deref() {
            Some(schema) if !schema.is_empty() && schema != "public" => {
                format!("{schema}.{}", self.name)
            }
            _ => self.name.clone(),
        }
    }
}

/// Satu halaman baris yang diminta.
#[derive(Clone, Debug, Default)]
pub struct RowRequest {
    pub offset: u64,
    pub limit: u64,
    /// Teks setelah `WHERE` (SQL) atau pola/penyaring lain; kosong = tanpa filter.
    pub filter: String,
    /// Kolom pengurut dan arah menurun.
    pub order: Option<(String, bool)>,
}

/// Hasil tabel generik. `None` pada sel berarti NULL.
#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    /// Hasil dipotong karena melewati batas baris/ukuran.
    pub truncated: bool,
    /// Total baris bila diketahui (untuk penomoran halaman).
    pub total: Option<u64>,
    /// Pesan untuk perintah tanpa hasil tabel, mis. `INSERT 0 1` atau `OK`.
    pub message: Option<String>,
}

impl Grid {
    pub fn message(text: impl Into<String>) -> Self {
        Self {
            message: Some(text.into()),
            ..Self::default()
        }
    }
}

/// Batas keras agar UI dan memori tidak terbebani.
pub const MAX_GRID_ROWS: usize = 1000;
/// Batas keluaran mentah klien (byte) sebelum dipotong.
pub const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;

/// Perintah SQL yang mengubah/menghapus data atau skema: UI meminta konfirmasi dahulu.
pub fn is_destructive_sql(sql: &str) -> bool {
    sql.split(';').any(|statement| {
        let first = statement
            .trim_start()
            .split(|c: char| !c.is_ascii_alphabetic())
            .next()
            .unwrap_or("")
            .to_ascii_uppercase();
        matches!(
            first.as_str(),
            "DROP"
                | "TRUNCATE"
                | "DELETE"
                | "UPDATE"
                | "ALTER"
                | "INSERT"
                | "CREATE"
                | "GRANT"
                | "REVOKE"
                | "REPLACE"
                | "RENAME"
                | "VACUUM"
                | "REINDEX"
        )
    })
}

/// Perintah Redis yang mengubah/menghapus data.
pub fn is_destructive_redis(command: &str) -> bool {
    let first = command
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    matches!(
        first.as_str(),
        "DEL"
            | "UNLINK"
            | "FLUSHDB"
            | "FLUSHALL"
            | "SET"
            | "SETEX"
            | "PSETEX"
            | "SETNX"
            | "GETSET"
            | "APPEND"
            | "INCR"
            | "INCRBY"
            | "DECR"
            | "DECRBY"
            | "HSET"
            | "HDEL"
            | "HMSET"
            | "LPUSH"
            | "RPUSH"
            | "LPOP"
            | "RPOP"
            | "LSET"
            | "LREM"
            | "SADD"
            | "SREM"
            | "SPOP"
            | "ZADD"
            | "ZREM"
            | "EXPIRE"
            | "PEXPIRE"
            | "PERSIST"
            | "RENAME"
            | "MOVE"
            | "CONFIG"
            | "SHUTDOWN"
            | "XADD"
            | "XDEL"
            | "XTRIM"
            | "EVAL"
            | "EVALSHA"
            | "SCRIPT"
            | "ACL"
            | "SWAPDB"
    )
}

/// Perintah MongoDB (JSON atau gaya mongo shell) yang menulis atau menghapus data. Pencocokan
/// berdasarkan kata, jadi nilai string yang kebetulan memuat kata itu hanya memicu konfirmasi.
pub fn is_destructive_mongo(text: &str) -> bool {
    const WORDS: &[&str] = &[
        "insert",
        "insertone",
        "insertmany",
        "update",
        "updateone",
        "updatemany",
        "replaceone",
        "delete",
        "deleteone",
        "deletemany",
        "remove",
        "drop",
        "dropdatabase",
        "dropindex",
        "dropindexes",
        "createindex",
        "createindexes",
        "create",
        "createcollection",
        "findandmodify",
        "findoneandupdate",
        "findoneanddelete",
        "findoneandreplace",
        "renamecollection",
        "bulkwrite",
        "collmod",
        "shutdown",
        "save",
        "converttocapped",
        "compact",
        "reindex",
        "setparameter",
        "createuser",
        "dropuser",
        "updateuser",
        "grantrolestouser",
        "revokerolesfromuser",
        "createrole",
        "droprole",
        "fsynclock",
    ];
    let lowered = text.to_ascii_lowercase();
    lowered.contains("$out")
        || lowered.contains("$merge")
        || lowered
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| WORDS.contains(&word))
}

/// Satu permintaan REST Elasticsearch dari konsol: baris `GET /indeks/_search`, lalu badan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElasticRequest {
    /// `GET`, `POST`, `PUT`, `DELETE`, atau `HEAD`.
    pub method: String,
    /// Selalu diawali `/`, boleh memuat `?parameter`.
    pub path: String,
    pub body: Option<String>,
}

/// Baca teks konsol bergaya Dev Tools. Baris kosong dan baris `#` di awal dilewati. `None` bila
/// baris pertama bukan `METODE /path`.
pub fn parse_elastic_request(text: &str) -> Option<ElasticRequest> {
    let mut lines = text.lines();
    let first = lines
        .by_ref()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let mut words = first.split_whitespace();
    let method = words.next()?.to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "DELETE" | "HEAD") {
        return None;
    }
    let target = words.next().unwrap_or("/");
    if words.next().is_some() {
        return None;
    }
    let path = if target.starts_with('/') {
        target.to_owned()
    } else {
        format!("/{target}")
    };
    let body = lines.collect::<Vec<_>>().join("\n");
    let body = body.trim();
    Some(ElasticRequest {
        method,
        path,
        body: (!body.is_empty()).then(|| body.to_owned()),
    })
}

/// Permintaan yang hanya membaca. `GET` dan `HEAD` selalu hanya membaca; `POST` hanya untuk
/// titik akhir pencarian yang dikenal, dan hanya pada bentuk `/_x` atau `/{target}/_x` supaya
/// `POST /indeks/_doc/_search` (yang menulis dokumen berid `_search`) tidak lolos.
pub fn elastic_is_read_only(method: &str, path: &str) -> bool {
    if matches!(method, "GET" | "HEAD") {
        return true;
    }
    if method != "POST" {
        return false;
    }
    let path = path.split('?').next().unwrap_or_default();
    if path.contains('%') || path.contains("..") {
        return false;
    }
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let rest = match segments.first() {
        Some(first) if !first.starts_with('_') || *first == "_all" => &segments[1..],
        _ => &segments[..],
    };
    matches!(
        rest,
        ["_search"]
            | ["_count"]
            | ["_msearch"]
            | ["_mget"]
            | ["_mtermvectors"]
            | ["_termvectors"]
            | ["_field_caps"]
            | ["_analyze"]
            | ["_validate", "query"]
            | ["_search", "template"]
            | ["_msearch", "template"]
            | ["_render", "template"]
            | ["_eql", "search"]
            | ["_sql"]
            | ["_sql", "translate"]
    )
}

/// Permintaan konsol Elasticsearch yang mengubah data atau pengaturan.
pub fn is_destructive_elastic(text: &str) -> bool {
    parse_elastic_request(text)
        .is_some_and(|request| !elastic_is_read_only(&request.method, &request.path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elastic_requests_are_parsed_dev_tools_style() {
        let request = parse_elastic_request("# note\n\nget logs/_search?size=1\n{\"query\":{}}\n")
            .expect("valid request");
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/logs/_search?size=1");
        assert_eq!(request.body.as_deref(), Some("{\"query\":{}}"));
        assert_eq!(
            parse_elastic_request("HEAD /").map(|request| request.body),
            Some(None)
        );
        assert_eq!(parse_elastic_request("SELECT 1"), None);
        assert_eq!(parse_elastic_request("GET /a b"), None);
        assert_eq!(parse_elastic_request("  \n# only a comment"), None);
    }

    #[test]
    fn elastic_read_only_allows_searches_and_nothing_that_writes() {
        for (method, path) in [
            ("GET", "/_cluster/health"),
            ("HEAD", "/logs"),
            ("POST", "/_search"),
            ("POST", "/logs/_search?size=3"),
            ("POST", "/logs,metrics/_count"),
            ("POST", "/_all/_search"),
            ("POST", "/logs/_validate/query"),
            ("POST", "/_sql?format=json"),
            ("POST", "/logs/_eql/search"),
        ] {
            assert!(elastic_is_read_only(method, path), "{method} {path}");
        }
        for (method, path) in [
            ("PUT", "/logs"),
            ("DELETE", "/logs"),
            ("POST", "/logs/_doc"),
            ("POST", "/logs/_doc/_search"),
            ("POST", "/logs/_delete_by_query"),
            ("POST", "/logs/_update_by_query"),
            ("POST", "/_bulk"),
            ("POST", "/logs/_refresh"),
            ("POST", "/_search/scroll"),
            ("POST", "/logs/%5Fdoc/_search"),
            ("POST", "/a/b/_search"),
        ] {
            assert!(!elastic_is_read_only(method, path), "{method} {path}");
        }
    }

    #[test]
    fn destructive_elastic_requests() {
        assert!(is_destructive_elastic("DELETE /logs"));
        assert!(is_destructive_elastic("POST /logs/_doc\n{\"a\":1}"));
        assert!(!is_destructive_elastic("GET /_cat/indices"));
        assert!(!is_destructive_elastic("POST /logs/_search\n{}"));
        assert!(!is_destructive_elastic("not a request"));
    }

    #[test]
    fn destructive_sql_is_detected_in_any_statement() {
        assert!(is_destructive_sql("drop table a"));
        assert!(is_destructive_sql("  select 1; DELETE FROM a"));
        assert!(is_destructive_sql("UPDATE a SET b = 1"));
        assert!(!is_destructive_sql("SELECT * FROM deleted_rows"));
        assert!(!is_destructive_sql("select 1; select 2"));
        assert!(!is_destructive_sql("EXPLAIN SELECT 1"));
    }

    #[test]
    fn destructive_redis_commands() {
        assert!(is_destructive_redis("flushall"));
        assert!(is_destructive_redis("SET a 1"));
        assert!(!is_destructive_redis("GET a"));
        assert!(!is_destructive_redis("scan 0"));
        assert!(!is_destructive_redis("SELECT 3"));
    }

    #[test]
    fn destructive_mongo_commands() {
        assert!(is_destructive_mongo(r#"{"drop": "users"}"#));
        assert!(is_destructive_mongo("db.users.deleteMany({})"));
        assert!(is_destructive_mongo(
            "db.users.updateOne({a:1},{$set:{a:2}})"
        ));
        assert!(is_destructive_mongo("db.dropDatabase()"));
        assert!(is_destructive_mongo(
            "db.a.aggregate([{$match:{}},{$out:'b'}])"
        ));
        assert!(!is_destructive_mongo(
            r#"{"find": "users", "filter": {"age": {"$gt": 1}}}"#
        ));
        assert!(!is_destructive_mongo(
            "db.users.find({name: 'x'}).sort({a: 1})"
        ));
        assert!(!is_destructive_mongo("show collections"));
        assert!(!is_destructive_mongo("db.updates.find()"));
    }

    #[test]
    fn display_hides_public_schema() {
        let object = |schema: Option<&str>| BrowseObject {
            schema: schema.map(str::to_owned),
            name: "users".into(),
            kind: "table".into(),
            rows: None,
        };
        assert_eq!(object(Some("public")).display(), "users");
        assert_eq!(object(Some("app")).display(), "app.users");
        assert_eq!(object(None).display(), "users");
    }
}
