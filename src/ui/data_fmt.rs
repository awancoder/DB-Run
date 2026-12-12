//! Fungsi murni untuk klien data: format angka, ekspor CSV/JSON, lebar kolom, dan sejenisnya.
//! Dipisah dari tampilan supaya bisa diuji tanpa GUI.

use std::cmp::Ordering;

use dbrun::core::browse::{BrowseKind, Container};

/// Jumlah baris per halaman di tab Data.
pub const PAGE_SIZE: u64 = 100;

/// Panjang maksimum teks sel yang digambar; isi lengkap tetap tersedia di panel rincian.
const PREVIEW_CHARS: usize = 300;

/// Batas lebar kolom (px).
pub const COLUMN_MIN: f32 = 90.0;
pub const COLUMN_MAX: f32 = 360.0;

/// `2345` -> `2,345` (pemisah ditentukan pemanggil karena Indonesia memakai titik).
pub fn group_digits(value: u64, separator: char) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(digit);
    }
    out
}

/// Rentang baris yang tampil, berbasis 1: `(1, 100)`; `None` bila halaman kosong.
pub fn page_range(offset: u64, count: usize) -> Option<(u64, u64)> {
    (count > 0).then(|| (offset + 1, offset + count as u64))
}

/// Apakah ada halaman berikutnya. Tanpa total, halaman penuh dianggap masih berlanjut.
pub fn has_next_page(offset: u64, count: usize, total: Option<u64>) -> bool {
    match total {
        Some(total) => offset + (count as u64) < total,
        None => count as u64 >= PAGE_SIZE,
    }
}

/// Ubah teks sel menjadi satu baris pendek untuk digambar di grid.
pub fn cell_preview(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(PREVIEW_CHARS + 4));
    for (count, ch) in text.chars().enumerate() {
        if count == PREVIEW_CHARS {
            out.push('…');
            break;
        }
        out.push(if ch.is_control() { ' ' } else { ch });
    }
    out
}

/// Lebar kolom dari judul dan isi (contoh beberapa baris pertama): sekitar 160 px bila isinya
/// pendek, melebar mengikuti isi sampai `COLUMN_MAX`.
pub fn column_width<'a>(header: &str, values: impl Iterator<Item = &'a str>) -> f32 {
    // Judul diberi ruang tambahan untuk ikon urut.
    let mut longest = header.chars().count() + 4;
    for value in values.take(100) {
        longest = longest.max(value.chars().take(PREVIEW_CHARS).count());
    }
    let wanted = longest as f32 * 7.4 + 28.0;
    wanted
        .clamp(COLUMN_MIN, COLUMN_MAX)
        .max(if longest <= 12 { 130.0 } else { 0.0 })
}

/// Lebar kolom nomor baris menurut jumlah digit terbesar.
pub fn row_number_width(max_number: u64) -> f32 {
    let digits = max_number.max(1).to_string().len() as f32;
    (digits * 8.5 + 26.0).max(48.0)
}

/// Satu bidang CSV (RFC 4180): diberi tanda kutip bila memuat koma, kutip, atau baris baru.
pub fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

/// Seluruh grid sebagai CSV; NULL menjadi bidang kosong.
pub fn to_csv(columns: &[String], rows: &[Vec<Option<String>>]) -> String {
    let mut out = columns
        .iter()
        .map(|c| csv_field(c))
        .collect::<Vec<_>>()
        .join(",");
    out.push('\n');
    for row in rows {
        let line = (0..columns.len())
            .map(|ix| {
                row.get(ix)
                    .and_then(|cell| cell.as_deref())
                    .map_or_else(String::new, csv_field)
            })
            .collect::<Vec<_>>()
            .join(",");
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// Teks JSON string lengkap dengan tanda kutip.
pub fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Apakah `text` angka JSON yang aman (tidak kehilangan ketelitian di pembaca JSON biasa).
fn is_plain_json_number(text: &str) -> bool {
    let body = text.strip_prefix('-').unwrap_or(text);
    let (int, rest) = match body.find(['.', 'e', 'E']) {
        Some(at) => body.split_at(at),
        None => (body, ""),
    };
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if int.len() > 1 && int.starts_with('0') {
        return false;
    }
    let mut rest = rest;
    if let Some(fraction) = rest.strip_prefix('.') {
        let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return false;
        }
        rest = &fraction[digits..];
    }
    if let Some(exponent) = rest.strip_prefix(['e', 'E']) {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
        if exponent.is_empty() || !exponent.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        rest = "";
    }
    let significant = text.bytes().filter(u8::is_ascii_digit).count();
    rest.is_empty() && significant <= 15
}

/// Seluruh grid sebagai larik objek JSON (diberi indentasi); NULL menjadi `null`.
pub fn to_json(columns: &[String], rows: &[Vec<Option<String>>]) -> String {
    if rows.is_empty() {
        return "[]".to_owned();
    }
    let mut out = String::from("[\n");
    for (row_ix, row) in rows.iter().enumerate() {
        out.push_str("  {\n");
        for (ix, column) in columns.iter().enumerate() {
            let value = match row.get(ix).and_then(|cell| cell.as_deref()) {
                None => "null".to_owned(),
                Some(text) if is_plain_json_number(text) => text.to_owned(),
                Some(text) => json_string(text),
            };
            out.push_str(&format!("    {}: {}", json_string(column), value));
            out.push_str(if ix + 1 < columns.len() { ",\n" } else { "\n" });
        }
        out.push_str(if row_ix + 1 < rows.len() {
            "  },\n"
        } else {
            "  }\n"
        });
    }
    out.push(']');
    out
}

/// Beri indentasi pada teks yang tampak seperti JSON (diawali `{` atau `[`, kurung seimbang,
/// string tertutup). `None` bila bukan JSON.
pub fn pretty_json(text: &str) -> Option<String> {
    let text = text.trim();
    if !(text.starts_with('{') || text.starts_with('[')) || text.len() < 2 {
        return None;
    }
    let mut out = String::with_capacity(text.len() * 2);
    let mut stack: Vec<char> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;
    let indent = |out: &mut String, level: usize| {
        out.push('\n');
        for _ in 0..level {
            out.push_str("  ");
        }
    };
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        let ch = chars[at];
        if in_string {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
        } else {
            match ch {
                '"' => {
                    in_string = true;
                    out.push(ch);
                }
                '{' | '[' => {
                    stack.push(if ch == '{' { '}' } else { ']' });
                    out.push(ch);
                    // Kurung kosong tetap rapat.
                    let next = chars[at + 1..].iter().find(|c| !c.is_whitespace());
                    if matches!(next, Some('}') | Some(']')) {
                        let close = *next.unwrap();
                        if stack.last() == Some(&close) {
                            out.push(close);
                            stack.pop();
                            while chars[at + 1] != close {
                                at += 1;
                            }
                            at += 1;
                        }
                    } else {
                        indent(&mut out, stack.len());
                    }
                }
                '}' | ']' => {
                    if stack.pop() != Some(ch) {
                        return None;
                    }
                    indent(&mut out, stack.len());
                    out.push(ch);
                }
                ',' => {
                    out.push(ch);
                    indent(&mut out, stack.len());
                }
                ':' => out.push_str(": "),
                c if c.is_whitespace() => {}
                c => out.push(c),
            }
        }
        at += 1;
    }
    (stack.is_empty() && !in_string).then_some(out)
}

/// Container yang dibuka pertama: yang diingat bila masih ada; untuk SQL database pengguna
/// pertama (bukan bawaan sistem); selain itu yang pertama.
pub fn pick_container(
    kind: BrowseKind,
    list: &[Container],
    remembered: Option<&str>,
) -> Option<String> {
    if let Some(name) = remembered
        && list.iter().any(|container| container.name == name)
    {
        return Some(name.to_owned());
    }
    const SYSTEM: [&str; 7] = [
        "postgres",
        "template0",
        "template1",
        "mysql",
        "information_schema",
        "performance_schema",
        "sys",
    ];
    const MONGO_SYSTEM: [&str; 3] = ["admin", "config", "local"];
    let preferred = match kind {
        BrowseKind::Sql => list
            .iter()
            .find(|container| !SYSTEM.contains(&container.name.to_lowercase().as_str())),
        BrowseKind::Mongo => list
            .iter()
            .find(|container| !MONGO_SYSTEM.contains(&container.name.to_lowercase().as_str())),
        BrowseKind::Redis | BrowseKind::Qdrant | BrowseKind::Elastic => None,
    };
    preferred
        .or_else(|| list.first())
        .map(|container| container.name.clone())
}

/// Urutan "alami" dua sel: angka dibanding angka, selain itu teks; NULL paling awal.
pub fn compare_cells(left: Option<&str>, right: Option<&str>) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(left), Some(right)) => {
            match (left.trim().parse::<f64>(), right.trim().parse::<f64>()) {
                (Ok(a), Ok(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
                _ => left.to_lowercase().cmp(&right.to_lowercase()),
            }
        }
    }
}

/// Urutkan baris menurut kolom `column` di tempat (stabil).
pub fn sort_rows(rows: &mut [Vec<Option<String>>], column: usize, descending: bool) {
    rows.sort_by(|a, b| {
        let order = compare_cells(
            a.get(column).and_then(|cell| cell.as_deref()),
            b.get(column).and_then(|cell| cell.as_deref()),
        );
        if descending { order.reverse() } else { order }
    });
}

/// Pernyataan Redis dalam teks konsol (satu per baris, baris kosong dan komentar diabaikan).
pub fn redis_lines(input: &str) -> impl Iterator<Item = &str> {
    input
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[Option<&str>]) -> Vec<Option<String>> {
        cells.iter().map(|cell| cell.map(str::to_owned)).collect()
    }

    #[test]
    fn digits_are_grouped() {
        assert_eq!(group_digits(0, ','), "0");
        assert_eq!(group_digits(999, ','), "999");
        assert_eq!(group_digits(1000, ','), "1,000");
        assert_eq!(group_digits(2345, ','), "2,345");
        assert_eq!(group_digits(1_234_567, '.'), "1.234.567");
    }

    #[test]
    fn page_label_pieces() {
        assert_eq!(page_range(0, 100), Some((1, 100)));
        assert_eq!(page_range(100, 37), Some((101, 137)));
        assert_eq!(page_range(0, 0), None);
        assert!(has_next_page(0, 100, Some(2345)));
        assert!(!has_next_page(2300, 45, Some(2345)));
        assert!(!has_next_page(0, 100, Some(100)));
        assert!(has_next_page(0, 100, None));
        assert!(!has_next_page(0, 40, None));
    }

    #[test]
    fn csv_quotes_only_when_needed() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_field("two\nlines"), "\"two\nlines\"");
        let columns = vec!["id".to_owned(), "note, text".to_owned()];
        let rows = vec![row(&[Some("1"), Some("a \"b\"")]), row(&[Some("2"), None])];
        assert_eq!(
            to_csv(&columns, &rows),
            "id,\"note, text\"\n1,\"a \"\"b\"\"\"\n2,\n"
        );
    }

    #[test]
    fn json_export_escapes_and_types() {
        assert_eq!(json_string("a\"b\\c\nd\u{1}"), "\"a\\\"b\\\\c\\nd\\u0001\"");
        let columns = vec!["id".to_owned(), "name".to_owned(), "x".to_owned()];
        let rows = vec![row(&[Some("7"), Some("Ann \"A\""), None])];
        assert_eq!(
            to_json(&columns, &rows),
            "[\n  {\n    \"id\": 7,\n    \"name\": \"Ann \\\"A\\\"\",\n    \"x\": null\n  }\n]"
        );
        assert_eq!(to_json(&columns, &[]), "[]");
    }

    #[test]
    fn json_numbers_are_strict() {
        for good in ["0", "12", "-3", "1.5", "1e5", "-2.5E-3"] {
            assert!(is_plain_json_number(good), "{good}");
        }
        for bad in [
            "",
            "-",
            "007",
            "1.",
            ".5",
            "1e",
            "abc",
            "9007199254740993",
            "1 2",
            "+1",
        ] {
            assert!(!is_plain_json_number(bad), "{bad}");
        }
    }

    #[test]
    fn pretty_json_indents_objects() {
        assert_eq!(
            pretty_json("{\"a\":1,\"b\":[1,2],\"c\":{}}").as_deref(),
            Some("{\n  \"a\": 1,\n  \"b\": [\n    1,\n    2\n  ],\n  \"c\": {}\n}")
        );
        assert_eq!(pretty_json("[]").as_deref(), Some("[]"));
        assert_eq!(
            pretty_json("{\"s\":\"a,b:{c}\"}").as_deref(),
            Some("{\n  \"s\": \"a,b:{c}\"\n}")
        );
        assert_eq!(pretty_json("plain text"), None);
        assert_eq!(pretty_json("{\"a\":1"), None);
        assert_eq!(pretty_json("{\"a\":1]"), None);
        assert_eq!(pretty_json("{\"a\":\"open}"), None);
    }

    #[test]
    fn preview_is_single_line_and_bounded() {
        assert_eq!(cell_preview("a\nb\tc"), "a b c");
        let long = "x".repeat(1000);
        let preview = cell_preview(&long);
        assert_eq!(preview.chars().count(), PREVIEW_CHARS + 1);
        assert!(preview.ends_with('…'));
    }

    #[test]
    fn column_width_follows_content() {
        let none = std::iter::empty();
        assert_eq!(column_width("id", none), 130.0);
        let short = column_width("name", ["Ann", "Bob"].into_iter());
        assert!((130.0..=COLUMN_MAX).contains(&short));
        let wide = column_width("c", ["x".repeat(80).as_str()].into_iter());
        assert_eq!(wide, COLUMN_MAX);
        let mid = column_width("email", ["someone@example.com"].into_iter());
        assert!(mid > short && mid < COLUMN_MAX);
        assert!(row_number_width(5) >= 48.0);
        assert!(row_number_width(123_456) > row_number_width(99));
    }

    #[test]
    fn first_container_skips_system_databases() {
        let list = |names: &[&str]| {
            names
                .iter()
                .map(|name| Container {
                    name: (*name).to_owned(),
                    detail: None,
                })
                .collect::<Vec<_>>()
        };
        let sql = list(&["postgres", "template1", "shop", "blog"]);
        assert_eq!(
            pick_container(BrowseKind::Sql, &sql, None).as_deref(),
            Some("shop")
        );
        assert_eq!(
            pick_container(BrowseKind::Sql, &sql, Some("blog")).as_deref(),
            Some("blog")
        );
        assert_eq!(
            pick_container(BrowseKind::Sql, &sql, Some("gone")).as_deref(),
            Some("shop")
        );
        let only_system = list(&["postgres", "template0"]);
        assert_eq!(
            pick_container(BrowseKind::Sql, &only_system, None).as_deref(),
            Some("postgres")
        );
        let redis = list(&["0", "1", "2"]);
        assert_eq!(
            pick_container(BrowseKind::Redis, &redis, None).as_deref(),
            Some("0")
        );
        assert_eq!(pick_container(BrowseKind::Sql, &[], None), None);
    }

    #[test]
    fn sorting_is_numeric_aware_with_nulls_first() {
        let mut rows = vec![
            row(&[Some("10")]),
            row(&[Some("9")]),
            row(&[None]),
            row(&[Some("100")]),
        ];
        sort_rows(&mut rows, 0, false);
        let flat = |rows: &[Vec<Option<String>>]| {
            rows.iter()
                .map(|r| r[0].clone().unwrap_or_default())
                .collect::<Vec<_>>()
        };
        assert_eq!(flat(&rows), ["", "9", "10", "100"]);
        sort_rows(&mut rows, 0, true);
        assert_eq!(flat(&rows), ["100", "10", "9", ""]);
        let mut text = vec![row(&[Some("b")]), row(&[Some("A")]), row(&[Some("c")])];
        sort_rows(&mut text, 0, false);
        assert_eq!(flat(&text), ["A", "b", "c"]);
    }

    #[test]
    fn redis_lines_skip_blanks_and_comments() {
        let lines: Vec<_> = redis_lines("GET a\n\n  # note\n  SET b 1  \n").collect();
        assert_eq!(lines, ["GET a", "SET b 1"]);
    }
}
