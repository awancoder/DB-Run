//! Saran ketikan untuk MongoDB: kolom filter (dokumen filter) dan konsol (perintah JSON atau
//! gaya mongo shell). Satu pemindai ringan melacak kurung/kurawal dan kunci terakhir supaya bisa
//! membedakan posisi kunci (nama field, operator `$…`) dari posisi nilai (`true`, `ObjectId(`…).

use dbrun::i18n::t;

use super::{Candidate, Kind, Mode, Suggestion, Vocabulary, finish, match_tier, remove_exact};

const QUERY_OPERATORS: &[&str] = &[
    "$eq",
    "$ne",
    "$gt",
    "$gte",
    "$lt",
    "$lte",
    "$in",
    "$nin",
    "$and",
    "$or",
    "$nor",
    "$not",
    "$exists",
    "$type",
    "$regex",
    "$options",
    "$expr",
    "$mod",
    "$all",
    "$elemMatch",
    "$size",
    "$text",
    "$search",
    "$where",
    "$jsonSchema",
];

const CONSOLE_OPERATORS: &[&str] = &[
    "$set",
    "$unset",
    "$inc",
    "$mul",
    "$min",
    "$max",
    "$rename",
    "$push",
    "$pull",
    "$pop",
    "$addToSet",
    "$pullAll",
    "$currentDate",
    "$setOnInsert",
    "$match",
    "$group",
    "$project",
    "$sort",
    "$limit",
    "$skip",
    "$unwind",
    "$lookup",
    "$count",
    "$addFields",
    "$replaceRoot",
    "$facet",
    "$sample",
    "$bucket",
    "$out",
    "$merge",
    "$sum",
    "$avg",
    "$first",
    "$last",
    "$cond",
    "$concat",
    "$toUpper",
    "$toLower",
    "$arrayElemAt",
    "$dateToString",
    "$multiply",
    "$add",
    "$subtract",
    "$divide",
    "$ifNull",
    "$map",
    "$filter",
    "$reduce",
    "$literal",
];

const CONSTANTS: &[&str] = &["true", "false", "null"];
const CONSTRUCTORS: &[&str] = &[
    "ObjectId(",
    "ISODate(",
    "NumberLong(",
    "NumberInt(",
    "NumberDecimal(",
    "Timestamp(",
    "UUID(",
];

const COLLECTION_METHODS: &[&str] = &[
    "find",
    "findOne",
    "countDocuments",
    "estimatedDocumentCount",
    "distinct",
    "aggregate",
    "insertOne",
    "insertMany",
    "updateOne",
    "updateMany",
    "replaceOne",
    "deleteOne",
    "deleteMany",
    "drop",
    "createIndex",
    "getIndexes",
    "stats",
];
const DATABASE_METHODS: &[&str] = &[
    "stats",
    "getCollectionNames",
    "createCollection",
    "dropDatabase",
    "runCommand",
];
const CURSOR_METHODS: &[&str] = &["sort", "limit", "skip"];

/// Nama perintah JSON (kunci pertama dokumen perintah).
const COMMANDS: &[&str] = &[
    "find",
    "aggregate",
    "count",
    "distinct",
    "insert",
    "update",
    "delete",
    "drop",
    "listCollections",
    "listIndexes",
    "listDatabases",
    "dbStats",
    "collStats",
    "create",
    "createIndexes",
    "ping",
    "serverStatus",
    "buildInfo",
    "hello",
];
/// Parameter perintah JSON (kunci berikutnya).
const PARAMETERS: &[&str] = &[
    "filter",
    "sort",
    "projection",
    "limit",
    "skip",
    "batchSize",
    "documents",
    "updates",
    "deletes",
    "pipeline",
    "cursor",
    "query",
    "key",
    "indexes",
    "q",
    "u",
    "multi",
    "upsert",
    "ordered",
    "maxTimeMS",
];
/// Kunci yang nilainya nama koleksi.
const COLLECTION_KEYS: &[&str] = &[
    "find",
    "aggregate",
    "count",
    "distinct",
    "insert",
    "update",
    "delete",
    "drop",
    "listIndexes",
    "collStats",
    "create",
    "createIndexes",
];

#[derive(Debug)]
struct Frame {
    open: char,
    /// Berikutnya adalah kunci (`{` setelah `{` atau `,`).
    expect_key: bool,
    key: Option<String>,
    keys: usize,
}

#[derive(Debug)]
struct InString {
    /// Awal isi string (byte, setelah tanda kutip pembuka).
    start: usize,
    key_position: bool,
    /// Kunci yang nilainya sedang diketik.
    owner: Option<String>,
}

#[derive(Debug, Default)]
struct Scan {
    frames: Vec<Frame>,
    string: Option<InString>,
    /// Awal kata di bawah kursor (byte); sama dengan posisi kursor bila belum ada ketikan.
    prefix_start: usize,
    /// Karakter bukan-spasi terakhir sebelum kata di bawah kursor.
    previous: Option<char>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '.')
}

fn scan(head: &str) -> Scan {
    let mut frames: Vec<Frame> = Vec::new();
    let mut string: Option<(char, InString)> = None;
    let mut word_start: Option<usize> = None;
    let mut pending: Option<String> = None;
    let mut skip = false;

    let finish_word = |from: &mut Option<usize>, to: usize, pending: &mut Option<String>| {
        if let Some(start) = from.take() {
            *pending = Some(head[start..to].to_owned());
        }
    };

    for (index, c) in head.char_indices() {
        if skip {
            skip = false;
            continue;
        }
        if let Some((quote, state)) = &string {
            if c == '\\' {
                skip = true;
            } else if c == *quote {
                pending = Some(head[state.start..index].to_owned());
                string = None;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            finish_word(&mut word_start, index, &mut pending);
            let top = frames.last();
            let key_position = top.is_some_and(|frame| frame.open == '{' && frame.expect_key);
            let owner = if key_position {
                None
            } else {
                top.and_then(|frame| frame.key.clone())
            };
            string = Some((
                c,
                InString {
                    start: index + c.len_utf8(),
                    key_position,
                    owner,
                },
            ));
            continue;
        }
        if is_word(c) {
            word_start.get_or_insert(index);
            continue;
        }
        finish_word(&mut word_start, index, &mut pending);
        match c {
            ':' => {
                if let Some(frame) = frames.last_mut().filter(|frame| frame.open == '{') {
                    frame.key = pending.take();
                    frame.expect_key = false;
                }
            }
            ',' => {
                if let Some(frame) = frames.last_mut().filter(|frame| frame.open == '{') {
                    frame.expect_key = true;
                    frame.keys += 1;
                }
                pending = None;
            }
            '{' | '[' | '(' => {
                frames.push(Frame {
                    open: c,
                    expect_key: c == '{',
                    key: None,
                    keys: 0,
                });
                pending = None;
            }
            '}' | ']' | ')' => {
                frames.pop();
                pending = None;
            }
            _ => {}
        }
    }

    let (prefix_start, in_string) = match string {
        Some((_, state)) => (state.start, Some(state)),
        None => (word_start.unwrap_or(head.len()), None),
    };
    let previous = head[..prefix_start].trim_end().chars().last();
    Scan {
        frames,
        string: in_string,
        prefix_start,
        previous,
    }
}

/// Teks yang cocok sebagai nama biasa dan boleh ditulis tanpa kutip sebagai kunci.
fn is_plain_key(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn quote_key(name: &str) -> String {
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
}

struct Builder {
    prefix: String,
    range: std::ops::Range<usize>,
    candidates: Vec<Candidate>,
}

impl Builder {
    fn add(
        &mut self,
        label: &str,
        insert: String,
        kind: Kind,
        detail: Option<String>,
        group: i8,
        contains: bool,
    ) {
        let Some(tier) = match_tier(label, &self.prefix, contains) else {
            return;
        };
        self.candidates.push(Candidate {
            suggestion: Suggestion {
                label: label.to_owned(),
                insert,
                kind,
                detail,
                range: self.range.clone(),
            },
            tier,
            group,
        });
    }

    /// Nama field; di luar string ditulis tanpa kutip bila memungkinkan.
    fn fields(&mut self, vocab: &Vocabulary, in_string: bool, dollar: bool) {
        for column in &vocab.columns {
            let name = column.name.as_str();
            let insert = match (in_string, dollar) {
                (true, true) => format!("${name}"),
                (true, false) => name.to_owned(),
                (false, _) if is_plain_key(name) => name.to_owned(),
                (false, _) => quote_key(name),
            };
            let label = if dollar {
                format!("${name}")
            } else {
                name.to_owned()
            };
            self.add(
                &label,
                insert,
                Kind::Column,
                Some(t("field").to_owned()),
                0,
                !dollar,
            );
        }
    }

    fn operators(&mut self, console: bool) {
        let mut seen: Vec<&str> = Vec::new();
        let lists: &[&[&str]] = if console {
            &[QUERY_OPERATORS, CONSOLE_OPERATORS]
        } else {
            &[QUERY_OPERATORS]
        };
        for name in lists.iter().flat_map(|list| list.iter()) {
            if !seen.contains(name) {
                seen.push(name);
                self.add(name, (*name).to_owned(), Kind::Operator, None, 1, false);
            }
        }
    }

    fn values(&mut self) {
        for name in CONSTANTS {
            self.add(name, (*name).to_owned(), Kind::Keyword, None, 1, false);
        }
        for name in CONSTRUCTORS {
            self.add(
                name.trim_end_matches('('),
                (*name).to_owned(),
                Kind::Function,
                None,
                2,
                false,
            );
        }
    }

    fn collections(&mut self, vocab: &Vocabulary) {
        for name in &vocab.collections {
            self.add(
                name,
                name.clone(),
                Kind::Table,
                Some(t("collection").to_owned()),
                0,
                true,
            );
        }
    }

    fn methods(&mut self, names: &[&str], kind: Kind) {
        for name in names {
            self.add(name, format!("{name}("), kind, None, 1, false);
        }
    }
}

pub(super) fn suggest(
    mode: Mode,
    text: &str,
    offset: usize,
    vocab: &Vocabulary,
    invoked: bool,
) -> Vec<Suggestion> {
    let head = &text[..offset];
    let console = mode == Mode::MongoConsole;
    let scan = scan(head);
    let prefix = &head[scan.prefix_start..];
    let range = scan.prefix_start..offset;
    let mut builder = Builder {
        prefix: prefix.to_owned(),
        range,
        candidates: Vec::new(),
    };

    if let Some(string) = &scan.string {
        if string.key_position {
            key_candidates(&mut builder, &scan, vocab, console, true);
        } else if console && prefix.starts_with('$') {
            builder.fields(vocab, true, true);
        } else if console
            && string
                .owner
                .as_deref()
                .is_some_and(|key| COLLECTION_KEYS.contains(&key))
        {
            builder.collections(vocab);
        } else {
            return Vec::new();
        }
        return finalize(builder, prefix, true);
    }

    // Angka dan ketikan kosong tanpa permintaan eksplisit tidak diberi saran.
    if prefix.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Vec::new();
    }
    if prefix.is_empty() && !invoked {
        return Vec::new();
    }

    match scan.frames.last() {
        Some(frame) if frame.open == '{' && frame.expect_key => {
            key_candidates(&mut builder, &scan, vocab, console, false);
        }
        Some(_) => builder.values(),
        None if !console => key_candidates(&mut builder, &scan, vocab, false, false),
        None => shell_candidates(&mut builder, &scan, head, vocab),
    }
    finalize(builder, prefix, false)
}

fn finalize(builder: Builder, prefix: &str, in_string: bool) -> Vec<Suggestion> {
    let items = finish(builder.candidates, prefix);
    if in_string {
        items
    } else {
        remove_exact(items, prefix)
    }
}

/// Posisi kunci: operator bila diawali `$`, selain itu nama field (dan, di dokumen perintah
/// tingkat atas pada konsol, nama perintah/parameter).
fn key_candidates(
    builder: &mut Builder,
    scan: &Scan,
    vocab: &Vocabulary,
    console: bool,
    in_string: bool,
) {
    if builder.prefix.starts_with('$') {
        builder.operators(console);
        return;
    }
    if console && scan.frames.len() == 1 && scan.frames[0].open == '{' {
        let names = if scan.frames[0].keys == 0 {
            COMMANDS
        } else {
            PARAMETERS
        };
        for name in names {
            let insert = if in_string {
                (*name).to_owned()
            } else {
                quote_key(name)
            };
            builder.add(name, insert, Kind::Command, None, 1, false);
        }
    }
    builder.fields(vocab, in_string, false);
}

/// Awal pernyataan konsol di luar JSON: `db.…`, rantai kursor, dan `show …`.
fn shell_candidates(builder: &mut Builder, scan: &Scan, head: &str, vocab: &Vocabulary) {
    let prefix = builder.prefix.clone();
    let start = scan.prefix_start;
    let end = start + prefix.len();

    // `.sort(`, `.limit(` sesudah pemanggilan.
    if let Some(name) = prefix.strip_prefix('.')
        && scan.previous == Some(')')
    {
        builder.prefix = name.to_owned();
        builder.range = start + 1..end;
        builder.methods(CURSOR_METHODS, Kind::Function);
        return;
    }

    if let Some(path) = prefix.strip_prefix("db.") {
        let base = start + 3;
        // db.<koleksi>.<metode>
        if let Some((collection, method)) = path.rsplit_once('.') {
            builder.prefix = method.to_owned();
            builder.range = base + collection.len() + 1..end;
            builder.methods(COLLECTION_METHODS, Kind::Function);
        } else {
            builder.prefix = path.to_owned();
            builder.range = base..end;
            builder.methods(DATABASE_METHODS, Kind::Function);
        }
        // Nama koleksi (juga yang memuat titik) dan metode database.
        builder.prefix = path.to_owned();
        builder.range = base..end;
        builder.collections(vocab);
        return;
    }

    let before = head[..start].trim();
    if before.eq_ignore_ascii_case("show") {
        for name in ["dbs", "collections"] {
            builder.add(name, name.to_owned(), Kind::Keyword, None, 0, false);
        }
        return;
    }
    if before.is_empty() || before.ends_with(';') {
        builder.add("db", "db.".to_owned(), Kind::Keyword, None, 0, false);
        builder.add(
            "show dbs",
            "show dbs".to_owned(),
            Kind::Keyword,
            None,
            1,
            false,
        );
        builder.add(
            "show collections",
            "show collections".to_owned(),
            Kind::Keyword,
            None,
            1,
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::super::Column;
    use super::*;

    fn vocab() -> Vocabulary {
        Vocabulary {
            columns: ["_id", "name", "age", "Full Name", "address"]
                .iter()
                .map(|name| Column {
                    name: (*name).to_owned(),
                    type_name: None,
                })
                .collect(),
            collections: vec!["users".into(), "orders".into(), "app.events".into()],
            ..Vocabulary::default()
        }
    }

    fn run(mode: Mode, text: &str) -> Vec<Suggestion> {
        suggest(mode, text, text.len(), &vocab(), false)
    }

    fn labels(items: &[Suggestion]) -> Vec<&str> {
        items.iter().map(|item| item.label.as_str()).collect()
    }

    fn insert<'a>(items: &'a [Suggestion], label: &str) -> &'a str {
        &items
            .iter()
            .find(|item| item.label == label)
            .unwrap_or_else(|| panic!("{label} missing in {:?}", labels(items)))
            .insert
    }

    #[test]
    fn filter_suggests_fields_at_key_positions() {
        let items = run(Mode::MongoFilter, "{na");
        assert_eq!(labels(&items)[0], "name");
        // Kecocokan "mengandung" ikut tampil di belakang awalan, seperti pada SQL.
        assert!(labels(&items).contains(&"Full Name"));
        assert_eq!(insert(&items, "name"), "name");
        let items = run(Mode::MongoFilter, "{name: 1, ag");
        assert_eq!(labels(&items), ["age"]);
        // Tanpa kurung kurawal pun dianggap posisi kunci.
        assert_eq!(labels(&run(Mode::MongoFilter, "ag")), ["age"]);
        // Field dengan spasi dikutip; tipe field memakai detail "field".
        let items = run(Mode::MongoFilter, "{Full");
        assert_eq!(insert(&items, "Full Name"), "\"Full Name\"");
        assert_eq!(items[0].kind, Kind::Column);
    }

    #[test]
    fn filter_suggests_operators_after_a_dollar() {
        let items = run(Mode::MongoFilter, "{age: {$g");
        assert_eq!(labels(&items), ["$gt", "$gte"]);
        assert!(items.iter().all(|item| item.kind == Kind::Operator));
        // Operator tulis/agregasi hanya di konsol.
        assert!(
            run(Mode::MongoFilter, "{$se")
                .iter()
                .all(|item| item.label != "$set")
        );
        assert!(
            run(
                Mode::MongoConsole,
                "{\"update\": \"users\", \"updates\": [{\"u\": {$se"
            )
            .iter()
            .any(|item| item.label == "$set")
        );
    }

    #[test]
    fn values_get_constants_not_fields() {
        let items = run(Mode::MongoFilter, "{active: tr");
        assert_eq!(labels(&items), ["true"]);
        let items = run(Mode::MongoFilter, "{_id: Obj");
        assert_eq!(labels(&items), ["ObjectId"]);
        assert_eq!(insert(&items, "ObjectId"), "ObjectId(");
        assert!(run(Mode::MongoFilter, "{age: na").is_empty());
    }

    #[test]
    fn nothing_for_empty_numbers_or_closed_strings() {
        assert!(run(Mode::MongoFilter, "").is_empty());
        assert!(run(Mode::MongoFilter, "{age: 12").is_empty());
        assert!(run(Mode::MongoFilter, "{name: \"Ana").is_empty());
        let invoked = suggest(Mode::MongoFilter, "{", 1, &vocab(), true);
        assert!(labels(&invoked).contains(&"name"));
    }

    #[test]
    fn keys_inside_quotes_are_completed_without_extra_quotes() {
        let text = "{\"na\": 1}";
        let items = suggest(Mode::MongoFilter, text, 4, &vocab(), false);
        assert_eq!(labels(&items)[0], "name");
        assert_eq!(items[0].insert, "name");
        assert_eq!(items[0].range, 2..4);
    }

    #[test]
    fn nested_documents_and_arrays_keep_context() {
        // Setelah dokumen bersarang ditutup kita kembali ke posisi kunci pada tingkat atas.
        let items = run(Mode::MongoFilter, "{age: {$gt: 1}, na");
        assert_eq!(labels(&items)[0], "name");
        let items = run(Mode::MongoFilter, "{$or: [{age: 1}, {na");
        assert_eq!(labels(&items)[0], "name");
        // Dalam array, nilai bukan kunci.
        assert!(run(Mode::MongoFilter, "{age: {$in: [na").is_empty());
    }

    #[test]
    fn console_shell_collections_and_methods() {
        let items = run(Mode::MongoConsole, "db.us");
        assert_eq!(items[0].label, "users");
        assert_eq!(items[0].kind, Kind::Table);
        assert_eq!(items[0].range, 3..5);
        let items = run(Mode::MongoConsole, "db.st");
        assert_eq!(labels(&items), ["stats"]);
        let items = run(Mode::MongoConsole, "db.users.fi");
        assert_eq!(labels(&items), ["find", "findOne"]);
        assert_eq!(insert(&items, "find"), "find(");
        assert_eq!(items[0].range, 9..11);
        let items = run(Mode::MongoConsole, "db.users.find({}).so");
        assert_eq!(labels(&items), ["sort"]);
        assert_eq!(items[0].range, 18..20);
    }

    #[test]
    fn console_dotted_collection_names() {
        let items = run(Mode::MongoConsole, "db.app.ev");
        assert!(
            labels(&items).contains(&"app.events"),
            "{:?}",
            labels(&items)
        );
    }

    #[test]
    fn console_shell_arguments_use_filter_rules() {
        let items = run(Mode::MongoConsole, "db.users.find({ag");
        assert_eq!(labels(&items), ["age"]);
        let items = run(Mode::MongoConsole, "db.users.find({age: {$l");
        assert_eq!(&labels(&items)[..3], ["$lt", "$lte", "$limit"]);
    }

    #[test]
    fn console_statement_start_and_show() {
        assert_eq!(labels(&run(Mode::MongoConsole, "d")), ["db"]);
        assert_eq!(insert(&run(Mode::MongoConsole, "d"), "db"), "db.");
        assert_eq!(
            labels(&run(Mode::MongoConsole, "sho")),
            ["show dbs", "show collections"]
        );
        assert_eq!(labels(&run(Mode::MongoConsole, "show c")), ["collections"]);
        // Pernyataan kedua pada baris baru.
        assert_eq!(
            labels(&run(Mode::MongoConsole, "db.users.find();\nd")),
            ["db"]
        );
    }

    #[test]
    fn console_json_commands() {
        let items = run(Mode::MongoConsole, "{fi");
        assert_eq!(labels(&items), ["find"]);
        assert_eq!(insert(&items, "find"), "\"find\"");
        // Kunci kedua: parameter.
        let items = run(Mode::MongoConsole, "{\"find\": \"users\", fi");
        assert_eq!(labels(&items)[0], "filter");
        // Nilai kunci perintah adalah nama koleksi.
        let text = "{\"find\": \"us";
        let items = suggest(Mode::MongoConsole, text, text.len(), &vocab(), false);
        assert_eq!(labels(&items), ["users"]);
        assert_eq!(items[0].insert, "users");
        // Referensi field agregasi dalam string.
        let text = "{\"aggregate\": \"users\", \"pipeline\": [{\"$group\": {\"_id\": \"$na";
        let items = suggest(Mode::MongoConsole, text, text.len(), &vocab(), false);
        assert_eq!(labels(&items), ["$name"]);
        assert_eq!(items[0].insert, "$name");
    }

    #[test]
    fn results_never_panic_on_any_prefix() {
        let text = "db.users.find({name: /^a/i, tags: [\"é\", 'x'], \"a b\": {$gt: ObjectId(\"1\")}}).sort({age: -1})";
        for end in (0..=text.len()).filter(|i| text.is_char_boundary(*i)) {
            for mode in [Mode::MongoFilter, Mode::MongoConsole] {
                let _ = suggest(mode, text, end, &vocab(), true);
            }
        }
    }
}
