//! Uji ujung ke ujung klien data SQL (PostgreSQL dan MariaDB) dengan server sungguhan: container,
//! objek, baris (halaman, filter, urutan), struktur, dan konsol. Mengunduh dan menjalankan server,
//! jadi dilewati secara bawaan.
//!
//! ```text
//! DBRUN_HOME=<folder uji> cargo test --test browse_sql_e2e -- --ignored --nocapture --test-threads=1
//! ```
//! Port memakai rentang 24xxx supaya tidak bentrok dengan `admin_e2e` (25xxx/23xxx). `DBRUN_HOME`
//! harus folder uji sendiri, bukan data pengguna.

use std::{net::TcpStream, num::NonZeroU16, time::Duration};

use dbrun::{
    core::{
        browse::{BrowseKind, BrowseObject, MAX_GRID_ROWS, RowRequest},
        config::{AppPaths, EngineId},
        engine::{EngineStatus, latest_stable},
        manager::DatabaseManager,
    },
    engines,
};

type Error = Box<dyn std::error::Error + Send + Sync>;

const DB: &str = "browse_e2e";
const TOTAL_ROWS: u64 = 1500;

fn port_of(id: EngineId) -> u16 {
    match id {
        EngineId::Postgres => 24432,
        EngineId::MariaDb => 24306,
        EngineId::MySql => 24307,
        other => unreachable!("{other:?} is not an SQL engine"),
    }
}

async fn wait_for_port(port: u16) -> bool {
    for _ in 0..120 {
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

async fn start(manager: &DatabaseManager, id: EngineId) -> Result<(), Error> {
    let release = latest_stable(engines::releases(id)).expect("catalog has a stable release");
    manager.install(id, release.version, &|_| {}).await?;
    manager
        .set_port(id, NonZeroU16::new(port_of(id)).unwrap())
        .await?;
    let status = manager.start(id).await?;
    assert!(
        matches!(status, EngineStatus::Running { .. }),
        "{id:?} did not start"
    );
    assert!(wait_for_port(port_of(id)).await, "{id:?} is not listening");
    Ok(())
}

/// Perbedaan sintaks antara kedua engine.
struct Flavor {
    id: EngineId,
    /// Perintah pembuat skema dan data awal (dijalankan lewat konsol).
    setup: Vec<String>,
    /// Isi kolom `note` baris 3 (backslash harus digandakan di MariaDB).
    backslash_literal: &'static str,
    /// Filter yang memuat titik koma di dalam string.
    semicolon_filter: &'static str,
}

fn flavor(id: EngineId) -> Flavor {
    let postgres = id == EngineId::Postgres;
    let (create, fill, backslash) = if postgres {
        (
            "CREATE TABLE parent (id integer PRIMARY KEY, name text UNIQUE);\n\
             CREATE TABLE items (id integer PRIMARY KEY, label text, note text, qty integer, \
                                 parent_id integer REFERENCES parent(id));\n\
             CREATE INDEX items_qty ON items (qty);",
            "INSERT INTO items SELECT g, 'row ' || g, NULL, g % 7, 1 FROM generate_series(6, 1500) g;",
            "back\\slash",
        )
    } else {
        (
            "CREATE TABLE parent (id int PRIMARY KEY, name varchar(50) UNIQUE);\n\
             CREATE TABLE items (id int PRIMARY KEY, label text, note text, qty int, parent_id int, \
                                 INDEX items_qty (qty), FOREIGN KEY (parent_id) REFERENCES parent(id));",
            if id == EngineId::MySql {
                // MySQL has no sequence tables; its recursive CTEs stop at 1000 rows by default.
                "SET SESSION cte_max_recursion_depth = 2000;\n\
                 INSERT INTO items WITH RECURSIVE s (n) AS (SELECT 6 UNION ALL SELECT n + 1 FROM s WHERE n < 1500) \
                 SELECT n, CONCAT('row ', n), NULL, n % 7, 1 FROM s;"
            } else {
                "INSERT INTO items SELECT seq, CONCAT('row ', seq), NULL, seq % 7, 1 FROM seq_6_to_1500;"
            },
            "back\\\\slash",
        )
    };
    let specials = format!(
        "INSERT INTO parent VALUES (1, 'first');\n\
         INSERT INTO items VALUES\n\
           (1, NULL, '', 1, 1),\n\
           (2, 'NULL', 'it''s \"quoted\"', 2, 1),\n\
           (3, 'line1\nline2\ttab', '{backslash}', 3, 1),\n\
           (4, 'h\u{e9}llo \u{65e5}\u{672c} \u{1f600}', 'a,b;c', 4, 1),\n\
           (5, ' ', '<b>&amp;</b>', 5, 1);\n\
         {fill}"
    );
    let mut setup = vec![create.to_owned(), specials];
    if postgres {
        setup.push("CREATE VIEW items_view AS SELECT id, label FROM items;".into());
        setup.push("CREATE MATERIALIZED VIEW items_mv AS SELECT id FROM items;".into());
        setup.push("CREATE SCHEMA other; CREATE TABLE other.thing (id integer, v text);".into());
        setup.push("INSERT INTO other.thing VALUES (1, 'x');".into());
        setup.push("CREATE TABLE a1b (id integer); CREATE TABLE a_b (id integer);".into());
        setup.push("ANALYZE items;".into());
    } else {
        setup.push("CREATE VIEW items_view AS SELECT id, label FROM items;".into());
        setup.push("CREATE TABLE a1b (id int); CREATE TABLE a_b (id int);".into());
        setup.push("ANALYZE TABLE items;".into());
    }
    Flavor {
        id,
        setup,
        backslash_literal: "back\\slash",
        semicolon_filter: "label = 'a;b -- c'",
    }
}

fn cell(row: &[Option<String>], index: usize) -> Option<&str> {
    row[index].as_deref()
}

fn table(name: &str) -> BrowseObject {
    BrowseObject {
        schema: None,
        name: name.into(),
        kind: "table".into(),
        rows: None,
    }
}

fn request(offset: u64, limit: u64, filter: &str, order: Option<(&str, bool)>) -> RowRequest {
    RowRequest {
        offset,
        limit,
        filter: filter.into(),
        order: order.map(|(column, descending)| (column.to_owned(), descending)),
    }
}

async fn exercise(manager: &DatabaseManager, flavor: &Flavor) -> Result<(), Error> {
    let id = flavor.id;
    let postgres = id == EngineId::Postgres;
    let features = manager
        .browse_features(id)
        .expect("engine has a data client");
    assert_eq!(features.kind, BrowseKind::Sql);
    assert!(features.console && features.containers && features.where_filter && features.sorting);

    // ---- Persiapan lewat konsol (sekaligus menguji perintah banyak-baris)
    manager.create_database(id, DB).await?;
    for statement in &flavor.setup {
        manager
            .run_console(id, DB, statement)
            .await
            .map_err(|error| format!("{statement}: {error}"))?;
    }

    // ---- Container
    let containers = manager.browse_containers(id).await?;
    let names: Vec<&str> = containers.iter().map(|c| c.name.as_str()).collect();
    assert!(names.contains(&DB), "{names:?}");
    assert!(
        containers
            .iter()
            .find(|c| c.name == DB)
            .unwrap()
            .detail
            .as_deref()
            .is_some_and(|d| !d.is_empty())
    );
    if postgres {
        assert!(names.contains(&"postgres"));
        assert!(
            !names.contains(&"template0") && !names.contains(&"template1"),
            "{names:?}"
        );
    } else {
        assert!(names.contains(&"mysql"), "{names:?}");
        for hidden in ["information_schema", "performance_schema", "sys"] {
            assert!(
                !names.contains(&hidden),
                "{hidden} must be hidden: {names:?}"
            );
        }
        assert_eq!(
            names.last(),
            Some(&"mysql"),
            "user databases come first: {names:?}"
        );
    }

    // ---- Objek
    let objects = manager.browse_objects(id, DB, "").await?;
    let find = |name: &str| {
        objects
            .iter()
            .find(|o| o.name == name)
            .unwrap_or_else(|| panic!("{name} missing: {objects:?}"))
    };
    assert_eq!(find("items").kind, "table");
    assert_eq!(find("items_view").kind, "view");
    assert_eq!(find("items_view").rows, None);
    if postgres {
        assert_eq!(find("items_mv").kind, "matview");
        assert_eq!(find("items").schema.as_deref(), Some("public"));
        assert_eq!(find("items").rows, Some(TOTAL_ROWS));
        let thing = find("thing");
        assert_eq!(thing.schema.as_deref(), Some("other"));
        assert_eq!(thing.display(), "other.thing");
        assert!(objects.iter().all(|o| !matches!(
            o.schema.as_deref(),
            Some("pg_catalog" | "information_schema")
        )));
        let keys: Vec<_> = objects
            .iter()
            .map(|o| (o.schema.clone(), o.name.clone()))
            .collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted, "ordered by schema, name");
    } else {
        assert_eq!(find("items").schema, None);
        assert!(
            find("items")
                .rows
                .is_some_and(|rows| (1000..=2500).contains(&rows)),
            "{:?}",
            find("items").rows
        );
    }
    let found = manager.browse_objects(id, DB, "ITEMS").await?;
    let found: Vec<&str> = found.iter().map(|o| o.name.as_str()).collect();
    assert!(
        found.contains(&"items") && found.contains(&"items_view") && !found.contains(&"parent"),
        "{found:?}"
    );
    let found = manager.browse_objects(id, DB, "a_b").await?;
    assert_eq!(
        found.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(),
        ["a_b"],
        "_ must not be a wildcard"
    );
    assert!(
        manager.browse_objects(id, DB, "%").await?.is_empty(),
        "% must not be a wildcard"
    );
    assert!(
        manager
            .browse_objects(id, DB, "no such thing")
            .await?
            .is_empty()
    );
    assert!(
        manager
            .browse_objects(id, DB, "it's \"x\" \\ ;")
            .await?
            .is_empty(),
        "quotes in the search are safe"
    );

    // ---- Baris: nilai sulit
    let items = find("items").clone();
    let first = manager
        .browse_rows(id, DB, &items, &request(0, 100, "", Some(("id", false))))
        .await?;
    assert_eq!(first.columns, ["id", "label", "note", "qty", "parent_id"]);
    assert_eq!(first.rows.len(), 100);
    assert_eq!(first.total, Some(TOTAL_ROWS));
    assert!(!first.truncated);
    assert_eq!(
        first.rows[0][..3],
        [Some("1".into()), None, Some("".into())],
        "NULL differs from empty string"
    );
    assert_eq!(
        cell(&first.rows[1], 1),
        Some("NULL"),
        "the text NULL is not NULL"
    );
    assert_eq!(cell(&first.rows[1], 2), Some("it's \"quoted\""));
    assert_eq!(
        cell(&first.rows[2], 1),
        Some("line1\nline2\ttab"),
        "newline and tab survive"
    );
    assert_eq!(cell(&first.rows[2], 2), Some(flavor.backslash_literal));
    assert_eq!(
        cell(&first.rows[3], 1),
        Some("h\u{e9}llo \u{65e5}\u{672c} \u{1f600}"),
        "unicode survives"
    );
    assert_eq!(cell(&first.rows[3], 2), Some("a,b;c"));
    assert_eq!(cell(&first.rows[4], 1), Some(" "));
    assert_eq!(cell(&first.rows[4], 2), Some("<b>&amp;</b>"));

    // ---- Baris: halaman, batas, urutan, filter
    let page = manager
        .browse_rows(id, DB, &items, &request(100, 100, "", Some(("id", false))))
        .await?;
    assert_eq!(cell(&page.rows[0], 0), Some("101"));
    let last = manager
        .browse_rows(id, DB, &items, &request(1450, 100, "", Some(("id", false))))
        .await?;
    assert_eq!(last.rows.len(), 50);
    assert_eq!(cell(last.rows.last().unwrap(), 0), Some("1500"));
    let beyond = manager
        .browse_rows(id, DB, &items, &request(5000, 100, "", Some(("id", false))))
        .await?;
    assert!(beyond.rows.is_empty());
    assert_eq!(
        beyond.columns.len(),
        5,
        "an empty page still has its columns"
    );
    let clamped = manager
        .browse_rows(
            id,
            DB,
            &items,
            &request(0, 100_000, "", Some(("id", false))),
        )
        .await?;
    assert_eq!(
        clamped.rows.len(),
        MAX_GRID_ROWS,
        "limit is clamped to the grid maximum"
    );
    let at_least_one = manager
        .browse_rows(id, DB, &items, &request(0, 0, "", Some(("id", false))))
        .await?;
    assert_eq!(at_least_one.rows.len(), 1);
    let desc = manager
        .browse_rows(id, DB, &items, &request(0, 3, "", Some(("id", true))))
        .await?;
    assert_eq!(
        desc.rows
            .iter()
            .map(|r| cell(r, 0).unwrap())
            .collect::<Vec<_>>(),
        ["1500", "1499", "1498"]
    );
    let by_label = manager
        .browse_rows(
            id,
            DB,
            &items,
            &request(0, 2, "label IS NOT NULL", Some(("label", false))),
        )
        .await?;
    assert_eq!(
        cell(&by_label.rows[0], 1),
        Some(" "),
        "ordering by a column works"
    );

    let expected = manager
        .run_console(
            id,
            DB,
            "SELECT COUNT(*) FROM items WHERE qty = 3 AND label LIKE 'row%'",
        )
        .await?;
    let expected: u64 = cell(&expected.rows[0], 0).unwrap().parse()?;
    let filtered = manager
        .browse_rows(
            id,
            DB,
            &items,
            &request(0, 50, "qty = 3 AND label LIKE 'row%'", Some(("id", false))),
        )
        .await?;
    assert_eq!(filtered.total, Some(expected));
    assert!(filtered.rows.iter().all(|r| cell(r, 3) == Some("3")));
    let none = manager
        .browse_rows(id, DB, &items, &request(0, 50, "id < 0", None))
        .await?;
    assert!(none.rows.is_empty() && none.total == Some(0) && none.columns.len() == 5);
    let blank = manager
        .browse_rows(id, DB, &items, &request(0, 5, "  \n ", None))
        .await?;
    assert_eq!(
        blank.total,
        Some(TOTAL_ROWS),
        "a blank filter means no filter"
    );
    let quoted = manager
        .browse_rows(
            id,
            DB,
            &items,
            &request(0, 5, flavor.semicolon_filter, None),
        )
        .await?;
    assert!(quoted.rows.is_empty() && quoted.total == Some(0));
    for bad in [
        "1=1; DROP TABLE items",
        "id = 1 -- x",
        "id = 1 /* x */",
        "id = 'open",
    ] {
        assert!(
            manager
                .browse_rows(id, DB, &items, &request(0, 5, bad, None))
                .await
                .is_err(),
            "{bad}"
        );
    }
    assert!(
        manager
            .browse_rows(id, DB, &items, &request(0, 5, "nope = 1", None))
            .await
            .is_err(),
        "server errors surface"
    );
    assert!(
        manager
            .browse_rows(id, DB, &items, &request(0, 5, "", Some(("nope", false))))
            .await
            .is_err()
    );
    let still = manager
        .run_console(id, DB, "SELECT COUNT(*) FROM items")
        .await?;
    assert_eq!(
        cell(&still.rows[0], 0),
        Some("1500"),
        "browsing never changes data"
    );
    let view = manager
        .browse_rows(
            id,
            DB,
            &find("items_view").clone(),
            &request(0, 10, "id > 2", Some(("id", false))),
        )
        .await?;
    assert_eq!(view.columns, ["id", "label"]);
    assert_eq!(view.total, Some(TOTAL_ROWS - 2));
    if postgres {
        let thing = manager
            .browse_rows(id, DB, &find("thing").clone(), &request(0, 10, "", None))
            .await?;
        assert_eq!(
            thing.rows,
            vec![vec![Some("1".to_owned()), Some("x".to_owned())]]
        );
    }

    // ---- Struktur
    let structure = manager.browse_structure(id, DB, &items).await?;
    assert_eq!(structure.columns.len(), 5);
    assert_eq!(structure.rows.len(), 5);
    let key_of = |name: &str| {
        let row = structure
            .rows
            .iter()
            .find(|r| cell(r, 0) == Some(name))
            .unwrap_or_else(|| panic!("{name}"));
        cell(row, 4).unwrap_or("").to_owned()
    };
    assert!(key_of("id").contains("PRIMARY KEY"), "{}", key_of("id"));
    assert!(key_of("qty").contains("INDEX"), "{}", key_of("qty"));
    assert!(
        key_of("parent_id").contains("FOREIGN KEY") && key_of("parent_id").contains("parent(id)"),
        "{}",
        key_of("parent_id")
    );
    assert_eq!(key_of("label"), "");
    let id_row = structure
        .rows
        .iter()
        .find(|r| cell(r, 0) == Some("id"))
        .unwrap();
    assert!(cell(id_row, 1).unwrap().contains("int"));
    assert_eq!(cell(id_row, 2), Some("NO"));
    let label_row = structure
        .rows
        .iter()
        .find(|r| cell(r, 0) == Some("label"))
        .unwrap();
    assert_eq!(cell(label_row, 2), Some("YES"));
    let parent = manager.browse_structure(id, DB, &table("parent")).await?;
    let name_row = parent
        .rows
        .iter()
        .find(|r| cell(r, 0) == Some("name"))
        .unwrap();
    assert!(
        cell(name_row, 4).unwrap().contains("UNIQUE"),
        "{:?}",
        name_row
    );

    // ---- Konsol
    let select = manager
        .run_console(id, DB, "SELECT NULL AS a, '' AS b, 'x' AS c")
        .await?;
    assert_eq!(select.columns, ["a", "b", "c"]);
    assert_eq!(
        select.rows,
        vec![vec![None, Some("".to_owned()), Some("x".to_owned())]]
    );
    assert!(select.message.is_none());
    let insert = manager
        .run_console(id, DB, "INSERT INTO a1b VALUES (1)")
        .await?;
    assert_eq!(insert.message.as_deref(), Some("1 row affected"));
    assert!(insert.rows.is_empty());
    let update = manager
        .run_console(id, DB, "UPDATE items SET qty = qty + 1000 WHERE id <= 3;")
        .await?;
    assert_eq!(update.message.as_deref(), Some("3 rows affected"));
    let noop = manager
        .run_console(id, DB, "UPDATE items SET qty = 0 WHERE id < 0")
        .await?;
    assert_eq!(noop.message.as_deref(), Some("0 rows affected"));
    let ddl = manager
        .run_console(id, DB, "CREATE TABLE made (id integer)")
        .await?;
    assert!(
        ddl.message.is_some() && ddl.rows.is_empty(),
        "{:?}",
        ddl.message
    );
    let multi = manager
        .run_console(
            id,
            DB,
            "SELECT 1 AS first_one; -- comment ;\nSELECT 2 AS second_one;",
        )
        .await?;
    assert_eq!(multi.columns, ["second_one"], "the last result is shown");
    let mixed = manager
        .run_console(id, DB, "INSERT INTO made VALUES (7); SELECT id FROM made")
        .await?;
    assert_eq!(mixed.rows, vec![vec![Some("7".to_owned())]]);
    let no_semicolon = manager
        .run_console(id, DB, "SELECT 5 AS five -- trailing comment")
        .await?;
    assert_eq!(no_semicolon.rows, vec![vec![Some("5".to_owned())]]);
    let empty = manager
        .run_console(id, DB, "SELECT id FROM made WHERE id < 0")
        .await?;
    assert!(empty.rows.is_empty());
    let other_db = manager
        .run_console(
            id,
            if postgres { "postgres" } else { "mysql" },
            "SELECT 1 AS n",
        )
        .await?;
    assert_eq!(other_db.rows.len(), 1);

    // Galat: perintah mana pun, tanpa awalan klien, dan perintah sesudahnya tidak berjalan.
    let syntax = manager
        .run_console(id, DB, "SELEC 1")
        .await
        .unwrap_err()
        .to_string();
    assert!(syntax.to_lowercase().contains("syntax"), "{syntax}");
    assert!(
        !syntax.contains("psql:") && !syntax.contains("ssl-verify"),
        "{syntax}"
    );
    let second = manager
        .run_console(
            id,
            DB,
            "SELECT 1; SELECT * FROM no_such_table; INSERT INTO made VALUES (99)",
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(second.contains("no_such_table"), "{second}");
    let made = manager
        .run_console(id, DB, "SELECT COUNT(*) FROM made WHERE id = 99")
        .await?;
    assert_eq!(
        cell(&made.rows[0], 0),
        Some("0"),
        "execution stops at the first error"
    );
    assert!(manager.run_console(id, DB, "").await.is_err());
    assert!(manager.run_console(id, DB, "   \n").await.is_err());
    assert!(manager.run_console(id, DB, "\\! echo hi").await.is_err());
    assert!(manager.run_console(id, DB, "SELECT 1 \\g").await.is_err());
    assert!(
        manager
            .run_console(id, "no_such_db", "SELECT 1")
            .await
            .is_err()
    );

    // Hasil besar: dipotong di MAX_GRID_ROWS baris.
    let big = if postgres {
        "SELECT g, repeat('x', 100) AS pad FROM generate_series(1, 5000) g"
    } else if id == EngineId::MySql {
        "SET SESSION cte_max_recursion_depth = 6000;\n\
         WITH RECURSIVE s (seq) AS (SELECT 1 UNION ALL SELECT seq + 1 FROM s WHERE seq < 5000) \
         SELECT seq, REPEAT('x', 100) AS pad FROM s"
    } else {
        "SELECT seq, REPEAT('x', 100) AS pad FROM seq_1_to_5000"
    };
    let big = manager.run_console(id, DB, big).await?;
    assert_eq!(big.rows.len(), MAX_GRID_ROWS);
    assert!(big.truncated);
    // Keluaran mentah melewati MAX_OUTPUT_BYTES: klien dihentikan, hasil sebagian ditandai terpotong.
    let huge = if postgres {
        "SELECT repeat('x', 1000000) AS pad FROM generate_series(1, 40)"
    } else if id == EngineId::MySql {
        "WITH RECURSIVE s (seq) AS (SELECT 1 UNION ALL SELECT seq + 1 FROM s WHERE seq < 40) \
         SELECT REPEAT('x', 1000000) AS pad FROM s"
    } else {
        "SELECT REPEAT('x', 1000000) AS pad FROM seq_1_to_40"
    };
    let started = std::time::Instant::now();
    let huge = manager.run_console(id, DB, huge).await?;
    assert!(
        huge.truncated && !huge.rows.is_empty() && huge.rows.len() < 40,
        "{} rows",
        huge.rows.len()
    );
    assert!(started.elapsed() < Duration::from_secs(25));

    // Batas waktu: bila pengguna mematikan batas server, klien dihentikan pada 30 detik.
    let sleeper = if postgres {
        "SET statement_timeout = 0; SELECT pg_sleep(100)"
    } else if id == EngineId::MySql {
        "SET max_execution_time = 0; SELECT SLEEP(100)"
    } else {
        "SET max_statement_time = 0; SELECT SLEEP(100)"
    };
    let started = std::time::Instant::now();
    let timeout = manager
        .run_console(id, DB, sleeper)
        .await
        .unwrap_err()
        .to_string();
    assert!(timeout.contains("timed out after 30 seconds"), "{timeout}");
    assert!(started.elapsed() < Duration::from_secs(40));
    // Dan batas server menyela perintah lambat lebih awal dengan pesan servernya.
    let slow = if postgres {
        "SELECT pg_sleep(100)"
    } else if id == EngineId::MySql {
        // MySQL's SLEEP() reports an interruption as a result, not as an error, and COUNT(*)
        // over a cross join is not evaluated row by row.
        "SELECT SUM(a.id * b.id * c.id) FROM items a, items b, items c"
    } else {
        "SELECT SLEEP(100)"
    };
    let canceled = manager.run_console(id, DB, slow).await;
    assert!(
        canceled.is_err(),
        "the server-side limit stops slow statements"
    );
    // Klien tetap berfungsi sesudahnya.
    assert_eq!(
        manager
            .run_console(id, DB, "SELECT 1 AS n")
            .await?
            .rows
            .len(),
        1
    );
    Ok(())
}

async fn run(id: EngineId) -> Result<(), Error> {
    let manager = manager().await?;
    start(&manager, id).await?;
    let result = exercise(&manager, &flavor(id)).await;
    let _ = manager.drop_database(id, DB).await;
    manager.stop(id).await?;
    result
}

#[tokio::test]
#[ignore = "downloads and runs a real PostgreSQL server"]
async fn postgres_data_client() -> Result<(), Error> {
    run(EngineId::Postgres).await
}

#[tokio::test]
#[ignore = "downloads and runs a real MariaDB server"]
async fn mariadb_data_client() -> Result<(), Error> {
    run(EngineId::MariaDb).await
}

#[tokio::test]
#[ignore = "downloads and runs a real MySQL server"]
async fn mysql_data_client() -> Result<(), Error> {
    run(EngineId::MySql).await
}
