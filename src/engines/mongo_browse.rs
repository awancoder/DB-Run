//! Klien data bawaan MongoDB: database -> koleksi -> dokumen, dengan konsol perintah.
//!
//! Dokumen ditampilkan sebagai tabel: kolom = field tingkat atas (dengan `_id` di depan), sel =
//! nilai skalar polos atau JSON satu baris untuk dokumen/array. Panel detail di UI menampilkan
//! nilai lengkap sebagai JSON yang dirapikan.

use tokio::net::TcpStream;

use crate::{
    core::{
        browse::{BrowseObject, Container, Grid, MAX_GRID_ROWS, RowRequest},
        config::InstanceConfig,
        engine::EngineResult,
    },
    i18n::t,
};

use super::{
    mongo_bson::{self as bson, Bson, Doc},
    mongo_client::{self, Connection},
    sqlgrid::human_size,
};

type Conn = Connection<TcpStream>;

/// Koleksi dengan jumlah dokumen yang dihitung per daftar (sisanya tanpa hitungan).
const COUNT_LIMIT: usize = 400;
/// Jumlah dokumen yang disampel untuk menyimpulkan skema pada tab Struktur.
const SAMPLE_SIZE: i64 = 100;
/// Batas kolom tabel hasil.
const MAX_COLUMNS: usize = 100;
/// Batas teks satu sel.
const MAX_CELL_BYTES: usize = 64 * 1024;
/// Jumlah dokumen bawaan pada `find` di konsol bila tidak ada `limit`.
const CONSOLE_LIMIT: i64 = 100;
const QUERY_MAX_MS: i64 = 20_000;
const COUNT_MAX_MS: i64 = 5_000;

async fn open(config: &InstanceConfig) -> EngineResult<Conn> {
    mongo_client::connect(config).await
}

fn need_database(container: &str) -> EngineResult<&str> {
    let name = container.trim();
    if name.is_empty() {
        return Err(t("Select a database first").into());
    }
    Ok(name)
}

// ---- Daftar database dan koleksi --------------------------------------------------------------

pub(super) async fn containers(config: &InstanceConfig) -> EngineResult<Vec<Container>> {
    let mut conn = open(config).await?;
    let reply = conn
        .command("admin", Doc::new().with("listDatabases", 1))
        .await?;
    let mut list: Vec<Container> = reply
        .get_array("databases")
        .unwrap_or(&[])
        .iter()
        .filter_map(Bson::as_doc)
        .filter_map(|database| {
            let name = database.get_str("name")?.to_owned();
            let size = database
                .get("sizeOnDisk")
                .and_then(Bson::as_i64)
                .and_then(|s| u64::try_from(s).ok());
            Some(Container {
                name,
                detail: size.map(human_size),
            })
        })
        .collect();
    // Server baru belum punya database pengguna; `test` (bawaan mongosh) selalu bisa dipilih
    // supaya data pertama bisa dibuat lewat konsol.
    if !list.iter().any(|container| container.name == "test") {
        list.push(Container {
            name: "test".to_owned(),
            detail: None,
        });
    }
    list.sort_by_key(|item| item.name.to_lowercase());
    Ok(list)
}

pub(super) async fn objects(
    config: &InstanceConfig,
    container: &str,
    search: &str,
) -> EngineResult<Vec<BrowseObject>> {
    let database = need_database(container)?;
    let mut conn = open(config).await?;
    let reply = conn
        .command(
            database,
            Doc::new()
                .with("listCollections", 1)
                .with("cursor", Doc::new().with("batchSize", 1000)),
        )
        .await?;
    let (docs, _) = conn
        .collect(database, "$cmd.listCollections", &reply, usize::MAX)
        .await?;
    let mut list = collections(&docs, search);
    for object in list
        .iter_mut()
        .take(COUNT_LIMIT)
        .filter(|o| o.kind != "view")
    {
        object.rows = count(&mut conn, database, &object.name, &Doc::new(), COUNT_MAX_MS).await;
    }
    Ok(list)
}

/// Dokumen `listCollections` -> objek, tanpa koleksi sistem, terurut, difilter oleh `search`.
fn collections(docs: &[Doc], search: &str) -> Vec<BrowseObject> {
    let needle = search.trim().to_lowercase();
    let mut list: Vec<BrowseObject> = docs
        .iter()
        .filter_map(|doc| {
            let name = doc.get_str("name")?;
            if name.starts_with("system.")
                || (!needle.is_empty() && !name.to_lowercase().contains(&needle))
            {
                return None;
            }
            Some(BrowseObject {
                schema: None,
                name: name.to_owned(),
                kind: match doc.get_str("type") {
                    Some("view") => "view",
                    Some("timeseries") => "timeseries",
                    _ => "collection",
                }
                .to_owned(),
                rows: None,
            })
        })
        .collect();
    list.sort_by_key(|item| item.name.to_lowercase());
    list
}

/// Jumlah dokumen yang cocok; `None` bila gagal atau terlalu lama.
async fn count(
    conn: &mut Conn,
    database: &str,
    collection: &str,
    filter: &Doc,
    max_ms: i64,
) -> Option<u64> {
    let reply = conn
        .command(
            database,
            Doc::new()
                .with("count", collection)
                .with("query", filter.clone())
                .with("maxTimeMS", max_ms),
        )
        .await
        .ok()?;
    reply
        .get("n")
        .and_then(Bson::as_i64)
        .and_then(|n| u64::try_from(n).ok())
}

// ---- Baris (dokumen) -----------------------------------------------------------------------------

fn parse_filter(text: &str) -> EngineResult<Doc> {
    if text.trim().is_empty() {
        return Ok(Doc::new());
    }
    // Kurung kurawal luar boleh dihilangkan: `age: {$gt: 18}` sama dengan `{age: {$gt: 18}}`.
    let trimmed = text.trim();
    let wrapped;
    let source = if trimmed.starts_with('{') {
        trimmed
    } else {
        wrapped = format!("{{{trimmed}}}");
        &wrapped
    };
    bson::parse_document(source)
        .map_err(|error| crate::tf!("Invalid filter: {error}", error = error).into())
}

pub(super) async fn rows(
    config: &InstanceConfig,
    container: &str,
    object: &BrowseObject,
    request: &RowRequest,
) -> EngineResult<Grid> {
    let database = need_database(container)?;
    let filter = parse_filter(&request.filter)?;
    let limit = i64::try_from(request.limit)
        .unwrap_or(i64::MAX)
        .clamp(1, MAX_GRID_ROWS as i64);
    let skip = i64::try_from(request.offset).unwrap_or(i64::MAX);
    let mut conn = open(config).await?;

    let mut command = Doc::new()
        .with("find", object.name.as_str())
        .with("filter", filter.clone());
    if let Some((column, descending)) = &request.order {
        let direction = if *descending { -1 } else { 1 };
        command.push("sort", Doc::new().with(column, direction));
    }
    command.push("skip", skip);
    command.push("limit", limit);
    command.push("batchSize", limit);
    command.push("allowDiskUse", true);
    command.push("maxTimeMS", QUERY_MAX_MS);

    let reply = conn.command(database, command).await?;
    let (docs, truncated) = conn
        .collect(database, &object.name, &reply, limit as usize)
        .await?;
    let mut grid = docs_to_grid(&docs);
    grid.truncated = truncated;
    grid.total = count(&mut conn, database, &object.name, &filter, COUNT_MAX_MS).await;
    Ok(grid)
}

fn cell(value: &Bson) -> String {
    let mut text = value.cell_text();
    if text.len() > MAX_CELL_BYTES {
        let mut end = MAX_CELL_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
    text
}

/// Dokumen -> tabel. `_id` di depan, lalu field menurut kemunculan pertama. Field yang tidak
/// ada pada sebuah dokumen menjadi sel NULL.
fn docs_to_grid(docs: &[Doc]) -> Grid {
    let mut columns: Vec<String> = Vec::new();
    for doc in docs {
        for (key, _) in doc.iter() {
            if columns.len() < MAX_COLUMNS && !columns.iter().any(|c| c == key) {
                columns.push(key.clone());
            }
        }
    }
    if let Some(index) = columns.iter().position(|c| c == "_id") {
        let id = columns.remove(index);
        columns.insert(0, id);
    }
    let rows = docs
        .iter()
        .map(|doc| {
            columns
                .iter()
                .map(|column| doc.get(column).map(cell))
                .collect()
        })
        .collect();
    Grid {
        columns,
        rows,
        ..Grid::default()
    }
}

// ---- Struktur --------------------------------------------------------------------------------------

pub(super) async fn structure(
    config: &InstanceConfig,
    container: &str,
    object: &BrowseObject,
) -> EngineResult<Grid> {
    let database = need_database(container)?;
    let mut conn = open(config).await?;
    let mut rows: Vec<(String, String)> = Vec::new();

    if object.kind != "view" {
        let pipeline = Bson::Array(vec![
            Doc::new()
                .with("$collStats", Doc::new().with("storageStats", Doc::new()))
                .into(),
        ]);
        let stats = conn
            .command(
                database,
                Doc::new()
                    .with("aggregate", object.name.as_str())
                    .with("pipeline", pipeline)
                    .with("cursor", Doc::new()),
            )
            .await;
        if let Ok(reply) = stats {
            let first = reply
                .get_doc("cursor")
                .and_then(|cursor| cursor.get_array("firstBatch"))
                .and_then(|batch| batch.first())
                .and_then(Bson::as_doc);
            if let Some(storage) = first.and_then(|doc| doc.get_doc("storageStats")) {
                rows.extend(storage_rows(storage));
            }
        }
    }

    let indexes = conn
        .command(
            database,
            Doc::new().with("listIndexes", object.name.as_str()),
        )
        .await
        .ok();
    if let Some(reply) = indexes {
        let (docs, _) = conn.collect(database, &object.name, &reply, 200).await?;
        rows.extend(docs.iter().filter_map(index_row));
    }

    let sample = conn
        .command(
            database,
            Doc::new()
                .with("find", object.name.as_str())
                .with("filter", Doc::new())
                .with("limit", SAMPLE_SIZE)
                .with("batchSize", SAMPLE_SIZE)
                .with("maxTimeMS", QUERY_MAX_MS),
        )
        .await?;
    let (docs, _) = conn
        .collect(database, &object.name, &sample, SAMPLE_SIZE as usize)
        .await?;
    rows.extend(field_rows(&docs));

    Ok(Grid {
        columns: vec![t("Property").to_owned(), t("Value").to_owned()],
        rows: rows
            .into_iter()
            .map(|(name, value)| vec![Some(name), Some(value)])
            .collect(),
        ..Grid::default()
    })
}

fn storage_rows(storage: &Doc) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let number = |key: &str| {
        storage
            .get(key)
            .and_then(Bson::as_i64)
            .and_then(|n| u64::try_from(n).ok())
    };
    if let Some(count) = number("count") {
        rows.push((t("Documents").to_owned(), count.to_string()));
    }
    if let Some(size) = number("size") {
        rows.push((t("Data size").to_owned(), human_size(size)));
    }
    if let Some(size) = number("avgObjSize") {
        rows.push((t("Average document size").to_owned(), human_size(size)));
    }
    if let Some(size) = number("storageSize") {
        rows.push((t("Storage size").to_owned(), human_size(size)));
    }
    if let Some(size) = number("totalIndexSize") {
        rows.push((t("Index size").to_owned(), human_size(size)));
    }
    if matches!(storage.get("capped"), Some(Bson::Bool(true))) {
        rows.push((t("Capped").to_owned(), t("Yes").to_owned()));
    }
    rows
}

/// `listIndexes` -> ("Index <nama>", "{"a":1} unique, ttl 60s").
fn index_row(index: &Doc) -> Option<(String, String)> {
    let name = index.get_str("name")?;
    let mut value = index.get_doc("key").map(Doc::to_json).unwrap_or_default();
    if matches!(index.get("unique"), Some(Bson::Bool(true))) {
        value.push_str(", unique");
    }
    if matches!(index.get("sparse"), Some(Bson::Bool(true))) {
        value.push_str(", sparse");
    }
    if let Some(seconds) = index.get("expireAfterSeconds").and_then(Bson::as_i64) {
        value.push_str(&format!(", ttl {seconds}s"));
    }
    if let Some(partial) = index.get_doc("partialFilterExpression") {
        value.push_str(&format!(", partial {}", partial.to_json()));
    }
    Some((crate::tf!("Index {name}", name = name), value))
}

/// Skema hasil sampel: untuk tiap field, tipe yang ditemui (terbanyak dahulu) dan, bila tidak ada
/// pada semua dokumen, berapa dokumen yang memilikinya.
/// (nama field, tipe beserta jumlahnya, jumlah dokumen yang memilikinya)
type FieldStats = (String, Vec<(&'static str, usize)>, usize);

fn field_rows(docs: &[Doc]) -> Vec<(String, String)> {
    let mut fields: Vec<FieldStats> = Vec::new();
    for doc in docs {
        for (key, value) in doc.iter() {
            let position = match fields.iter().position(|(name, ..)| name == key) {
                Some(position) => position,
                None => {
                    if fields.len() >= 60 {
                        continue;
                    }
                    fields.push((key.clone(), Vec::new(), 0));
                    fields.len() - 1
                }
            };
            let entry = &mut fields[position];
            entry.2 += 1;
            let kind = value.type_name();
            match entry.1.iter_mut().find(|(name, _)| *name == kind) {
                Some((_, count)) => *count += 1,
                None => entry.1.push((kind, 1)),
            }
        }
    }
    fields
        .into_iter()
        .map(|(name, mut kinds, present)| {
            kinds.sort_by_key(|kind| std::cmp::Reverse(kind.1));
            let mut value = kinds
                .iter()
                .map(|(kind, _)| *kind)
                .collect::<Vec<_>>()
                .join(", ");
            if present < docs.len() {
                value.push_str(&crate::tf!(
                    " ({present} of {total} sampled)",
                    present = present,
                    total = docs.len()
                ));
            }
            (crate::tf!("Field {name}", name = name), value)
        })
        .collect()
}

// ---- Konsol --------------------------------------------------------------------------------------------

/// Hasil penguraian satu pernyataan konsol.
#[derive(Debug, PartialEq)]
enum Statement {
    /// Jalankan perintah ini pada database terpilih.
    Command(Doc),
    /// Jalankan pada database `admin`.
    Admin(Doc),
}

pub(super) async fn console(
    config: &InstanceConfig,
    container: &str,
    input: &str,
) -> EngineResult<Grid> {
    run_console(config, container, input, false).await
}

/// Konsol yang hanya menerima perintah baca (daftar putih nama perintah).
pub(super) async fn console_read_only(
    config: &InstanceConfig,
    container: &str,
    input: &str,
) -> EngineResult<Grid> {
    run_console(config, container, input, true).await
}

/// Perintah baca yang diizinkan pada mode baca-saja. Daftar putih: perintah lain ditolak.
const READ_ONLY_COMMANDS: &[&str] = &[
    "find",
    "aggregate",
    "count",
    "distinct",
    "listcollections",
    "listindexes",
    "listdatabases",
    "dbstats",
    "collstats",
    "ping",
    "buildinfo",
    "hello",
    "ismaster",
];

fn check_read_only(command: &Doc, input: &str) -> EngineResult<()> {
    let name = command
        .0
        .first()
        .map(|(key, _)| key.to_ascii_lowercase())
        .unwrap_or_default();
    // `$out` dan `$merge` menulis hasil pipeline ke koleksi.
    let writes = name == "aggregate" && {
        let lowered = input.to_ascii_lowercase();
        lowered.contains("$out") || lowered.contains("$merge")
    };
    if READ_ONLY_COMMANDS.contains(&name.as_str()) && !writes {
        Ok(())
    } else {
        Err(crate::tf!(
            "Read-only mode: the command {name} is not allowed. Allow data changes in DB Run Settings to run it.",
            name = if name.is_empty() { "?".to_owned() } else { name }
        )
        .into())
    }
}

async fn run_console(
    config: &InstanceConfig,
    container: &str,
    input: &str,
    read_only: bool,
) -> EngineResult<Grid> {
    let database = need_database(container)?;
    let statement = parse_statement(input)
        .map_err(|error| crate::tf!("Invalid command: {error}", error = error))?;
    if read_only {
        let (Statement::Command(command) | Statement::Admin(command)) = &statement;
        check_read_only(command, input)?;
    }
    let mut conn = open(config).await?;
    let (target, command) = match statement {
        Statement::Command(command) => (database, command),
        Statement::Admin(command) => ("admin", command),
    };
    let collection = command
        .0
        .first()
        .and_then(|(_, v)| v.as_str())
        .unwrap_or("$cmd")
        .to_owned();
    let reply = conn.command(target, command).await?;
    if reply.get_doc("cursor").is_some() {
        let namespace_collection = reply
            .get_doc("cursor")
            .and_then(|cursor| cursor.get_str("ns"))
            .and_then(|ns| ns.split_once('.').map(|(_, name)| name.to_owned()))
            .unwrap_or(collection);
        let (docs, truncated) = conn
            .collect(target, &namespace_collection, &reply, MAX_GRID_ROWS)
            .await?;
        let mut grid = docs_to_grid(&docs);
        grid.truncated = truncated;
        if docs.is_empty() {
            grid.message = Some(t("No documents").to_owned());
        }
        return Ok(grid);
    }
    Ok(reply_to_grid(&reply))
}

/// Balasan perintah biasa -> tabel: satu field berisi array menjadi daftar baris; selain itu
/// tabel Field/Value.
fn reply_to_grid(reply: &Doc) -> Grid {
    const META: [&str; 4] = ["ok", "$clusterTime", "operationTime", "$gleStats"];
    let mut entries: Vec<&(String, Bson)> = reply
        .iter()
        .filter(|(key, _)| !META.contains(&key.as_str()))
        .collect();
    // `listDatabases` menyertakan total ukuran di samping daftarnya; tampilkan daftarnya saja.
    if let Some(databases) = entries.iter().find(|(key, _)| key == "databases").copied() {
        entries = vec![databases];
    }
    if let [(_, Bson::Array(items))] = entries.as_slice() {
        if items.iter().all(|item| matches!(item, Bson::Document(_))) {
            let docs: Vec<Doc> = items
                .iter()
                .filter_map(|item| item.as_doc().cloned())
                .collect();
            return docs_to_grid(&docs);
        }
        return Grid {
            columns: vec![t("Value").to_owned()],
            rows: items.iter().map(|item| vec![Some(cell(item))]).collect(),
            ..Grid::default()
        };
    }
    if entries.is_empty() {
        return Grid::message(t("OK"));
    }
    Grid {
        columns: vec![t("Field").to_owned(), t("Value").to_owned()],
        rows: entries
            .into_iter()
            .map(|(key, value)| vec![Some(key.clone()), Some(cell(value))])
            .collect(),
        ..Grid::default()
    }
}

/// Uraikan masukan konsol: dokumen perintah JSON, `show dbs|collections`, atau gaya mongo shell
/// `db.koleksi.metode(args)` dengan rantai `.sort() .limit() .skip()`.
fn parse_statement(input: &str) -> Result<Statement, String> {
    let text = input.trim().trim_end_matches(';').trim();
    if text.is_empty() {
        return Err("The command is empty".to_owned());
    }
    if text.starts_with('{') {
        let command = bson::parse_document(text)?;
        if command.is_empty() {
            return Err("The command document is empty".to_owned());
        }
        return Ok(Statement::Command(command));
    }
    let lowered = text.to_lowercase();
    let mut words = lowered.split_whitespace();
    if words.next() == Some("show") {
        return match words.next() {
            Some("dbs" | "databases") if words.next().is_none() => {
                Ok(Statement::Admin(Doc::new().with("listDatabases", 1)))
            }
            Some("collections" | "tables") if words.next().is_none() => Ok(Statement::Command(
                Doc::new()
                    .with("listCollections", 1)
                    .with("nameOnly", true)
                    .with("cursor", Doc::new()),
            )),
            _ => Err("Supported: show dbs, show collections".to_owned()),
        };
    }
    if text.starts_with("db.") || text == "db" {
        return parse_shell(text);
    }
    Err("Use a JSON command such as {\"find\": \"users\"} or a shell call such as db.users.find({})".to_owned())
}

fn parse_shell(text: &str) -> Result<Statement, String> {
    let mut parser = bson::Parser::new(text);
    let path = parser.word();
    let parts: Vec<&str> = path.split('.').collect();
    if parts.first() != Some(&"db") || parts.len() < 2 || parts.iter().any(|part| part.is_empty()) {
        return Err("Expected db.<collection>.<method>(…)".to_owned());
    }
    let method = parts[parts.len() - 1];
    let collection = parts[1..parts.len() - 1].join(".");
    let args = call_arguments(&mut parser)?;

    // Rantai pengubah kursor: .sort({}) .limit(n) .skip(n)
    let mut chain: Vec<(String, Vec<Bson>)> = Vec::new();
    while !parser.at_end() {
        let name = parser.word();
        let Some(name) = name
            .strip_prefix('.')
            .filter(|n| !n.is_empty() && !n.contains('.'))
        else {
            return Err("Unexpected text after the call".to_owned());
        };
        chain.push((name.to_owned(), call_arguments(&mut parser)?));
    }
    if !chain.is_empty() && !matches!(method, "find" | "aggregate") {
        return Err(format!("{method}() does not accept chained calls"));
    }

    let statement = if collection.is_empty() {
        database_method(method, args)?
    } else {
        collection_method(&collection, method, args, &chain)?
    };
    Ok(statement)
}

/// `( arg, arg )` sesudah nama metode.
fn call_arguments(parser: &mut bson::Parser) -> Result<Vec<Bson>, String> {
    parser.expect('(')?;
    let mut args = Vec::new();
    loop {
        if parser.eat(')') {
            return Ok(args);
        }
        args.push(parser.value(0)?);
        if !parser.eat(',') {
            parser.expect(')')?;
            return Ok(args);
        }
    }
}

fn doc_arg(args: &[Bson], index: usize, what: &str) -> Result<Doc, String> {
    match args.get(index) {
        Some(Bson::Document(doc)) => Ok(doc.clone()),
        None => Ok(Doc::new()),
        _ => Err(format!("{what} must be an object")),
    }
}

fn required_doc(args: &[Bson], index: usize, what: &str) -> Result<Doc, String> {
    match args.get(index) {
        Some(Bson::Document(doc)) => Ok(doc.clone()),
        _ => Err(format!("{what} is required and must be an object")),
    }
}

fn database_method(method: &str, args: Vec<Bson>) -> Result<Statement, String> {
    Ok(Statement::Command(match method {
        "stats" => Doc::new().with("dbStats", 1),
        "getCollectionNames" => Doc::new()
            .with("listCollections", 1)
            .with("nameOnly", true)
            .with("cursor", Doc::new()),
        "dropDatabase" => Doc::new().with("dropDatabase", 1),
        "runCommand" => {
            let command = required_doc(&args, 0, "The command")?;
            if command.is_empty() {
                return Err("The command document is empty".to_owned());
            }
            command
        }
        "createCollection" => match args.first() {
            Some(Bson::String(name)) => Doc::new().with("create", name.as_str()),
            _ => return Err("createCollection() needs a collection name".to_owned()),
        },
        other => return Err(format!("Unsupported database method {other}()")),
    }))
}

fn collection_method(
    collection: &str,
    method: &str,
    args: Vec<Bson>,
    chain: &[(String, Vec<Bson>)],
) -> Result<Statement, String> {
    let name = collection;
    let command = match method {
        "find" | "findOne" => {
            let mut command = Doc::new()
                .with("find", name)
                .with("filter", doc_arg(&args, 0, "The filter")?);
            let projection = doc_arg(&args, 1, "The projection")?;
            if !projection.is_empty() {
                command.push("projection", projection);
            }
            let mut limit = if method == "findOne" {
                1
            } else {
                CONSOLE_LIMIT
            };
            for (modifier, modifier_args) in chain {
                match modifier.as_str() {
                    "sort" => command.push("sort", required_doc(modifier_args, 0, "sort()")?),
                    "skip" => command.push(
                        "skip",
                        modifier_args
                            .first()
                            .and_then(Bson::as_i64)
                            .filter(|n| *n >= 0)
                            .ok_or("skip() needs a number")?,
                    ),
                    "limit" => {
                        limit = modifier_args
                            .first()
                            .and_then(Bson::as_i64)
                            .filter(|n| *n >= 0)
                            .ok_or("limit() needs a number")?;
                    }
                    other => return Err(format!("Unsupported cursor method {other}()")),
                }
            }
            // Satu dokumen lebih dari batas tabel, supaya terlihat bila masih ada sisanya.
            let ceiling = MAX_GRID_ROWS as i64 + 1;
            let limit = if limit == 0 {
                ceiling
            } else {
                limit.min(ceiling)
            };
            command.push("limit", limit);
            command.push("batchSize", limit);
            command.push("maxTimeMS", QUERY_MAX_MS);
            command
        }
        "countDocuments" | "count" => Doc::new()
            .with("count", name)
            .with("query", doc_arg(&args, 0, "The filter")?),
        "estimatedDocumentCount" => Doc::new().with("count", name),
        "distinct" => {
            let Some(Bson::String(field)) = args.first() else {
                return Err("distinct() needs a field name".to_owned());
            };
            Doc::new()
                .with("distinct", name)
                .with("key", field.as_str())
                .with("query", doc_arg(&args, 1, "The filter")?)
        }
        "aggregate" => {
            let Some(Bson::Array(stages)) = args.first() else {
                return Err("aggregate() needs an array of stages".to_owned());
            };
            if !chain.is_empty() {
                return Err("aggregate() does not accept chained calls".to_owned());
            }
            Doc::new()
                .with("aggregate", name)
                .with("pipeline", Bson::Array(stages.clone()))
                .with("cursor", Doc::new())
        }
        "insertOne" => Doc::new().with("insert", name).with(
            "documents",
            Bson::Array(vec![required_doc(&args, 0, "The document")?.into()]),
        ),
        "insertMany" => match args.first() {
            Some(Bson::Array(docs))
                if !docs.is_empty() && docs.iter().all(|d| matches!(d, Bson::Document(_))) =>
            {
                Doc::new()
                    .with("insert", name)
                    .with("documents", Bson::Array(docs.clone()))
            }
            _ => return Err("insertMany() needs a non-empty array of documents".to_owned()),
        },
        "updateOne" | "updateMany" | "replaceOne" => {
            let filter = required_doc(&args, 0, "The filter")?;
            let update = required_doc(&args, 1, "The update")?;
            let options = doc_arg(&args, 2, "The options")?;
            let mut entry = Doc::new()
                .with("q", filter)
                .with("u", update)
                .with("multi", method == "updateMany");
            if matches!(options.get("upsert"), Some(Bson::Bool(true))) {
                entry.push("upsert", true);
            }
            Doc::new()
                .with("update", name)
                .with("updates", Bson::Array(vec![entry.into()]))
        }
        "deleteOne" | "deleteMany" => {
            let filter = required_doc(&args, 0, "The filter")?;
            let entry = Doc::new()
                .with("q", filter)
                .with("limit", i32::from(method == "deleteOne"));
            Doc::new()
                .with("delete", name)
                .with("deletes", Bson::Array(vec![entry.into()]))
        }
        "drop" => Doc::new().with("drop", name),
        "createIndex" => {
            let keys = required_doc(&args, 0, "The index keys")?;
            let options = doc_arg(&args, 1, "The options")?;
            let index_name = options
                .get_str("name")
                .map_or_else(|| default_index_name(&keys), str::to_owned);
            let mut entry = Doc::new().with("key", keys).with("name", index_name);
            for (key, value) in options.iter().filter(|(key, _)| key != "name") {
                entry.push(key, value.clone());
            }
            Doc::new()
                .with("createIndexes", name)
                .with("indexes", Bson::Array(vec![entry.into()]))
        }
        "getIndexes" => Doc::new().with("listIndexes", name),
        "stats" => Doc::new().with("collStats", name),
        other => return Err(format!("Unsupported method {other}()")),
    };
    Ok(Statement::Command(command))
}

/// `{a: 1, b: -1}` -> `a_1_b_-1`.
fn default_index_name(keys: &Doc) -> String {
    keys.iter()
        .map(|(key, value)| {
            format!(
                "{key}_{}",
                value
                    .as_str()
                    .map_or_else(|| value.cell_text(), str::to_owned)
            )
        })
        .collect::<Vec<_>>()
        .join("_")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(input: &str) -> Doc {
        match parse_statement(input).unwrap() {
            Statement::Command(doc) | Statement::Admin(doc) => doc,
        }
    }

    #[test]
    fn docs_become_a_table_with_id_first_and_null_for_missing_fields() {
        let docs = vec![
            Doc::new()
                .with("name", "Ana")
                .with("_id", 1)
                .with("tags", Bson::Array(vec!["a".into()])),
            Doc::new().with("_id", 2).with("age", 30),
        ];
        let grid = docs_to_grid(&docs);
        assert_eq!(grid.columns, ["_id", "name", "tags", "age"]);
        assert_eq!(
            grid.rows[0],
            [
                Some("1".into()),
                Some("Ana".into()),
                Some("[\"a\"]".into()),
                None
            ]
        );
        assert_eq!(
            grid.rows[1],
            [Some("2".into()), None, None, Some("30".into())]
        );
        assert!(docs_to_grid(&[]).columns.is_empty());
    }

    #[test]
    fn grid_columns_are_capped() {
        let wide = Doc((0..MAX_COLUMNS + 50)
            .map(|i| (format!("f{i}"), Bson::Int32(i as i32)))
            .collect());
        let grid = docs_to_grid(&[wide]);
        assert_eq!(grid.columns.len(), MAX_COLUMNS);
        assert_eq!(grid.rows[0].len(), MAX_COLUMNS);
    }

    #[test]
    fn huge_cells_are_cut_on_a_char_boundary() {
        let text = "é".repeat(MAX_CELL_BYTES);
        let cut = cell(&Bson::from(text));
        assert!(cut.len() <= MAX_CELL_BYTES + 3);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn collections_skip_system_sort_and_filter() {
        let docs = vec![
            Doc::new().with("name", "orders").with("type", "collection"),
            Doc::new()
                .with("name", "system.views")
                .with("type", "collection"),
            Doc::new().with("name", "Active").with("type", "view"),
            Doc::new()
                .with("name", "metrics")
                .with("type", "timeseries"),
        ];
        let all = collections(&docs, "");
        let names: Vec<_> = all
            .iter()
            .map(|o| (o.name.as_str(), o.kind.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("Active", "view"),
                ("metrics", "timeseries"),
                ("orders", "collection")
            ]
        );
        assert_eq!(collections(&docs, "ORD").len(), 1);
    }

    #[test]
    fn filters_accept_shell_syntax_and_report_errors() {
        let filter = parse_filter("{age: {$gt: 18}, name: /^a/i}").unwrap();
        assert_eq!(filter.len(), 2);
        assert!(parse_filter("   ").unwrap().is_empty());
        let error = parse_filter("{age: ").unwrap_err().to_string();
        assert!(error.contains("Invalid filter"), "{error}");
        assert!(parse_filter("[1]").is_err());
        // Tanpa kurung kurawal luar.
        assert_eq!(parse_filter("age: 5, name: 'x'").unwrap().len(), 2);
        assert_eq!(parse_filter("a: {b: 1}").unwrap().len(), 1);
    }

    #[test]
    fn console_accepts_json_commands() {
        let doc = command(r#"{"find": "users", "filter": {"age": {"$gt": 1}}}"#);
        assert_eq!(doc.get_str("find"), Some("users"));
        assert!(parse_statement("{}").is_err());
        assert!(parse_statement("").is_err());
        assert!(parse_statement("select 1").is_err());
    }

    #[test]
    fn console_show_commands() {
        assert!(
            matches!(parse_statement("show dbs").unwrap(), Statement::Admin(d) if d.get("listDatabases").is_some())
        );
        assert!(
            matches!(parse_statement("SHOW COLLECTIONS;").unwrap(), Statement::Command(d) if d.get("listCollections").is_some())
        );
        assert!(parse_statement("show users").is_err());
    }

    #[test]
    fn shell_find_with_chain() {
        let doc = command(
            "db.users.find({age: {$gte: 18}}, {name: 1}).sort({age: -1}).skip(5).limit(20)",
        );
        assert_eq!(doc.get_str("find"), Some("users"));
        assert!(doc.get_doc("filter").is_some());
        assert_eq!(
            doc.get_doc("projection").unwrap().get("name"),
            Some(&Bson::Int32(1))
        );
        assert_eq!(
            doc.get_doc("sort").unwrap().get("age"),
            Some(&Bson::Int32(-1))
        );
        assert_eq!(doc.get("skip"), Some(&Bson::Int64(5)));
        assert_eq!(doc.get("limit"), Some(&Bson::Int64(20)));

        let default = command("db.users.find()");
        assert_eq!(default.get("limit"), Some(&Bson::Int64(CONSOLE_LIMIT)));
        let capped = command("db.users.find().limit(999999)");
        assert_eq!(
            capped.get("limit"),
            Some(&Bson::Int64(MAX_GRID_ROWS as i64 + 1))
        );
        assert_eq!(
            command("db.users.findOne({})").get("limit"),
            Some(&Bson::Int64(1))
        );
        assert!(parse_statement("db.users.find().explode()").is_err());
        assert!(parse_statement("db.users.drop().limit(1)").is_err());
    }

    #[test]
    fn shell_collection_names_may_contain_dots() {
        assert_eq!(
            command("db.app.events.find()").get_str("find"),
            Some("app.events")
        );
    }

    #[test]
    fn shell_writes_map_to_commands() {
        let insert = command(r#"db.users.insertOne({name: "Ana"})"#);
        assert_eq!(insert.get_str("insert"), Some("users"));
        assert_eq!(insert.get_array("documents").unwrap().len(), 1);

        let update = command(r#"db.users.updateMany({a: 1}, {$set: {a: 2}}, {upsert: true})"#);
        let entry = update.get_array("updates").unwrap()[0]
            .as_doc()
            .unwrap()
            .clone();
        assert_eq!(entry.get("multi"), Some(&Bson::Bool(true)));
        assert_eq!(entry.get("upsert"), Some(&Bson::Bool(true)));

        let delete = command(r#"db.users.deleteOne({a: 1})"#);
        let entry = delete.get_array("deletes").unwrap()[0]
            .as_doc()
            .unwrap()
            .clone();
        assert_eq!(entry.get("limit"), Some(&Bson::Int32(1)));
        let delete = command(r#"db.users.deleteMany({})"#);
        assert_eq!(
            delete.get_array("deletes").unwrap()[0]
                .as_doc()
                .unwrap()
                .get("limit"),
            Some(&Bson::Int32(0))
        );

        assert_eq!(command("db.users.drop()").get_str("drop"), Some("users"));
        assert!(parse_statement("db.users.insertOne()").is_err());
        assert!(parse_statement("db.users.insertMany([])").is_err());
        assert!(parse_statement("db.users.updateOne({a: 1})").is_err());
    }

    #[test]
    fn shell_index_and_aggregate_and_distinct() {
        let index = command("db.users.createIndex({email: 1, age: -1}, {unique: true})");
        let entry = index.get_array("indexes").unwrap()[0]
            .as_doc()
            .unwrap()
            .clone();
        assert_eq!(entry.get_str("name"), Some("email_1_age_-1"));
        assert_eq!(entry.get("unique"), Some(&Bson::Bool(true)));

        let aggregate = command("db.users.aggregate([{$match: {a: 1}}, {$group: {_id: '$b'}}])");
        assert_eq!(aggregate.get_array("pipeline").unwrap().len(), 2);
        assert!(aggregate.get_doc("cursor").is_some());
        assert!(parse_statement("db.users.aggregate({})").is_err());

        let distinct = command("db.users.distinct('city', {a: 1})");
        assert_eq!(distinct.get_str("key"), Some("city"));
        assert_eq!(
            command("db.users.countDocuments({a: 1})").get_str("count"),
            Some("users")
        );
    }

    #[test]
    fn shell_database_methods() {
        assert_eq!(command("db.stats()").get("dbStats"), Some(&Bson::Int32(1)));
        assert_eq!(
            command("db.runCommand({ping: 1})").get("ping"),
            Some(&Bson::Int32(1))
        );
        assert_eq!(
            command("db.createCollection('logs')").get_str("create"),
            Some("logs")
        );
        assert!(parse_statement("db.runCommand({})").is_err());
        assert!(parse_statement("db.nothing()").is_err());
        assert!(parse_statement("db.users.find(").is_err());
        assert!(parse_statement("db.").is_err());
    }

    #[test]
    fn replies_become_tables() {
        let list = Doc::new().with("ok", Bson::Double(1.0)).with(
            "databases",
            Bson::Array(vec![
                Doc::new().with("name", "a").with("sizeOnDisk", 5).into(),
            ]),
        );
        let grid = reply_to_grid(&list);
        assert_eq!(grid.columns, ["name", "sizeOnDisk"]);

        let distinct = Doc::new()
            .with("values", Bson::Array(vec!["x".into(), "y".into()]))
            .with("ok", Bson::Double(1.0));
        let grid = reply_to_grid(&distinct);
        assert_eq!(grid.rows.len(), 2);
        assert_eq!(grid.rows[0], [Some("x".into())]);

        let write = Doc::new().with("n", 1).with("ok", Bson::Double(1.0));
        let grid = reply_to_grid(&write);
        assert_eq!(grid.rows, [[Some("n".into()), Some("1".into())]]);

        let empty = Doc::new().with("ok", Bson::Double(1.0));
        assert!(reply_to_grid(&empty).message.is_some());
    }

    #[test]
    fn schema_sampling_reports_types_and_coverage() {
        let docs = vec![
            Doc::new().with("a", 1).with("b", "x"),
            Doc::new().with("a", "text"),
            Doc::new().with("a", 2),
        ];
        let rows: std::collections::HashMap<_, _> = field_rows(&docs).into_iter().collect();
        assert_eq!(rows["Field a"], "int, string");
        assert_eq!(rows["Field b"], "string (1 of 3 sampled)");
    }

    #[test]
    fn index_rows_describe_options() {
        let index = Doc::new()
            .with("name", "email_1")
            .with("key", Doc::new().with("email", 1))
            .with("unique", true)
            .with("expireAfterSeconds", 60);
        assert_eq!(
            index_row(&index),
            Some((
                "Index email_1".to_owned(),
                r#"{"email":1}, unique, ttl 60s"#.to_owned()
            ))
        );
    }
}
