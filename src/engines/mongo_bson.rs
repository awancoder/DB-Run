//! BSON minimal untuk klien data MongoDB bawaan: encode/decode, render ke JSON (extended JSON
//! relaxed) dan pembaca JSON longgar ala mongo shell (kunci tanpa kutip, `ObjectId("..")`, dan
//! sejenisnya). Tanpa dependensi tambahan.

use std::fmt::Write as _;

/// Kedalaman maksimum dokumen bersarang (decode, encode, parse, render).
const MAX_DEPTH: usize = 100;

/// Dokumen BSON: pasangan kunci-nilai berurutan.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc(pub Vec<(String, Bson)>);

#[derive(Clone, Debug, PartialEq)]
pub enum Bson {
    Double(f64),
    String(String),
    Document(Doc),
    Array(Vec<Bson>),
    Binary(u8, Vec<u8>),
    Undefined,
    ObjectId([u8; 12]),
    Bool(bool),
    /// Milidetik sejak epoch Unix.
    DateTime(i64),
    Null,
    Regex(String, String),
    DbPointer(String, [u8; 12]),
    JavaScript(String),
    Symbol(String),
    JavaScriptWithScope(String, Doc),
    Int32(i32),
    /// (detik, penambah).
    Timestamp(u32, u32),
    Int64(i64),
    Decimal128([u8; 16]),
    MinKey,
    MaxKey,
}

impl From<&str> for Bson {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}
impl From<String> for Bson {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}
impl From<i32> for Bson {
    fn from(value: i32) -> Self {
        Self::Int32(value)
    }
}
impl From<i64> for Bson {
    fn from(value: i64) -> Self {
        Self::Int64(value)
    }
}
impl From<bool> for Bson {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}
impl From<Doc> for Bson {
    fn from(value: Doc) -> Self {
        Self::Document(value)
    }
}

impl Bson {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_doc(&self) -> Option<&Doc> {
        match self {
            Self::Document(doc) => Some(doc),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Bson]> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    /// Angka apa pun sebagai `i64` (pecahan dibulatkan ke bawah bila masuk rentang).
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int32(value) => Some(i64::from(*value)),
            Self::Int64(value) => Some(*value),
            Self::Double(value) if value.is_finite() && value.abs() < 9.0e18 => Some(*value as i64),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Double(value) => Some(*value),
            Self::Int32(value) => Some(f64::from(*value)),
            Self::Int64(value) => Some(*value as f64),
            _ => None,
        }
    }

    /// Nama tipe seperti di operator `$type`.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Double(_) => "double",
            Self::String(_) => "string",
            Self::Document(_) => "object",
            Self::Array(_) => "array",
            Self::Binary(..) => "binData",
            Self::Undefined => "undefined",
            Self::ObjectId(_) => "objectId",
            Self::Bool(_) => "bool",
            Self::DateTime(_) => "date",
            Self::Null => "null",
            Self::Regex(..) => "regex",
            Self::DbPointer(..) => "dbPointer",
            Self::JavaScript(_) => "javascript",
            Self::Symbol(_) => "symbol",
            Self::JavaScriptWithScope(..) => "javascriptWithScope",
            Self::Int32(_) => "int",
            Self::Timestamp(..) => "timestamp",
            Self::Int64(_) => "long",
            Self::Decimal128(_) => "decimal",
            Self::MinKey => "minKey",
            Self::MaxKey => "maxKey",
        }
    }
}

impl Doc {
    pub fn new() -> Self {
        Self::default()
    }

    /// Tambah di akhir (gaya builder).
    pub fn with(mut self, key: &str, value: impl Into<Bson>) -> Self {
        self.0.push((key.to_owned(), value.into()));
        self
    }

    pub fn push(&mut self, key: &str, value: impl Into<Bson>) {
        self.0.push((key.to_owned(), value.into()));
    }

    pub fn get(&self, key: &str) -> Option<&Bson> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(Bson::as_str)
    }

    pub fn get_doc(&self, key: &str) -> Option<&Doc> {
        self.get(key).and_then(Bson::as_doc)
    }

    pub fn get_array(&self, key: &str) -> Option<&[Bson]> {
        self.get(key).and_then(Bson::as_array)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &(String, Bson)> {
        self.0.iter()
    }
}

// ---- Encode ---------------------------------------------------------------------------------

fn put_cstring(out: &mut Vec<u8>, text: &str) -> Result<(), String> {
    if text.as_bytes().contains(&0) {
        return Err("A BSON key or pattern cannot contain a NUL character".to_owned());
    }
    out.extend_from_slice(text.as_bytes());
    out.push(0);
    Ok(())
}

fn put_string(out: &mut Vec<u8>, text: &str) {
    out.extend_from_slice(&(text.len() as i32 + 1).to_le_bytes());
    out.extend_from_slice(text.as_bytes());
    out.push(0);
}

fn encode_into(doc: &Doc, out: &mut Vec<u8>, depth: usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err("The document is nested too deeply".to_owned());
    }
    let start = out.len();
    out.extend_from_slice(&[0; 4]);
    for (key, value) in &doc.0 {
        encode_element(key, value, out, depth)?;
    }
    out.push(0);
    let length = (out.len() - start) as i32;
    out[start..start + 4].copy_from_slice(&length.to_le_bytes());
    Ok(())
}

fn encode_element(key: &str, value: &Bson, out: &mut Vec<u8>, depth: usize) -> Result<(), String> {
    let tag: u8 = match value {
        Bson::Double(_) => 0x01,
        Bson::String(_) => 0x02,
        Bson::Document(_) => 0x03,
        Bson::Array(_) => 0x04,
        Bson::Binary(..) => 0x05,
        Bson::Undefined => 0x06,
        Bson::ObjectId(_) => 0x07,
        Bson::Bool(_) => 0x08,
        Bson::DateTime(_) => 0x09,
        Bson::Null => 0x0A,
        Bson::Regex(..) => 0x0B,
        Bson::DbPointer(..) => 0x0C,
        Bson::JavaScript(_) => 0x0D,
        Bson::Symbol(_) => 0x0E,
        Bson::JavaScriptWithScope(..) => 0x0F,
        Bson::Int32(_) => 0x10,
        Bson::Timestamp(..) => 0x11,
        Bson::Int64(_) => 0x12,
        Bson::Decimal128(_) => 0x13,
        Bson::MaxKey => 0x7F,
        Bson::MinKey => 0xFF,
    };
    out.push(tag);
    put_cstring(out, key)?;
    match value {
        Bson::Double(number) => out.extend_from_slice(&number.to_le_bytes()),
        Bson::String(text) | Bson::JavaScript(text) | Bson::Symbol(text) => put_string(out, text),
        Bson::Document(doc) => encode_into(doc, out, depth + 1)?,
        Bson::Array(items) => {
            let doc = Doc(items
                .iter()
                .enumerate()
                .map(|(i, v)| (i.to_string(), v.clone()))
                .collect());
            encode_into(&doc, out, depth + 1)?;
        }
        Bson::Binary(subtype, data) => {
            out.extend_from_slice(&(data.len() as i32).to_le_bytes());
            out.push(*subtype);
            out.extend_from_slice(data);
        }
        Bson::Undefined | Bson::Null | Bson::MinKey | Bson::MaxKey => {}
        Bson::ObjectId(id) => out.extend_from_slice(id),
        Bson::Bool(flag) => out.push(u8::from(*flag)),
        Bson::DateTime(millis) | Bson::Int64(millis) => {
            out.extend_from_slice(&millis.to_le_bytes())
        }
        Bson::Regex(pattern, options) => {
            put_cstring(out, pattern)?;
            put_cstring(out, options)?;
        }
        Bson::DbPointer(namespace, id) => {
            put_string(out, namespace);
            out.extend_from_slice(id);
        }
        Bson::JavaScriptWithScope(code, scope) => {
            let start = out.len();
            out.extend_from_slice(&[0; 4]);
            put_string(out, code);
            encode_into(scope, out, depth + 1)?;
            let length = (out.len() - start) as i32;
            out[start..start + 4].copy_from_slice(&length.to_le_bytes());
        }
        Bson::Int32(number) => out.extend_from_slice(&number.to_le_bytes()),
        Bson::Timestamp(seconds, increment) => {
            out.extend_from_slice(&increment.to_le_bytes());
            out.extend_from_slice(&seconds.to_le_bytes());
        }
        Bson::Decimal128(bytes) => out.extend_from_slice(bytes),
    }
    Ok(())
}

pub fn encode(doc: &Doc) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(128);
    encode_into(doc, &mut out, 0)?;
    Ok(out)
}

// ---- Decode ---------------------------------------------------------------------------------

const MALFORMED: &str = "The BSON data is malformed";

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .pos
            .checked_add(count)
            .filter(|end| *end <= self.data.len())
            .ok_or(MALFORMED)?;
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn byte(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| MALFORMED)?,
        ))
    }

    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| MALFORMED)?,
        ))
    }

    fn cstring(&mut self) -> Result<String, String> {
        let rest = &self.data[self.pos..];
        let length = rest.iter().position(|&b| b == 0).ok_or(MALFORMED)?;
        let text = String::from_utf8_lossy(&rest[..length]).into_owned();
        self.pos += length + 1;
        Ok(text)
    }

    fn string(&mut self) -> Result<String, String> {
        let length = usize::try_from(self.i32()?)
            .ok()
            .filter(|n| *n >= 1)
            .ok_or(MALFORMED)?;
        let bytes = self.take(length)?;
        if bytes[length - 1] != 0 {
            return Err(MALFORMED.to_owned());
        }
        Ok(String::from_utf8_lossy(&bytes[..length - 1]).into_owned())
    }

    fn document(&mut self, depth: usize) -> Result<Doc, String> {
        if depth > MAX_DEPTH {
            return Err(MALFORMED.to_owned());
        }
        let start = self.pos;
        let length = usize::try_from(self.i32()?)
            .ok()
            .filter(|n| *n >= 5)
            .ok_or(MALFORMED)?;
        let end = start
            .checked_add(length)
            .filter(|end| *end <= self.data.len())
            .ok_or(MALFORMED)?;
        let mut items = Vec::new();
        loop {
            let tag = self.byte()?;
            if tag == 0 {
                break;
            }
            let key = self.cstring()?;
            let value = self.value(tag, depth)?;
            items.push((key, value));
            if self.pos >= end {
                return Err(MALFORMED.to_owned());
            }
        }
        if self.pos != end {
            return Err(MALFORMED.to_owned());
        }
        Ok(Doc(items))
    }

    fn value(&mut self, tag: u8, depth: usize) -> Result<Bson, String> {
        Ok(match tag {
            0x01 => Bson::Double(f64::from_le_bytes(
                self.take(8)?.try_into().map_err(|_| MALFORMED)?,
            )),
            0x02 => Bson::String(self.string()?),
            0x03 => Bson::Document(self.document(depth + 1)?),
            0x04 => Bson::Array(
                self.document(depth + 1)?
                    .0
                    .into_iter()
                    .map(|(_, v)| v)
                    .collect(),
            ),
            0x05 => {
                let length = usize::try_from(self.i32()?).map_err(|_| MALFORMED)?;
                let subtype = self.byte()?;
                Bson::Binary(subtype, self.take(length)?.to_vec())
            }
            0x06 => Bson::Undefined,
            0x07 => Bson::ObjectId(self.take(12)?.try_into().map_err(|_| MALFORMED)?),
            0x08 => Bson::Bool(self.byte()? != 0),
            0x09 => Bson::DateTime(self.i64()?),
            0x0A => Bson::Null,
            0x0B => Bson::Regex(self.cstring()?, self.cstring()?),
            0x0C => {
                let namespace = self.string()?;
                Bson::DbPointer(namespace, self.take(12)?.try_into().map_err(|_| MALFORMED)?)
            }
            0x0D => Bson::JavaScript(self.string()?),
            0x0E => Bson::Symbol(self.string()?),
            0x0F => {
                self.i32()?;
                let code = self.string()?;
                Bson::JavaScriptWithScope(code, self.document(depth + 1)?)
            }
            0x10 => Bson::Int32(self.i32()?),
            0x11 => {
                let raw = self.i64()? as u64;
                Bson::Timestamp((raw >> 32) as u32, raw as u32)
            }
            0x12 => Bson::Int64(self.i64()?),
            0x13 => Bson::Decimal128(self.take(16)?.try_into().map_err(|_| MALFORMED)?),
            0x7F => Bson::MaxKey,
            0xFF => Bson::MinKey,
            _ => return Err(MALFORMED.to_owned()),
        })
    }
}

pub fn decode(data: &[u8]) -> Result<Doc, String> {
    let mut reader = Reader { data, pos: 0 };
    reader.document(0)
}

// ---- Render ---------------------------------------------------------------------------------

/// Tanggal ISO 8601 UTC dari milidetik epoch, mis. `2024-05-01T12:30:00.123Z`.
pub fn iso_date(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    let rest = millis.rem_euclid(86_400_000);
    // Algoritma civil-from-days (Howard Hinnant).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let (hours, minutes, seconds, ms) = (
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000,
    );
    format!("{year:04}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}.{ms:03}Z")
}

/// Milidetik epoch dari `YYYY-MM-DD` atau `YYYY-MM-DDTHH:MM[:SS[.fff]][Z|±HH:MM]`.
pub fn parse_iso_date(text: &str) -> Option<i64> {
    let text = text.trim();
    let (date, time) = match text.split_once(['T', ' ']) {
        Some((date, time)) => (date, Some(time)),
        None => (text, None),
    };
    let mut parts = date.splitn(3, '-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let shifted_year = year - i64::from(month <= 2);
    let era = shifted_year.div_euclid(400);
    let year_of_era = shifted_year.rem_euclid(400);
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let mut millis = days * 86_400_000;

    if let Some(time) = time {
        let (clock, offset) = if let Some(clock) = time.strip_suffix(['Z', 'z']) {
            (clock, 0)
        } else if let Some(index) = time.rfind(['+', '-']).filter(|index| *index > 0) {
            let (clock, zone) = time.split_at(index);
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let zone = zone[1..].replace(':', "");
            if zone.len() != 4 {
                return None;
            }
            let hours: i64 = zone[..2].parse().ok()?;
            let minutes: i64 = zone[2..].parse().ok()?;
            (clock, sign * (hours * 60 + minutes) * 60_000)
        } else {
            (time, 0)
        };
        let mut fields = clock.splitn(3, ':');
        let hours: i64 = fields.next()?.parse().ok()?;
        let minutes: i64 = fields.next()?.parse().ok()?;
        let seconds_text = fields.next().unwrap_or("0");
        let (whole, fraction) = seconds_text.split_once('.').unwrap_or((seconds_text, ""));
        let seconds: i64 = whole.parse().ok()?;
        let mut fraction_ms: i64 = 0;
        if !fraction.is_empty() {
            let digits: String = fraction.chars().take(3).collect();
            fraction_ms = digits.parse::<i64>().ok()? * 10_i64.pow(3 - digits.len() as u32);
        }
        if hours > 24 || minutes > 59 || seconds > 60 {
            return None;
        }
        millis += hours * 3_600_000 + minutes * 60_000 + seconds * 1000 + fraction_ms - offset;
    }
    Some(millis)
}

pub fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok())
        .collect()
}

/// Teks desimal untuk Decimal128 (format BID little-endian), mis. `123.45`, `1E+3`, `NaN`.
pub fn decimal128_text(bytes: &[u8; 16]) -> String {
    let value = u128::from_le_bytes(*bytes);
    let negative = value >> 127 == 1;
    let sign = if negative { "-" } else { "" };
    let combination = ((value >> 122) & 0x1F) as u32;
    if combination == 0b11111 {
        return "NaN".to_owned();
    }
    if combination == 0b11110 {
        return format!("{sign}Infinity");
    }
    let (exponent_bits, coefficient) = if (value >> 125) & 0b11 == 0b11 {
        // Bentuk 11: koefisien berawalan 100 (selalu > 10^34-1, dianggap nol/tidak sah).
        (((value >> 111) & 0x3FFF) as i32, 0_u128)
    } else {
        (
            ((value >> 113) & 0x3FFF) as i32,
            value & ((1_u128 << 113) - 1),
        )
    };
    let exponent = exponent_bits - 6176;
    let digits = coefficient.to_string();
    if exponent == 0 {
        return format!("{sign}{digits}");
    }
    if exponent > 0 {
        return format!("{sign}{digits}E+{exponent}");
    }
    let scale = (-exponent) as usize;
    if digits.len() > scale {
        let (whole, fraction) = digits.split_at(digits.len() - scale);
        format!("{sign}{whole}.{fraction}")
    } else if exponent >= -6 || coefficient == 0 {
        format!("{sign}0.{}{digits}", "0".repeat(scale - digits.len()))
    } else {
        format!("{sign}{digits}E{exponent}")
    }
}

fn json_escape(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn double_text(number: f64) -> String {
    if number.fract() == 0.0 && number.abs() < 1e15 {
        format!("{number:.1}")
    } else {
        format!("{number}")
    }
}

impl Bson {
    /// Extended JSON relaxed, satu baris.
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out, 0);
        out
    }

    fn write_json(&self, out: &mut String, depth: usize) {
        if depth > MAX_DEPTH {
            out.push_str("\"…\"");
            return;
        }
        match self {
            Self::Double(number) if number.is_finite() => out.push_str(&double_text(*number)),
            Self::Double(number) => {
                let text = if number.is_nan() {
                    "NaN"
                } else if *number > 0.0 {
                    "Infinity"
                } else {
                    "-Infinity"
                };
                let _ = write!(out, "{{\"$numberDouble\":\"{text}\"}}");
            }
            Self::String(text) => json_escape(text, out),
            Self::Document(doc) => doc.write_json(out, depth),
            Self::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_json(out, depth + 1);
                }
                out.push(']');
            }
            Self::Binary(subtype, data) => {
                let _ = write!(
                    out,
                    "{{\"$binary\":{{\"base64\":\"{}\",\"subType\":\"{subtype:02x}\"}}}}",
                    base64(data)
                );
            }
            Self::Undefined => out.push_str("{\"$undefined\":true}"),
            Self::ObjectId(id) => {
                let _ = write!(out, "{{\"$oid\":\"{}\"}}", hex(id));
            }
            Self::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
            Self::DateTime(millis) => {
                let _ = write!(out, "{{\"$date\":\"{}\"}}", iso_date(*millis));
            }
            Self::Null => out.push_str("null"),
            Self::Regex(pattern, options) => {
                out.push_str("{\"$regularExpression\":{\"pattern\":");
                json_escape(pattern, out);
                out.push_str(",\"options\":");
                json_escape(options, out);
                out.push_str("}}");
            }
            Self::DbPointer(namespace, id) => {
                out.push_str("{\"$dbPointer\":{\"$ref\":");
                json_escape(namespace, out);
                let _ = write!(out, ",\"$id\":{{\"$oid\":\"{}\"}}}}}}", hex(id));
            }
            Self::JavaScript(code) => {
                out.push_str("{\"$code\":");
                json_escape(code, out);
                out.push('}');
            }
            Self::Symbol(text) => {
                out.push_str("{\"$symbol\":");
                json_escape(text, out);
                out.push('}');
            }
            Self::JavaScriptWithScope(code, scope) => {
                out.push_str("{\"$code\":");
                json_escape(code, out);
                out.push_str(",\"$scope\":");
                scope.write_json(out, depth + 1);
                out.push('}');
            }
            Self::Int32(number) => {
                let _ = write!(out, "{number}");
            }
            Self::Timestamp(seconds, increment) => {
                let _ = write!(
                    out,
                    "{{\"$timestamp\":{{\"t\":{seconds},\"i\":{increment}}}}}"
                );
            }
            Self::Int64(number) => {
                let _ = write!(out, "{number}");
            }
            Self::Decimal128(bytes) => {
                let _ = write!(out, "{{\"$numberDecimal\":\"{}\"}}", decimal128_text(bytes));
            }
            Self::MinKey => out.push_str("{\"$minKey\":1}"),
            Self::MaxKey => out.push_str("{\"$maxKey\":1}"),
        }
    }

    /// Teks untuk sel tabel: string apa adanya, nilai skalar polos, ObjectId hex, tanggal ISO,
    /// dokumen/array sebagai JSON satu baris.
    pub fn cell_text(&self) -> String {
        match self {
            Self::String(text) | Self::Symbol(text) => text.clone(),
            Self::ObjectId(id) => hex(id),
            Self::DateTime(millis) => iso_date(*millis),
            Self::Decimal128(bytes) => decimal128_text(bytes),
            other => other.to_json(),
        }
    }
}

impl Doc {
    pub fn to_json(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out, 0);
        out
    }

    fn write_json(&self, out: &mut String, depth: usize) {
        out.push('{');
        for (i, (key, value)) in self.0.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            json_escape(key, out);
            out.push(':');
            value.write_json(out, depth + 1);
        }
        out.push('}');
    }
}

fn base64(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let triple = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(TABLE[(triple >> 18) as usize & 63] as char);
        out.push(TABLE[(triple >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer = 0_u32;
    let mut bits = 0;
    for ch in text.trim_end_matches('=').chars() {
        let value = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            'a'..='z' => ch as u32 - 'a' as u32 + 26,
            '0'..='9' => ch as u32 - '0' as u32 + 52,
            '+' => 62,
            '/' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Some(out)
}

// ---- Parser JSON longgar --------------------------------------------------------------------

/// Baca satu nilai dari teks ala mongo shell: JSON, ditambah kunci tanpa kutip, kutip tunggal,
/// koma penutup, komentar, dan `ObjectId("..")`, `ISODate("..")`, `NumberLong(..)`,
/// `NumberInt(..)`, `NumberDecimal("..")`, `Timestamp(t, i)`, `/regex/flags`, serta bentuk
/// extended JSON (`{"$oid": ..}`, `{"$date": ..}`, `{"$numberLong": ..}`, dan lainnya).
pub fn parse(text: &str) -> Result<Bson, String> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        pos: 0,
    };
    let value = parser.value(0)?;
    parser.skip();
    if parser.pos < parser.chars.len() {
        return Err(parser.error("Unexpected text after the value"));
    }
    Ok(value)
}

/// Seperti [`parse`] tetapi harus berupa objek `{…}`.
pub fn parse_document(text: &str) -> Result<Doc, String> {
    match parse(text)? {
        Bson::Document(doc) => Ok(doc),
        _ => Err("Expected a JSON object such as {\"field\": \"value\"}".to_owned()),
    }
}

/// Seperti [`parse`] tetapi mengembalikan juga posisi karakter sesudah nilai (untuk pemanggil
/// yang menguraikan argumen berurutan).
pub struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    pub fn new(text: &str) -> Self {
        Self {
            chars: text.chars().collect(),
            pos: 0,
        }
    }

    fn error(&self, message: &str) -> String {
        format!("{message} (position {})", self.pos + 1)
    }

    pub fn skip(&mut self) {
        loop {
            while self.chars.get(self.pos).is_some_and(|c| c.is_whitespace()) {
                self.pos += 1;
            }
            if self.chars.get(self.pos) == Some(&'/') && self.chars.get(self.pos + 1) == Some(&'/')
            {
                while self.chars.get(self.pos).is_some_and(|c| *c != '\n') {
                    self.pos += 1;
                }
            } else {
                return;
            }
        }
    }

    pub fn peek(&mut self) -> Option<char> {
        self.skip();
        self.chars.get(self.pos).copied()
    }

    pub fn at_end(&mut self) -> bool {
        self.peek().is_none()
    }

    pub fn eat(&mut self, expected: char) -> bool {
        if self.peek() == Some(expected) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    pub fn expect(&mut self, expected: char) -> Result<(), String> {
        if self.eat(expected) {
            Ok(())
        } else {
            Err(self.error(&format!("Expected '{expected}'")))
        }
    }

    /// Pengenal (huruf/angka/_/$/.) berikutnya, atau string kosong.
    pub fn word(&mut self) -> String {
        self.skip();
        let start = self.pos;
        while self
            .chars
            .get(self.pos)
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '.'))
        {
            self.pos += 1;
        }
        self.chars[start..self.pos].iter().collect()
    }

    fn string(&mut self, quote: char) -> Result<String, String> {
        self.pos += 1;
        let mut out = String::new();
        loop {
            let Some(&ch) = self.chars.get(self.pos) else {
                return Err(self.error("Unterminated string"));
            };
            self.pos += 1;
            if ch == quote {
                return Ok(out);
            }
            if ch != '\\' {
                out.push(ch);
                continue;
            }
            let Some(&escape) = self.chars.get(self.pos) else {
                return Err(self.error("Unterminated string"));
            };
            self.pos += 1;
            match escape {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'u' => {
                    let digits: String = self.chars.iter().skip(self.pos).take(4).collect();
                    let code = u32::from_str_radix(&digits, 16)
                        .ok()
                        .filter(|_| digits.len() == 4)
                        .ok_or_else(|| self.error("Invalid \\u escape"))?;
                    self.pos += 4;
                    let ch = if (0xD800..0xDC00).contains(&code) {
                        // Pasangan surrogat: 😀
                        let low: String = self.chars.iter().skip(self.pos + 2).take(4).collect();
                        let low = u32::from_str_radix(&low, 16).ok();
                        match (self.chars.get(self.pos), self.chars.get(self.pos + 1), low) {
                            (Some('\\'), Some('u'), Some(low))
                                if (0xDC00..0xE000).contains(&low) =>
                            {
                                self.pos += 6;
                                char::from_u32(0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00))
                            }
                            _ => None,
                        }
                    } else {
                        char::from_u32(code)
                    };
                    out.push(ch.unwrap_or('\u{FFFD}'));
                }
                other => out.push(other),
            }
        }
    }

    fn number(&mut self) -> Result<Bson, String> {
        let start = self.pos;
        if self.chars.get(self.pos) == Some(&'-') || self.chars.get(self.pos) == Some(&'+') {
            self.pos += 1;
        }
        while self
            .chars
            .get(self.pos)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | 'E' | '+' | '-'))
        {
            self.pos += 1;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        if let Ok(number) = text.parse::<i64>() {
            return Ok(match i32::try_from(number) {
                Ok(small) => Bson::Int32(small),
                Err(_) => Bson::Int64(number),
            });
        }
        match text.parse::<f64>() {
            Ok(number) if number.is_finite() => Ok(Bson::Double(number)),
            _ => Err(self.error("Invalid number")),
        }
    }

    pub fn value(&mut self, depth: usize) -> Result<Bson, String> {
        if depth > MAX_DEPTH {
            return Err(self.error("The value is nested too deeply"));
        }
        let Some(ch) = self.peek() else {
            return Err(self.error("Unexpected end of input"));
        };
        match ch {
            '{' => Ok(simplify(self.object(depth)?)),
            '[' => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    if self.eat(']') {
                        break;
                    }
                    items.push(self.value(depth + 1)?);
                    if !self.eat(',') {
                        self.expect(']')?;
                        break;
                    }
                }
                Ok(Bson::Array(items))
            }
            '"' | '\'' => Ok(Bson::String(self.string(ch)?)),
            '/' => self.regex(),
            '-' | '+' | '0'..='9' => self.number(),
            c if c.is_alphabetic() || c == '_' || c == '$' => self.keyword(depth),
            _ => Err(self.error("Unexpected character")),
        }
    }

    fn regex(&mut self) -> Result<Bson, String> {
        self.pos += 1;
        let mut pattern = String::new();
        loop {
            let Some(&ch) = self.chars.get(self.pos) else {
                return Err(self.error("Unterminated regular expression"));
            };
            self.pos += 1;
            match ch {
                '/' => break,
                '\\' => {
                    pattern.push('\\');
                    if let Some(&next) = self.chars.get(self.pos) {
                        pattern.push(next);
                        self.pos += 1;
                    }
                }
                other => pattern.push(other),
            }
        }
        let mut options = String::new();
        while let Some(&flag) = self
            .chars
            .get(self.pos)
            .filter(|c| matches!(c, 'i' | 'm' | 's' | 'x' | 'u' | 'l'))
        {
            options.push(flag);
            self.pos += 1;
        }
        Ok(Bson::Regex(pattern, options))
    }

    fn object(&mut self, depth: usize) -> Result<Doc, String> {
        self.pos += 1;
        let mut doc = Doc::new();
        loop {
            if self.eat('}') {
                break;
            }
            let Some(ch) = self.peek() else {
                return Err(self.error("Unterminated object"));
            };
            let key = if ch == '"' || ch == '\'' {
                self.string(ch)?
            } else {
                let word = self.word();
                if word.is_empty() {
                    return Err(self.error("Expected a field name"));
                }
                word
            };
            self.expect(':')?;
            let value = self.value(depth + 1)?;
            doc.0.push((key, value));
            if !self.eat(',') {
                self.expect('}')?;
                break;
            }
        }
        Ok(doc)
    }

    /// `true`, `false`, `null`, `NaN`, `Infinity`, atau pemanggilan seperti `ObjectId("..")`.
    fn keyword(&mut self, depth: usize) -> Result<Bson, String> {
        let mut name = self.word();
        if name == "new" {
            name = self.word();
        }
        match name.as_str() {
            "true" => return Ok(Bson::Bool(true)),
            "false" => return Ok(Bson::Bool(false)),
            "null" => return Ok(Bson::Null),
            "undefined" => return Ok(Bson::Undefined),
            "NaN" => return Ok(Bson::Double(f64::NAN)),
            "Infinity" => return Ok(Bson::Double(f64::INFINITY)),
            "MinKey" => return Ok(Bson::MinKey),
            "MaxKey" => return Ok(Bson::MaxKey),
            _ => {}
        }
        if !self.eat('(') {
            return Err(self.error(&format!("Unknown value '{name}'")));
        }
        let mut args = Vec::new();
        loop {
            if self.eat(')') {
                break;
            }
            args.push(self.value(depth + 1)?);
            if !self.eat(',') {
                self.expect(')')?;
                break;
            }
        }
        self.construct(&name, args)
    }

    fn construct(&self, name: &str, args: Vec<Bson>) -> Result<Bson, String> {
        let first = args.first();
        let bad = |what: &str| self.error(&format!("Invalid argument for {name}(): {what}"));
        match name {
            "ObjectId" => match first {
                None => Ok(Bson::ObjectId(new_object_id())),
                Some(Bson::String(text)) => object_id(text)
                    .map(Bson::ObjectId)
                    .ok_or_else(|| bad("expected 24 hex characters")),
                _ => Err(bad("expected a string")),
            },
            "ISODate" | "Date" => match first {
                None => Ok(Bson::DateTime(now_millis())),
                Some(Bson::String(text)) => parse_iso_date(text)
                    .map(Bson::DateTime)
                    .ok_or_else(|| bad("unrecognised date")),
                Some(number) => number
                    .as_i64()
                    .map(Bson::DateTime)
                    .ok_or_else(|| bad("expected a date string")),
            },
            "NumberLong" | "Long" => match first {
                Some(Bson::String(text)) => text
                    .trim()
                    .parse()
                    .map(Bson::Int64)
                    .map_err(|_| bad("not an integer")),
                Some(number) => number
                    .as_i64()
                    .map(Bson::Int64)
                    .ok_or_else(|| bad("not an integer")),
                None => Err(bad("missing value")),
            },
            "NumberInt" | "Int32" => match first {
                Some(Bson::String(text)) => text
                    .trim()
                    .parse()
                    .map(Bson::Int32)
                    .map_err(|_| bad("not a 32-bit integer")),
                Some(number) => number
                    .as_i64()
                    .and_then(|n| i32::try_from(n).ok())
                    .map(Bson::Int32)
                    .ok_or_else(|| bad("not a 32-bit integer")),
                None => Err(bad("missing value")),
            },
            "Double" | "NumberDouble" => first
                .and_then(Bson::as_f64)
                .map(Bson::Double)
                .ok_or_else(|| bad("expected a number")),
            "NumberDecimal" | "Decimal128" => match first {
                Some(Bson::String(text)) => parse_decimal128(text)
                    .map(Bson::Decimal128)
                    .ok_or_else(|| bad("not a decimal")),
                _ => Err(bad("expected a string")),
            },
            "Timestamp" => match (
                args.first().and_then(Bson::as_i64),
                args.get(1).and_then(Bson::as_i64),
            ) {
                (Some(seconds), Some(increment)) => {
                    Ok(Bson::Timestamp(seconds as u32, increment as u32))
                }
                _ => Err(bad("expected (seconds, increment)")),
            },
            "RegExp" | "BinData" | "UUID" | "HexData" => match (name, first) {
                ("RegExp", Some(Bson::String(pattern))) => Ok(Bson::Regex(
                    pattern.clone(),
                    args.get(1).and_then(Bson::as_str).unwrap_or("").to_owned(),
                )),
                ("UUID", Some(Bson::String(text))) => from_hex(&text.replace('-', ""))
                    .filter(|bytes| bytes.len() == 16)
                    .map(|bytes| Bson::Binary(4, bytes))
                    .ok_or_else(|| bad("expected a 32 hex digit UUID")),
                ("HexData", _) => match (
                    first.and_then(Bson::as_i64),
                    args.get(1).and_then(Bson::as_str),
                ) {
                    (Some(subtype), Some(text)) => from_hex(text)
                        .map(|bytes| Bson::Binary(subtype as u8, bytes))
                        .ok_or_else(|| bad("invalid hex")),
                    _ => Err(bad("expected (subtype, hex)")),
                },
                ("BinData", _) => match (
                    first.and_then(Bson::as_i64),
                    args.get(1).and_then(Bson::as_str),
                ) {
                    (Some(subtype), Some(text)) => unbase64(text)
                        .map(|bytes| Bson::Binary(subtype as u8, bytes))
                        .ok_or_else(|| bad("invalid base64")),
                    _ => Err(bad("expected (subtype, base64)")),
                },
                _ => Err(bad("expected a string")),
            },
            _ => Err(self.error(&format!("Unknown function {name}()"))),
        }
    }
}

/// Dokumen berkunci tunggal extended JSON → nilai bertipe.
fn simplify(doc: Doc) -> Bson {
    if doc.len() == 1 {
        let (key, value) = &doc.0[0];
        let converted = match (key.as_str(), value) {
            ("$oid", Bson::String(text)) => object_id(text).map(Bson::ObjectId),
            ("$date", Bson::String(text)) => parse_iso_date(text).map(Bson::DateTime),
            ("$date", number) if number.as_i64().is_some() => number.as_i64().map(Bson::DateTime),
            ("$date", Bson::Document(inner)) => match inner.get("$numberLong") {
                Some(Bson::String(text)) => text.parse().ok().map(Bson::DateTime),
                _ => None,
            },
            ("$numberLong", Bson::String(text)) => text.trim().parse().ok().map(Bson::Int64),
            ("$numberInt", Bson::String(text)) => text.trim().parse().ok().map(Bson::Int32),
            ("$numberDouble", Bson::String(text)) => match text.as_str() {
                "NaN" => Some(Bson::Double(f64::NAN)),
                "Infinity" => Some(Bson::Double(f64::INFINITY)),
                "-Infinity" => Some(Bson::Double(f64::NEG_INFINITY)),
                other => other.trim().parse().ok().map(Bson::Double),
            },
            ("$numberDecimal", Bson::String(text)) => parse_decimal128(text).map(Bson::Decimal128),
            ("$regularExpression", Bson::Document(inner)) => Some(Bson::Regex(
                inner.get_str("pattern").unwrap_or("").to_owned(),
                inner.get_str("options").unwrap_or("").to_owned(),
            )),
            ("$minKey", _) => Some(Bson::MinKey),
            ("$maxKey", _) => Some(Bson::MaxKey),
            ("$undefined", _) => Some(Bson::Undefined),
            ("$symbol", Bson::String(text)) => Some(Bson::Symbol(text.clone())),
            ("$code", Bson::String(text)) => Some(Bson::JavaScript(text.clone())),
            ("$timestamp", Bson::Document(inner)) => match (
                inner.get("t").and_then(Bson::as_i64),
                inner.get("i").and_then(Bson::as_i64),
            ) {
                (Some(t), Some(i)) => Some(Bson::Timestamp(t as u32, i as u32)),
                _ => None,
            },
            ("$binary", Bson::Document(inner)) => {
                let data = inner.get_str("base64").and_then(unbase64);
                let subtype = inner
                    .get_str("subType")
                    .and_then(|s| u8::from_str_radix(s, 16).ok());
                data.zip(subtype)
                    .map(|(data, subtype)| Bson::Binary(subtype, data))
            }
            _ => None,
        };
        if let Some(value) = converted {
            return value;
        }
    }
    Bson::Document(doc)
}

pub fn object_id(text: &str) -> Option<[u8; 12]> {
    from_hex(text.trim())?.try_into().ok()
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// ObjectId baru: 4 byte detik + 5 byte acak + 3 byte penghitung.
fn new_object_id() -> [u8; 12] {
    use std::sync::atomic::{AtomicU32, Ordering};
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let mut id = [0u8; 12];
    id[..4].copy_from_slice(&((now_millis() / 1000) as u32).to_be_bytes());
    let mut random = [0u8; 5];
    let _ = getrandom::fill(&mut random);
    id[4..9].copy_from_slice(&random);
    let count = COUNTER
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(u32::from_le_bytes([random[0], random[1], random[2], 0]));
    id[9..].copy_from_slice(&count.to_be_bytes()[1..]);
    id
}

/// Decimal128 dari teks desimal biasa (`12.34`, `-5`, `1E+3`); koefisien hingga 34 digit.
fn parse_decimal128(text: &str) -> Option<[u8; 16]> {
    let text = text.trim();
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let sign = u128::from(negative) << 127;
    match body.to_ascii_lowercase().as_str() {
        "nan" => return Some((sign | (0b11111_u128 << 122)).to_le_bytes()),
        "infinity" | "inf" => return Some((sign | (0b11110_u128 << 122)).to_le_bytes()),
        _ => {}
    }
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().ok()?),
        None => (body, 0),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = format!("{whole}{fraction}");
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let trimmed = digits.trim_start_matches('0');
    if trimmed.len() > 34 {
        return None;
    }
    let coefficient: u128 = if trimmed.is_empty() {
        0
    } else {
        trimmed.parse().ok()?
    };
    let exponent = exponent - fraction.len() as i32;
    if !(-6176..=6111).contains(&exponent) {
        return None;
    }
    let biased = (exponent + 6176) as u128;
    Some((sign | (biased << 113) | coefficient).to_le_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Doc {
        Doc::new()
            .with("name", "Ana")
            .with("age", 30)
            .with("big", 5_000_000_000_i64)
            .with("score", Bson::Double(1.5))
            .with("ok", true)
            .with("none", Bson::Null)
            .with(
                "id",
                Bson::ObjectId([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
            )
            .with("at", Bson::DateTime(1_714_566_600_123))
            .with("tags", Bson::Array(vec!["a".into(), 2.into()]))
            .with("nested", Doc::new().with("k", "v"))
            .with("bin", Bson::Binary(0, vec![1, 2, 3, 4]))
            .with("re", Bson::Regex("^a".into(), "i".into()))
            .with("ts", Bson::Timestamp(7, 9))
    }

    #[test]
    fn encode_then_decode_round_trips() {
        let doc = sample();
        let bytes = encode(&doc).unwrap();
        assert_eq!(decode(&bytes).unwrap(), doc);
    }

    #[test]
    fn encodes_the_reference_hello_world_document() {
        // {"hello": "world"} dari spesifikasi BSON.
        let bytes = encode(&Doc::new().with("hello", "world")).unwrap();
        assert_eq!(
            bytes,
            [
                0x16, 0, 0, 0, 0x02, b'h', b'e', b'l', b'l', b'o', 0, 6, 0, 0, 0, b'w', b'o', b'r',
                b'l', b'd', 0, 0
            ]
        );
    }

    #[test]
    fn decode_rejects_malformed_input() {
        assert!(decode(&[]).is_err());
        assert!(decode(&[5, 0, 0, 0]).is_err());
        assert!(decode(&[100, 0, 0, 0, 0]).is_err());
        // Panjang string melebihi sisa data.
        assert!(decode(&[0x10, 0, 0, 0, 0x02, b'a', 0, 99, 0, 0, 0, b'x', 0, 0, 0, 0]).is_err());
        // Tag tidak dikenal.
        assert!(decode(&[0x08, 0, 0, 0, 0x55, b'a', 0, 0]).is_err());
        // Terpotong di tengah ObjectId.
        assert!(decode(&[0x0e, 0, 0, 0, 0x07, b'a', 0, 1, 2, 3, 4, 5, 6, 0]).is_err());
    }

    #[test]
    fn deep_nesting_is_rejected_not_overflowed() {
        let mut value = Bson::Int32(1);
        for _ in 0..(MAX_DEPTH + 10) {
            value = Bson::Document(Doc::new().with("a", value));
        }
        assert!(encode(&Doc::new().with("a", value)).is_err());
        let text = format!("{}1{}", "[".repeat(500), "]".repeat(500));
        assert!(parse(&text).is_err());
    }

    #[test]
    fn json_rendering_is_extended_json_relaxed() {
        let json = sample().to_json();
        assert!(json.starts_with(
            r#"{"name":"Ana","age":30,"big":5000000000,"score":1.5,"ok":true,"none":null,"#
        ));
        assert!(json.contains(r#""id":{"$oid":"0102030405060708090a0b0c"}"#));
        assert!(json.contains(r#""at":{"$date":"2024-05-01T12:30:00.123Z"}"#));
        assert!(json.contains(r#""tags":["a",2]"#));
        assert!(json.contains(r#""bin":{"$binary":{"base64":"AQIDBA==","subType":"00"}}"#));
        assert!(json.contains(r#""re":{"$regularExpression":{"pattern":"^a","options":"i"}}"#));
        assert!(json.contains(r#""ts":{"$timestamp":{"t":7,"i":9}}"#));
        assert_eq!(Bson::from("a\"b\n").to_json(), r#""a\"b\n""#);
        assert_eq!(Bson::Double(2.0).to_json(), "2.0");
        assert_eq!(
            Bson::Double(f64::NAN).to_json(),
            r#"{"$numberDouble":"NaN"}"#
        );
    }

    #[test]
    fn cell_text_is_plain_for_scalars() {
        assert_eq!(Bson::from("text").cell_text(), "text");
        assert_eq!(Bson::Int32(5).cell_text(), "5");
        assert_eq!(
            Bson::ObjectId([0xab; 12]).cell_text(),
            "abababababababababababab"
        );
        assert_eq!(Bson::DateTime(0).cell_text(), "1970-01-01T00:00:00.000Z");
        assert_eq!(Bson::Array(vec![1.into()]).cell_text(), "[1]");
    }

    #[test]
    fn iso_dates_round_trip() {
        for millis in [
            0,
            1_714_566_600_123,
            -1,
            951_782_400_000,
            4_102_444_799_999,
            -62_135_596_800_000,
        ] {
            assert_eq!(parse_iso_date(&iso_date(millis)), Some(millis), "{millis}");
        }
        assert_eq!(parse_iso_date("2024-02-29"), Some(1_709_164_800_000));
        assert_eq!(
            parse_iso_date("2024-05-01T14:30:00+02:00"),
            parse_iso_date("2024-05-01T12:30:00Z")
        );
        assert_eq!(parse_iso_date("2024-13-01"), None);
        assert_eq!(parse_iso_date("nope"), None);
    }

    #[test]
    fn decimal128_text_and_parse() {
        for text in ["0", "1", "-5", "123.45", "0.001", "-0.5", "1E+3"] {
            let bytes = parse_decimal128(text).unwrap();
            assert_eq!(decimal128_text(&bytes), text, "{text}");
        }
        assert_eq!(decimal128_text(&parse_decimal128("NaN").unwrap()), "NaN");
        assert_eq!(
            decimal128_text(&parse_decimal128("-Infinity").unwrap()),
            "-Infinity"
        );
        assert!(parse_decimal128("abc").is_none());
    }

    #[test]
    fn parser_accepts_shell_style_input() {
        let doc =
            parse_document(r#"{name: 'Ana', "age": {$gt: 18,}, tags: ["a", 'b'], n: null} // ok"#)
                .unwrap();
        assert_eq!(doc.get_str("name"), Some("Ana"));
        assert_eq!(
            doc.get_doc("age").unwrap().get("$gt"),
            Some(&Bson::Int32(18))
        );
        assert_eq!(doc.get("n"), Some(&Bson::Null));
        assert_eq!(doc.get_array("tags").unwrap().len(), 2);

        let doc = parse_document(
            r#"{_id: ObjectId("0102030405060708090a0b0c"), at: ISODate("2024-05-01"), n: NumberLong("5"), r: /^a.*/i}"#,
        )
        .unwrap();
        assert_eq!(
            doc.get("_id"),
            Some(&Bson::ObjectId([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]))
        );
        assert_eq!(doc.get("at"), Some(&Bson::DateTime(1_714_521_600_000)));
        assert_eq!(doc.get("n"), Some(&Bson::Int64(5)));
        assert_eq!(doc.get("r"), Some(&Bson::Regex("^a.*".into(), "i".into())));
    }

    #[test]
    fn parser_understands_extended_json() {
        let doc = parse_document(
            r#"{"_id": {"$oid": "0102030405060708090a0b0c"}, "d": {"$date": "1970-01-01T00:00:01Z"}, "l": {"$numberLong": "9007199254740993"}}"#,
        )
        .unwrap();
        assert!(matches!(doc.get("_id"), Some(Bson::ObjectId(_))));
        assert_eq!(doc.get("d"), Some(&Bson::DateTime(1000)));
        assert_eq!(doc.get("l"), Some(&Bson::Int64(9_007_199_254_740_993)));
        // Dokumen berkunci `$` biasa seperti $gt tetap dokumen.
        let doc = parse_document(r#"{"a": {"$gt": 1}}"#).unwrap();
        assert!(doc.get_doc("a").is_some());
    }

    #[test]
    fn parser_numbers_pick_the_smallest_type() {
        assert_eq!(parse("5").unwrap(), Bson::Int32(5));
        assert_eq!(parse("-5").unwrap(), Bson::Int32(-5));
        assert_eq!(parse("3000000000").unwrap(), Bson::Int64(3_000_000_000));
        assert_eq!(parse("1.5").unwrap(), Bson::Double(1.5));
        assert_eq!(parse("1e3").unwrap(), Bson::Double(1000.0));
    }

    #[test]
    fn parser_reports_errors_with_a_position() {
        for bad in [
            "{",
            "{a:}",
            "{\"a\" 1}",
            "[1,",
            "'open",
            "{a: Nope(1)}",
            "{a: ObjectId(\"zz\")}",
            "1 2",
            "",
        ] {
            let error = parse(bad).unwrap_err();
            assert!(!error.is_empty(), "{bad}");
        }
        assert!(parse("{a: 1").unwrap_err().contains("position"));
        assert!(parse_document("[1]").is_err());
    }

    #[test]
    fn parser_handles_unicode_escapes() {
        assert_eq!(parse(r#""é😀""#).unwrap(), Bson::from("é😀"));
        assert_eq!(parse(r#""a\tb""#).unwrap(), Bson::from("a\tb"));
    }

    #[test]
    fn new_object_ids_are_unique() {
        assert_ne!(new_object_id(), new_object_id());
    }
}
