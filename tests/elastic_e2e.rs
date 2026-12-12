//! Uji ujung ke ujung Elasticsearch dengan server sungguhan: pasang, jalankan, jelajahi data lewat
//! klien bawaan, hentikan, lalu jalankan lagi dan pastikan data bertahan. Mengunduh paket
//! ratusan MB, jadi dilewati secara bawaan.
//!
//! ```text
//! DBRUN_HOME=<folder uji> cargo test --test elastic_e2e -- --ignored --nocapture --test-threads=1
//! ```
//! `DBRUN_HOME` harus folder uji sendiri, bukan data pengguna.

use std::{net::TcpStream, num::NonZeroU16, time::Duration};

use dbrun::{
    core::{
        browse::{Grid, RowRequest},
        config::{AppPaths, EngineId},
        engine::{EngineStatus, latest_stable},
        manager::DatabaseManager,
    },
    engines,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

const PORT: u16 = 29200;
const ID: EngineId = EngineId::Elasticsearch;

/// Elasticsearch membuka port beberapa detik sebelum siap menjawab; tunggu sampai kluster hijau
/// atau kuning.
async fn wait_until_ready() -> bool {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    for _ in 0..240 {
        if let Ok(response) = client
            .get(format!(
                "http://127.0.0.1:{PORT}/_cluster/health?wait_for_status=yellow&timeout=1s"
            ))
            .send()
            .await
            && response.status().is_success()
        {
            return true;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    false
}

async fn wait_until_closed() -> bool {
    for _ in 0..60 {
        if TcpStream::connect(("127.0.0.1", PORT)).is_err() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

async fn start(manager: &DatabaseManager) -> Result<(), Error> {
    let status = manager.start(ID).await?;
    assert!(
        matches!(status, EngineStatus::Running { .. }),
        "Elasticsearch did not start"
    );
    if !wait_until_ready().await {
        if let Ok(logs) = manager.subscribe_logs(ID) {
            for entry in logs.history {
                eprintln!("[Elasticsearch log] {}", entry.message);
            }
        }
        panic!("Elasticsearch never became ready");
    }
    Ok(())
}

fn page(offset: u64, limit: u64, filter: &str) -> RowRequest {
    RowRequest {
        offset,
        limit,
        filter: filter.to_owned(),
        ..RowRequest::default()
    }
}

fn cell(grid: &Grid, row: usize, column: usize) -> String {
    grid.rows[row][column]
        .clone()
        .unwrap_or_else(|| "<NULL>".to_owned())
}

#[tokio::test]
#[ignore = "downloads and runs a real Elasticsearch server"]
async fn elasticsearch_install_browse_console_and_restart() -> Result<(), Error> {
    assert!(
        std::env::var_os("DBRUN_HOME").is_some(),
        "set DBRUN_HOME to a scratch folder before running this test"
    );
    let manager = DatabaseManager::load(AppPaths::discover()?, engines::registered())?;
    let release = latest_stable(engines::releases(ID)).expect("catalog has a stable release");
    manager.install(ID, release.version, &|_| {}).await?;
    manager.set_port(ID, NonZeroU16::new(PORT).unwrap()).await?;
    start(&manager).await?;

    let features = manager.browse_features(ID).expect("a data client");
    assert!(features.console && !features.containers && features.where_filter);
    assert!(manager.browse_objects(ID, "", "").await?.is_empty());

    // Tulis lewat konsol (penulisan diizinkan di sini), termasuk badan NDJSON.
    manager
        .run_console(
            ID,
            "",
            r#"PUT /books
{"mappings":{"properties":{"title":{"type":"text","fields":{"raw":{"type":"keyword"}}},"year":{"type":"integer"},"meta":{"properties":{"lang":{"type":"keyword"}}}}}}"#,
        )
        .await?;
    let mut bulk = String::from("POST /_bulk?refresh=true\n");
    for n in 0..30 {
        bulk.push_str(&format!(
            "{{\"index\":{{\"_index\":\"books\",\"_id\":\"{n}\"}}}}\n{{\"title\":\"Book {n} héllo\",\"year\":{},\"meta\":{{\"lang\":\"{}\"}}}}\n",
            1990 + n,
            if n % 2 == 0 { "en" } else { "id" }
        ));
    }
    manager.run_console(ID, "", &bulk).await?;

    let objects = manager.browse_objects(ID, "", "").await?;
    let names: Vec<_> = objects
        .iter()
        .map(|o| (o.name.as_str(), o.kind.as_str(), o.rows))
        .collect();
    assert_eq!(names, [("books", "index", Some(30))]);
    assert!(manager.browse_objects(ID, "", "zzz").await?.is_empty());
    let books = objects[0].clone();

    // Dokumen, halaman, dan filter query string.
    let grid = manager
        .browse_rows(ID, "", &books, &page(0, 10, ""))
        .await?;
    // Kolom mengikuti urutan kunci dokumen yang diindeks.
    assert_eq!(grid.columns, ["_id", "title", "year", "meta"]);
    assert_eq!((grid.rows.len(), grid.total), (10, Some(30)));
    let grid = manager
        .browse_rows(ID, "", &books, &page(20, 100, ""))
        .await?;
    assert_eq!(grid.rows.len(), 10);
    let grid = manager
        .browse_rows(ID, "", &books, &page(0, 100, "meta.lang:en AND year:>2000"))
        .await?;
    assert_eq!(grid.total, Some(9), "{:?}", grid.rows);
    assert!(
        grid.rows
            .iter()
            .all(|row| row[3].as_deref() == Some(r#"{"lang":"en"}"#))
    );
    let error = manager
        .browse_rows(ID, "", &books, &page(0, 100, "year:["))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("Elasticsearch"), "{error}");
    let error = manager
        .browse_rows(ID, "", &books, &page(10_000, 10, ""))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("10000"), "{error}");

    // Struktur: mapping diratakan, termasuk objek bersarang dan sub-field.
    let grid = manager.browse_structure(ID, "", &books).await?;
    let text: Vec<String> = grid
        .rows
        .iter()
        .map(|row| {
            format!(
                "{}={}",
                row[0].as_deref().unwrap_or_default(),
                row[1].as_deref().unwrap_or_default()
            )
        })
        .collect();
    assert_eq!(
        text,
        [
            "meta=object",
            "meta.lang=keyword",
            "title=text",
            "title.raw=keyword",
            "year=integer"
        ]
    );

    // Konsol: pencarian menjadi tabel, JSON lain apa adanya, HEAD hanya status.
    let grid = manager
        .run_console(
            ID,
            "",
            "GET books/_search\n{\"query\":{\"term\":{\"title.raw\":\"nothing\"}}}",
        )
        .await?;
    assert!(grid.rows.is_empty());
    let grid = manager
        .run_console(
            ID,
            "",
            "POST /books/_search?size=2\n{\"sort\":[{\"year\":\"desc\"}]}",
        )
        .await?;
    assert_eq!((grid.rows.len(), grid.total), (2, Some(30)));
    assert_eq!(cell(&grid, 0, 0), "29");
    let grid = manager.run_console(ID, "", "GET /_cluster/health").await?;
    assert!(
        grid.message
            .is_some_and(|text| text.contains("cluster_name"))
    );
    let grid = manager.run_console(ID, "", "HEAD /books").await?;
    assert_eq!(grid.message.as_deref(), Some("HTTP 200"));
    let grid = manager.run_console(ID, "", "HEAD /nothing-here").await?;
    assert_eq!(grid.message.as_deref(), Some("HTTP 404"));
    let grid = manager
        .run_console(ID, "", "POST /_sql?format=json\n{\"query\":\"SELECT year FROM books ORDER BY year DESC LIMIT 1\"}")
        .await?;
    assert_eq!(
        (grid.columns.as_slice(), cell(&grid, 0, 0).as_str()),
        (&["year".to_owned()][..], "2019")
    );
    assert!(
        manager
            .run_console(ID, "", "GET /nothing-here/_search")
            .await
            .is_err()
    );
    assert!(manager.run_console(ID, "", "nonsense").await.is_err());

    // Mode baca-saja: pencarian lewat, semua yang menulis ditolak dan tidak berefek.
    let grid = manager
        .run_console_read_only(ID, "", "POST /books/_search?size=1\n{}")
        .await?;
    assert_eq!(grid.total, Some(30));
    for request in [
        "DELETE /books",
        "POST /books/_doc\n{\"title\":\"x\"}",
        "POST /books/_doc/_search\n{\"title\":\"x\"}",
        "POST /books/_delete_by_query\n{\"query\":{\"match_all\":{}}}",
        "PUT /other",
    ] {
        assert!(
            manager
                .run_console_read_only(ID, "", request)
                .await
                .is_err(),
            "{request}"
        );
    }
    let objects = manager.browse_objects(ID, "", "").await?;
    assert_eq!(
        objects
            .iter()
            .map(|o| (o.name.as_str(), o.rows))
            .collect::<Vec<_>>(),
        [("books", Some(30))]
    );

    // Berhenti baik-baik, lalu jalan lagi: data tetap ada.
    // Berhenti baik-baik: port sudah bebas dan semua proses Java habis begitu stop() kembali.
    manager.stop(ID).await?;
    assert!(matches!(manager.status(ID).await?, EngineStatus::Stopped));
    assert!(
        wait_until_closed().await,
        "Elasticsearch still listens after stop"
    );
    start(&manager).await?;
    let objects = manager.browse_objects(ID, "", "").await?;
    assert_eq!(objects.first().map(|o| o.rows), Some(Some(30)));

    manager.shutdown().await?;
    assert!(
        wait_until_closed().await,
        "Elasticsearch left running after shutdown"
    );
    Ok(())
}
