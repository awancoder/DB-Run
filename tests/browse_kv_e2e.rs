//! Uji ujung ke ujung klien data bawaan untuk Redis dan Qdrant dengan server sungguhan.
//! Mengunduh dan menjalankan server, jadi dilewati secara bawaan.
//!
//! ```text
//! DBRUN_HOME=<folder uji> cargo test --test browse_kv_e2e -- --ignored --nocapture --test-threads=1
//! ```
//! `DBRUN_HOME` harus folder uji sendiri, bukan data pengguna.

use std::{net::TcpStream, num::NonZeroU16, time::Duration};

use dbrun::{
    core::{
        browse::{BrowseObject, Grid, RowRequest},
        config::{AppPaths, EngineId},
        engine::{EngineStatus, latest_stable},
        manager::DatabaseManager,
    },
    engines,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

const REDIS_PORT: u16 = 26479;
const QDRANT_PORT: u16 = 26433;

async fn wait_for_port(port: u16) -> bool {
    for _ in 0..90 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

async fn manager() -> Result<DatabaseManager, Error> {
    assert!(
        std::env::var_os("DBRUN_HOME").is_some(),
        "set DBRUN_HOME to a scratch folder before running this test"
    );
    DatabaseManager::load(AppPaths::discover()?, engines::registered())
}

async fn prepare(manager: &DatabaseManager, id: EngineId, port: u16) -> Result<(), Error> {
    let release = latest_stable(engines::releases(id)).expect("catalog has a stable release");
    manager.install(id, release.version, &|_| {}).await?;
    manager.set_port(id, NonZeroU16::new(port).unwrap()).await?;
    Ok(())
}

async fn start(manager: &DatabaseManager, id: EngineId, port: u16) -> Result<(), Error> {
    let status = manager.start(id).await?;
    assert!(
        matches!(status, EngineStatus::Running { .. }),
        "{id:?} did not start"
    );
    assert!(wait_for_port(port).await, "{id:?} is not listening");
    Ok(())
}

fn page(offset: u64, limit: u64) -> RowRequest {
    RowRequest {
        offset,
        limit,
        ..RowRequest::default()
    }
}

fn object(name: &str, kind: &str) -> BrowseObject {
    BrowseObject {
        schema: None,
        name: name.to_owned(),
        kind: kind.to_owned(),
        rows: None,
    }
}

fn cell(grid: &Grid, row: usize, column: usize) -> String {
    grid.rows[row][column]
        .clone()
        .unwrap_or_else(|| "<NULL>".to_owned())
}

fn property(grid: &Grid, name: &str) -> Option<String> {
    grid.rows
        .iter()
        .find(|row| row[0].as_deref() == Some(name))
        .and_then(|row| row[1].clone())
}

// ---- Redis ------------------------------------------------------------------------------------

async fn console(manager: &DatabaseManager, db: &str, input: &str) -> Result<Grid, Error> {
    manager.run_console(EngineId::Redis, db, input).await
}

async fn console_error(manager: &DatabaseManager, db: &str, input: &str) -> String {
    match console(manager, db, input).await {
        Ok(_) => panic!("expected an error for {input:?}"),
        Err(error) => error.to_string(),
    }
}

async fn redis_data_checks(manager: &DatabaseManager) -> Result<(), Error> {
    let id = EngineId::Redis;
    let features = manager
        .browse_features(id)
        .expect("redis has a data client");
    assert!(features.console && features.containers && !features.where_filter && !features.sorting);

    // Semua index (default Redis: 16) ditampilkan supaya db kosong tetap bisa dipilih; awalnya
    // semuanya kosong.
    let containers = manager.browse_containers(id).await?;
    assert_eq!(containers.len(), 16);
    assert_eq!(containers[0].name, "0");
    assert_eq!(containers[15].name, "15");

    // Satu key per tipe.
    let setup = "\
SET s1 hello
SET n 41
HSET h f1 v1 f2 v2 f3 v3
RPUSH l a b c
SADD st z y x
ZADD z 1 one 2 two 3 three
XADD stream 1-1 temp 20 hum 50
XADD stream 2-1 temp 21 hum 49
SETRANGE big 2097151 x
EXPIRE s1 1000";
    console(manager, "0", setup).await?;
    for start in (0..2000).step_by(200) {
        let batch: String = (start..start + 200)
            .map(|i| format!("SET key:{i:04} v{i}\n"))
            .collect();
        console(manager, "0", &batch).await?;
    }
    console(manager, "2", "SET other 1").await?;

    // Container: semua 16 index ditampilkan, termasuk db2 yang kini berisi key.
    let containers = manager.browse_containers(id).await?;
    let names: Vec<&str> = containers.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, (0..16).map(|i| i.to_string()).collect::<Vec<_>>());
    assert!(
        containers[2]
            .detail
            .as_deref()
            .is_some_and(|d| d.starts_with('1'))
    );

    // Objek: SCAN dibatasi ~500 key, terurut, lengkap dengan tipe dan ukuran.
    let all = manager.browse_objects(id, "0", "").await?;
    assert!(all.len() >= 500 && all.len() <= 1000, "{}", all.len());
    assert!(all.windows(2).all(|pair| pair[0].name <= pair[1].name));
    let typed = manager.browse_objects(id, "0", "stream").await?;
    assert_eq!(typed.len(), 1);
    assert_eq!((typed[0].kind.as_str(), typed[0].rows), ("stream", Some(2)));
    let hash = manager.browse_objects(id, "0", "h").await?;
    assert!(
        hash.iter()
            .any(|o| o.name == "h" && o.kind == "hash" && o.rows == Some(3))
    );
    // Pencarian tanpa glob dibungkus *teks*; semua kecocokan ditemukan walau SCAN bertahap.
    let found = manager.browse_objects(id, "0", "key:19").await?;
    assert_eq!(found.len(), 100, "key:19xx");
    assert!(found.iter().all(|o| o.kind == "string" && o.rows.is_some()));
    // Pola glob dipakai apa adanya.
    assert_eq!(manager.browse_objects(id, "0", "key:000?").await?.len(), 10);
    assert!(
        manager
            .browse_objects(id, "0", "no-such-key-anywhere")
            .await?
            .is_empty()
    );
    assert_eq!(manager.browse_objects(id, "2", "").await?.len(), 1);

    // Baris per tipe.
    let grid = manager
        .browse_rows(id, "0", &object("s1", "string"), &page(0, 100))
        .await?;
    assert_eq!(
        (grid.columns.as_slice(), grid.total),
        (&["Value".to_owned()][..], Some(1))
    );
    assert_eq!(cell(&grid, 0, 0), "hello");
    let grid = manager
        .browse_rows(id, "0", &object("h", "hash"), &page(1, 100))
        .await?;
    assert_eq!(grid.rows.len(), 2);
    assert_eq!(
        (cell(&grid, 0, 0), cell(&grid, 0, 1)),
        ("f2".into(), "v2".into())
    );
    assert_eq!(grid.total, Some(3));
    let grid = manager
        .browse_rows(id, "0", &object("l", "list"), &page(0, 100))
        .await?;
    assert_eq!(grid.columns, ["Index", "Value"]);
    assert_eq!(
        (cell(&grid, 2, 0), cell(&grid, 2, 1)),
        ("2".into(), "c".into())
    );
    let grid = manager
        .browse_rows(id, "0", &object("st", "set"), &page(0, 2))
        .await?;
    assert_eq!((grid.rows.len(), grid.total), (2, Some(3)));
    assert_eq!(cell(&grid, 0, 0), "x");
    let grid = manager
        .browse_rows(id, "0", &object("z", "zset"), &page(0, 100))
        .await?;
    assert_eq!(grid.columns, ["Member", "Score"]);
    assert_eq!(
        (cell(&grid, 2, 0), cell(&grid, 2, 1)),
        ("three".into(), "3".into())
    );
    let grid = manager
        .browse_rows(id, "0", &object("stream", "stream"), &page(1, 100))
        .await?;
    assert_eq!(grid.rows.len(), 1);
    assert_eq!(cell(&grid, 0, 0), "2-1");
    assert_eq!(cell(&grid, 0, 1), "temp: 21, hum: 49");
    // String raksasa dipotong.
    let grid = manager
        .browse_rows(id, "0", &object("big", "string"), &page(0, 1))
        .await?;
    assert!(grid.truncated);
    assert_eq!(cell(&grid, 0, 0).len(), 1024 * 1024);
    // Key yang sudah hilang.
    assert!(
        manager
            .browse_rows(id, "0", &object("gone", "string"), &page(0, 10))
            .await
            .is_err()
    );

    // Daftar besar: paginasi 0 / 1000 / 2400 dari 2500 item.
    let items: String = (0..2500).map(|i| format!(" i{i}")).collect();
    console(manager, "0", &format!("RPUSH biglist{items}")).await?;
    let first = manager
        .browse_rows(id, "0", &object("biglist", "list"), &page(0, 1000))
        .await?;
    assert_eq!((first.rows.len(), first.total), (1000, Some(2500)));
    assert_eq!(cell(&first, 999, 1), "i999");
    let middle = manager
        .browse_rows(id, "0", &object("biglist", "list"), &page(1000, 1000))
        .await?;
    assert_eq!(
        (cell(&middle, 0, 0), cell(&middle, 0, 1)),
        ("1000".into(), "i1000".into())
    );
    let last = manager
        .browse_rows(id, "0", &object("biglist", "list"), &page(2400, 1000))
        .await?;
    assert_eq!(last.rows.len(), 100);
    assert_eq!(cell(&last, 99, 1), "i2499");
    let beyond = manager
        .browse_rows(id, "0", &object("biglist", "list"), &page(5000, 1000))
        .await?;
    assert!(beyond.rows.is_empty());
    // Batas permintaan dijepit ke 1000.
    let clamped = manager
        .browse_rows(id, "0", &object("biglist", "list"), &page(0, 99999))
        .await?;
    assert_eq!(clamped.rows.len(), 1000);

    // Hash besar (> 20000 field) memakai HSCAN; set besar memakai SSCAN.
    let fields: String = (0..25_000).map(|i| format!(" f{i} v{i}")).collect();
    console(manager, "0", &format!("HSET bighash{fields}")).await?;
    let members: String = (0..22_000).map(|i| format!(" m{i}")).collect();
    console(manager, "0", &format!("SADD bigset{members}")).await?;
    let grid = manager
        .browse_rows(id, "0", &object("bighash", "hash"), &page(0, 1000))
        .await?;
    assert_eq!((grid.rows.len(), grid.total), (1000, Some(25_000)));
    let grid = manager
        .browse_rows(id, "0", &object("bighash", "hash"), &page(24_500, 1000))
        .await?;
    assert_eq!(grid.rows.len(), 500);
    let grid = manager
        .browse_rows(id, "0", &object("bigset", "set"), &page(21_500, 1000))
        .await?;
    assert_eq!((grid.rows.len(), grid.total), (500, Some(22_000)));

    // Stream: lewati 1200 entri lalu ambil sisanya.
    let entries: String = (0..1500)
        .map(|i| format!("XADD bigstream {}-1 n {i}\n", i + 1))
        .collect();
    console(manager, "0", &entries).await?;
    let grid = manager
        .browse_rows(id, "0", &object("bigstream", "stream"), &page(1200, 1000))
        .await?;
    assert_eq!((grid.rows.len(), grid.total), (300, Some(1500)));
    assert_eq!(
        (cell(&grid, 0, 0), cell(&grid, 0, 1)),
        ("1201-1".into(), "n: 1200".into())
    );

    // Struktur.
    let grid = manager
        .browse_structure(id, "0", &object("s1", "string"))
        .await?;
    assert_eq!(grid.columns, ["Property", "Value"]);
    assert_eq!(property(&grid, "Key").as_deref(), Some("s1"));
    assert_eq!(property(&grid, "Type").as_deref(), Some("string"));
    let ttl = property(&grid, "TTL").expect("ttl");
    assert!(ttl.ends_with(" s"), "{ttl}");
    assert_eq!(property(&grid, "Encoding").as_deref(), Some("embstr"));
    assert!(property(&grid, "Memory").is_some());
    assert_eq!(property(&grid, "Length (bytes)").as_deref(), Some("5"));
    let grid = manager
        .browse_structure(id, "0", &object("h", "hash"))
        .await?;
    assert_eq!(property(&grid, "TTL").as_deref(), Some("No expiry"));
    assert_eq!(property(&grid, "Fields").as_deref(), Some("3"));
    assert!(
        manager
            .browse_structure(id, "0", &object("gone", "string"))
            .await
            .is_err()
    );

    // Konsol.
    let grid = console(manager, "0", "SET greeting \"hello world\"").await?;
    assert_eq!(
        (grid.columns.as_slice(), cell(&grid, 0, 0)),
        (&["Result".to_owned()][..], "OK".into())
    );
    assert_eq!(
        cell(&console(manager, "0", "GET greeting").await?, 0, 0),
        "hello world"
    );
    assert_eq!(
        cell(&console(manager, "0", "SET q 'it\\'s'").await?, 0, 0),
        "OK"
    );
    assert_eq!(cell(&console(manager, "0", "GET q").await?, 0, 0), "it's");
    assert_eq!(
        console(manager, "0", "GET nope-nope")
            .await?
            .message
            .as_deref(),
        Some("(nil)")
    );
    assert_eq!(
        cell(&console(manager, "0", "INCR counter").await?, 0, 0),
        "(integer) 1"
    );
    let grid = console(manager, "0", "HGETALL h").await?;
    assert_eq!(grid.columns, ["Index", "Value"]);
    assert_eq!(grid.rows.len(), 6);
    let grid = console(manager, "0", "LRANGE l 0 -1").await?;
    assert_eq!(
        (cell(&grid, 0, 1), cell(&grid, 2, 1)),
        ("a".into(), "c".into())
    );
    let grid = console(manager, "0", "EXEC").await;
    assert!(grid.is_err());
    let grid = console(manager, "0", "SET bin \"\\xff\\xfe\"\nGET bin").await?;
    assert!(
        cell(&grid, 0, 0).contains("(binary)"),
        "{}",
        cell(&grid, 0, 0)
    );
    let grid = console(manager, "0", "COMMAND DOCS get").await?;
    assert!(!grid.rows.is_empty());
    // Array bersarang dipipihkan.
    let grid = console(manager, "0", "SCAN 0 COUNT 1").await?;
    assert_eq!(grid.rows.len(), 2);
    assert!(cell(&grid, 1, 1).starts_with('['), "{}", cell(&grid, 1, 1));
    assert_eq!(
        console(manager, "0", "LRANGE empty-list 0 -1")
            .await?
            .message
            .as_deref(),
        Some("(empty list or set)")
    );
    // Konsol berjalan di db yang dipilih.
    assert_eq!(cell(&console(manager, "2", "GET other").await?, 0, 0), "1");
    assert_eq!(
        console(manager, "0", "GET other").await?.message.as_deref(),
        Some("(nil)")
    );
    // Hasil dipotong di 1000 baris.
    let grid = console(manager, "0", "LRANGE biglist 0 -1").await?;
    assert_eq!((grid.rows.len(), grid.truncated), (1000, true));

    // Galat dan penolakan.
    let message = console_error(manager, "0", "NOTACOMMAND x").await;
    assert!(
        message.to_lowercase().contains("unknown command"),
        "{message}"
    );
    let message = console_error(manager, "0", "LPUSH s1 x").await;
    assert!(message.contains("WRONGTYPE"), "{message}");
    for refused in [
        "SELECT 1",
        "SUBSCRIBE a",
        "PSUBSCRIBE a*",
        "MONITOR",
        "BLPOP l 0",
        "XREAD BLOCK 0 STREAMS stream $",
        "SYNC",
        "PSYNC ? -1",
    ] {
        console_error(manager, "0", refused).await;
    }
    console_error(manager, "0", "SET a \"unterminated").await;
    console_error(manager, "0", "   ").await;
    Ok(())
}

#[tokio::test]
#[ignore = "downloads and runs real database servers"]
async fn redis_browse_with_and_without_password() -> Result<(), Error> {
    let id = EngineId::Redis;
    let manager = manager().await?;
    prepare(&manager, id, REDIS_PORT).await?;

    // Dengan kata sandi (bawaan).
    start(&manager, id, REDIS_PORT).await?;
    redis_data_checks(&manager).await?;
    manager.set_password(id, "Changed_Pass-123").await?;
    assert_eq!(
        cell(&console(&manager, "0", "GET greeting").await?, 0, 0),
        "hello world"
    );
    manager.stop(id).await?;

    // Tanpa kata sandi di server: klien tetap bekerja (AUTH ditolak server diabaikan).
    let doc = manager.read_config(id).await?;
    let stripped: String = doc
        .content
        .lines()
        .filter(|line| !line.trim_start().starts_with("requirepass"))
        .map(|line| format!("{line}\n"))
        .collect();
    manager.write_config(id, &stripped).await?;
    start(&manager, id, REDIS_PORT).await?;
    assert_eq!(
        cell(&console(&manager, "0", "GET greeting").await?, 0, 0),
        "hello world"
    );
    assert_eq!(manager.browse_objects(id, "0", "greeting").await?.len(), 1);
    assert_eq!(
        console(&manager, "0", "SET open-door 1").await?.rows.len(),
        1
    );
    // Server tanpa kata sandi tidak bisa dihentikan lewat redis-cli ber-AUTH; hentikan lewat konsol.
    if manager.stop(id).await.is_err() {
        let _ = console(&manager, "0", "SHUTDOWN NOSAVE").await;
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    Ok(())
}

// ---- Qdrant -----------------------------------------------------------------------------------

struct Rest {
    client: reqwest::Client,
    key: Option<String>,
}

impl Rest {
    async fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<String>,
    ) -> Result<(u16, String), Error> {
        let mut request = self
            .client
            .request(method, format!("http://127.0.0.1:{QDRANT_PORT}{path}"));
        if let Some(key) = &self.key {
            request = request.header("api-key", key);
        }
        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(body);
        }
        let response = request.send().await?;
        let status = response.status().as_u16();
        Ok((status, response.text().await?))
    }

    async fn ok(&self, method: reqwest::Method, path: &str, body: &str) -> Result<(), Error> {
        let (status, text) = self.call(method, path, Some(body.to_owned())).await?;
        assert!(status < 300, "{path}: {status} {text}");
        Ok(())
    }
}

#[tokio::test]
#[ignore = "downloads and runs real database servers"]
async fn qdrant_browse_collections_and_paging() -> Result<(), Error> {
    use reqwest::Method;

    let id = EngineId::Qdrant;
    let manager = manager().await?;
    prepare(&manager, id, QDRANT_PORT).await?;
    start(&manager, id, QDRANT_PORT).await?;

    let features = manager
        .browse_features(id)
        .expect("qdrant has a data client");
    assert!(!features.console && !features.containers);
    let containers = manager.browse_containers(id).await?;
    assert_eq!((containers.len(), containers[0].name.as_str()), (1, ""));
    assert!(manager.browse_objects(id, "", "").await?.is_empty());

    let rest = Rest {
        client: reqwest::Client::builder().no_proxy().build()?,
        key: None,
    };
    rest.ok(
        Method::PUT,
        "/collections/docs",
        r#"{"vectors":{"size":4,"distance":"Cosine"}}"#,
    )
    .await?;
    rest.ok(
        Method::PUT,
        "/collections/docs/index",
        r#"{"field_name":"city","field_schema":"keyword"}"#,
    )
    .await?;
    for batch in 0..5 {
        let points: Vec<String> = (batch * 500..(batch + 1) * 500)
            .map(|i| {
                format!(
                    r#"{{"id":{i},"vector":[{a},{b},0.5,0.25],"payload":{{"city":"c{c}","n":{i},"text":"héllo \"{i}\""}}}}"#,
                    a = (i % 10) as f32 / 10.0 + 0.1,
                    b = (i % 7) as f32 / 7.0 + 0.1,
                    c = i % 7,
                )
            })
            .collect();
        rest.ok(
            Method::PUT,
            "/collections/docs/points?wait=true",
            &format!(r#"{{"points":[{}]}}"#, points.join(",")),
        )
        .await?;
    }
    // Koleksi dengan vektor bernama dan id UUID.
    rest.ok(
        Method::PUT,
        "/collections/Named%20Vectors",
        r#"{"vectors":{"text":{"size":2,"distance":"Dot"},"image":{"size":3,"distance":"Euclid","on_disk":true}}}"#,
    )
    .await?;
    rest.ok(
        Method::PUT,
        "/collections/Named%20Vectors/points?wait=true",
        r#"{"points":[
            {"id":"11111111-1111-1111-1111-111111111111","vector":{"text":[1,2],"image":[1,2,3]},"payload":{"k":1}},
            {"id":"22222222-2222-2222-2222-222222222222","vector":{"text":[1,2],"image":[1,2,3]}}]}"#,
    )
    .await?;

    let objects = manager.browse_objects(id, "", "").await?;
    let names: Vec<_> = objects
        .iter()
        .map(|o| (o.name.as_str(), o.kind.as_str(), o.rows))
        .collect();
    assert_eq!(
        names,
        [
            ("Named Vectors", "collection", Some(2)),
            ("docs", "collection", Some(2500))
        ]
    );
    let docs = objects.iter().find(|o| o.name == "docs").unwrap().clone();
    let named = objects
        .iter()
        .find(|o| o.name == "Named Vectors")
        .unwrap()
        .clone();

    // Paginasi numerik di atas offset berbasis id.
    let grid = manager.browse_rows(id, "", &docs, &page(0, 100)).await?;
    assert_eq!(grid.columns, ["ID", "Payload"]);
    assert_eq!((grid.rows.len(), grid.total), (100, Some(2500)));
    assert_eq!(cell(&grid, 0, 0), "0");
    assert!(
        cell(&grid, 0, 1).contains(r#""city":"c0""#),
        "{}",
        cell(&grid, 0, 1)
    );
    assert!(
        cell(&grid, 0, 1).contains(r#""text":"héllo \"0\"""#),
        "{}",
        cell(&grid, 0, 1)
    );
    let grid = manager
        .browse_rows(id, "", &docs, &page(1000, 1000))
        .await?;
    assert_eq!(
        (grid.rows.len(), cell(&grid, 0, 0).as_str()),
        (1000, "1000")
    );
    assert_eq!(cell(&grid, 999, 0), "1999");
    let grid = manager
        .browse_rows(id, "", &docs, &page(2400, 1000))
        .await?;
    assert_eq!(
        (
            grid.rows.len(),
            cell(&grid, 0, 0).as_str(),
            cell(&grid, 99, 0).as_str()
        ),
        (100, "2400", "2499")
    );
    let grid = manager.browse_rows(id, "", &docs, &page(1234, 7)).await?;
    assert_eq!(
        (
            grid.rows.len(),
            cell(&grid, 0, 0).as_str(),
            cell(&grid, 6, 0).as_str()
        ),
        (7, "1234", "1240")
    );
    let grid = manager.browse_rows(id, "", &docs, &page(2500, 10)).await?;
    assert!(grid.rows.is_empty());
    assert_eq!(grid.total, Some(2500));
    let grid = manager
        .browse_rows(id, "", &docs, &page(2000, 5000))
        .await?;
    assert_eq!(grid.rows.len(), 500);
    let error = manager
        .browse_rows(id, "", &docs, &page(900_000, 10))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("200000"), "{error}");

    // id UUID.
    let grid = manager.browse_rows(id, "", &named, &page(1, 10)).await?;
    assert_eq!(grid.rows.len(), 1);
    assert_eq!(cell(&grid, 0, 0), "22222222-2222-2222-2222-222222222222");

    // Struktur.
    let grid = manager.browse_structure(id, "", &docs).await?;
    assert_eq!(grid.columns, ["Property", "Value"]);
    assert_eq!(property(&grid, "Points").as_deref(), Some("2500"));
    assert_eq!(
        property(&grid, "Status")
            .as_deref()
            .map(str::to_lowercase)
            .as_deref(),
        Some("green")
    );
    assert_eq!(property(&grid, "Vector").as_deref(), Some("size 4, Cosine"));
    assert!(property(&grid, "Segments").is_some());
    assert!(property(&grid, "HNSW").unwrap().contains("m=16"));
    assert!(
        property(&grid, "Payload index city")
            .unwrap()
            .starts_with("keyword")
    );
    let grid = manager.browse_structure(id, "", &named).await?;
    assert_eq!(
        property(&grid, "Vector text").as_deref(),
        Some("size 2, Dot")
    );
    assert_eq!(
        property(&grid, "Vector image").as_deref(),
        Some("size 3, Euclid, on_disk")
    );
    // Koleksi yang tidak ada: galat HTTP dengan status dan pesan.
    let error = manager
        .browse_structure(id, "", &object("missing", "collection"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("404"), "{error}");

    // Dengan API key di konfigurasi: tanpa key ditolak, klien bawaan tetap bekerja.
    manager.stop(id).await?;
    let doc = manager.read_config(id).await?;
    assert!(doc.content.contains("  enable_cors:"), "{}", doc.content);
    let with_key = doc
        .content
        .replacen("service:\n", "service:\n  api_key: e2e-secret-key\n", 1);
    manager.write_config(id, &with_key).await?;
    start(&manager, id, QDRANT_PORT).await?;
    let (status, _) = rest.call(Method::GET, "/collections", None).await?;
    assert!(status == 401 || status == 403, "{status}");
    let objects = manager.browse_objects(id, "", "").await?;
    assert_eq!(objects.len(), 2, "api key must be sent by the client");
    let grid = manager.browse_rows(id, "", &docs, &page(2400, 10)).await?;
    assert_eq!(grid.rows.len(), 10);
    manager.stop(id).await?;
    Ok(())
}
