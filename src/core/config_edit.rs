//! Membaca dan mengubah satu pengaturan di dalam teks berkas konfigurasi database tanpa
//! merusak komentar dan urutan baris. Dipakai oleh formulir "Pengaturan umum".

/// Cara sebuah berkas menulis pengaturan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Syntax {
    /// `kunci nilai` (Redis).
    Space,
    /// `kunci = nilai` (PostgreSQL).
    Equals,
    /// `kunci = nilai` di dalam satu seksi `[nama]` (MariaDB).
    Ini(&'static str),
    /// YAML bersarang; kunci ditulis `induk.anak.cucu` (MongoDB, Qdrant).
    Yaml,
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Text,
    /// Teks yang harus diapit tanda kutip tunggal di berkasnya (PostgreSQL).
    QuotedText,
    Number {
        min: f64,
        max: f64,
        integer: bool,
    },
    Toggle {
        on: &'static str,
        off: &'static str,
    },
    Choice(&'static [&'static str]),
}

/// Satu pengaturan yang ditampilkan di formulir. Teks Inggris adalah kunci terjemahan.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub tip: &'static str,
    pub kind: Kind,
    /// Nilai yang berlaku bila baris tidak ada di berkas.
    pub default: &'static str,
}

impl Field {
    /// Apakah `value` boleh ditulis ke berkas. Nilai kosong berarti "hapus pengaturan".
    pub fn accepts(&self, value: &str) -> bool {
        let value = value.trim();
        if value.is_empty() {
            return true;
        }
        if value.contains(['\n', '\r']) {
            return false;
        }
        match self.kind {
            Kind::Text | Kind::QuotedText => !value.contains(['#', '\'', '"']),
            Kind::Number { min, max, integer } => {
                if integer && value.parse::<i64>().is_err() {
                    return false;
                }
                value.parse::<f64>().is_ok_and(|n| n >= min && n <= max)
            }
            Kind::Toggle { on, off } => value == on || value == off,
            Kind::Choice(options) => options.contains(&value),
        }
    }
}

/// Nilai aktif sebuah pengaturan, atau `None` bila barisnya tidak ada atau diberi komentar.
pub fn get(syntax: Syntax, text: &str, field: &Field) -> Option<String> {
    match syntax {
        Syntax::Yaml => yaml_get(text, field.key),
        _ => {
            let lines = lines(text);
            let range = section_range(syntax, &lines)?;
            lines[range.clone()]
                .iter()
                .rev()
                .find_map(|line| parse_active(syntax, line, field.key))
                .map(|found| found.value)
        }
    }
}

/// Ubah `field` menjadi `value`. Nilai kosong menonaktifkan (memberi komentar) barisnya.
/// Hasilnya tidak berubah bila `value` sudah berlaku.
pub fn set(syntax: Syntax, text: &str, field: &Field, value: &str) -> String {
    let value = value.trim();
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let had_trailing_newline = text.ends_with('\n');
    let mut lines: Vec<String> = lines(text);
    match syntax {
        Syntax::Yaml => yaml_set(&mut lines, field, value),
        _ => flat_set(syntax, &mut lines, field, value),
    }
    let mut result = lines.join(eol);
    if had_trailing_newline || text.is_empty() {
        result.push_str(eol);
    }
    result
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

/// Bandingkan kunci tanpa membedakan `-`/`_` dan huruf besar-kecil.
fn same_key(left: &str, right: &str) -> bool {
    left.len() == right.len()
        && left
            .bytes()
            .zip(right.bytes())
            .all(|(a, b)| norm(a) == norm(b))
}

fn norm(byte: u8) -> u8 {
    if byte == b'-' {
        b'_'
    } else {
        byte.to_ascii_lowercase()
    }
}

struct Active {
    key: String,
    value: String,
    /// Komentar di akhir baris, termasuk spasi pemisahnya. Kosong bila tidak ada.
    trailing: String,
}

/// Urai satu baris `kunci nilai` atau `kunci = nilai` yang tidak diberi komentar.
fn parse_line(syntax: Syntax, line: &str) -> Option<Active> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(['#', ';', '[']) {
        return None;
    }
    let (key, rest) = match syntax {
        Syntax::Space => {
            let split = trimmed.find(char::is_whitespace)?;
            (&trimmed[..split], trimmed[split..].trim())
        }
        _ => {
            let (key, rest) = trimmed.split_once('=')?;
            (key.trim(), rest.trim())
        }
    };
    if key.is_empty() || key.contains(char::is_whitespace) {
        return None;
    }
    let (value, trailing) = split_value(syntax, rest);
    Some(Active {
        key: key.to_owned(),
        value,
        trailing,
    })
}

fn parse_active(syntax: Syntax, line: &str, key: &str) -> Option<Active> {
    parse_line(syntax, line).filter(|found| same_key(&found.key, key))
}

/// Pisahkan nilai dari komentar di akhir baris dan buka tanda kutipnya.
fn split_value(syntax: Syntax, rest: &str) -> (String, String) {
    if let Some(quote) = rest.chars().next().filter(|c| matches!(c, '\'' | '"')) {
        let body = &rest[1..];
        if let Some(end) = body.find(quote) {
            let trailing = body[end + 1..].trim_end();
            let trailing = if trailing.starts_with('#') {
                format!(" {trailing}")
            } else {
                String::new()
            };
            return (body[..end].to_owned(), trailing);
        }
    }
    if syntax != Syntax::Space
        && let Some(index) = rest.find(" #").or_else(|| rest.find("\t#"))
    {
        return (
            rest[..index].trim_end().to_owned(),
            format!(" {}", rest[index..].trim()),
        );
    }
    (rest.to_owned(), String::new())
}

/// Baris `#kunci = nilai` yang bisa diaktifkan kembali. Hanya untuk berkas bertanda `=`,
/// supaya kalimat komentar biasa tidak salah dikira pengaturan.
fn parse_commented(syntax: Syntax, line: &str, key: &str) -> Option<Active> {
    if syntax == Syntax::Space {
        return None;
    }
    let trimmed = line.trim_start();
    let body = trimmed
        .strip_prefix('#')?
        .trim_start_matches('#')
        .trim_start();
    if !body.contains('=') {
        return None;
    }
    parse_line(syntax, body).filter(|found| same_key(&found.key, key))
}

fn section_range(syntax: Syntax, lines: &[String]) -> Option<std::ops::Range<usize>> {
    let Syntax::Ini(name) = syntax else {
        return Some(0..lines.len());
    };
    let start = lines.iter().position(|line| is_section(line, name))? + 1;
    let end = lines[start..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |offset| start + offset);
    Some(start..end)
}

fn is_section(line: &str, name: &str) -> bool {
    line.trim()
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .is_some_and(|found| found.trim().eq_ignore_ascii_case(name))
}

fn render_value(syntax: Syntax, field: &Field, value: &str) -> String {
    match (syntax, field.kind) {
        (Syntax::Equals, Kind::QuotedText) => format!("'{}'", value.replace('\'', "''")),
        (Syntax::Space, _) if value.contains(char::is_whitespace) => format!("\"{value}\""),
        _ => value.to_owned(),
    }
}

fn flat_set(syntax: Syntax, lines: &mut Vec<String>, field: &Field, value: &str) {
    let section = section_range(syntax, lines);
    let range = section.clone().unwrap_or(0..0);

    let active: Vec<usize> = range
        .clone()
        .filter(|&index| parse_active(syntax, &lines[index], field.key).is_some())
        .collect();

    if value.is_empty() {
        for index in active {
            lines[index] = format!("#{}", lines[index]);
        }
        return;
    }

    let separator = if syntax == Syntax::Space { " " } else { " = " };
    let build = |found: &Active| {
        format!(
            "{}{separator}{}{}",
            found.key,
            render_value(syntax, field, value),
            found.trailing
        )
    };

    if let Some(&index) = active.last() {
        let found = parse_active(syntax, &lines[index], field.key).expect("matched above");
        let indent: String = lines[index]
            .chars()
            .take_while(|c| c.is_whitespace())
            .collect();
        lines[index] = format!("{indent}{}", build(&found));
        return;
    }

    if let Some(index) = range
        .clone()
        .find(|&index| parse_commented(syntax, &lines[index], field.key).is_some())
    {
        let found = parse_commented(syntax, &lines[index], field.key).expect("matched above");
        lines[index] = build(&found);
        return;
    }

    let fresh = format!(
        "{}{separator}{}",
        field.key,
        render_value(syntax, field, value)
    );
    match (syntax, section) {
        (Syntax::Ini(_), Some(range)) => {
            // Setelah baris terakhir yang berisi sesuatu di seksi ini.
            let mut at = range.start;
            for index in range {
                if !lines[index].trim().is_empty() {
                    at = index + 1;
                }
            }
            lines.insert(at, fresh);
        }
        (Syntax::Ini(name), None) => {
            if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(format!("[{name}]"));
            lines.push(fresh);
        }
        _ => lines.push(fresh),
    }
}

// ---- YAML ----------------------------------------------------------------------------------

struct YamlLine {
    indent: usize,
    key: String,
    value: String,
    trailing: String,
    /// Jalur lengkap dari akar, misalnya `storage.wiredTiger.cacheSizeGB`.
    path: String,
}

/// Urai baris pemetaan `kunci: nilai`. Komentar, baris kosong, dan elemen daftar tidak dihitung.
fn yaml_lines(lines: &[String]) -> Vec<Option<YamlLine>> {
    let mut stack: Vec<(usize, String)> = Vec::new();
    lines
        .iter()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with(['#', '-']) {
                return None;
            }
            let indent = line.len() - trimmed.len();
            let colon = trimmed.find(':')?;
            let key = trimmed[..colon].trim().trim_matches(['"', '\'']).to_owned();
            if key.is_empty() || key.contains(char::is_whitespace) {
                return None;
            }
            let after = &trimmed[colon + 1..];
            if !after.is_empty() && !after.starts_with(char::is_whitespace) {
                return None;
            }
            let (value, trailing) = split_value(Syntax::Yaml, after.trim());
            while stack.last().is_some_and(|(level, _)| *level >= indent) {
                stack.pop();
            }
            stack.push((indent, key.clone()));
            let path = stack
                .iter()
                .map(|(_, key)| key.as_str())
                .collect::<Vec<_>>()
                .join(".");
            Some(YamlLine {
                indent,
                key,
                value,
                trailing,
                path,
            })
        })
        .collect()
}

fn yaml_get(text: &str, path: &str) -> Option<String> {
    let lines = lines(text);
    yaml_lines(&lines)
        .into_iter()
        .flatten()
        .find(|line| line.path == path && !line.value.is_empty())
        .map(|line| line.value)
}

fn yaml_scalar(value: &str) -> String {
    let plain = !value.starts_with(['&', '*', '!', '|', '>', '%', '@', '`', '[', '{'])
        && !value.contains(": ")
        && !value.ends_with(':');
    if plain {
        value.to_owned()
    } else {
        format!("\"{}\"", value.replace('"', "\\\""))
    }
}

fn yaml_set(lines: &mut Vec<String>, field: &Field, value: &str) {
    let parsed = yaml_lines(lines);
    let existing = parsed.iter().position(|line| {
        line.as_ref()
            .is_some_and(|line| line.path == field.key && !line.value.is_empty())
    });

    if value.is_empty() {
        if let Some(index) = existing {
            lines[index] = format!("#{}", lines[index]);
        }
        return;
    }

    if let Some(index) = existing {
        let line = parsed[index].as_ref().expect("matched above");
        lines[index] = format!(
            "{}{}: {}{}",
            " ".repeat(line.indent),
            line.key,
            yaml_scalar(value),
            line.trailing
        );
        return;
    }

    let parts: Vec<&str> = field.key.split('.').collect();
    // Induk terdalam yang sudah ada.
    let mut deepest: Option<(usize, usize)> = None; // (indeks baris, jumlah bagian)
    for depth in (1..parts.len()).rev() {
        let prefix = parts[..depth].join(".");
        if let Some(index) = parsed
            .iter()
            .position(|line| line.as_ref().is_some_and(|line| line.path == prefix))
        {
            deepest = Some((index, depth));
            break;
        }
    }

    let (insert_at, depth, indent) = match deepest {
        Some((index, depth)) => {
            let parent_indent = parsed[index].as_ref().expect("matched above").indent;
            // Akhir blok induk: sebelum baris aktif berikutnya yang tidak lebih menjorok.
            let mut end = lines.len();
            for next in index + 1..lines.len() {
                if let Some(line) = &parsed[next]
                    && line.indent <= parent_indent
                {
                    end = next;
                    break;
                }
                let trimmed = lines[next].trim_start();
                if !trimmed.is_empty()
                    && !trimmed.starts_with('#')
                    && lines[next].len() - trimmed.len() <= parent_indent
                {
                    end = next;
                    break;
                }
            }
            // Jangan melewati baris kosong atau komentar di ujung blok.
            while end > index + 1
                && (lines[end - 1].trim().is_empty()
                    || lines[end - 1].trim_start().starts_with('#'))
            {
                end -= 1;
            }
            (end, depth, parent_indent + 2)
        }
        None => (lines.len(), 0, 0),
    };

    let mut fresh = Vec::new();
    for (offset, part) in parts[depth..parts.len() - 1].iter().enumerate() {
        fresh.push(format!("{}{part}:", " ".repeat(indent + offset * 2)));
    }
    let leaf_indent = indent + (parts.len() - 1 - depth) * 2;
    fresh.push(format!(
        "{}{}: {}",
        " ".repeat(leaf_indent),
        parts[parts.len() - 1],
        yaml_scalar(value)
    ));
    for (offset, line) in fresh.into_iter().enumerate() {
        lines.insert(insert_at + offset, line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(key: &'static str, kind: Kind) -> Field {
        Field {
            key,
            label: "",
            tip: "",
            kind,
            default: "",
        }
    }

    const NUMBER: Kind = Kind::Number {
        min: 0.0,
        max: 100000.0,
        integer: true,
    };

    #[test]
    fn redis_style_lines_are_read_and_replaced_in_place() {
        let text = "# Redis\nbind 127.0.0.1\nmaxclients 100\nappendonly yes\n";
        let clients = field("maxclients", NUMBER);
        assert_eq!(get(Syntax::Space, text, &clients).as_deref(), Some("100"));
        let changed = set(Syntax::Space, text, &clients, "500");
        assert_eq!(
            changed,
            "# Redis\nbind 127.0.0.1\nmaxclients 500\nappendonly yes\n"
        );
        // Kunci yang belum ada ditambahkan di akhir.
        let timeout = field("timeout", NUMBER);
        assert_eq!(get(Syntax::Space, text, &timeout), None);
        assert!(set(Syntax::Space, text, &timeout, "30").ends_with("appendonly yes\ntimeout 30\n"));
        // Kalimat komentar tidak dianggap pengaturan.
        let prose = "# maxclients are limited by the OS\n";
        assert_eq!(get(Syntax::Space, prose, &clients), None);
        assert!(set(Syntax::Space, prose, &clients, "5").ends_with("maxclients 5\n"));
    }

    #[test]
    fn empty_value_comments_the_line_out() {
        let text = "maxmemory 256mb\nappendonly yes\n";
        let memory = field("maxmemory", Kind::Text);
        let off = set(Syntax::Space, text, &memory, "");
        assert_eq!(off, "#maxmemory 256mb\nappendonly yes\n");
        assert_eq!(get(Syntax::Space, &off, &memory), None);
    }

    #[test]
    fn values_with_spaces_are_quoted_for_space_syntax() {
        let policy = field("note", Kind::Text);
        assert_eq!(
            set(Syntax::Space, "", &policy, "hello world"),
            "note \"hello world\"\n"
        );
        assert_eq!(
            get(Syntax::Space, "note \"hello world\"\n", &policy).as_deref(),
            Some("hello world")
        );
    }

    #[test]
    fn postgres_style_reactivates_commented_samples_and_keeps_comments() {
        let text = "#max_connections = 100\t\t# (change requires restart)\nshared_buffers = 128MB # memory\n";
        let connections = field("max_connections", NUMBER);
        assert_eq!(get(Syntax::Equals, text, &connections), None);
        let changed = set(Syntax::Equals, text, &connections, "200");
        assert!(
            changed.starts_with("max_connections = 200 # (change requires restart)\n"),
            "{changed}"
        );

        let buffers = field("shared_buffers", Kind::Text);
        assert_eq!(
            get(Syntax::Equals, text, &buffers).as_deref(),
            Some("128MB")
        );
        let changed = set(Syntax::Equals, text, &buffers, "1GB");
        assert!(
            changed.contains("shared_buffers = 1GB # memory\n"),
            "{changed}"
        );
    }

    #[test]
    fn postgres_quoted_text_is_quoted_and_unquoted() {
        let zone = field("timezone", Kind::QuotedText);
        let text = "timezone = 'UTC'\n";
        assert_eq!(get(Syntax::Equals, text, &zone).as_deref(), Some("UTC"));
        assert_eq!(
            set(Syntax::Equals, text, &zone, "Asia/Jakarta"),
            "timezone = 'Asia/Jakarta'\n"
        );
    }

    #[test]
    fn ini_changes_stay_inside_their_section() {
        let text = "[client]\nport = 3306\n\n[mysqld]\nmax_connections = 151\n#innodb_buffer_pool_size = 256M\n\n[other]\nmax_connections = 1\n";
        let connections = field("max_connections", NUMBER);
        let syntax = Syntax::Ini("mysqld");
        assert_eq!(get(syntax, text, &connections).as_deref(), Some("151"));
        let changed = set(syntax, text, &connections, "300");
        assert!(
            changed.contains("[mysqld]\nmax_connections = 300\n"),
            "{changed}"
        );
        assert!(
            changed.contains("[other]\nmax_connections = 1\n"),
            "{changed}"
        );

        // Kunci baru masuk ke akhir seksi, sebelum seksi berikutnya.
        let packet = field("max_allowed_packet", Kind::Text);
        let changed = set(syntax, text, &packet, "64M");
        let section_end = changed.find("[other]").unwrap();
        assert!(
            changed[..section_end].contains("max_allowed_packet = 64M"),
            "{changed}"
        );

        // Contoh yang diberi komentar diaktifkan di tempatnya.
        let pool = field("innodb_buffer_pool_size", Kind::Text);
        assert!(
            set(syntax, text, &pool, "512M")
                .contains("max_connections = 151\ninnodb_buffer_pool_size = 512M\n")
        );
    }

    #[test]
    fn ini_matches_dashes_and_underscores_and_creates_a_missing_section() {
        let charset = field("character_set_server", Kind::Text);
        let syntax = Syntax::Ini("mysqld");
        let text = "[mysqld]\ncharacter-set-server = latin1\n";
        assert_eq!(get(syntax, text, &charset).as_deref(), Some("latin1"));
        assert_eq!(
            set(syntax, text, &charset, "utf8mb4"),
            "[mysqld]\ncharacter-set-server = utf8mb4\n"
        );
        assert_eq!(
            set(syntax, "[client]\nport = 1\n", &charset, "utf8mb4"),
            "[client]\nport = 1\n\n[mysqld]\ncharacter_set_server = utf8mb4\n"
        );
    }

    #[test]
    fn windows_line_endings_are_preserved() {
        let text = "[mysqld]\r\nmax_connections = 151\r\n";
        let connections = field("max_connections", NUMBER);
        let changed = set(Syntax::Ini("mysqld"), text, &connections, "99");
        assert_eq!(changed, "[mysqld]\r\nmax_connections = 99\r\n");
    }

    #[test]
    fn yaml_replaces_existing_nested_values() {
        let text = "# comment\nsystemLog:\n  verbosity: 0 # quiet\nnet:\n  port: 1\n";
        let verbosity = field("systemLog.verbosity", Kind::Text);
        assert_eq!(get(Syntax::Yaml, text, &verbosity).as_deref(), Some("0"));
        assert_eq!(
            set(Syntax::Yaml, text, &verbosity, "2"),
            "# comment\nsystemLog:\n  verbosity: 2 # quiet\nnet:\n  port: 1\n"
        );
    }

    #[test]
    fn yaml_adds_missing_keys_under_existing_parents_or_at_the_end() {
        let text = "service:\n  host: 127.0.0.1\n\ncluster:\n  enabled: false\n";
        let workers = field("service.max_workers", NUMBER);
        let changed = set(Syntax::Yaml, text, &workers, "4");
        assert_eq!(
            changed,
            "service:\n  host: 127.0.0.1\n  max_workers: 4\n\ncluster:\n  enabled: false\n"
        );

        let deep = field("storage.performance.max_search_threads", NUMBER);
        let changed = set(Syntax::Yaml, text, &deep, "2");
        assert!(
            changed.ends_with("storage:\n  performance:\n    max_search_threads: 2\n"),
            "{changed}"
        );
        assert_eq!(get(Syntax::Yaml, &changed, &deep).as_deref(), Some("2"));

        let top = field("log_level", Kind::Text);
        assert!(set(Syntax::Yaml, text, &top, "DEBUG").ends_with("log_level: DEBUG\n"));
    }

    #[test]
    fn yaml_ignores_commented_samples_and_unsets_by_commenting() {
        let text = "systemLog:\n  verbosity: 1\n#storage:\n#  wiredTiger:\n#    cacheSizeGB: 1\n";
        let cache = field("storage.wiredTiger.cacheSizeGB", Kind::Text);
        assert_eq!(get(Syntax::Yaml, text, &cache), None);
        let changed = set(Syntax::Yaml, text, &cache, "2");
        assert!(
            changed.ends_with("storage:\n  wiredTiger:\n    cacheSizeGB: 2\n"),
            "{changed}"
        );
        assert_eq!(get(Syntax::Yaml, &changed, &cache).as_deref(), Some("2"));

        let verbosity = field("systemLog.verbosity", Kind::Text);
        let off = set(Syntax::Yaml, text, &verbosity, "");
        assert!(off.contains("#  verbosity: 1\n"), "{off}");
        assert_eq!(get(Syntax::Yaml, &off, &verbosity), None);
    }

    #[test]
    fn yaml_nested_siblings_with_the_same_name_are_told_apart_by_path() {
        let text = "a:\n  port: 1\nb:\n  port: 2\n";
        let second = field("b.port", NUMBER);
        assert_eq!(get(Syntax::Yaml, text, &second).as_deref(), Some("2"));
        assert_eq!(
            set(Syntax::Yaml, text, &second, "9"),
            "a:\n  port: 1\nb:\n  port: 9\n"
        );
    }

    #[test]
    fn fields_validate_their_values() {
        let number = field(
            "n",
            Kind::Number {
                min: 1.0,
                max: 10.0,
                integer: true,
            },
        );
        assert!(
            number.accepts("5")
                && number.accepts("")
                && !number.accepts("11")
                && !number.accepts("x")
                && !number.accepts("1.5")
        );
        let toggle = field(
            "t",
            Kind::Toggle {
                on: "yes",
                off: "no",
            },
        );
        assert!(toggle.accepts("yes") && !toggle.accepts("on"));
        let choice = field("c", Kind::Choice(&["a", "b"]));
        assert!(choice.accepts("a") && !choice.accepts("z"));
        let text = field("x", Kind::Text);
        assert!(text.accepts("64M") && !text.accepts("a#b") && !text.accepts("a\nb"));
    }

    #[test]
    fn setting_an_unchanged_value_is_a_no_op() {
        let text = "[mysqld]\nmax_connections = 151\n";
        let connections = field("max_connections", NUMBER);
        assert_eq!(set(Syntax::Ini("mysqld"), text, &connections, "151"), text);
    }
}
