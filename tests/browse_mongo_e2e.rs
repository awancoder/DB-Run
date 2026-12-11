//! Uji ujung ke ujung klien data bawaan MongoDB dengan `mongod` sungguhan.
//! Mengunduh (bila belum ada) dan menjalankan server, jadi dilewati secara bawaan.
//!
//! ```text
//! DBRUN_HOME=<folder uji> cargo test --test browse_mongo_e2e -- --ignored --nocapture --test-threads=1
//! ```
//! `DBRUN_HOME` harus folder uji sendiri, bukan data pengguna. Untuk menghindari unduhan besar,
//! salin `mongod.exe` ke `<DBRUN_HOME>/data/binaries/mongodb-<versi>/bin/` lebih dahulu.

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

const PORT: u16 = 26517;
const ID: EngineId = EngineId::MongoDb;

async fn wait_for_port(port: u16) -> bool {
    for _ in 0..90 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    false
}

fn object(name: &str, kind: &str) -> BrowseObject {
    BrowseObject {
        schema: None,
        name: name.to_owned(),
        kind: kind.to_owned(),
        rows: None,
    }
}

fn cell(grid: &Grid, row: usize, column: &str) -> String {
    let index = grid
        .columns
        .iter()
        .position(|c| c == column)
        .unwrap_or_else(|| panic!("no column {column}: {:?}", grid.columns));
    grid.rows[row][index]
        .clone()
        .unwrap_or_else(|| "<NULL>".to_owned())
}

fn property(grid: &Grid, name: &str) -> Option<String> {
    grid.rows
        .iter()
        .find(|row| row[0].as_deref() == Some(name))
        .and_then(|row| row[1].clone())
}

async fn console(manager: &DatabaseManager, db: &str, input: &str) -> Result<Grid, Error> {
    manager.run_console(ID, db, input).await
}

fn request(filter: &str, order: Option<(&str, bool)>, offset: u64, limit: u64) -> RowRequest {
    RowRequest {
        offset,
        limit,
        filter: filter.to_owned(),
        order: order.map(|(column, descending)| (column.to_owned(), descending)),
    }
}

#[tokio::test]
#[ignore = "runs a real mongod"]
async fn mongo_browse_and_console() -> Result<(), Error> {
    assert!(
        std::env::var_os("DBRUN_HOME").is_some(),
        "set DBRUN_HOME to a scratch folder"
    );
    let manager = DatabaseManager::load(AppPaths::discover()?, engines::registered())?;
    let release = latest_stable(engines::releases(ID)).expect("catalog has a stable release");
    manager.install(ID, release.version, &|_| {}).await?;
    manager.set_port(ID, NonZeroU16::new(PORT).unwrap()).await?;
    let EngineStatus::Running { pid } = manager.start(ID).await? else {
        panic!("mongod did not start");
    };
    assert!(wait_for_port(PORT).await, "mongod is not listening");

    let result = checks(&manager).await;
    // `manager.stop` menjalankan ulang exe saat ini sebagai pembantu; exe tes tidak mengenalnya.
    let _ = std::process::Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .output();
    result
}

fn lap(started: &std::time::Instant, what: &str) {
    println!("[{:>6.1}s] {what}", started.elapsed().as_secs_f64());
}

async fn checks(manager: &DatabaseManager) -> Result<(), Error> {
    let started = std::time::Instant::now();
    let features = manager
        .browse_features(ID)
        .expect("mongodb has a data client");
    assert!(features.console && features.containers && features.where_filter && features.sorting);

    // Server baru: hanya database sistem.
    let names: Vec<String> = manager
        .browse_containers(ID)
        .await?
        .into_iter()
        .map(|c| c.name)
        .collect();
    assert!(names.contains(&"admin".to_owned()), "{names:?}");

    // Isi data lewat konsol: JSON dan gaya shell.
    console(manager, "shop", r#"db.users.insertMany([
        {_id: 1, name: "Ana", age: 31, tags: ["a", "b"], address: {city: "Bandung"}, joined: ISODate("2024-05-01T10:00:00Z")},
        {_id: 2, name: "Budi", age: 25, address: {city: "Jakarta"}},
        {_id: 3, name: "Citra", age: 40, score: 9.5, active: true},
        {_id: 4, name: "Dewi", age: null}
    ])"#)
    .await?;
    console(manager, "shop", r#"{"insert": "orders", "documents": [{"_id": {"$oid": "0102030405060708090a0b0c"}, "total": {"$numberLong": "5000000000"}}]}"#).await?;
    let bulk: Vec<String> = (0..2500)
        .map(|i| format!("{{_id: {i}, n: {i}, even: {}}}", i % 2 == 0))
        .collect();
    console(
        manager,
        "shop",
        &format!("db.bulk.insertMany([{}])", bulk.join(",")),
    )
    .await?;
    console(manager, "blog", "db.posts.insertOne({title: 'hi'})").await?;
    console(manager, "shop", "db.createCollection('empty')").await?;

    lap(&started, "seeded");
    // Container.
    let containers = manager.browse_containers(ID).await?;
    let names: Vec<&str> = containers.iter().map(|c| c.name.as_str()).collect();
    assert!(
        names.contains(&"shop") && names.contains(&"blog"),
        "{names:?}"
    );
    assert!(
        containers
            .iter()
            .find(|c| c.name == "shop")
            .unwrap()
            .detail
            .is_some()
    );

    // Objek: terurut, ada hitungan, tanpa koleksi sistem; pencarian tidak peka huruf besar.
    let objects = manager.browse_objects(ID, "shop", "").await?;
    let listed: Vec<(&str, Option<u64>)> =
        objects.iter().map(|o| (o.name.as_str(), o.rows)).collect();
    assert_eq!(
        listed,
        [
            ("bulk", Some(2500)),
            ("empty", Some(0)),
            ("orders", Some(1)),
            ("users", Some(4))
        ]
    );
    assert_eq!(manager.browse_objects(ID, "shop", "USE").await?.len(), 1);
    assert!(manager.browse_objects(ID, "", "").await.is_err());

    lap(&started, "objects");
    // Baris: `_id` di depan, nilai terbentuk dari tipe BSON.
    let users = object("users", "collection");
    let grid = manager
        .browse_rows(ID, "shop", &users, &request("", None, 0, 100))
        .await?;
    assert_eq!(grid.columns[0], "_id");
    assert_eq!(grid.total, Some(4));
    assert_eq!(grid.rows.len(), 4);
    assert_eq!(cell(&grid, 0, "name"), "Ana");
    assert_eq!(cell(&grid, 0, "tags"), r#"["a","b"]"#);
    assert_eq!(cell(&grid, 0, "address"), r#"{"city":"Bandung"}"#);
    assert_eq!(cell(&grid, 0, "joined"), "2024-05-01T10:00:00.000Z");
    assert_eq!(cell(&grid, 1, "tags"), "<NULL>", "missing field is NULL");
    assert_eq!(cell(&grid, 2, "score"), "9.5");
    assert_eq!(cell(&grid, 2, "active"), "true");
    assert_eq!(cell(&grid, 3, "age"), "null");

    lap(&started, "rows");
    // Filter gaya shell dan JSON ketat, sort, paginasi.
    let grid = manager
        .browse_rows(
            ID,
            "shop",
            &users,
            &request("{age: {$gte: 30}}", None, 0, 100),
        )
        .await?;
    assert_eq!((grid.rows.len(), grid.total), (2, Some(2)));
    let grid = manager
        .browse_rows(
            ID,
            "shop",
            &users,
            &request(r#"{"address.city": "Jakarta"}"#, None, 0, 100),
        )
        .await?;
    assert_eq!(cell(&grid, 0, "name"), "Budi");
    let grid = manager
        .browse_rows(ID, "shop", &users, &request("{name: /^c/i}", None, 0, 100))
        .await?;
    assert_eq!(cell(&grid, 0, "name"), "Citra");
    let grid = manager
        .browse_rows(
            ID,
            "shop",
            &users,
            &request("{_id: {$in: [1, 2, 3]}}", Some(("age", true)), 0, 100),
        )
        .await?;
    let ages: Vec<String> = (0..3).map(|i| cell(&grid, i, "age")).collect();
    assert_eq!(ages, ["40", "31", "25"]);
    let grid = manager
        .browse_rows(ID, "shop", &users, &request("", Some(("_id", true)), 1, 2))
        .await?;
    assert_eq!(
        (cell(&grid, 0, "_id"), cell(&grid, 1, "_id"), grid.total),
        ("3".into(), "2".into(), Some(4))
    );
    let error = manager
        .browse_rows(ID, "shop", &users, &request("{age: ", None, 0, 10))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("filter"), "{error}");
    let error = manager
        .browse_rows(
            ID,
            "shop",
            &users,
            &request(r#"{"$bogus": 1}"#, None, 0, 10),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("bogus"), "{error}");

    // Tipe lain: ObjectId, Int64.
    let grid = manager
        .browse_rows(
            ID,
            "shop",
            &object("orders", "collection"),
            &request("", None, 0, 10),
        )
        .await?;
    assert_eq!(cell(&grid, 0, "_id"), "0102030405060708090a0b0c");
    assert_eq!(cell(&grid, 0, "total"), "5000000000");
    let grid = manager
        .browse_rows(
            ID,
            "shop",
            &object("orders", "collection"),
            &request(
                r#"{_id: ObjectId("0102030405060708090a0b0c")}"#,
                None,
                0,
                10,
            ),
        )
        .await?;
    assert_eq!(grid.rows.len(), 1);

    lap(&started, "filters");
    // Koleksi besar: halaman 0 / tengah / akhir / lewat akhir, dan batas jumlah baris.
    let bulk = object("bulk", "collection");
    let grid = manager
        .browse_rows(ID, "shop", &bulk, &request("", Some(("n", false)), 0, 1000))
        .await?;
    assert_eq!((grid.rows.len(), grid.total), (1000, Some(2500)));
    assert_eq!(cell(&grid, 999, "n"), "999");
    let grid = manager
        .browse_rows(
            ID,
            "shop",
            &bulk,
            &request("", Some(("n", false)), 2400, 1000),
        )
        .await?;
    assert_eq!(
        (grid.rows.len(), cell(&grid, 0, "n"), cell(&grid, 99, "n")),
        (100, "2400".into(), "2499".into())
    );
    let grid = manager
        .browse_rows(ID, "shop", &bulk, &request("", None, 2500, 10))
        .await?;
    assert!(grid.rows.is_empty());
    let grid = manager
        .browse_rows(ID, "shop", &bulk, &request("{even: true}", None, 0, 5000))
        .await?;
    assert_eq!(
        (grid.rows.len(), grid.total),
        (1000, Some(1250)),
        "limit is capped at 1000"
    );
    let grid = manager
        .browse_rows(
            ID,
            "shop",
            &object("empty", "collection"),
            &request("", None, 0, 100),
        )
        .await?;
    assert!(grid.rows.is_empty());

    lap(&started, "big collection");
    // Struktur: statistik, indeks, skema hasil sampel.
    console(
        manager,
        "shop",
        "db.users.createIndex({name: 1}, {unique: true})",
    )
    .await?;
    let grid = manager.browse_structure(ID, "shop", &users).await?;
    assert_eq!(grid.columns, ["Property", "Value"]);
    assert_eq!(property(&grid, "Documents").as_deref(), Some("4"));
    assert!(property(&grid, "Data size").is_some());
    assert_eq!(
        property(&grid, "Index _id_").as_deref(),
        Some(r#"{"_id":1}"#)
    );
    assert_eq!(
        property(&grid, "Index name_1").as_deref(),
        Some(r#"{"name":1}, unique"#)
    );
    assert_eq!(property(&grid, "Field name").as_deref(), Some("string"));
    assert_eq!(
        property(&grid, "Field score").as_deref(),
        Some("double (1 of 4 sampled)")
    );
    assert_eq!(property(&grid, "Field age").as_deref(), Some("int, null"));

    lap(&started, "structure");
    // Konsol: JSON, shell, rantai, agregasi, distinct, hitung.
    let grid = console(
        manager,
        "shop",
        r#"{"find": "users", "filter": {"age": {"$lt": 35}}, "sort": {"age": 1}}"#,
    )
    .await?;
    assert_eq!(
        (grid.rows.len(), cell(&grid, 0, "name")),
        (2, "Budi".into())
    );
    let grid = console(
        manager,
        "shop",
        "db.users.find({}, {name: 1}).sort({_id: -1}).limit(2)",
    )
    .await?;
    assert_eq!(grid.columns, ["_id", "name"]);
    assert_eq!(
        (grid.rows.len(), cell(&grid, 0, "name")),
        (2, "Dewi".into())
    );
    let grid = console(manager, "shop", "db.users.aggregate([{$match: {age: {$gt: 0}}}, {$group: {_id: null, total: {$sum: '$age'}}}])").await?;
    assert_eq!(cell(&grid, 0, "total"), "96");
    let grid = console(
        manager,
        "shop",
        "db.users.distinct('name', {age: {$gt: 30}})",
    )
    .await?;
    assert_eq!(grid.rows, [[Some("Ana".into())], [Some("Citra".into())]]);
    let grid = console(manager, "shop", "db.bulk.countDocuments({even: true})").await?;
    assert_eq!(cell(&grid, 0, "Value"), "1250");
    let grid = console(manager, "shop", "db.bulk.find().limit(5000)").await?;
    assert_eq!(grid.rows.len(), 1000);
    assert!(
        grid.truncated,
        "more documents remain beyond the 1000 row cap"
    );
    let grid = console(manager, "shop", "show collections").await?;
    assert_eq!(grid.rows.len(), 4);
    let grid = console(manager, "shop", "show dbs").await?;
    assert!(
        grid.rows
            .iter()
            .any(|row| row[0].as_deref() == Some("shop"))
    );
    let grid = console(manager, "shop", "db.stats()").await?;
    assert!(property(&grid, "collections").is_some());
    let grid = console(manager, "shop", "db.users.find({name: 'nobody'})").await?;
    assert!(grid.rows.is_empty() && grid.message.is_some());

    lap(&started, "console reads");
    // Menulis lewat konsol.
    let grid = console(
        manager,
        "shop",
        "db.users.updateOne({_id: 4}, {$set: {age: 22}})",
    )
    .await?;
    assert_eq!(property(&grid, "nModified").as_deref(), Some("1"));
    let grid = console(manager, "shop", "db.users.deleteMany({age: {$lt: 24}})").await?;
    assert_eq!(property(&grid, "n").as_deref(), Some("1"));
    let grid = manager
        .browse_rows(ID, "shop", &users, &request("", None, 0, 100))
        .await?;
    assert_eq!(grid.rows.len(), 3);
    console(manager, "shop", "db.empty.drop()").await?;
    assert_eq!(manager.browse_objects(ID, "shop", "").await?.len(), 3);

    lap(&started, "writes");
    // Galat: perintah salah, sintaks salah, pelanggaran indeks unik.
    for bad in [
        "",
        "   ",
        "select 1",
        "{}",
        "db.users.find(",
        "db.users.explode()",
        "{\"nope\": 1}",
        "use shop",
    ] {
        assert!(console(manager, "shop", bad).await.is_err(), "{bad:?}");
    }
    let error = console(manager, "shop", "db.users.insertOne({_id: 1})").await?;
    assert!(
        property(&error, "writeErrors").is_some(),
        "duplicate key is reported in the reply: {:?}",
        error.rows
    );
    assert!(console(manager, "", "db.users.find()").await.is_err());
    Ok(())
}
