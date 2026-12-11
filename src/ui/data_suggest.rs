//! Saran ketikan (popup autocomplete) untuk kolom filter `WHERE` dan konsol tab Data.
//!
//! Bagian atas berisi logika murni (`suggest`) yang diuji unit; bagian bawah adalah
//! `CompletionProvider` yang menjembatani logika itu ke editor kode gpui-component.

use std::{cell::RefCell, ops::Range, rc::Rc};

use dbrun::i18n::t;
use gpui_kit::{
    App, Result, Task, Window,
    component::input::{CompletionProvider, EditorState, Rope, RopeExt as _, highlight_contains},
    px,
};
use lsp_types::{
    CompletionContext, CompletionItem, CompletionItemKind, CompletionResponse, CompletionTextEdit,
    CompletionTriggerKind, Range as LspRange, TextEdit,
};

mod mongo;

/// Batas jumlah saran yang ditampilkan sekaligus.
const MAX_ITEMS: usize = 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Dialect {
    Postgres,
    MariaDb,
}

impl Dialect {
    /// Tanda kutip untuk pengenal (nama kolom/tabel).
    pub fn quote(self) -> char {
        match self {
            Self::Postgres => '"',
            Self::MariaDb => '`',
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    /// Kolom filter: teks setelah `WHERE`.
    SqlFilter,
    /// Konsol SQL (PostgreSQL / MariaDB).
    SqlConsole,
    /// Konsol perintah Redis: satu perintah per baris.
    RedisConsole,
    /// Kolom filter MongoDB: dokumen filter.
    MongoFilter,
    /// Konsol MongoDB: perintah JSON atau gaya mongo shell.
    MongoConsole,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    Column,
    Table,
    View,
    Keyword,
    Operator,
    Function,
    Command,
    Key,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Column {
    pub name: String,
    /// Tipe data (mis. `integer`), tampil sebagai keterangan di popup.
    pub type_name: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Table {
    pub schema: Option<String>,
    pub name: String,
    pub view: bool,
}

impl Table {
    /// Nama dengan schema bila schema bukan `public`.
    fn label(&self) -> String {
        match self.schema.as_deref() {
            Some(schema) if !schema.is_empty() && schema != "public" => {
                format!("{schema}.{}", self.name)
            }
            _ => self.name.clone(),
        }
    }
}

/// Nama-nama yang dikenal: kolom tabel terpilih, daftar tabel, dan key Redis yang dimuat.
#[derive(Clone, Debug, Default)]
pub struct Vocabulary {
    pub columns: Vec<Column>,
    pub tables: Vec<Table>,
    pub redis_keys: Vec<String>,
    /// Nama koleksi MongoDB yang dimuat.
    pub collections: Vec<String>,
    /// Kolom berasal dari struktur tabel (punya tipe), jadi tidak ditimpa nama kolom dari baris.
    columns_typed: bool,
}

impl Vocabulary {
    pub fn clear(&mut self) {
        self.clear_columns();
        self.tables.clear();
        self.redis_keys.clear();
        self.collections.clear();
    }

    pub fn clear_columns(&mut self) {
        self.columns.clear();
        self.columns_typed = false;
    }

    /// Nama kolom dari hasil baris; diabaikan bila struktur (dengan tipe) sudah ada.
    pub fn set_columns_from_rows(&mut self, names: &[String]) {
        if self.columns_typed {
            return;
        }
        self.columns = names
            .iter()
            .map(|name| Column {
                name: name.clone(),
                type_name: None,
            })
            .collect();
    }

    /// Kolom dari tabel struktur (kolom pertama nama, kedua tipe).
    pub fn set_columns_from_structure(&mut self, columns: Vec<Column>) {
        self.columns = columns;
        self.columns_typed = true;
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Suggestion {
    /// Teks yang tampil di popup.
    pub label: String,
    /// Teks pengganti (sudah dikutip bila perlu).
    pub insert: String,
    pub kind: Kind,
    /// Keterangan tambahan (tipe kolom); kosong berarti pakai nama jenisnya.
    pub detail: Option<String>,
    /// Rentang teks (byte) yang diganti `insert`.
    pub range: Range<usize>,
}

// ---- Daftar kata -------------------------------------------------------------------------------

/// Sah di dalam klausa WHERE (kolom filter).
const F: u8 = 1;
/// Sah di konsol.
const C: u8 = 2;
/// Boleh membuka pernyataan.
const S: u8 = 4;
/// Nama tipe data.
const T: u8 = 8;
const FC: u8 = F | C;

const KW: Kind = Kind::Keyword;
const OP: Kind = Kind::Operator;
const FN: Kind = Kind::Function;

struct Word {
    text: &'static str,
    kind: Kind,
    scope: u8,
    only: Option<Dialect>,
}

const fn w(text: &'static str, kind: Kind, scope: u8) -> Word {
    Word {
        text,
        kind,
        scope,
        only: None,
    }
}

const fn wp(text: &'static str, kind: Kind, scope: u8) -> Word {
    Word {
        text,
        kind,
        scope,
        only: Some(Dialect::Postgres),
    }
}

const fn wm(text: &'static str, kind: Kind, scope: u8) -> Word {
    Word {
        text,
        kind,
        scope,
        only: Some(Dialect::MariaDb),
    }
}

#[rustfmt::skip]
const SQL_WORDS: &[Word] = &[
    // Operator dan kata yang sah di klausa WHERE.
    w("AND", OP, FC), w("OR", OP, FC), w("NOT", OP, FC),
    w("IN", OP, FC), w("NOT IN", OP, FC),
    w("LIKE", OP, FC), w("NOT LIKE", OP, FC),
    wp("ILIKE", OP, FC), wp("NOT ILIKE", OP, FC), wp("SIMILAR TO", OP, FC),
    wm("REGEXP", OP, FC), wm("RLIKE", OP, FC),
    w("BETWEEN", OP, FC), w("IS", OP, FC), w("IS NULL", OP, FC), w("IS NOT NULL", OP, FC),
    w("EXISTS", OP, FC), w("NOT EXISTS", OP, FC), w("ANY", OP, FC), w("ALL", OP, FC), w("SOME", OP, FC),
    w("NULL", KW, FC), w("TRUE", KW, FC), w("FALSE", KW, FC),
    w("CASE", KW, FC), w("WHEN", KW, FC), w("THEN", KW, FC), w("ELSE", KW, FC), w("END", KW, FC),
    w("ESCAPE", KW, FC), w("COLLATE", KW, FC), w("INTERVAL", KW, FC),
    w("CURRENT_DATE", KW, FC), w("CURRENT_TIME", KW, FC), w("CURRENT_TIMESTAMP", KW, FC),
    // Fungsi umum.
    w("LOWER(", FN, FC), w("UPPER(", FN, FC), w("LENGTH(", FN, FC), w("TRIM(", FN, FC),
    w("SUBSTRING(", FN, FC), w("REPLACE(", FN, FC), w("CONCAT(", FN, FC),
    w("COALESCE(", FN, FC), w("NULLIF(", FN, FC), w("CAST(", FN, FC),
    w("ABS(", FN, FC), w("ROUND(", FN, FC), w("FLOOR(", FN, FC), w("CEIL(", FN, FC),
    w("NOW(", FN, FC), w("DATE(", FN, FC), w("EXTRACT(", FN, FC),
    wp("DATE_TRUNC(", FN, FC), wp("TO_CHAR(", FN, FC), wp("AGE(", FN, FC),
    wm("IFNULL(", FN, FC), wm("IF(", FN, FC), wm("DATE_FORMAT(", FN, FC), wm("CURDATE(", FN, FC),
    wm("DATEDIFF(", FN, FC), wm("DATE_ADD(", FN, FC), wm("DATE_SUB(", FN, FC),
    wm("UNIX_TIMESTAMP(", FN, FC), wm("FIND_IN_SET(", FN, FC), wm("JSON_EXTRACT(", FN, FC),
    // Agregat (konsol).
    w("COUNT(", FN, C), w("SUM(", FN, C), w("AVG(", FN, C), w("MIN(", FN, C), w("MAX(", FN, C),
    wp("STRING_AGG(", FN, C), wp("ARRAY_AGG(", FN, C), wm("GROUP_CONCAT(", FN, C),
    // Pernyataan (boleh di awal).
    w("SELECT", KW, C | S), w("WITH", KW, C | S),
    w("INSERT INTO", KW, C | S), w("UPDATE", KW, C | S), w("DELETE FROM", KW, C | S),
    w("CREATE TABLE", KW, C | S), w("CREATE INDEX", KW, C | S), w("CREATE VIEW", KW, C | S),
    w("ALTER TABLE", KW, C | S), w("DROP TABLE", KW, C | S), w("DROP INDEX", KW, C | S),
    w("DROP VIEW", KW, C | S), w("TRUNCATE", KW, C | S),
    w("EXPLAIN", KW, C | S), w("EXPLAIN ANALYZE", KW, C | S), w("ANALYZE", KW, C | S),
    w("BEGIN", KW, C | S), w("COMMIT", KW, C | S), w("ROLLBACK", KW, C | S),
    w("SHOW", KW, C | S), w("SET", KW, C | S), wp("VACUUM", KW, C | S),
    wm("DESCRIBE", KW, C | S), wm("USE", KW, C | S),
    wm("SHOW TABLES", KW, C | S), wm("SHOW DATABASES", KW, C | S),
    wm("SHOW COLUMNS FROM", KW, C | S), wm("SHOW CREATE TABLE", KW, C | S),
    // Klausa dan kata sambung.
    w("DISTINCT", KW, C), w("FROM", KW, C), w("WHERE", KW, C),
    w("GROUP BY", KW, C), w("ORDER BY", KW, C), w("HAVING", KW, C), w("BY", KW, C),
    w("LIMIT", KW, C), w("OFFSET", KW, C), wp("FETCH FIRST", KW, C),
    w("JOIN", KW, C), w("INNER JOIN", KW, C), w("LEFT JOIN", KW, C), w("RIGHT JOIN", KW, C),
    wp("FULL JOIN", KW, C), w("CROSS JOIN", KW, C), w("OUTER", KW, C),
    w("ON", KW, C), w("USING", KW, C), w("AS", KW, C),
    w("UNION", KW, C), w("UNION ALL", KW, C), w("INTERSECT", KW, C), wp("EXCEPT", KW, C),
    w("VALUES", KW, C), w("RETURNING", KW, C), w("INTO", KW, C),
    wp("ON CONFLICT", KW, C), wp("DO NOTHING", KW, C), wm("ON DUPLICATE KEY UPDATE", KW, C),
    w("ASC", KW, C), w("DESC", KW, C), wp("NULLS FIRST", KW, C), wp("NULLS LAST", KW, C),
    w("FIRST", KW, C), w("LAST", KW, C),
    w("TABLE", KW, C), w("INDEX", KW, C), w("VIEW", KW, C), w("UNIQUE", KW, C),
    w("IF EXISTS", KW, C), w("IF NOT EXISTS", KW, C), w("DEFAULT", KW, C),
    w("PRIMARY KEY", KW, C), w("FOREIGN KEY", KW, C), w("REFERENCES", KW, C), w("CASCADE", KW, C),
    w("ADD COLUMN", KW, C), w("DROP COLUMN", KW, C), w("RENAME TO", KW, C),
    wm("AUTO_INCREMENT", KW, C),
    // Tipe data (hanya di DDL, setelah AS, dan setelah `::`).
    w("INTEGER", KW, C | T), w("INT", KW, C | T), w("BIGINT", KW, C | T), w("SMALLINT", KW, C | T),
    wp("SERIAL", KW, C | T), wp("BIGSERIAL", KW, C | T),
    w("NUMERIC(", KW, C | T), w("DECIMAL(", KW, C | T), w("REAL", KW, C | T), w("FLOAT", KW, C | T),
    wp("DOUBLE PRECISION", KW, C | T), w("VARCHAR(", KW, C | T), w("CHAR(", KW, C | T),
    w("TEXT", KW, C | T), w("BOOLEAN", KW, C | T), w("DATE", KW, C | T), w("TIME", KW, C | T),
    w("TIMESTAMP", KW, C | T), wp("TIMESTAMPTZ", KW, C | T), wp("UUID", KW, C | T),
    w("JSON", KW, C | T), wp("JSONB", KW, C | T), wp("BYTEA", KW, C | T),
    wm("DATETIME", KW, C | T), wm("TINYINT", KW, C | T), wm("BLOB", KW, C | T),
];

/// Kata yang wajar mengikuti kata sebelumnya; tampil paling atas.
const FOLLOWERS: &[(&str, &[&str])] = &[
    ("ORDER", &["BY"]),
    ("GROUP", &["BY"]),
    ("PARTITION", &["BY"]),
    ("INSERT", &["INTO"]),
    ("DELETE", &["FROM"]),
    ("LEFT", &["JOIN", "OUTER"]),
    ("RIGHT", &["JOIN", "OUTER"]),
    ("INNER", &["JOIN"]),
    ("FULL", &["JOIN", "OUTER"]),
    ("CROSS", &["JOIN"]),
    ("OUTER", &["JOIN"]),
    ("IS", &["NOT", "NULL", "TRUE", "FALSE"]),
    ("NOT", &["NULL", "IN", "LIKE", "BETWEEN", "EXISTS"]),
    ("NULLS", &["FIRST", "LAST"]),
    ("UNION", &["ALL", "SELECT"]),
    ("CREATE", &["TABLE", "INDEX", "VIEW", "UNIQUE"]),
    ("ALTER", &["TABLE"]),
    ("DROP", &["TABLE", "INDEX", "VIEW"]),
    ("EXPLAIN", &["ANALYZE", "SELECT"]),
];

/// Setelah kata ini yang dicari adalah nama tabel.
const TABLE_WORDS: &[&str] = &[
    "FROM", "JOIN", "INTO", "UPDATE", "TABLE", "DESCRIBE", "TRUNCATE",
];

/// Kata kunci yang membuka klausa (untuk mengenali daftar `FROM a, b`).
const CLAUSE_WORDS: &[&str] = &[
    "SELECT",
    "FROM",
    "WHERE",
    "GROUP",
    "ORDER",
    "HAVING",
    "SET",
    "ON",
    "JOIN",
    "INTO",
    "VALUES",
    "UPDATE",
    "LIMIT",
    "USING",
    "RETURNING",
];

/// Kata kunci yang justru berlaku sebagai nilai (setelahnya yang wajar adalah operator).
const OPERAND_WORDS: &[&str] = &[
    "NULL",
    "TRUE",
    "FALSE",
    "END",
    "ASC",
    "DESC",
    "CURRENT_DATE",
    "CURRENT_TIME",
    "CURRENT_TIMESTAMP",
];

/// Kata yang harus dikutip bila dipakai sebagai nama kolom/tabel.
const RESERVED: &[&str] = &[
    "all",
    "and",
    "any",
    "as",
    "asc",
    "between",
    "by",
    "case",
    "check",
    "column",
    "constraint",
    "create",
    "default",
    "delete",
    "desc",
    "distinct",
    "drop",
    "else",
    "end",
    "exists",
    "false",
    "for",
    "foreign",
    "from",
    "group",
    "having",
    "in",
    "insert",
    "into",
    "is",
    "join",
    "like",
    "limit",
    "not",
    "null",
    "offset",
    "on",
    "or",
    "order",
    "primary",
    "references",
    "select",
    "set",
    "table",
    "then",
    "to",
    "true",
    "union",
    "unique",
    "update",
    "user",
    "using",
    "values",
    "when",
    "where",
    "with",
];

// ---- Pemindaian SQL ----------------------------------------------------------------------------

#[derive(Clone, Debug, Eq, PartialEq)]
enum Tok {
    Word(String),
    /// Pengenal berkutip (isinya tanpa kutip).
    Quoted(String),
    Str,
    Num,
    Sym(char),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    Code,
    /// Di dalam literal string.
    Str,
    /// Di dalam komentar.
    Comment,
    /// Di dalam pengenal berkutip; nilainya posisi (byte) tanda kutip pembuka.
    Quoted(usize),
}

struct Scan {
    state: State,
    /// Token pernyataan yang sedang ditulis (direset oleh `;`).
    tokens: Vec<Tok>,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn scan_sql(text: &str, dialect: Dialect) -> Scan {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let n = chars.len();
    let quote = dialect.quote();
    let maria = dialect == Dialect::MariaDb;
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < n {
        let (pos, c) = chars[i];
        let next = chars.get(i + 1).map(|(_, c)| *c);
        if c.is_whitespace() {
            i += 1;
        } else if (c == '-' && next == Some('-')) || (c == '#' && maria) {
            while i < n && chars[i].1 != '\n' {
                i += 1;
            }
            if i >= n {
                return Scan {
                    state: State::Comment,
                    tokens,
                };
            }
        } else if c == '/' && next == Some('*') {
            i += 2;
            loop {
                if i + 1 >= n {
                    return Scan {
                        state: State::Comment,
                        tokens,
                    };
                }
                if chars[i].1 == '*' && chars[i + 1].1 == '/' {
                    i += 2;
                    break;
                }
                i += 1;
            }
        } else if c == '\'' || (c == '"' && maria) {
            i += 1;
            let mut closed = false;
            while i < n {
                let ch = chars[i].1;
                if ch == '\\' && maria {
                    i += 2;
                } else if ch == c {
                    if chars.get(i + 1).map(|(_, c)| *c) == Some(c) {
                        i += 2;
                    } else {
                        i += 1;
                        closed = true;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if !closed {
                return Scan {
                    state: State::Str,
                    tokens,
                };
            }
            tokens.push(Tok::Str);
        } else if c == quote {
            i += 1;
            let mut name = String::new();
            let mut closed = false;
            while i < n {
                let ch = chars[i].1;
                if ch == quote {
                    if chars.get(i + 1).map(|(_, c)| *c) == Some(quote) {
                        name.push(quote);
                        i += 2;
                    } else {
                        i += 1;
                        closed = true;
                        break;
                    }
                } else {
                    name.push(ch);
                    i += 1;
                }
            }
            if !closed {
                return Scan {
                    state: State::Quoted(pos),
                    tokens,
                };
            }
            tokens.push(Tok::Quoted(name));
        } else if c.is_alphabetic() || c == '_' {
            let mut word = String::new();
            while i < n && (is_word_char(chars[i].1) || chars[i].1 == '$') {
                word.push(chars[i].1);
                i += 1;
            }
            tokens.push(Tok::Word(word));
        } else if c.is_ascii_digit() {
            while i < n && (is_word_char(chars[i].1) || chars[i].1 == '.') {
                i += 1;
            }
            tokens.push(Tok::Num);
        } else {
            if c == ';' {
                tokens.clear();
            } else {
                tokens.push(Tok::Sym(c));
            }
            i += 1;
        }
    }
    Scan {
        state: State::Code,
        tokens,
    }
}

// ---- Pencocokan dan urutan ---------------------------------------------------------------------

/// 0 = awalan, 1 = mengandung. Mengandung hanya dipakai untuk ketikan >= 2 huruf.
fn match_tier(candidate: &str, prefix: &str, contains: bool) -> Option<u8> {
    if prefix.is_empty() {
        return Some(0);
    }
    let (candidate, prefix) = (candidate.to_lowercase(), prefix.to_lowercase());
    if candidate.starts_with(&prefix) {
        Some(0)
    } else if contains && prefix.chars().count() >= 2 && candidate.contains(&prefix) {
        Some(1)
    } else {
        None
    }
}

struct Candidate {
    suggestion: Suggestion,
    tier: u8,
    group: i8,
}

fn is_word_kind(kind: Kind) -> bool {
    matches!(kind, Kind::Keyword | Kind::Operator | Kind::Function)
}

fn finish(mut candidates: Vec<Candidate>, prefix: &str) -> Vec<Suggestion> {
    if prefix.is_empty() {
        // Tanpa ketikan, urutan sumber dipertahankan (kolom menurut urutan tabel, dst.).
        candidates.sort_by_key(|c| (c.tier, c.group));
    } else {
        // Nama diurutkan abjad; kata kunci menurut urutan daftar (AND, OR, NOT, IN dulu).
        // Kata yang sudah lengkap (cocok persis) selalu di paling atas.
        let exact = |c: &Candidate| !c.suggestion.label.eq_ignore_ascii_case(prefix);
        candidates.sort_by(|a, b| {
            (exact(a), a.tier, a.group)
                .cmp(&(exact(b), b.tier, b.group))
                .then_with(|| {
                    if is_word_kind(a.suggestion.kind) && is_word_kind(b.suggestion.kind) {
                        std::cmp::Ordering::Equal
                    } else {
                        a.suggestion
                            .label
                            .to_lowercase()
                            .cmp(&b.suggestion.label.to_lowercase())
                    }
                })
        });
    }
    candidates
        .into_iter()
        .map(|c| c.suggestion)
        .take(MAX_ITEMS)
        .collect()
}

/// Nama biasa (`[a-z_][a-z0-9_]*`) dan bukan kata terpesan tidak perlu dikutip.
fn is_plain(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !RESERVED.contains(&name)
}

fn quoted(name: &str, dialect: Dialect) -> String {
    let quote = dialect.quote();
    let doubled = format!("{quote}{quote}");
    format!("{quote}{}{quote}", name.replace(quote, &doubled))
}

fn identifier(name: &str, dialect: Dialect) -> String {
    if is_plain(name) {
        name.to_owned()
    } else {
        quoted(name, dialect)
    }
}

fn table_insert(table: &Table, dialect: Dialect) -> String {
    match table.schema.as_deref() {
        Some(schema) if !schema.is_empty() && schema != "public" => {
            format!(
                "{}.{}",
                identifier(schema, dialect),
                identifier(&table.name, dialect)
            )
        }
        _ => identifier(&table.name, dialect),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Ctx {
    /// Awal pernyataan di konsol.
    Start,
    /// Setelah FROM/JOIN/INTO/UPDATE/...: nama tabel.
    Table,
    /// Tempat ekspresi: kolom dan fungsi dulu.
    Expr,
    /// Setelah sebuah nilai/kolom: operator dan kata sambung dulu.
    Operator,
}

fn group_of(ctx: Ctx, kind: Kind) -> i8 {
    let table = matches!(kind, Kind::Table | Kind::View);
    let word = matches!(kind, Kind::Keyword | Kind::Operator);
    match ctx {
        Ctx::Expr => match (kind, table, word) {
            (Kind::Column, ..) => 0,
            (_, true, _) => 1,
            (Kind::Function, ..) => 2,
            _ => 3,
        },
        Ctx::Operator => match (kind, table, word) {
            (_, _, true) => 0,
            (Kind::Column, ..) => 1,
            (Kind::Function, ..) => 2,
            _ => 3,
        },
        Ctx::Table => match (kind, table, word) {
            (_, true, _) => 0,
            (_, _, true) => 2,
            (Kind::Column, ..) => 3,
            _ => 4,
        },
        Ctx::Start => match (kind, table, word) {
            (_, _, true) => 0,
            (_, true, _) => 1,
            (Kind::Column, ..) => 2,
            _ => 3,
        },
    }
}

fn is_keyword_word(word: &str) -> bool {
    SQL_WORDS.iter().any(|entry| {
        entry
            .text
            .split_whitespace()
            .any(|part| part.trim_end_matches('(').eq_ignore_ascii_case(word))
    }) || CLAUSE_WORDS
        .iter()
        .any(|clause| clause.eq_ignore_ascii_case(word))
}

fn is_operand_word(word: &str, vocab: &Vocabulary) -> bool {
    if vocab
        .columns
        .iter()
        .any(|column| column.name.eq_ignore_ascii_case(word))
        || vocab
            .tables
            .iter()
            .any(|table| table.name.eq_ignore_ascii_case(word))
    {
        return true;
    }
    OPERAND_WORDS
        .iter()
        .any(|operand| operand.eq_ignore_ascii_case(word))
        || !is_keyword_word(word)
}

fn is_word(token: &Tok, expected: &str) -> bool {
    matches!(token, Tok::Word(word) if word.eq_ignore_ascii_case(expected))
}

fn last_word(tokens: &[Tok]) -> Option<String> {
    match tokens.last() {
        Some(Tok::Word(word)) => Some(word.to_ascii_uppercase()),
        _ => None,
    }
}

fn context(mode: Mode, tokens: &[Tok], vocab: &Vocabulary) -> Ctx {
    let Some(last) = tokens.last() else {
        return if mode == Mode::SqlConsole {
            Ctx::Start
        } else {
            Ctx::Expr
        };
    };
    match last {
        Tok::Word(word) => {
            let up = word.to_ascii_uppercase();
            if TABLE_WORDS.contains(&up.as_str()) {
                Ctx::Table
            } else if is_operand_word(&up, vocab) {
                Ctx::Operator
            } else {
                Ctx::Expr
            }
        }
        Tok::Quoted(_) | Tok::Str | Tok::Num | Tok::Sym(')') => Ctx::Operator,
        Tok::Sym(',') => {
            let clause = tokens.iter().rev().find_map(|token| match token {
                Tok::Word(word) => {
                    let up = word.to_ascii_uppercase();
                    CLAUSE_WORDS.contains(&up.as_str()).then_some(up)
                }
                _ => None,
            });
            if clause.as_deref() == Some("FROM") {
                Ctx::Table
            } else {
                Ctx::Expr
            }
        }
        Tok::Sym(_) => Ctx::Expr,
    }
}

/// Pengenal sebelum titik pada `qualifier.kata`.
fn qualifier(tokens: &[Tok]) -> Option<String> {
    let [.., before, Tok::Sym('.')] = tokens else {
        return None;
    };
    match before {
        Tok::Word(name) | Tok::Quoted(name) => Some(name.clone()),
        _ => None,
    }
}

/// Posisi awal kata di ujung `text` (kata = huruf, angka, garis bawah).
fn word_start(text: &str) -> usize {
    text.char_indices()
        .rev()
        .take_while(|(_, c)| is_word_char(*c))
        .last()
        .map_or(text.len(), |(index, _)| index)
}

fn clamp_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

// ---- Saran SQL ---------------------------------------------------------------------------------

fn column_candidates(
    vocab: &Vocabulary,
    prefix: &str,
    range: &Range<usize>,
    dialect: Dialect,
    force_quote: bool,
    out: &mut Vec<(Suggestion, u8)>,
) {
    for column in &vocab.columns {
        if let Some(tier) = match_tier(&column.name, prefix, true) {
            out.push((
                Suggestion {
                    label: column.name.clone(),
                    insert: if force_quote {
                        quoted(&column.name, dialect)
                    } else {
                        identifier(&column.name, dialect)
                    },
                    kind: Kind::Column,
                    detail: column.type_name.clone().filter(|text| !text.is_empty()),
                    range: range.clone(),
                },
                tier,
            ));
        }
    }
}

fn table_candidates(
    vocab: &Vocabulary,
    prefix: &str,
    range: &Range<usize>,
    dialect: Dialect,
    force_quote: bool,
    out: &mut Vec<(Suggestion, u8)>,
) {
    for table in &vocab.tables {
        let label = table.label();
        let tier = match (
            match_tier(&table.name, prefix, true),
            match_tier(&label, prefix, true),
        ) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if let Some(tier) = tier {
            out.push((
                Suggestion {
                    insert: if force_quote {
                        quoted(&table.name, dialect)
                    } else {
                        table_insert(table, dialect)
                    },
                    label,
                    kind: if table.view { Kind::View } else { Kind::Table },
                    detail: None,
                    range: range.clone(),
                },
                tier,
            ));
        }
    }
}

/// Saran di dalam pengenal berkutip: `"Order D|` menawarkan nama dengan kutip lengkap.
fn suggest_quoted(
    dialect: Dialect,
    text: &str,
    start: usize,
    offset: usize,
    vocab: &Vocabulary,
) -> Vec<Suggestion> {
    let quote = dialect.quote();
    let prefix = &text[start + quote.len_utf8()..offset];
    // Pengetikan otomatis menutup kutip; ikut digantikan supaya tidak dobel.
    let end = if text[offset..].starts_with(quote) {
        offset + quote.len_utf8()
    } else {
        offset
    };
    let range = start..end;
    let mut found = Vec::new();
    column_candidates(vocab, prefix, &range, dialect, true, &mut found);
    table_candidates(vocab, prefix, &range, dialect, true, &mut found);
    let candidates = found
        .into_iter()
        .map(|(suggestion, tier)| Candidate {
            group: group_of(Ctx::Expr, suggestion.kind),
            suggestion,
            tier,
        })
        .collect();
    finish(candidates, prefix)
}

fn suggest_sql(
    mode: Mode,
    dialect: Dialect,
    text: &str,
    offset: usize,
    vocab: &Vocabulary,
    invoked: bool,
) -> Vec<Suggestion> {
    let before = &text[..offset];
    let start = word_start(before);
    let prefix = &before[start..];
    let scan = scan_sql(&before[..start], dialect);
    match scan.state {
        State::Str | State::Comment => return Vec::new(),
        State::Quoted(quote_at) => return suggest_quoted(dialect, text, quote_at, offset, vocab),
        State::Code => {}
    }
    if prefix.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return Vec::new();
    }
    let tokens = scan.tokens;
    let range = start..offset;
    let qualifier = qualifier(&tokens);
    if prefix.is_empty() && !invoked && qualifier.is_none() {
        return Vec::new();
    }

    let mut found = Vec::new();
    if let Some(name) = &qualifier {
        // `schema.` -> tabel di schema itu; selain itu kolom tabel terpilih.
        let in_schema = |table: &Table| {
            table
                .schema
                .as_deref()
                .is_some_and(|schema| schema.eq_ignore_ascii_case(name))
        };
        if vocab.tables.iter().any(in_schema) {
            let only = Vocabulary {
                tables: vocab
                    .tables
                    .iter()
                    .filter(|table| in_schema(table))
                    .map(|table| Table {
                        schema: None,
                        ..table.clone()
                    })
                    .collect(),
                ..Vocabulary::default()
            };
            table_candidates(&only, prefix, &range, dialect, false, &mut found);
        } else {
            column_candidates(vocab, prefix, &range, dialect, false, &mut found);
        }
        let candidates = found
            .into_iter()
            .map(|(suggestion, tier)| Candidate {
                group: 0,
                suggestion,
                tier,
            })
            .collect();
        return remove_exact(finish(candidates, prefix), prefix);
    }

    let cast = matches!(tokens.as_slice(), [.., Tok::Sym(':')]);
    let ctx = context(mode, &tokens, vocab);
    let previous = last_word(&tokens);
    let followers: &[&str] = previous
        .as_deref()
        .and_then(|word| FOLLOWERS.iter().find(|(key, _)| *key == word))
        .map_or(&[], |(_, list)| *list);
    let ddl = tokens
        .iter()
        .any(|token| is_word(token, "CREATE") || is_word(token, "ALTER"));
    let allow_types = cast || ddl || previous.as_deref() == Some("AS");
    let in_case = tokens.iter().filter(|token| is_word(token, "CASE")).count()
        > tokens.iter().filter(|token| is_word(token, "END")).count();

    if !cast {
        column_candidates(vocab, prefix, &range, dialect, false, &mut found);
        table_candidates(vocab, prefix, &range, dialect, false, &mut found);
    }
    let mut candidates: Vec<Candidate> = found
        .into_iter()
        .map(|(suggestion, tier)| Candidate {
            group: group_of(ctx, suggestion.kind),
            suggestion,
            tier,
        })
        .collect();

    let scope = if mode == Mode::SqlFilter { F } else { C };
    for entry in SQL_WORDS {
        if entry.scope & scope == 0 || entry.only.is_some_and(|only| only != dialect) {
            continue;
        }
        let type_word = entry.scope & T != 0;
        if cast != type_word && (cast || !allow_types) {
            continue;
        }
        if ctx == Ctx::Start && !cast && entry.scope & S == 0 {
            continue;
        }
        if !in_case && matches!(entry.text, "WHEN" | "THEN" | "ELSE" | "END") {
            continue;
        }
        // Kata kunci hanya cocok lewat awalan; mengandung terlalu berisik.
        let Some(tier) = match_tier(entry.text, prefix, false) else {
            continue;
        };
        let function = entry.kind == Kind::Function;
        let label = if function {
            entry.text.trim_end_matches('(')
        } else {
            entry.text
        };
        let follower = followers.contains(&entry.text);
        candidates.push(Candidate {
            group: if follower {
                -1
            } else {
                group_of(ctx, entry.kind)
            },
            tier,
            suggestion: Suggestion {
                label: label.to_owned(),
                insert: entry.text.to_owned(),
                kind: entry.kind,
                detail: None,
                range: range.clone(),
            },
        });
    }
    remove_exact(finish(candidates, prefix), prefix)
}

/// Saran yang sama persis dengan ketikan tetap ditampilkan (pengguna melihat bahwa kata itu memang
/// kolom/tabel) selama masih ada saran lain. Bila ia satu-satunya, menu ditutup supaya Enter
/// langsung menerapkan filter.
fn remove_exact(mut items: Vec<Suggestion>, prefix: &str) -> Vec<Suggestion> {
    if !prefix.is_empty() && items.len() == 1 && items[0].insert == prefix {
        items.clear();
    }
    items
}

// ---- Redis -------------------------------------------------------------------------------------

#[rustfmt::skip]
const REDIS_COMMANDS: &[&str] = &[
    "GET", "SET", "DEL", "EXISTS", "EXPIRE", "TTL", "KEYS", "SCAN", "TYPE", "INCR", "DECR", "MGET", "MSET",
    "HGET", "HSET", "HGETALL", "HDEL", "HKEYS", "HVALS", "HLEN", "HEXISTS", "HMGET", "HMSET", "HINCRBY",
    "LPUSH", "RPUSH", "LPOP", "RPOP", "LRANGE", "LLEN", "LINDEX", "LSET", "LREM", "LTRIM", "LINSERT",
    "SADD", "SREM", "SMEMBERS", "SISMEMBER", "SCARD", "SPOP", "SUNION", "SINTER", "SDIFF",
    "ZADD", "ZREM", "ZRANGE", "ZREVRANGE", "ZRANGEBYSCORE", "ZRANK", "ZSCORE", "ZCARD", "ZCOUNT", "ZINCRBY",
    "XADD", "XLEN", "XRANGE", "XREVRANGE", "XREAD", "XGROUP", "XACK", "XDEL", "XTRIM", "XINFO",
    "INFO", "DBSIZE", "SELECT", "PING", "ECHO", "AUTH", "CONFIG", "CLIENT", "COMMAND", "TIME",
    "FLUSHDB", "FLUSHALL", "SAVE", "BGSAVE", "BGREWRITEAOF", "LASTSAVE", "SLOWLOG", "MONITOR", "MEMORY",
    "EXPIREAT", "PEXPIRE", "PEXPIREAT", "PTTL", "PERSIST", "EXPIRETIME", "PEXPIRETIME", "RENAME", "RENAMENX",
    "COPY", "MOVE", "UNLINK", "OBJECT", "DUMP", "RESTORE", "TOUCH", "RANDOMKEY", "SORT", "WAIT",
    "SETNX", "SETEX", "PSETEX", "GETSET", "GETDEL", "GETEX", "GETRANGE", "SETRANGE", "APPEND", "STRLEN",
    "INCRBY", "INCRBYFLOAT", "DECRBY", "MSETNX", "LCS", "SUBSTR",
    "SETBIT", "GETBIT", "BITCOUNT", "BITPOS", "BITOP", "BITFIELD",
    "HSETNX", "HSTRLEN", "HINCRBYFLOAT", "HSCAN", "HRANDFIELD",
    "LPUSHX", "RPUSHX", "LPOS", "LMOVE", "RPOPLPUSH", "BLPOP", "BRPOP", "BLMOVE", "BRPOPLPUSH", "LMPOP", "BLMPOP",
    "SMISMEMBER", "SRANDMEMBER", "SMOVE", "SUNIONSTORE", "SINTERSTORE", "SINTERCARD", "SDIFFSTORE", "SSCAN",
    "ZRANGEBYLEX", "ZRANGESTORE", "ZREVRANGEBYSCORE", "ZREVRANK", "ZMSCORE", "ZLEXCOUNT", "ZREMRANGEBYRANK",
    "ZREMRANGEBYSCORE", "ZREMRANGEBYLEX", "ZUNION", "ZUNIONSTORE", "ZINTER", "ZINTERSTORE", "ZDIFF",
    "ZDIFFSTORE", "ZPOPMIN", "ZPOPMAX", "BZPOPMIN", "BZPOPMAX", "ZRANDMEMBER", "ZSCAN",
    "XREADGROUP", "XPENDING", "XCLAIM", "XAUTOCLAIM", "XSETID",
    "PFADD", "PFCOUNT", "PFMERGE",
    "GEOADD", "GEODIST", "GEOHASH", "GEOPOS", "GEORADIUS", "GEORADIUSBYMEMBER", "GEOSEARCH", "GEOSEARCHSTORE",
    "PUBLISH", "SUBSCRIBE", "UNSUBSCRIBE", "PSUBSCRIBE", "PUNSUBSCRIBE", "PUBSUB",
    "MULTI", "EXEC", "DISCARD", "WATCH", "UNWATCH",
    "EVAL", "EVALSHA", "EVAL_RO", "SCRIPT", "FUNCTION", "FCALL",
    "LATENCY", "ROLE", "REPLICAOF", "SLAVEOF", "DEBUG", "SWAPDB", "ACL", "MODULE", "LOLWUT", "HELLO",
    "RESET", "QUIT", "SHUTDOWN", "CLUSTER", "READONLY", "READWRITE", "FAILOVER",
    "JSON.GET", "JSON.SET", "JSON.DEL", "JSON.TYPE", "JSON.ARRAPPEND", "JSON.NUMINCRBY",
];

/// Kata opsi yang lazim muncul sebagai argumen.
#[rustfmt::skip]
const REDIS_OPTIONS: &[&str] = &[
    "EX", "PX", "EXAT", "PXAT", "NX", "XX", "KEEPTTL", "GET", "WITHSCORES", "MATCH", "COUNT", "TYPE",
    "LIMIT", "BYSCORE", "BYLEX", "REV", "LT", "GT", "CH", "INCR", "AGGREGATE", "WEIGHTS", "ASC", "DESC",
    "ALPHA", "STORE", "BEFORE", "AFTER", "MAXLEN", "MINID", "STREAMS", "BLOCK", "NOACK", "GROUP", "COPY",
    "REPLACE", "FIELDS", "WITHVALUES", "WITHCOORD", "WITHDIST", "WITHHASH", "LEFT", "RIGHT", "RANK",
    "ID", "IDLE", "RETRYCOUNT", "FORCE", "JUSTID", "ASYNC", "SYNC",
];

const REDIS_SUBCOMMANDS: &[(&str, &[&str])] = &[
    ("CONFIG", &["GET", "SET", "RESETSTAT", "REWRITE"]),
    (
        "CLIENT",
        &[
            "LIST", "ID", "INFO", "KILL", "SETNAME", "GETNAME", "PAUSE", "UNPAUSE", "REPLY",
        ],
    ),
    ("XINFO", &["STREAM", "GROUPS", "CONSUMERS"]),
    (
        "XGROUP",
        &[
            "CREATE",
            "DESTROY",
            "SETID",
            "CREATECONSUMER",
            "DELCONSUMER",
        ],
    ),
    (
        "OBJECT",
        &["ENCODING", "FREQ", "IDLETIME", "REFCOUNT", "HELP"],
    ),
    (
        "MEMORY",
        &["USAGE", "STATS", "DOCTOR", "PURGE", "MALLOC-STATS"],
    ),
    ("SCRIPT", &["LOAD", "EXISTS", "FLUSH", "KILL"]),
    (
        "CLUSTER",
        &["INFO", "NODES", "SLOTS", "SHARDS", "KEYSLOT", "MYID"],
    ),
    (
        "ACL",
        &[
            "LIST", "USERS", "WHOAMI", "GETUSER", "SETUSER", "DELUSER", "CAT", "LOG",
        ],
    ),
    ("COMMAND", &["COUNT", "DOCS", "INFO", "LIST", "GETKEYS"]),
    ("PUBSUB", &["CHANNELS", "NUMSUB", "NUMPAT", "SHARDCHANNELS"]),
    ("SLOWLOG", &["GET", "LEN", "RESET"]),
    (
        "FUNCTION",
        &[
            "LOAD", "LIST", "DELETE", "FLUSH", "STATS", "DUMP", "RESTORE",
        ],
    ),
    (
        "LATENCY",
        &["LATEST", "HISTORY", "RESET", "DOCTOR", "GRAPH"],
    ),
    ("MODULE", &["LIST", "LOAD", "UNLOAD"]),
];

/// Teks argumen Redis yang aman ditulis polos? Selain itu harus berkutip.
fn redis_needs_quotes(key: &str) -> bool {
    key.is_empty()
        || key
            .chars()
            .any(|c| c.is_whitespace() || c == '"' || c == '\'' || c == '\\' || c.is_control())
}

fn redis_quote(key: &str) -> String {
    let mut out = String::from('"');
    for c in key.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Hilangkan escape `\"` dan `\\` dari isi argumen berkutip.
fn redis_unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn suggest_redis(text: &str, offset: usize, vocab: &Vocabulary, invoked: bool) -> Vec<Suggestion> {
    let line_start = text[..offset].rfind('\n').map_or(0, |index| index + 1);
    let line = &text[line_start..offset];
    if line.trim_start().starts_with('#') {
        return Vec::new();
    }

    // Pecah baris menjadi argumen (mengenali kutip) sampai posisi kursor.
    let mut done: Vec<String> = Vec::new();
    let mut current: Option<usize> = None;
    let mut quote: Option<char> = None;
    let mut skip = false;
    for (index, c) in line.char_indices() {
        if skip {
            skip = false;
            continue;
        }
        match quote {
            Some(open) => {
                if c == '\\' {
                    skip = true;
                } else if c == open {
                    quote = None;
                }
            }
            None if c.is_whitespace() => {
                if let Some(from) = current.take() {
                    done.push(line[from..index].to_owned());
                }
            }
            None => {
                current.get_or_insert(index);
                if c == '"' || c == '\'' {
                    quote = Some(c);
                }
            }
        }
    }
    let raw = current.map_or("", |from| &line[from..]);
    let from = line_start + current.unwrap_or(line.len());
    let first_quote = raw.chars().next().filter(|c| *c == '"' || *c == '\'');
    let in_quote = quote.is_some();
    let (prefix, force_quote) = match (in_quote, first_quote) {
        (true, Some(_)) => (redis_unescape(&raw[1..]), true),
        (true, None) => return Vec::new(),
        (false, _) if raw.contains('"') || raw.contains('\'') => return Vec::new(),
        (false, _) => (raw.to_owned(), false),
    };
    if prefix.is_empty() && !invoked && !in_quote {
        return Vec::new();
    }
    // Kutip penutup otomatis ikut digantikan.
    let end = match first_quote {
        Some(open) if text[offset..].starts_with(open) => offset + open.len_utf8(),
        _ => offset,
    };
    let range = from..end;
    let index = done.len();

    let mut candidates: Vec<Candidate> = Vec::new();
    if index == 0 {
        for command in REDIS_COMMANDS {
            if let Some(tier) = match_tier(command, &prefix, false) {
                candidates.push(Candidate {
                    tier,
                    group: 0,
                    suggestion: Suggestion {
                        label: (*command).to_owned(),
                        insert: (*command).to_owned(),
                        kind: Kind::Command,
                        detail: None,
                        range: range.clone(),
                    },
                });
            }
        }
    } else {
        let command = done[0].to_ascii_uppercase();
        let subcommands = REDIS_SUBCOMMANDS
            .iter()
            .find(|(name, _)| *name == command)
            .map(|(_, list)| *list);
        if let (1, Some(list)) = (index, subcommands) {
            for sub in list {
                if let Some(tier) = match_tier(sub, &prefix, false) {
                    candidates.push(Candidate {
                        tier,
                        group: 0,
                        suggestion: Suggestion {
                            label: (*sub).to_owned(),
                            insert: (*sub).to_owned(),
                            kind: Kind::Command,
                            detail: None,
                            range: range.clone(),
                        },
                    });
                }
            }
        } else {
            for key in &vocab.redis_keys {
                if let Some(tier) = match_tier(key, &prefix, true) {
                    candidates.push(Candidate {
                        tier,
                        group: 0,
                        suggestion: Suggestion {
                            label: key.clone(),
                            insert: if force_quote || redis_needs_quotes(key) {
                                redis_quote(key)
                            } else {
                                key.clone()
                            },
                            kind: Kind::Key,
                            detail: None,
                            range: range.clone(),
                        },
                    });
                }
            }
            if !in_quote {
                for option in REDIS_OPTIONS {
                    if let Some(tier) = match_tier(option, &prefix, false) {
                        candidates.push(Candidate {
                            tier,
                            group: 1,
                            suggestion: Suggestion {
                                label: (*option).to_owned(),
                                insert: (*option).to_owned(),
                                kind: Kind::Keyword,
                                detail: None,
                                range: range.clone(),
                            },
                        });
                    }
                }
            }
        }
    }
    let items = finish(candidates, &prefix);
    if in_quote {
        items
    } else {
        remove_exact(items, &prefix)
    }
}

// ---- Titik masuk -------------------------------------------------------------------------------

/// Saran untuk teks `text` dengan kursor di `offset` (byte). `invoked` bernilai true bila pengguna
/// memintanya (Ctrl+Space); tanpa itu saran hanya muncul saat ada ketikan atau setelah titik.
pub fn suggest(
    mode: Mode,
    dialect: Dialect,
    text: &str,
    offset: usize,
    vocab: &Vocabulary,
    invoked: bool,
) -> Vec<Suggestion> {
    let offset = clamp_boundary(text, offset);
    match mode {
        Mode::RedisConsole => suggest_redis(text, offset, vocab, invoked),
        Mode::MongoFilter | Mode::MongoConsole => {
            mongo::suggest(mode, text, offset, vocab, invoked)
        }
        Mode::SqlFilter | Mode::SqlConsole => {
            suggest_sql(mode, dialect, text, offset, vocab, invoked)
        }
    }
}

// ---- Penyedia saran untuk editor ---------------------------------------------------------------

pub struct SuggestProvider {
    vocab: Rc<RefCell<Vocabulary>>,
    mode: Mode,
    dialect: Dialect,
}

/// Pasang penyedia saran pada editor.
pub fn attach(
    editor: &mut EditorState,
    vocab: Rc<RefCell<Vocabulary>>,
    mode: Mode,
    dialect: Dialect,
) {
    let lsp = editor.lsp_mut();
    lsp.completion_provider = Some(Rc::new(SuggestProvider {
        vocab,
        mode,
        dialect,
    }));
    lsp.set_completion_highlighter(Rc::new(highlight_contains));
    lsp.completion_menu.max_width = px(380.);
}

fn kind_detail(suggestion: &Suggestion) -> String {
    if let Some(detail) = &suggestion.detail {
        return detail.clone();
    }
    match suggestion.kind {
        Kind::Column => t("column"),
        Kind::Table => t("table"),
        Kind::View => t("view"),
        Kind::Keyword => t("keyword"),
        Kind::Operator => t("operator"),
        Kind::Function => t("function"),
        Kind::Command => t("command"),
        Kind::Key => t("key"),
    }
    .to_owned()
}

fn lsp_kind(kind: Kind) -> CompletionItemKind {
    match kind {
        Kind::Column => CompletionItemKind::FIELD,
        Kind::Table => CompletionItemKind::STRUCT,
        Kind::View => CompletionItemKind::CLASS,
        Kind::Keyword => CompletionItemKind::KEYWORD,
        Kind::Operator => CompletionItemKind::OPERATOR,
        Kind::Function => CompletionItemKind::FUNCTION,
        Kind::Command => CompletionItemKind::METHOD,
        Kind::Key => CompletionItemKind::VARIABLE,
    }
}

impl CompletionProvider for SuggestProvider {
    fn completions(
        &self,
        text: &Rope,
        offset: usize,
        trigger: CompletionContext,
        _: &mut Window,
        _: &mut App,
    ) -> Task<Result<CompletionResponse>> {
        let invoked = trigger.trigger_kind == CompletionTriggerKind::INVOKED;
        let source = text.to_string();
        let found = suggest(
            self.mode,
            self.dialect,
            &source,
            offset,
            &self.vocab.borrow(),
            invoked,
        );
        let items = found
            .iter()
            .map(|suggestion| CompletionItem {
                label: suggestion.label.clone(),
                kind: Some(lsp_kind(suggestion.kind)),
                detail: Some(kind_detail(suggestion)),
                text_edit: Some(CompletionTextEdit::Edit(TextEdit {
                    range: LspRange::new(
                        text.offset_to_position(suggestion.range.start),
                        text.offset_to_position(suggestion.range.end),
                    ),
                    new_text: suggestion.insert.clone(),
                })),
                ..CompletionItem::default()
            })
            .collect();
        Task::ready(Ok(CompletionResponse::Array(items)))
    }

    /// Setiap ketikan (juga spasi dan hapus) menyegarkan daftar; tanpa kata yang diketik daftarnya
    /// kosong sehingga popup menutup sendiri.
    fn is_completion_trigger(&self, _: usize, _: &str, _: &mut App) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocab() -> Vocabulary {
        Vocabulary {
            columns: vec![
                Column {
                    name: "id".into(),
                    type_name: Some("integer".into()),
                },
                Column {
                    name: "name".into(),
                    type_name: Some("text".into()),
                },
                Column {
                    name: "created_at".into(),
                    type_name: None,
                },
                Column {
                    name: "Order Date".into(),
                    type_name: None,
                },
                Column {
                    name: "items".into(),
                    type_name: None,
                },
            ],
            tables: vec![
                Table {
                    schema: Some("public".into()),
                    name: "users".into(),
                    view: false,
                },
                Table {
                    schema: Some("public".into()),
                    name: "orders".into(),
                    view: false,
                },
                Table {
                    schema: Some("sales".into()),
                    name: "invoices".into(),
                    view: true,
                },
            ],
            redis_keys: vec![
                "user:1".into(),
                "user:2".into(),
                "session".into(),
                "my key".into(),
            ],
            ..Vocabulary::default()
        }
    }

    fn labels(items: &[Suggestion]) -> Vec<&str> {
        items.iter().map(|item| item.label.as_str()).collect()
    }

    fn run(mode: Mode, text: &str) -> Vec<Suggestion> {
        suggest(mode, Dialect::Postgres, text, text.len(), &vocab(), false)
    }

    fn pos(items: &[Suggestion], label: &str) -> usize {
        items
            .iter()
            .position(|item| item.label == label)
            .unwrap_or_else(|| panic!("{label} missing"))
    }

    #[test]
    fn prefix_matches_come_before_contains_matches() {
        // `at` prefixes nothing but is contained in created_at.
        let items = run(Mode::SqlFilter, "at");
        assert!(items.iter().any(|item| item.label == "created_at"));
        let items = run(Mode::SqlFilter, "na");
        assert_eq!(items[0].label, "name");
        let vocab = Vocabulary {
            columns: vec![
                Column {
                    name: "last_name".into(),
                    type_name: None,
                },
                Column {
                    name: "name".into(),
                    type_name: None,
                },
                Column {
                    name: "name_en".into(),
                    type_name: None,
                },
            ],
            ..Vocabulary::default()
        };
        let items = suggest(Mode::SqlFilter, Dialect::Postgres, "name", 4, &vocab, false);
        // A word that is already complete stays listed first while other matches exist.
        assert_eq!(labels(&items), ["name", "name_en", "last_name"]);
    }

    #[test]
    fn exact_match_stays_listed_unless_it_is_the_only_one() {
        // `name` is a column and `time_zone_name` also contains it: keep both, exact one first.
        let both = Vocabulary {
            columns: vec![Column {
                name: "name".into(),
                type_name: Some("text".into()),
            }],
            tables: vec![Table {
                schema: None,
                name: "time_zone_name".into(),
                view: false,
            }],
            ..Vocabulary::default()
        };
        let items = suggest(Mode::SqlFilter, Dialect::Postgres, "name", 4, &both, false);
        assert_eq!(labels(&items), ["name", "time_zone_name"]);
        // Alone, an exact match closes the menu so Enter can apply the filter.
        let vocab = Vocabulary {
            columns: vec![Column {
                name: "id".into(),
                type_name: None,
            }],
            ..Vocabulary::default()
        };
        let items = suggest(Mode::SqlFilter, Dialect::Postgres, "id", 2, &vocab, false);
        assert!(items.is_empty());
    }

    #[test]
    fn empty_prefix_needs_an_explicit_request() {
        assert!(run(Mode::SqlFilter, "id = ").is_empty());
        assert!(run(Mode::SqlFilter, "").is_empty());
        let invoked = suggest(Mode::SqlFilter, Dialect::Postgres, "", 0, &vocab(), true);
        assert_eq!(invoked[0].label, "id");
    }

    #[test]
    fn nothing_inside_strings_or_comments() {
        assert!(run(Mode::SqlFilter, "name = 'jo").is_empty());
        assert!(run(Mode::SqlFilter, "name = 'it''s na").is_empty());
        assert!(run(Mode::SqlConsole, "select 1 -- na").is_empty());
        assert!(run(Mode::SqlConsole, "select /* na").is_empty());
        // Closed string and closed comment end the special state.
        assert!(!run(Mode::SqlFilter, "name = 'jo' an").is_empty());
        assert!(!run(Mode::SqlConsole, "/* c */ sel").is_empty());
        assert!(!run(Mode::SqlConsole, "-- c\nsel").is_empty());
    }

    #[test]
    fn mariadb_double_quotes_are_strings_and_hash_is_a_comment() {
        let maria = |text: &str| {
            suggest(
                Mode::SqlConsole,
                Dialect::MariaDb,
                text,
                text.len(),
                &vocab(),
                false,
            )
        };
        assert!(maria("select \"na").is_empty());
        assert!(maria("select 1 # na").is_empty());
        let pg = suggest(
            Mode::SqlConsole,
            Dialect::Postgres,
            "select 1 # na",
            13,
            &vocab(),
            false,
        );
        assert!(!pg.is_empty());
    }

    #[test]
    fn numbers_get_no_suggestions() {
        assert!(run(Mode::SqlFilter, "id > 10").is_empty());
        assert!(run(Mode::SqlFilter, "id > 1e").is_empty());
    }

    #[test]
    fn filter_prefers_columns_over_keywords() {
        let items = run(Mode::SqlFilter, "i");
        let id = pos(&items, "id");
        let keyword = pos(&items, "IN");
        assert!(id < keyword);
        assert_eq!(items[id].kind, Kind::Column);
        assert_eq!(items[id].detail.as_deref(), Some("integer"));
        assert_eq!(items[keyword].kind, Kind::Operator);
    }

    #[test]
    fn after_a_column_operators_come_first() {
        let items = run(Mode::SqlFilter, "id i");
        assert!(pos(&items, "IN") < pos(&items, "items"));
        let items = run(Mode::SqlFilter, "id = 5 a");
        assert_eq!(items[0].label, "AND");
        // `IS` is followed by NOT/NULL.
        let items = suggest(
            Mode::SqlFilter,
            Dialect::Postgres,
            "id is ",
            6,
            &vocab(),
            true,
        );
        assert_eq!(labels(&items)[..2], ["NOT", "NULL"]);
    }

    #[test]
    fn ilike_is_postgres_only() {
        let pg = run(Mode::SqlFilter, "name ili");
        assert!(pg.iter().any(|item| item.label == "ILIKE"));
        let maria = suggest(
            Mode::SqlFilter,
            Dialect::MariaDb,
            "name ili",
            8,
            &vocab(),
            false,
        );
        assert!(maria.iter().all(|item| item.label != "ILIKE"));
        let maria = suggest(
            Mode::SqlFilter,
            Dialect::MariaDb,
            "name reg",
            8,
            &vocab(),
            false,
        );
        assert_eq!(maria[0].label, "REGEXP");
    }

    #[test]
    fn filter_has_no_statement_keywords() {
        let items = run(Mode::SqlFilter, "sel");
        assert!(items.iter().all(|item| item.label != "SELECT"));
        let items = run(Mode::SqlConsole, "sel");
        assert_eq!(items[0].label, "SELECT");
        assert_eq!(items[0].insert, "SELECT");
    }

    #[test]
    fn tables_come_first_after_from_and_join() {
        let items = run(Mode::SqlConsole, "select * from u");
        assert_eq!(items[0].label, "users");
        assert_eq!(items[0].kind, Kind::Table);
        let items = run(Mode::SqlConsole, "select * from users join ");
        assert!(items.is_empty());
        let items = suggest(
            Mode::SqlConsole,
            Dialect::Postgres,
            "select * from users join ",
            25,
            &vocab(),
            true,
        );
        assert_eq!(items[0].kind, Kind::Table);
        // A comma inside a FROM list keeps expecting tables.
        let items = run(Mode::SqlConsole, "select * from users, o");
        assert_eq!(items[0].label, "orders");
    }

    #[test]
    fn schema_tables_are_qualified_and_views_flagged() {
        let items = run(Mode::SqlConsole, "select * from inv");
        assert_eq!(items[0].label, "sales.invoices");
        assert_eq!(items[0].insert, "sales.invoices");
        assert_eq!(items[0].kind, Kind::View);
        let items = run(Mode::SqlConsole, "select * from sales.in");
        assert_eq!(items[0].label, "invoices");
        assert_eq!(items[0].insert, "invoices");
    }

    #[test]
    fn statement_start_offers_statement_keywords() {
        let items = run(Mode::SqlConsole, "i");
        assert!(items.iter().any(|item| item.label == "INSERT INTO"));
        assert!(items.iter().all(|item| item.label != "INNER JOIN"));
        // After a semicolon a new statement starts.
        let items = run(Mode::SqlConsole, "select 1; i");
        assert!(items.iter().any(|item| item.label == "INSERT INTO"));
        // Keywords are uppercased even when typed in lower case.
        let items = run(Mode::SqlConsole, "select * from users wh");
        assert_eq!(items[0].insert, "WHERE");
    }

    #[test]
    fn follower_words_win() {
        let items = suggest(
            Mode::SqlConsole,
            Dialect::Postgres,
            "select * from users order b",
            27,
            &vocab(),
            false,
        );
        assert_eq!(items[0].label, "BY");
        let items = run(Mode::SqlConsole, "select * from users group ");
        assert!(items.is_empty());
    }

    #[test]
    fn qualifier_after_dot_suggests_columns() {
        let items = run(Mode::SqlFilter, "users.");
        assert_eq!(items[0].label, "id");
        assert!(items.iter().all(|item| item.kind == Kind::Column));
        let items = run(Mode::SqlFilter, "users.na");
        assert_eq!(labels(&items), ["name"]);
        assert_eq!(items[0].range, 6..8);
        // A quoted qualifier works too.
        let items = run(Mode::SqlFilter, "\"users\".cr");
        assert_eq!(items[0].label, "created_at");
    }

    #[test]
    fn identifiers_are_quoted_per_dialect() {
        let pg = suggest(
            Mode::SqlFilter,
            Dialect::Postgres,
            "ord",
            3,
            &vocab(),
            false,
        );
        let date = pg.iter().find(|item| item.label == "Order Date").unwrap();
        assert_eq!(date.insert, "\"Order Date\"");
        assert_eq!(date.range, 0..3);
        let maria = suggest(Mode::SqlFilter, Dialect::MariaDb, "ord", 3, &vocab(), false);
        let date = maria
            .iter()
            .find(|item| item.label == "Order Date")
            .unwrap();
        assert_eq!(date.insert, "`Order Date`");
        // Plain names stay bare; reserved words and quote characters are quoted.
        assert_eq!(identifier("created_at", Dialect::Postgres), "created_at");
        assert_eq!(identifier("order", Dialect::Postgres), "\"order\"");
        assert_eq!(identifier("a\"b", Dialect::Postgres), "\"a\"\"b\"");
        assert_eq!(identifier("a`b", Dialect::MariaDb), "`a``b`");
        assert_eq!(identifier("2fast", Dialect::MariaDb), "`2fast`");
    }

    #[test]
    fn inside_a_quoted_identifier_names_are_offered_with_quotes() {
        let text = "\"Order D\"";
        let items = suggest(Mode::SqlFilter, Dialect::Postgres, text, 8, &vocab(), false);
        assert_eq!(items[0].label, "Order Date");
        assert_eq!(items[0].insert, "\"Order Date\"");
        // The auto-inserted closing quote after the caret is replaced as well.
        assert_eq!(items[0].range, 0..9);
        // Even a plain column gets quoted, because the opening quote is already there.
        let items = suggest(
            Mode::SqlFilter,
            Dialect::Postgres,
            "\"na",
            3,
            &vocab(),
            false,
        );
        assert_eq!(items[0].insert, "\"name\"");
        let items = suggest(Mode::SqlFilter, Dialect::MariaDb, "`na", 3, &vocab(), false);
        assert_eq!(items[0].insert, "`name`");
    }

    #[test]
    fn types_only_after_cast_ddl_or_as() {
        let items = run(Mode::SqlConsole, "select id::te");
        assert_eq!(labels(&items), ["TEXT"]);
        let items = run(Mode::SqlConsole, "create table t (id int");
        assert!(
            items
                .iter()
                .any(|item| item.insert == "INT" && item.kind == Kind::Keyword)
        );
        let items = run(Mode::SqlConsole, "create table t (id bigi");
        assert_eq!(items[0].label, "BIGINT");
        let items = run(Mode::SqlConsole, "select bigi");
        assert!(items.is_empty());
    }

    #[test]
    fn functions_insert_an_opening_parenthesis() {
        let items = run(Mode::SqlConsole, "select coal");
        assert_eq!(items[0].label, "COALESCE");
        assert_eq!(items[0].insert, "COALESCE(");
        assert_eq!(items[0].kind, Kind::Function);
        let maria = suggest(
            Mode::SqlConsole,
            Dialect::MariaDb,
            "select ifn",
            10,
            &vocab(),
            false,
        );
        assert_eq!(maria[0].label, "IFNULL");
        assert!(run(Mode::SqlConsole, "select ifn").is_empty());
    }

    #[test]
    fn results_are_capped() {
        let columns = (0..100)
            .map(|index| Column {
                name: format!("col_{index}"),
                type_name: None,
            })
            .collect();
        let vocab = Vocabulary {
            columns,
            ..Vocabulary::default()
        };
        let items = suggest(Mode::SqlFilter, Dialect::Postgres, "col", 3, &vocab, false);
        assert_eq!(items.len(), MAX_ITEMS);
        let items = suggest(Mode::SqlFilter, Dialect::Postgres, "", 0, &vocab, true);
        assert_eq!(items.len(), MAX_ITEMS);
        assert_eq!(items[0].label, "col_0");
    }

    #[test]
    fn caret_in_the_middle_only_looks_backwards() {
        let text = "na = 1";
        let items = suggest(Mode::SqlFilter, Dialect::Postgres, text, 2, &vocab(), false);
        assert_eq!(items[0].label, "name");
        assert_eq!(items[0].range, 0..2);
        // Offsets inside a multi-byte character are clamped, not panicking.
        let text = "é";
        let _ = suggest(Mode::SqlFilter, Dialect::Postgres, text, 1, &vocab(), false);
    }

    #[test]
    fn redis_first_token_is_a_command() {
        let items = run(Mode::RedisConsole, "hg");
        assert_eq!(items[0].kind, Kind::Command);
        assert!(labels(&items).contains(&"HGETALL"));
        assert_eq!(
            items
                .iter()
                .find(|item| item.label == "HGETALL")
                .unwrap()
                .insert,
            "HGETALL"
        );
        // A full command name stays first while longer commands also match.
        let items = run(Mode::RedisConsole, "GET");
        assert_eq!(items[0].label, "GET");
        assert!(items.iter().any(|item| item.label == "GETRANGE"));
        // Each line is its own command.
        let items = run(Mode::RedisConsole, "GET a\nsad");
        assert_eq!(items[0].label, "SADD");
        // Without the explicit request an empty line offers nothing.
        assert!(run(Mode::RedisConsole, "GET a\n").is_empty());
        let invoked = suggest(
            Mode::RedisConsole,
            Dialect::Postgres,
            "GET a\n",
            6,
            &vocab(),
            true,
        );
        assert_eq!(invoked[0].label, "GET");
    }

    #[test]
    fn redis_arguments_are_keys_then_options() {
        let items = run(Mode::RedisConsole, "GET us");
        assert_eq!(labels(&items), ["user:1", "user:2"]);
        assert_eq!(items[0].kind, Kind::Key);
        assert_eq!(items[0].range, 4..6);
        // Contains match for keys.
        let items = run(Mode::RedisConsole, "GET sion");
        assert_eq!(labels(&items), ["session"]);
        // Options after keys.
        let items = run(Mode::RedisConsole, "ZRANGE user:1 0 -1 withs");
        assert_eq!(labels(&items), ["WITHSCORES"]);
        let items = run(Mode::RedisConsole, "SET user:1 v e");
        assert!(
            items
                .iter()
                .any(|item| item.label == "EX" && item.kind == Kind::Keyword)
        );
    }

    #[test]
    fn redis_keys_with_spaces_are_quoted() {
        let items = run(Mode::RedisConsole, "GET my");
        assert_eq!(items[0].label, "my key");
        assert_eq!(items[0].insert, "\"my key\"");
        // Typing inside an opened quote keeps quoting and swallows the auto-closed quote.
        let text = "GET \"my\"";
        let items = suggest(
            Mode::RedisConsole,
            Dialect::Postgres,
            text,
            7,
            &vocab(),
            false,
        );
        assert_eq!(items[0].insert, "\"my key\"");
        assert_eq!(items[0].range, 4..8);
        assert_eq!(redis_quote("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }

    #[test]
    fn redis_subcommands_and_comments() {
        let items = run(Mode::RedisConsole, "CONFIG g");
        assert_eq!(labels(&items), ["GET"]);
        assert_eq!(items[0].kind, Kind::Command);
        assert!(run(Mode::RedisConsole, "# GE").is_empty());
        assert!(run(Mode::RedisConsole, "SET a \"unfinished va").is_empty());
    }

    #[test]
    fn redis_command_list_is_complete_and_unique() {
        assert!(REDIS_COMMANDS.len() >= 200);
        let mut seen = std::collections::HashSet::new();
        for command in REDIS_COMMANDS {
            assert!(seen.insert(*command), "duplicate command {command}");
            assert_eq!(*command, command.to_ascii_uppercase());
        }
    }

    #[test]
    fn vocabulary_prefers_structure_over_rows() {
        let mut vocab = Vocabulary::default();
        vocab.set_columns_from_rows(&["a".to_owned()]);
        assert_eq!(vocab.columns[0].type_name, None);
        vocab.set_columns_from_structure(vec![Column {
            name: "a".into(),
            type_name: Some("int".into()),
        }]);
        vocab.set_columns_from_rows(&["b".to_owned()]);
        assert_eq!(vocab.columns[0].name, "a");
        vocab.clear_columns();
        vocab.set_columns_from_rows(&["b".to_owned()]);
        assert_eq!(vocab.columns[0].name, "b");
    }

    #[test]
    fn every_word_scope_is_sane() {
        for entry in SQL_WORDS {
            assert_eq!(entry.text, entry.text.to_ascii_uppercase());
            assert!(entry.scope & (F | C) != 0, "{} unreachable", entry.text);
        }
        for (_, followers) in FOLLOWERS {
            for follower in *followers {
                assert!(
                    SQL_WORDS.iter().any(|entry| entry.text == *follower),
                    "missing follower {follower}"
                );
            }
        }
    }
}
