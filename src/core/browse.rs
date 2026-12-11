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

/// Jenis klien yang tersedia untuk sebuah engine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrowseKind {
    Sql,
    Redis,
    Qdrant,
    Mongo,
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

#[cfg(test)]
mod tests {
    use super::*;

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
