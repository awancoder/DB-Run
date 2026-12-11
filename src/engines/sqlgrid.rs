//! Pembantu bersama klien data SQL (PostgreSQL dan MariaDB): penyusun SQL yang aman, pemindai
//! tanda kutip/komentar, dan pengurai keluaran klien baris perintah menjadi [`Grid`].
//!
//! Format keluaran dipilih lewat percobaan dengan klien aslinya (bukan CSV):
//!
//! * `psql --csv` tidak membedakan NULL dari string kosong, tidak memisahkan hasil dari beberapa
//!   perintah, dan tag perintah (`UPDATE 3`) tampak seperti baris data. Karena itu `psql` dijalankan
//!   dengan `-A -0 -F <pemisah> -P null=<penanda>`: setiap record berakhir byte NUL (yang tidak
//!   mungkin ada di teks PostgreSQL), kolom dipisah deret karakter kontrol, NULL memakai penanda
//!   khusus, dan setiap hasil diakhiri baris `(N rows)` sehingga tag perintah dapat dikenali.
//! * `mariadb --batch` mencetak NULL sebagai teks `NULL`; `--xml` memberi `xsi:nil="true"` sehingga
//!   NULL, string kosong, tab, baris baru, dan tanda kutip tidak ambigu.
//!
//! Di Windows klien memakai mode teks, jadi setiap `\n` keluar sebagai `\r\n`. Mengganti semua
//! `\r\n` menjadi `\n` mengembalikan data persis (`\r\n` asli keluar sebagai `\r\r\n`).

use crate::core::{
    browse::{Grid, MAX_GRID_ROWS, RowRequest},
    engine::EngineResult,
};
use crate::i18n::t;

/// Dialek SQL; menentukan cara mengutip dan memindai.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Dialect {
    Postgres,
    MariaDb,
}

// ---- Mengutip ----------------------------------------------------------------------------

/// Pengenal berkutip: `"x"` (PostgreSQL) atau `` `x` `` (MariaDB); tanda kutip di dalamnya digandakan.
pub fn quote_ident(dialect: Dialect, name: &str) -> String {
    let quote = match dialect {
        Dialect::Postgres => '"',
        Dialect::MariaDb => '`',
    };
    let mut out = String::with_capacity(name.len() + 2);
    out.push(quote);
    for c in name.chars() {
        if c == quote {
            out.push(quote);
        }
        out.push(c);
    }
    out.push(quote);
    out
}

/// Literal string SQL. PostgreSQL memakai bentuk `E'..'` bila ada backslash supaya hasilnya sama
/// berapa pun nilai `standard_conforming_strings`; MariaDB menggandakan backslash.
pub fn literal(dialect: Dialect, value: &str) -> String {
    let escaped = value.replace('\'', "''");
    match dialect {
        Dialect::Postgres if value.contains('\\') => {
            format!("E'{}'", escaped.replace('\\', "\\\\"))
        }
        Dialect::Postgres => format!("'{escaped}'"),
        Dialect::MariaDb => format!("'{}'", escaped.replace('\\', "\\\\")),
    }
}

/// Karakter escape untuk `LIKE ... ESCAPE '!'`; dipilih selain backslash agar sama di kedua dialek.
pub const LIKE_ESCAPE: char = '!';

/// Netralkan `%`, `_`, dan karakter escape itu sendiri supaya pencarian bersifat "mengandung".
pub fn like_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '%' | '_' | LIKE_ESCAPE) {
            out.push(LIKE_ESCAPE);
        }
        out.push(c);
    }
    out
}

/// Literal pola `%teks%` siap dipakai setelah `LIKE`/`ILIKE` (disertai `ESCAPE '!'`).
pub fn like_contains(dialect: Dialect, search: &str) -> String {
    literal(dialect, &format!("%{}%", like_escape(search.trim())))
}

// ---- Pemindai ----------------------------------------------------------------------------

/// Hasil pemindaian: karakter di luar string, pengenal berkutip, dan komentar.
struct Scan {
    /// Karakter "kode" (string diwakili satu tanda kutip pembuka).
    code: Vec<char>,
    /// Ada penanda komentar di luar string.
    comment: bool,
    /// String/komentar tidak ditutup.
    unterminated: bool,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn scan(sql: &str, dialect: Dialect) -> Scan {
    let chars: Vec<char> = sql.chars().collect();
    let count = chars.len();
    let mut result = Scan {
        code: Vec::new(),
        comment: false,
        unterminated: false,
    };
    let mut i = 0;
    while i < count {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            '\'' | '"' | '`' if c == '`' && dialect == Dialect::Postgres => {
                result.code.push(c);
                i += 1;
            }
            '\'' | '"' | '`' => {
                // PostgreSQL: backslash hanya berlaku di E'...'. MariaDB: selalu.
                let escapes = match dialect {
                    Dialect::MariaDb => c != '`',
                    Dialect::Postgres => {
                        c == '\''
                            && i > 0
                            && matches!(chars[i - 1], 'e' | 'E')
                            && (i < 2 || !is_word(chars[i - 2]))
                    }
                };
                result.code.push(c);
                i += 1;
                let mut closed = false;
                while i < count {
                    if escapes && chars[i] == '\\' {
                        i += 2;
                    } else if chars[i] == c {
                        if chars.get(i + 1) == Some(&c) {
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
                result.unterminated |= !closed;
            }
            '$' if dialect == Dialect::Postgres && (i == 0 || !is_word(chars[i - 1])) => {
                // `$tag$ ... $tag$`; `$1` adalah parameter, bukan kutipan.
                let mut j = i + 1;
                while j < count && is_word(chars[j]) && !(j == i + 1 && chars[j].is_ascii_digit()) {
                    j += 1;
                }
                if j < count && chars[j] == '$' {
                    let tag: Vec<char> = chars[i..=j].to_vec();
                    let mut k = j + 1;
                    let mut closed = false;
                    while k + tag.len() <= count {
                        if chars[k..k + tag.len()] == tag[..] {
                            k += tag.len();
                            closed = true;
                            break;
                        }
                        k += 1;
                    }
                    result.code.push('\'');
                    result.unterminated |= !closed;
                    i = if closed { k } else { count };
                } else {
                    result.code.push(c);
                    i += 1;
                }
            }
            '-' if next == Some('-')
                && (dialect == Dialect::Postgres
                    || chars
                        .get(i + 2)
                        .is_none_or(|after| after.is_whitespace() || after.is_control())) =>
            {
                result.comment = true;
                while i < count && chars[i] != '\n' {
                    i += 1;
                }
            }
            '#' if dialect == Dialect::MariaDb => {
                result.comment = true;
                while i < count && chars[i] != '\n' {
                    i += 1;
                }
            }
            '/' if next == Some('*') => {
                result.comment = true;
                let mut depth = 1;
                i += 2;
                while i < count && depth > 0 {
                    if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                        depth -= 1;
                        i += 2;
                    } else if dialect == Dialect::Postgres
                        && chars[i] == '/'
                        && chars.get(i + 1) == Some(&'*')
                    {
                        depth += 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                result.unterminated |= depth > 0;
                // Komentar bertindak sebagai spasi.
                result.code.push(' ');
            }
            _ => {
                result.code.push(c);
                i += 1;
            }
        }
    }
    result
}

/// Kata pertama (huruf kecil) setiap perintah di luar string dan komentar.
fn statement_words(code: &[char]) -> Vec<String> {
    let mut words = Vec::new();
    let mut at_start = true;
    let mut word = String::new();
    for &c in code {
        if at_start {
            if is_word(c) {
                word.push(c.to_ascii_lowercase());
                continue;
            }
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
                at_start = false;
            } else if c.is_whitespace() {
                continue;
            } else {
                at_start = false;
            }
        }
        if c == ';' {
            at_start = true;
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

// ---- Validasi masukan --------------------------------------------------------------------

/// Kata perintah klien MariaDB yang menjalankan program atau menyentuh berkas di komputer ini.
const MARIADB_CLIENT_WORDS: &[&str] = &["system", "source", "tee", "pager", "edit"];

/// Hasil pemeriksaan masukan konsol.
#[derive(Debug, Eq, PartialEq)]
pub struct ConsoleInput {
    /// Kata pertama perintah terakhir (huruf kecil); kosong bila tidak ada.
    pub last_word: String,
    /// Masukan mengubah pemisah perintah (`DELIMITER`), jadi SQL tambahan tidak boleh ditempel.
    pub custom_delimiter: bool,
}

/// Periksa teks konsol: tidak kosong dan tanpa perintah klien (`\!`, `\copy`, `system`, ...) yang
/// akan dijalankan klien di komputer ini, bukan di server.
pub fn check_console_input(dialect: Dialect, sql: &str) -> EngineResult<ConsoleInput> {
    if sql.trim().is_empty() {
        return Err(t("Type a SQL statement first").into());
    }
    let scanned = scan(sql, dialect);
    let words = statement_words(&scanned.code);
    let forbidden = scanned.code.contains(&'\\')
        || (dialect == Dialect::MariaDb
            && words
                .iter()
                .any(|word| MARIADB_CLIENT_WORDS.contains(&word.as_str())));
    if forbidden {
        return Err(
            t("Client commands such as \\! or system are not allowed in the console").into(),
        );
    }
    Ok(ConsoleInput {
        last_word: words.last().cloned().unwrap_or_default(),
        custom_delimiter: words.iter().any(|word| word == "delimiter"),
    })
}

/// Pernyataan yang boleh dibuka pada mode baca-saja.
const READ_ONLY_FIRST: &[&str] = &[
    "select", "with", "show", "explain", "values", "table", "describe", "desc",
];

/// Kata yang tidak boleh muncul di mana pun (di luar string dan komentar) pada mode baca-saja:
/// penulisan di dalam CTE, `SELECT ... INTO`, `EXPLAIN ANALYZE` (menjalankan kueri), dan fungsi
/// yang menyentuh berkas, sesi lain, atau keadaan server. Ini lapisan pertama; lapisan terakhir
/// adalah transaksi baca-saja di server. Pengguna PostgreSQL di sini adalah superuser, jadi
/// fungsi administrasi sengaja ditolak lebih luas daripada yang perlu.
const READ_ONLY_FORBIDDEN: &[&str] = &[
    "insert",
    "update",
    "delete",
    "merge",
    "into",
    "copy",
    "call",
    "do",
    "analyze",
    "analyse",
    "outfile",
    "dumpfile",
    "load_file",
    "lo_import",
    "lo_export",
    "pg_read_file",
    "pg_read_binary_file",
    "pg_ls_dir",
    "pg_stat_file",
    "pg_terminate_backend",
    "pg_cancel_backend",
    "pg_reload_conf",
    "set_config",
    "dblink",
    "dblink_exec",
    // Mengubah data lewat fungsi, atau menahan server (kueri baca tidak butuh ini).
    "nextval",
    "setval",
    "lo_create",
    "lo_creat",
    "lo_unlink",
    "lo_put",
    "lo_from_bytea",
    "lo_truncate",
    "lo_open",
    "lowrite",
    "pg_sleep",
    "pg_sleep_for",
    "pg_sleep_until",
    "sleep",
    "benchmark",
    "get_lock",
    "release_lock",
    "pg_advisory_lock",
    "pg_advisory_xact_lock",
    "pg_logfile_rotate",
    "pg_switch_wal",
    "pg_switch_xlog",
    "pg_create_restore_point",
    "pg_promote",
    "pg_rotate_logfile",
    "pg_current_logfile",
];

/// Awalan nama fungsi yang ditolak: seluruh keluarga fungsi administrasi PostgreSQL yang membaca
/// isi direktori server (`pg_ls_logdir`, `pg_ls_waldir`, ...) atau mengubah replikasi dan
/// pencadangan server.
const READ_ONLY_FORBIDDEN_PREFIXES: &[&str] = &[
    "pg_ls_",
    "pg_replication_",
    "pg_create_",
    "pg_drop_",
    "pg_backup_",
    "pg_start_backup",
    "pg_stop_backup",
    "pg_wal_replay_",
    "pg_import_",
    "pg_export_",
    "pg_file_",
];

fn is_forbidden_word(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    READ_ONLY_FORBIDDEN.contains(&word.as_str())
        || READ_ONLY_FORBIDDEN_PREFIXES
            .iter()
            .any(|prefix| word.starts_with(prefix))
}

/// Terima hanya SQL baca (`SELECT`, `WITH`, `SHOW`, `EXPLAIN`, ...). Dipakai untuk klien luar
/// (server MCP) yang tidak diizinkan mengubah data.
pub fn check_read_only(dialect: Dialect, sql: &str) -> EngineResult<()> {
    let refuse = || -> EngineResult<()> {
        Err(t("Read-only mode: only SELECT, SHOW, EXPLAIN and similar statements are allowed. Allow data changes in DB Run Settings to run others.").into())
    };
    let scanned = scan(sql, dialect);
    // Komentar bersyarat MariaDB (`/*! ... */`) dijalankan server, padahal dianggap komentar di sini.
    if scanned.unterminated
        || (dialect == Dialect::MariaDb && (sql.contains("/*!") || sql.contains("/*M!")))
    {
        return refuse();
    }
    let code: String = scanned.code.iter().collect();
    for statement in code
        .split(';')
        .map(str::trim)
        .filter(|statement| !statement.is_empty())
    {
        if !statement.starts_with('(') {
            let first: String = statement.chars().take_while(|c| is_word(*c)).collect();
            if !READ_ONLY_FIRST.contains(&first.to_ascii_lowercase().as_str()) {
                return refuse();
            }
        }
    }
    let forbidden = code.split(|c: char| !is_word(c)).any(is_forbidden_word);
    if forbidden { refuse() } else { Ok(()) }
}

/// Bersihkan filter `WHERE`: kosong/spasi = tanpa filter. Titik koma dan penanda komentar di luar
/// string ditolak supaya filter tidak bisa memotong atau menyambung perintah.
pub fn clean_filter(dialect: Dialect, filter: &str) -> EngineResult<Option<String>> {
    let filter = filter.trim();
    if filter.is_empty() {
        return Ok(None);
    }
    let scanned = scan(filter, dialect);
    if scanned.code.contains(&';') || scanned.comment {
        return Err(t("The filter cannot contain ; or comments").into());
    }
    if scanned.unterminated {
        return Err(t("The filter has an unclosed quote or comment").into());
    }
    Ok(Some(filter.to_owned()))
}

/// Batas baris per halaman: 1..=`MAX_GRID_ROWS`.
pub fn page_limit(limit: u64) -> u64 {
    limit.clamp(1, MAX_GRID_ROWS as u64)
}

/// `FROM <tabel> [WHERE (<filter>)]` untuk hitung dan halaman. `table` sudah dikutip.
fn from_clause(dialect: Dialect, table: &str, request: &RowRequest) -> EngineResult<String> {
    Ok(match clean_filter(dialect, &request.filter)? {
        Some(filter) => format!("FROM {table} WHERE ({filter})"),
        None => format!("FROM {table}"),
    })
}

/// `SELECT * FROM <tabel> [WHERE (..)] [ORDER BY ..] LIMIT n OFFSET m`.
pub fn page_sql(dialect: Dialect, table: &str, request: &RowRequest) -> EngineResult<String> {
    let mut sql = format!("SELECT * {}", from_clause(dialect, table, request)?);
    if let Some((column, descending)) = &request.order
        && !column.is_empty()
    {
        let direction = if *descending { "DESC" } else { "ASC" };
        sql.push_str(&format!(
            " ORDER BY {} {direction}",
            quote_ident(dialect, column)
        ));
    }
    sql.push_str(&format!(
        " LIMIT {} OFFSET {};",
        page_limit(request.limit),
        request.offset
    ));
    Ok(sql)
}

/// `SELECT COUNT(*) FROM <tabel> [WHERE (..)]` dengan filter yang sama seperti [`page_sql`].
pub fn count_sql(dialect: Dialect, table: &str, request: &RowRequest) -> EngineResult<String> {
    Ok(format!(
        "SELECT COUNT(*) {};",
        from_clause(dialect, table, request)?
    ))
}

// ---- Pengurai keluaran -------------------------------------------------------------------

/// Pemisah kolom `psql` (deret karakter kontrol yang praktis tidak ada di data).
pub const PSQL_FIELD_SEP: &str = "\u{1f}\u{1e}\u{1f}";
/// Penanda NULL `psql`.
pub const PSQL_NULL: &str = "\u{1f}\u{1d}NULL\u{1d}\u{1f}";

/// Keluaran `psql` yang sudah diurai.
#[derive(Debug, Default)]
pub struct PsqlOutput {
    /// Hasil berbaris, sesuai urutan perintah.
    pub grids: Vec<Grid>,
    /// Tag perintah tanpa baris (`INSERT 0 1`, `CREATE TABLE`), sesuai urutan perintah.
    pub tags: Vec<String>,
}

/// Kembalikan `\r\n` menjadi `\n` (lihat dokumentasi modul); hanya diperlukan di Windows.
pub fn normalize_newlines(text: &str, windows: bool) -> String {
    if windows {
        text.replace("\r\n", "\n")
    } else {
        text.to_owned()
    }
}

fn is_tag_line(line: &str) -> bool {
    line.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && line.len() <= 64
        && line.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')
}

/// Pisahkan tag perintah (baris berakhir `\n`) yang mendahului sisa teks.
fn take_tags<'a>(mut text: &'a str, tags: &mut Vec<String>) -> &'a str {
    while let Some(end) = text.find('\n') {
        let line = text[..end].trim_end_matches('\r');
        if !is_tag_line(line) {
            break;
        }
        tags.push(line.to_owned());
        text = &text[end + 1..];
    }
    text
}

/// `(3 rows)` / `(1 row)` -> jumlahnya.
fn footer_count(token: &str) -> Option<usize> {
    let inner = token.strip_prefix('(')?;
    let number = inner
        .strip_suffix(" rows)")
        .or_else(|| inner.strip_suffix(" row)"))?;
    number.parse().ok()
}

fn psql_cell(value: &str) -> Option<String> {
    (value != PSQL_NULL).then(|| value.to_owned())
}

/// Urai keluaran `psql -A -0 -F <PSQL_FIELD_SEP> -P null=<PSQL_NULL>` (tanpa `-q`, `-t`).
/// `truncated`: keluaran dipotong di tengah (klien dihentikan).
pub fn parse_psql(bytes: &[u8], truncated: bool) -> PsqlOutput {
    let text = normalize_newlines(&String::from_utf8_lossy(bytes), cfg!(windows));
    let mut parts: Vec<&str> = text.split('\0').collect();
    // Potongan terakhir tidak diakhiri NUL: hanya tag perintah (atau sisa yang terpotong).
    let tail = parts.pop().unwrap_or("");
    let mut output = PsqlOutput::default();
    let mut current: Option<(Grid, usize)> = None;
    for token in parts {
        match &mut current {
            None => {
                let header = take_tags(token, &mut output.tags);
                let columns = header.split(PSQL_FIELD_SEP).map(str::to_owned).collect();
                current = Some((
                    Grid {
                        columns,
                        ..Grid::default()
                    },
                    0,
                ));
            }
            Some((grid, seen)) => {
                if footer_count(token) == Some(*seen) {
                    output.grids.push(std::mem::take(grid));
                    current = None;
                } else {
                    if *seen < MAX_GRID_ROWS {
                        grid.rows
                            .push(token.split(PSQL_FIELD_SEP).map(psql_cell).collect());
                    } else {
                        grid.truncated = true;
                    }
                    *seen += 1;
                }
            }
        }
    }
    if let Some((mut grid, _)) = current {
        grid.truncated = true;
        output.grids.push(grid);
    }
    if !truncated {
        take_tags(tail, &mut output.tags);
    }
    output
}

fn unescape_xml(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else { break };
        let entity = &rest[1..end];
        let decoded = match entity {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Urai keluaran `mariadb --xml`: satu [`Grid`] per `<resultset>`. Hasil tanpa baris tidak
/// memiliki nama kolom (klien tidak mencetaknya).
pub fn parse_mariadb_xml(text: &str) -> Vec<Grid> {
    const FIELD: &str = "<field name=\"";
    let mut grids = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("<resultset") {
        rest = &rest[at..];
        let Some(open_end) = rest.find('>') else {
            break;
        };
        let empty_tag = rest[..open_end].ends_with('/');
        rest = &rest[open_end + 1..];
        let (body, closed) = if empty_tag {
            ("", true)
        } else {
            match rest.find("</resultset>") {
                Some(end) => {
                    let body = &rest[..end];
                    rest = &rest[end + "</resultset>".len()..];
                    (body, true)
                }
                None => {
                    let body = rest;
                    rest = "";
                    (body, false)
                }
            }
        };

        let mut grid = Grid {
            truncated: !closed,
            ..Grid::default()
        };
        let mut cursor = body;
        let mut seen = 0usize;
        while let Some(row_at) = cursor.find("<row>") {
            cursor = &cursor[row_at + "<row>".len()..];
            // Baris yang terpotong (tanpa </row>) dibuang.
            let Some(row_end) = cursor.find("</row>") else {
                grid.truncated = true;
                break;
            };
            let mut row_text = &cursor[..row_end];
            cursor = &cursor[row_end + "</row>".len()..];
            let mut names = Vec::new();
            let mut cells = Vec::new();
            while let Some(field_at) = row_text.find(FIELD) {
                row_text = &row_text[field_at + FIELD.len()..];
                let Some(name_end) = row_text.find('"') else {
                    break;
                };
                names.push(unescape_xml(&row_text[..name_end]));
                row_text = &row_text[name_end + 1..];
                if let Some(after) = row_text.strip_prefix(" xsi:nil=\"true\" />") {
                    cells.push(None);
                    row_text = after;
                } else {
                    let value_start = row_text.find('>').map_or(0, |gt| gt + 1);
                    let value_end = row_text.find("</field>").unwrap_or(row_text.len());
                    cells.push(Some(unescape_xml(
                        &row_text[value_start.min(value_end)..value_end],
                    )));
                    row_text = &row_text[(value_end + "</field>".len()).min(row_text.len())..];
                }
            }
            if grid.columns.is_empty() {
                grid.columns = names;
            }
            if seen < MAX_GRID_ROWS {
                grid.rows.push(cells);
            } else {
                grid.truncated = true;
            }
            seen += 1;
        }
        grids.push(grid);
    }
    grids
}

// ---- Pesan dan galat ---------------------------------------------------------------------

/// "1 row affected" / "N rows affected".
pub fn rows_message(count: u64) -> String {
    if count == 1 {
        t("1 row affected").to_owned()
    } else {
        crate::tf!("{count} rows affected", count = count)
    }
}

/// Tag perintah PostgreSQL menjadi pesan: `INSERT 0 3` -> "3 rows affected"; tag lain apa adanya.
pub fn describe_tag(tag: &str) -> String {
    let command = tag.split_whitespace().next().unwrap_or("");
    let count = tag
        .split_whitespace()
        .next_back()
        .and_then(|word| word.parse::<u64>().ok());
    match (command, count) {
        ("INSERT" | "UPDATE" | "DELETE" | "MERGE" | "COPY" | "MOVE" | "FETCH", Some(count)) => {
            rows_message(count)
        }
        _ => tag.to_owned(),
    }
}

/// Buang awalan `psql:<stdin>:N: ` dan baris NOTICE dari galat `psql`.
pub fn clean_psql_error(stderr: &str) -> String {
    let lines: Vec<String> = stderr
        .lines()
        .filter_map(|line| {
            let line = if let Some(rest) = line.strip_prefix("psql:") {
                rest.split_once(": ").map_or(rest, |(_, message)| message)
            } else {
                line
            };
            let line = line.strip_prefix("error: ").unwrap_or(line).trim_end();
            let ignored = ["NOTICE:", "INFO:", "DEBUG:", "LOG:"]
                .iter()
                .any(|prefix| line.starts_with(prefix));
            (!ignored && !line.is_empty()).then(|| line.replacen("ERROR:  ", "ERROR: ", 1))
        })
        .collect();
    finish_error(lines)
}

/// Buang peringatan klien MariaDB dari galatnya; `ERROR 1146 (42S02) at line 3: ...` dipertahankan.
pub fn clean_mariadb_error(stderr: &str) -> String {
    let lines = stderr
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.starts_with("WARNING: option --ssl-verify"))
        .map(str::to_owned)
        .collect();
    finish_error(lines)
}

fn finish_error(lines: Vec<String>) -> String {
    let text = lines.join("\n");
    let text: String = text.trim().chars().take(1500).collect();
    if text.is_empty() {
        t("The database returned an error").to_owned()
    } else {
        text
    }
}

/// Angka perkiraan baris; kosong, tak terbaca, atau negatif -> `None`.
pub fn parse_estimate(value: Option<&String>) -> Option<u64> {
    let text = value?.trim();
    text.parse::<u64>().ok().or_else(|| {
        let number: f64 = text.parse().ok()?;
        (number >= 0.0 && number.is_finite()).then_some(number as u64)
    })
}

/// Ukuran manusiawi: `512 B`, `1.5 MB`.
pub fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Satu sel pertama dari hasil pertama (mis. `COUNT(*)`).
pub fn first_cell(grid: &Grid) -> Option<&String> {
    grid.rows.first()?.first()?.as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[Option<&str>]) -> Vec<Option<String>> {
        cells.iter().map(|cell| cell.map(str::to_owned)).collect()
    }

    // ---- mengutip

    #[test]
    fn identifiers_are_quoted_and_escaped() {
        assert_eq!(quote_ident(Dialect::Postgres, "users"), "\"users\"");
        assert_eq!(quote_ident(Dialect::Postgres, "we\"ird"), "\"we\"\"ird\"");
        assert_eq!(quote_ident(Dialect::Postgres, "a`b"), "\"a`b\"");
        assert_eq!(quote_ident(Dialect::MariaDb, "users"), "`users`");
        assert_eq!(quote_ident(Dialect::MariaDb, "we`ird"), "`we``ird`");
        assert_eq!(quote_ident(Dialect::MariaDb, "a\"b"), "`a\"b`");
    }

    #[test]
    fn literals_are_escaped() {
        assert_eq!(literal(Dialect::Postgres, "it's"), "'it''s'");
        assert_eq!(literal(Dialect::Postgres, "a\\b"), "E'a\\\\b'");
        assert_eq!(literal(Dialect::MariaDb, "it's"), "'it''s'");
        assert_eq!(literal(Dialect::MariaDb, "a\\b'"), "'a\\\\b'''");
    }

    #[test]
    fn like_wildcards_are_escaped() {
        assert_eq!(like_escape("50%_off!"), "50!%!_off!!");
        assert_eq!(like_contains(Dialect::Postgres, " a_b "), "'%a!_b%'");
        assert_eq!(like_contains(Dialect::MariaDb, "x"), "'%x%'");
    }

    // ---- pemindai dan validasi

    #[test]
    fn filter_blank_means_no_filter() {
        assert_eq!(clean_filter(Dialect::Postgres, "   \n\t").unwrap(), None);
        assert_eq!(clean_filter(Dialect::MariaDb, "").unwrap(), None);
        assert_eq!(
            clean_filter(Dialect::Postgres, "  id > 3 ")
                .unwrap()
                .as_deref(),
            Some("id > 3")
        );
    }

    #[test]
    fn filter_rejects_semicolons_and_comments_outside_strings() {
        for dialect in [Dialect::Postgres, Dialect::MariaDb] {
            assert!(clean_filter(dialect, "1=1; drop table x").is_err());
            assert!(clean_filter(dialect, "a = 1 -- x").is_err());
            assert!(clean_filter(dialect, "a = 1 /* x */").is_err());
            assert!(clean_filter(dialect, "a = 'unterminated").is_err());
            assert!(clean_filter(dialect, "a = 1 /* open").is_err());
            // Di dalam string semuanya sah.
            assert!(clean_filter(dialect, "name = 'a;b -- c /* d */'").is_ok());
            assert!(clean_filter(dialect, "name = 'it''s;'").is_ok());
        }
        assert!(clean_filter(Dialect::MariaDb, "a = 1 # x").is_err());
        assert!(clean_filter(Dialect::Postgres, "a # 1 = 0").is_ok());
        assert!(clean_filter(Dialect::MariaDb, "a--1 = 0").is_ok());
        assert!(clean_filter(Dialect::Postgres, "t = $$a;b$$").is_ok());
        assert!(clean_filter(Dialect::Postgres, "t = $x$a;b$x$").is_ok());
        assert!(clean_filter(Dialect::Postgres, "t = $x$a;b").is_err());
        assert!(clean_filter(Dialect::Postgres, "a = $1").is_ok());
    }

    #[test]
    fn backslash_escapes_follow_the_dialect() {
        // MariaDB: \' tidak menutup string, jadi titik koma ada di dalamnya.
        assert!(clean_filter(Dialect::MariaDb, r"a = 'x\';y'").is_ok());
        // PostgreSQL: string biasa tidak punya escape backslash -> string sudah tertutup.
        assert!(clean_filter(Dialect::Postgres, r"a = 'x\';y'").is_err());
        assert!(clean_filter(Dialect::Postgres, r"a = E'x\';y'").is_ok());
        assert!(clean_filter(Dialect::Postgres, r#"a = "x;y""#).is_ok());
    }

    #[test]
    fn page_sql_builds_filter_order_and_clamped_paging() {
        let request = RowRequest {
            offset: 40,
            limit: 20,
            filter: " id > 5 ".into(),
            order: Some(("na\"me".into(), true)),
        };
        assert_eq!(
            page_sql(Dialect::Postgres, "\"public\".\"t\"", &request).unwrap(),
            "SELECT * FROM \"public\".\"t\" WHERE (id > 5) ORDER BY \"na\"\"me\" DESC LIMIT 20 OFFSET 40;"
        );
        assert_eq!(
            count_sql(Dialect::Postgres, "\"public\".\"t\"", &request).unwrap(),
            "SELECT COUNT(*) FROM \"public\".\"t\" WHERE (id > 5);"
        );
        let plain = RowRequest {
            limit: 0,
            ..RowRequest::default()
        };
        assert_eq!(
            page_sql(Dialect::MariaDb, "`t`", &plain).unwrap(),
            "SELECT * FROM `t` LIMIT 1 OFFSET 0;"
        );
        let huge = RowRequest {
            limit: 10_000_000,
            order: Some(("a".into(), false)),
            ..RowRequest::default()
        };
        assert_eq!(
            page_sql(Dialect::MariaDb, "`t`", &huge).unwrap(),
            "SELECT * FROM `t` ORDER BY `a` ASC LIMIT 1000 OFFSET 0;"
        );
        assert_eq!(
            count_sql(Dialect::MariaDb, "`t`", &plain).unwrap(),
            "SELECT COUNT(*) FROM `t`;"
        );
        let bad = RowRequest {
            filter: "1=1; --".into(),
            ..RowRequest::default()
        };
        assert!(page_sql(Dialect::MariaDb, "`t`", &bad).is_err());
        assert!(count_sql(Dialect::MariaDb, "`t`", &bad).is_err());
        let blank_filter = RowRequest {
            filter: "  ".into(),
            limit: 5,
            ..RowRequest::default()
        };
        assert_eq!(
            page_sql(Dialect::Postgres, "\"t\"", &blank_filter).unwrap(),
            "SELECT * FROM \"t\" LIMIT 5 OFFSET 0;"
        );
    }

    #[test]
    fn console_rejects_empty_input_and_client_commands() {
        assert!(check_console_input(Dialect::Postgres, "  \n ").is_err());
        assert!(check_console_input(Dialect::Postgres, "select 1; \\! calc").is_err());
        assert!(check_console_input(Dialect::Postgres, "select 1 \\g").is_err());
        assert!(check_console_input(Dialect::Postgres, "\\copy t to 'x'").is_err());
        assert!(check_console_input(Dialect::MariaDb, "\\! calc").is_err());
        assert!(check_console_input(Dialect::MariaDb, "select 1; system calc").is_err());
        assert!(check_console_input(Dialect::MariaDb, "SOURCE x.sql").is_err());
        assert!(check_console_input(Dialect::MariaDb, "tee out.txt").is_err());
        // Aman: backslash di dalam string/komentar, dan kolom bernama "source" di tengah perintah.
        assert!(check_console_input(Dialect::Postgres, "select 'a\\b', \"c\\d\" -- \\x\n").is_ok());
        assert!(check_console_input(Dialect::Postgres, "select E'a\\\\b'").is_ok());
        assert!(check_console_input(Dialect::MariaDb, "select 'a\\\\b' # \\x").is_ok());
        assert!(check_console_input(Dialect::MariaDb, "select a,\nsource\nfrom t").is_ok());
        assert!(check_console_input(Dialect::MariaDb, "select source_id from t; select 1").is_ok());
        assert!(check_console_input(Dialect::Postgres, "select $$a\\b$$").is_ok());
    }

    #[test]
    fn console_reports_last_statement_word_and_delimiter() {
        let input =
            check_console_input(Dialect::MariaDb, "select 1; /* c */ UPDATE t SET a = 1;\n")
                .unwrap();
        assert_eq!(input.last_word, "update");
        assert!(!input.custom_delimiter);
        let input = check_console_input(
            Dialect::MariaDb,
            "DELIMITER //\ncreate procedure p() begin end//",
        )
        .unwrap();
        assert!(input.custom_delimiter);
        let input = check_console_input(Dialect::Postgres, "create table a(x int)").unwrap();
        assert_eq!(input.last_word, "create");
    }

    // ---- pengurai psql

    fn psql_text(parts: &[&str]) -> Vec<u8> {
        parts.join("\0").into_bytes()
    }

    #[test]
    fn psql_parses_values_null_and_empty_apart() {
        let sep = PSQL_FIELD_SEP;
        let null = PSQL_NULL;
        let out = psql_text(&[
            &format!("id{sep}a{sep}b"),
            &format!("1{sep}{null}{sep}"),
            &format!("2{sep}NULL{sep}line1\nline2\ttab \"q\" <&>,"),
            "(2 rows)",
            "",
        ]);
        let parsed = parse_psql(&out, false);
        assert_eq!(parsed.grids.len(), 1);
        let grid = &parsed.grids[0];
        assert_eq!(grid.columns, ["id", "a", "b"]);
        assert_eq!(grid.rows[0], row(&[Some("1"), None, Some("")]));
        assert_eq!(
            grid.rows[1],
            row(&[
                Some("2"),
                Some("NULL"),
                Some("line1\nline2\ttab \"q\" <&>,")
            ])
        );
        assert!(!grid.truncated && parsed.tags.is_empty());
    }

    #[test]
    fn psql_tags_and_multiple_results_in_order() {
        let sep = PSQL_FIELD_SEP;
        let out = psql_text(&[
            &format!("CREATE TABLE\nINSERT 0 3\nx{sep}y"),
            &format!("1{sep}2"),
            "(1 row)",
            "UPDATE 2\n?column?",
            "(1 row)",
            "(1 row)",
            "?column?",
            "last",
            "(1 row)",
            "DELETE 7\n",
        ]);
        let parsed = parse_psql(&out, false);
        assert_eq!(
            parsed.tags,
            ["CREATE TABLE", "INSERT 0 3", "UPDATE 2", "DELETE 7"]
        );
        assert_eq!(parsed.grids.len(), 3);
        assert_eq!(parsed.grids[0].columns, ["x", "y"]);
        // Nilai yang menyerupai footer tetap data selama jumlahnya tidak cocok.
        assert_eq!(parsed.grids[1].rows, vec![row(&[Some("(1 row)")])]);
        assert_eq!(parsed.grids[2].rows, vec![row(&[Some("last")])]);
    }

    #[test]
    fn psql_tags_only_and_empty_result() {
        let parsed = parse_psql(b"SET\nINSERT 0 1\n", false);
        assert!(parsed.grids.is_empty());
        assert_eq!(parsed.tags, ["SET", "INSERT 0 1"]);

        let sep = PSQL_FIELD_SEP;
        let parsed = parse_psql(
            psql_text(&[&format!("id{sep}a"), "(0 rows)", ""]).as_slice(),
            false,
        );
        assert_eq!(parsed.grids[0].columns, ["id", "a"]);
        assert!(parsed.grids[0].rows.is_empty());
        assert!(parse_psql(b"", false).grids.is_empty());
    }

    #[test]
    fn psql_caps_rows_and_marks_truncated() {
        let mut parts = vec!["n".to_owned()];
        parts.extend((0..MAX_GRID_ROWS + 50).map(|n| n.to_string()));
        parts.push(format!("({} rows)", MAX_GRID_ROWS + 50));
        parts.push(String::new());
        let parsed = parse_psql(parts.join("\0").as_bytes(), false);
        let grid = &parsed.grids[0];
        assert_eq!(grid.rows.len(), MAX_GRID_ROWS);
        assert!(grid.truncated);
    }

    #[test]
    fn psql_cut_output_keeps_complete_rows_and_flags_truncation() {
        let out = b"n\x001\x002\x003".to_vec();
        let parsed = parse_psql(&out, true);
        assert_eq!(parsed.grids[0].rows.len(), 2);
        assert!(parsed.grids[0].truncated);
    }

    #[test]
    fn windows_newlines_roundtrip() {
        // "\n" -> "\r\n"; "\r\n" asli -> "\r\r\n"; "\r" tetap.
        assert_eq!(normalize_newlines("a\r\nb\r\r\nc\rd", true), "a\nb\r\nc\rd");
        assert_eq!(normalize_newlines("a\r\nb", false), "a\r\nb");
    }

    // ---- pengurai XML MariaDB

    #[test]
    fn xml_distinguishes_null_from_empty_and_decodes_entities() {
        let xml = "<?xml version=\"1.0\"?>\n\n<resultset statement=\"select * from x\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n  <row>\n\t<field name=\"id\">1</field>\n\t<field name=\"a\" xsi:nil=\"true\" />\n\t<field name=\"b\"></field>\n  </row>\n\n  <row>\n\t<field name=\"id\">2</field>\n\t<field name=\"a\">NULL</field>\n\t<field name=\"b\">a&quot;b&lt;c&gt;&amp;d\nline2\ttab \u{65e5}</field>\n  </row>\n</resultset>\n";
        let grids = parse_mariadb_xml(xml);
        assert_eq!(grids.len(), 1);
        assert_eq!(grids[0].columns, ["id", "a", "b"]);
        assert_eq!(grids[0].rows[0], row(&[Some("1"), None, Some("")]));
        assert_eq!(
            grids[0].rows[1],
            row(&[
                Some("2"),
                Some("NULL"),
                Some("a\"b<c>&d\nline2\ttab \u{65e5}")
            ])
        );
        assert!(!grids[0].truncated);
    }

    #[test]
    fn xml_handles_empty_sets_and_multiple_results() {
        let xml = "<resultset statement=\"a\" xmlns:xsi=\"x\"></resultset>\n<resultset statement=\"b\"><row><field name=\"n\">5</field></row></resultset>";
        let grids = parse_mariadb_xml(xml);
        assert_eq!(grids.len(), 2);
        assert!(grids[0].columns.is_empty() && grids[0].rows.is_empty());
        assert_eq!(grids[1].columns, ["n"]);
        assert!(parse_mariadb_xml("").is_empty());
        assert!(parse_mariadb_xml("ERROR 1064").is_empty());
    }

    #[test]
    fn xml_truncated_output_drops_the_cut_row() {
        let xml = "<resultset statement=\"a\"><row><field name=\"n\">1</field></row><row><field name=\"n\">2</fie";
        let grids = parse_mariadb_xml(xml);
        assert_eq!(grids[0].rows.len(), 1);
        assert!(grids[0].truncated);
    }

    #[test]
    fn xml_caps_rows() {
        let mut xml = String::from("<resultset statement=\"a\">");
        for n in 0..MAX_GRID_ROWS + 3 {
            xml.push_str(&format!("<row><field name=\"n\">{n}</field></row>"));
        }
        xml.push_str("</resultset>");
        let grids = parse_mariadb_xml(&xml);
        assert_eq!(grids[0].rows.len(), MAX_GRID_ROWS);
        assert!(grids[0].truncated);
    }

    #[test]
    fn xml_entities() {
        assert_eq!(
            unescape_xml("a&#65;&#x42;&amp;lt;&unknown; &"),
            "aAB&lt;&unknown; &"
        );
    }

    // ---- pesan dan galat

    #[test]
    fn tags_become_row_messages() {
        assert_eq!(describe_tag("INSERT 0 3"), "3 rows affected");
        assert_eq!(describe_tag("INSERT 0 1"), "1 row affected");
        assert_eq!(describe_tag("UPDATE 0"), "0 rows affected");
        assert_eq!(describe_tag("CREATE TABLE"), "CREATE TABLE");
        assert_eq!(describe_tag("SET"), "SET");
        assert_eq!(rows_message(2), "2 rows affected");
    }

    #[test]
    fn psql_errors_lose_their_noise() {
        let stderr = "psql:<stdin>:1: NOTICE:  relation \"x\" already exists, skipping\npsql:<stdin>:4: ERROR:  value too long\nLINE 1: insert\n        ^\n";
        assert_eq!(
            clean_psql_error(stderr),
            "ERROR: value too long\nLINE 1: insert\n        ^"
        );
        assert_eq!(
            clean_psql_error(
                "psql: error: connection to server at \"127.0.0.1\" failed: refused\n"
            ),
            "connection to server at \"127.0.0.1\" failed: refused"
        );
        assert_eq!(clean_psql_error(""), "The database returned an error");
    }

    #[test]
    fn mariadb_errors_lose_the_ssl_warning() {
        let stderr = "WARNING: option --ssl-verify-server-cert is disabled, because of an insecure passwordless login.\nERROR 1146 (42S02) at line 3: Table 't1.x' doesn't exist\n";
        assert_eq!(
            clean_mariadb_error(stderr),
            "ERROR 1146 (42S02) at line 3: Table 't1.x' doesn't exist"
        );
    }

    #[test]
    fn estimates_clamp_negatives() {
        assert_eq!(parse_estimate(Some(&"42".to_owned())), Some(42));
        assert_eq!(parse_estimate(Some(&"-1".to_owned())), None);
        assert_eq!(parse_estimate(Some(&"12.0".to_owned())), Some(12));
        assert_eq!(parse_estimate(Some(&"".to_owned())), None);
        assert_eq!(parse_estimate(None), None);
    }

    #[test]
    fn sizes_are_human_readable() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(1023), "1023 B");
        assert_eq!(human_size(1024), "1.0 KB");
        assert_eq!(human_size(1536 * 1024), "1.5 MB");
        assert_eq!(human_size(200 * 1024 * 1024), "200 MB");
        assert_eq!(human_size(5 * 1024u64.pow(4)), "5.0 TB");
    }
}

#[cfg(test)]
mod read_only_tests {
    use super::*;

    fn allowed(dialect: Dialect, sql: &str) -> bool {
        check_read_only(dialect, sql).is_ok()
    }

    #[test]
    fn reads_are_allowed() {
        for dialect in [Dialect::Postgres, Dialect::MariaDb] {
            assert!(allowed(
                dialect,
                "SELECT * FROM users WHERE name = 'delete me'"
            ));
            assert!(allowed(dialect, "select 1; select 2;"));
            assert!(allowed(dialect, "  -- note\nSHOW TABLES"));
            assert!(allowed(dialect, "WITH a AS (SELECT 1) SELECT * FROM a"));
            assert!(allowed(dialect, "EXPLAIN SELECT 1"));
            assert!(allowed(dialect, "(SELECT 1) UNION (SELECT 2)"));
            assert!(allowed(dialect, "SELECT \"update\" FROM t"));
        }
    }

    #[test]
    fn writes_are_refused() {
        for dialect in [Dialect::Postgres, Dialect::MariaDb] {
            assert!(!allowed(dialect, "DROP TABLE users"));
            assert!(!allowed(dialect, "SELECT 1; DELETE FROM users"));
            assert!(!allowed(
                dialect,
                "WITH d AS (DELETE FROM users RETURNING *) SELECT * FROM d"
            ));
            assert!(!allowed(dialect, "SELECT * INTO copy_of FROM users"));
            assert!(!allowed(dialect, "EXPLAIN ANALYZE SELECT 1"));
            assert!(!allowed(dialect, "SET default_transaction_read_only = off"));
            assert!(!allowed(dialect, "COMMIT"));
            assert!(!allowed(dialect, "SELECT 'unterminated"));
            assert!(!allowed(dialect, "SELECT 1 /* open"));
        }
        assert!(!allowed(
            Dialect::Postgres,
            "COPY (SELECT 1) TO PROGRAM 'calc'"
        ));
        assert!(!allowed(
            Dialect::Postgres,
            "SELECT pg_read_file('/etc/passwd')"
        ));
        assert!(!allowed(
            Dialect::Postgres,
            "SELECT $$'$$; DROP TABLE x; SELECT $$'$$"
        ));
        assert!(!allowed(
            Dialect::MariaDb,
            "SELECT 1 /*!50000 ; DROP TABLE x */"
        ));
        assert!(!allowed(
            Dialect::MariaDb,
            "SELECT load_file('C:/secret.txt')"
        ));
        assert!(!allowed(Dialect::MariaDb, "SELECT 1 INTO OUTFILE 'x.txt'"));
    }

    #[test]
    fn server_administration_functions_are_refused() {
        for sql in [
            "SELECT * FROM pg_ls_logdir()",
            "SELECT pg_ls_waldir()",
            "SELECT pg_ls_tmpdir()",
            "SELECT pg_switch_wal()",
            "SELECT pg_create_restore_point('x')",
            "SELECT pg_drop_replication_slot('s')",
            "SELECT pg_logfile_rotate()",
            "SELECT nextval('s')",
            "SELECT pg_sleep(60)",
            "SELECT lo_unlink(1)",
            "SELECT PG_LS_LOGDIR()",
        ] {
            assert!(!allowed(Dialect::Postgres, sql), "{sql}");
        }
        for sql in [
            "SELECT SLEEP(60)",
            "SELECT BENCHMARK(1000000000, MD5('x'))",
            "SELECT GET_LOCK('a', 60)",
        ] {
            assert!(!allowed(Dialect::MariaDb, sql), "{sql}");
        }
        // Nama kolom/tabel yang hanya mirip tetap boleh.
        assert!(allowed(
            Dialect::Postgres,
            "SELECT pg_size_pretty(pg_database_size('x'))"
        ));
        assert!(allowed(Dialect::Postgres, "SELECT * FROM pg_stat_activity"));
        assert!(allowed(
            Dialect::MariaDb,
            "SELECT sleeper, lock_name FROM t"
        ));
    }
}
