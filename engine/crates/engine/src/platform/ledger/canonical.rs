//! The canonical line of a stored row of the books: the journal of the movements seals it
//! ([`super::journal`]), the digest of a document and the period lock compare it
//! ([`super::digest`], `platform::integrity::period_lock`), a rewrite compares it with the row it
//! would write (`gl.rs`, `registers.rs`) and the fingerprint of the closing hashes it
//! (`platform::queries`). **This is the only definition:** SQL never builds it.
//!
//! ```text
//! line  = tag ‖ for each column with a value, in the byte order of the names:
//!               '|' ‖ name ‖ ':' ‖ value
//! NULL  — not written at all (neither the name nor a value)
//! ```
//!
//! | logical type of the column | value |
//! |---|---|
//! | `int`, `money`, `quantity`, `resource` | decimal text, no `+`, no leading zeros |
//! | `text`, `code`, `uuid` (canonical lowercase), `hash` | a JSON string in quotes; only `"` → `\"`, `\` → `\\` and U+0000…U+001F → `\u00XX` (lowercase hex) are escaped; the rest of UTF-8 is written as its bytes |
//! | `date` | `YYYY-MM-DD` (no quotes) |
//! | `json` | canonical JSON: the keys of the objects in byte order, no spaces, strings as `text`, `true` / `false` / `null` as they are, arrays in their order; **a member of an object whose value is `null` is not written** (the same sparseness as for the columns, inside JSON: an optional field added later and serialized as `null` changes no line; the code of the core reads `null` and a missing key alike); `null` in an array stays; **numbers — integers only** within `i64`, decimal text; a fraction or an exponent (`1.0`, `1E2`, `-0`) is refused |
//!
//! A value is encoded by the **logical type of its column** from the declaration
//! ([`super::columns::BookColumn::logical`]), not by the storage class a driver returned. So the
//! line of the values about to be written and the line of the row read back are the same bytes
//! whatever SQLite's affinity did, and a reader of PostgreSQL with its own `uuid`, `date`, `jsonb`
//! builds the same [`CanonValue`]s. A storage class that does not fit the type (a text in a `money`
//! column, an integer in a `uuid` one) is an error, not a guess.
//!
//! Why: a column added later with `NULL` in every row (a new column of the books after epoch 9)
//! writes no byte — the line, the journal, the digests and the fingerprints of the closed months
//! stay; and the line depends neither on a library's escaping (the seal is recomputed years later,
//! Положення № 88 п. 6.4) nor on the database. The name of a column is part of its pair, so a
//! column of the books is never renamed after epoch 9 (`book_columns_e9.txt`).
//!
//! Why «integers only» and not RFC 8785 (JCS): JCS normalizes numbers through an IEEE double, so
//! integers above 2⁵³ lose digits and `1.0` merges with `1`. The decimals of the core are already
//! strings (`kernel::number`, the sums, the rates), so the rule only makes that form checkable (the
//! write-time rule `engine.ledger_json_integers`).

use chrono::NaiveDate;
use rusqlite::types::{ToSqlOutput, ValueRef};

use super::columns::{BookColumn, BookColumns, Logical};
use crate::error::{Error, Result};

/// A value of the canonical line, typed by the logical type of its column, not by the storage class
/// a driver returned: the SQLite reader builds it today, and a PostgreSQL reader would build the
/// same. The definition of the seal has no `rusqlite` type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonValue<'a> {
    /// `int`, `money`, `quantity`, `resource`.
    Int(i64),
    /// `text`, `code`, `uuid` (canonical lowercase), `hash`.
    Text(&'a str),
    /// `date` → `YYYY-MM-DD`.
    Date(NaiveDate),
    /// `json` → canonical JSON (the module doc).
    Json(&'a str),
}

/// The canonical line of a row of the books: `tag`, then the pair of every column that has a value,
/// in the byte order of the names (`None` is `NULL` and is not written). The only definition (see
/// the module doc). An error means a JSON value that cannot be made canonical (a fraction, an
/// exponent, an integer past `i64`, not JSON at all).
pub fn canonical_line(tag: &str, columns: &[(&str, Option<CanonValue<'_>>)]) -> Result<Vec<u8>> {
    let mut present: Vec<(&str, CanonValue<'_>)> = columns
        .iter()
        .filter_map(|(name, value)| value.map(|v| (*name, v)))
        .collect();
    if !present.is_sorted_by(|a, b| a.0.as_bytes() <= b.0.as_bytes()) {
        present.sort_unstable_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    }
    let mut out = Vec::with_capacity(16 + present.len() * 24);
    out.extend_from_slice(tag.as_bytes());
    for (name, value) in present {
        out.push(b'|');
        out.extend_from_slice(name.as_bytes());
        out.push(b':');
        write_value(&value, &mut out).map_err(|e| {
            Error::internal(format!("канонічний рядок «{tag}», стовпець «{name}»: {e}"))
        })?;
    }
    Ok(out)
}

/// One value of a pair (the table of the module doc).
fn write_value(value: &CanonValue<'_>, out: &mut Vec<u8>) -> std::result::Result<(), String> {
    use chrono::Datelike as _;
    use std::io::Write as _;
    match value {
        CanonValue::Int(v) => write!(out, "{v}").map_err(|e| e.to_string())?,
        CanonValue::Text(t) => write_text(t, out),
        CanonValue::Date(d) => write!(out, "{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
            .map_err(|e| e.to_string())?,
        CanonValue::Json(j) => write_json(j, out)?,
    }
    Ok(())
}

/// A JSON string: quotes; only `"`, `\` and the controls U+0000…U+001F are escaped (the controls
/// as `\u00XX`, lowercase hex).
fn write_text(text: &str, out: &mut Vec<u8>) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let bytes = text.as_bytes();
    out.reserve(bytes.len() + 2);
    out.push(b'"');
    // The runs without a byte to escape are copied whole.
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        let escaped: Option<&[u8]> = match b {
            b'"' => Some(b"\\\""),
            b'\\' => Some(b"\\\\"),
            0x00..=0x1f => None,
            _ => continue,
        };
        // saturate: start ≤ i < len — the range is always within the bytes
        out.extend_from_slice(bytes.get(start..i).unwrap_or_default());
        match escaped {
            Some(e) => out.extend_from_slice(e),
            None => {
                out.extend_from_slice(b"\\u00");
                out.push(HEX[usize::from(b >> 4)]);
                out.push(HEX[usize::from(b & 0x0f)]);
            }
        }
        start = i + 1;
    }
    // saturate: start ≤ len — the range is always within the bytes
    out.extend_from_slice(bytes.get(start..).unwrap_or_default());
    out.push(b'"');
}

/// Whether every number in the JSON text `json` is an integer within `i64` written plainly: no
/// fraction, no exponent, no `-0`, no leading zero (the write-time rule
/// `engine.ledger_json_integers`). `Err` holds the first number that is not, or why the text is not
/// JSON.
pub fn json_integers_only(json: &str) -> std::result::Result<(), String> {
    plain_numbers(json)?;
    serde_json::from_str::<serde::de::IgnoredAny>(json)
        .map(|_| ())
        .map_err(|e| format!("не JSON: {e}"))
}

/// The numbers of the JSON text are plain integers (the scan of [`json_integers_only`] without
/// parsing the text: the canonical JSON parses it once itself).
fn plain_numbers(json: &str) -> std::result::Result<(), String> {
    let bytes = json.as_bytes();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            match b {
                b'\\' => i += 1,
                b'"' => in_string = false,
                _ => {}
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if b == b'-' || b.is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && matches!(bytes[i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
            {
                i += 1;
            }
            // saturate: the token is ASCII (the bytes matched above), so the range is on chars
            let token = json.get(start..i).unwrap_or_default();
            let digits = match token.strip_prefix('-') {
                Some(d) => d,
                None => token,
            };
            let plain = !digits.is_empty()
                && digits.bytes().all(|d| d.is_ascii_digit())
                && (digits == "0" || !digits.starts_with('0'))
                && token != "-0";
            if !plain || token.parse::<i64>().is_err() {
                return Err(format!(
                    "число «{token}» у JSON книги: лише цілі в межах i64 без дробу й експоненти (суми й ставки — рядками)"
                ));
            }
            continue;
        }
        i += 1;
    }
    Ok(())
}

/// Canonical JSON of `json` (the module doc).
fn write_json(json: &str, out: &mut Vec<u8>) -> std::result::Result<(), String> {
    plain_numbers(json)?;
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("не JSON: {e}"))?;
    write_json_value(&value, out)
}

fn write_json_value(
    value: &serde_json::Value,
    out: &mut Vec<u8>,
) -> std::result::Result<(), String> {
    use serde_json::Value;
    match value {
        Value::Null => out.extend_from_slice(b"null"),
        Value::Bool(true) => out.extend_from_slice(b"true"),
        Value::Bool(false) => out.extend_from_slice(b"false"),
        Value::Number(n) => {
            let v = n
                .as_i64()
                .ok_or_else(|| format!("число {n} у JSON книги не ціле в межах i64"))?;
            out.extend_from_slice(v.to_string().as_bytes());
        }
        Value::String(s) => write_text(s, out),
        Value::Array(items) => {
            out.push(b'[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_json_value(item, out)?;
            }
            out.push(b']');
        }
        Value::Object(map) => {
            // A member whose value is `null` is not written: `{"a":null}` is `{}`.
            let mut keys: Vec<&String> = map
                .iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, _)| k)
                .collect();
            keys.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            out.push(b'{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(b',');
                }
                write_text(key, out);
                out.push(b':');
                if let Some(v) = map.get(key) {
                    write_json_value(v, out)?;
                }
            }
            out.push(b'}');
        }
    }
    Ok(())
}

/// A JSON string of `text` (the rules of `text`; the fingerprint of the closing names its parts so).
pub(crate) fn canonical_text(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 2);
    write_text(text, &mut out);
    out
}

/// Whether `text` is an id in its canonical form: 36 characters, lowercase hex and hyphens at
/// 8, 13, 18, 23.
fn canonical_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

/// The value of a column read from SQLite, typed by the logical type of its declaration. A storage
/// class that does not fit the type (a text in a `money` column, an integer in a `uuid` one), an id
/// or a key not in its canonical text, or a date that is not `YYYY-MM-DD` is an error, not a guess.
pub(crate) fn canon_of<'v>(col: &BookColumn, v: ValueRef<'v>) -> Result<Option<CanonValue<'v>>> {
    let wrong = |what: &str| {
        Error::internal(format!(
            "стовпець книги «{}» ({}): {what}",
            col.name,
            col.logical.code()
        ))
    };
    let text = |v: ValueRef<'v>| -> Result<&'v str> {
        match v {
            ValueRef::Text(t) => std::str::from_utf8(t).map_err(|_| wrong("текст не UTF-8")),
            ValueRef::Integer(_) => Err(wrong("ціле там, де очікується текст")),
            ValueRef::Real(_) => Err(wrong("REAL у книзі")),
            ValueRef::Blob(_) => Err(wrong("BLOB у книзі")),
            ValueRef::Null => Err(wrong("NULL")),
        }
    };
    if matches!(v, ValueRef::Null) {
        return Ok(None);
    }
    Ok(Some(match col.logical {
        Logical::RowId => return Err(wrong("ключ рядка не входить у канонічний рядок")),
        Logical::Int | Logical::Money | Logical::Quantity | Logical::Resource => match v {
            ValueRef::Integer(i) => CanonValue::Int(i),
            ValueRef::Text(_) => return Err(wrong("текст там, де очікується ціле")),
            ValueRef::Real(_) => return Err(wrong("REAL у книзі")),
            ValueRef::Blob(_) | ValueRef::Null => return Err(wrong("BLOB у книзі")),
        },
        Logical::Text | Logical::Code => CanonValue::Text(text(v)?),
        Logical::Uuid => {
            let t = text(v)?;
            if !canonical_uuid(t) {
                return Err(wrong(&format!(
                    "ідентифікатор «{t}» не в канонічному записі"
                )));
            }
            CanonValue::Text(t)
        }
        Logical::Hash => {
            let t = text(v)?;
            if crate::platform::analytics::DimSetKey::parse(t).is_none() {
                return Err(wrong(&format!("ключ «{t}» — не 32 шістнадцяткові цифри")));
            }
            CanonValue::Text(t)
        }
        Logical::Date => {
            let t = text(v)?;
            let d = match NaiveDate::parse_from_str(t, "%Y-%m-%d") {
                Ok(d) if d.format("%Y-%m-%d").to_string() == t => d,
                _ => return Err(wrong(&format!("дата «{t}» не YYYY-MM-DD"))),
            };
            CanonValue::Date(d)
        }
        Logical::Json => CanonValue::Json(text(v)?),
    }))
}

/// The value of a bound parameter as SQLite receives it. It must be a plain value: a zero blob or
/// an array is not a value of a column of the books.
fn value_of<'p>(out: &'p ToSqlOutput<'p>) -> Result<ValueRef<'p>> {
    if let ToSqlOutput::Borrowed(v) = out {
        return Ok(*v);
    }
    if let ToSqlOutput::Owned(v) = out {
        return Ok(ValueRef::from(v));
    }
    Err(Error::internal(
        "значення стовпця книги — не просте значення SQLite",
    ))
}

/// The canonical line of the guarded columns of `C` built from the values about to be bound, in the
/// order of [`BookColumns::GUARDED_COLUMNS`] (`guarded_params` of the derive): the same bytes that
/// [`stored_line`] gives for the row once it is written.
pub fn line_of_params<C: BookColumns>(params: &[&dyn rusqlite::ToSql]) -> Result<Vec<u8>> {
    let outs: Vec<ToSqlOutput<'_>> = params
        .iter()
        .map(|p| p.to_sql())
        .collect::<rusqlite::Result<_>>()?;
    let mut columns = Vec::with_capacity(outs.len());
    for (col, out) in C::guarded().zip(&outs) {
        columns.push((col.name, canon_of(col, value_of(out)?)?));
    }
    canonical_line(C::TAG, &columns)
}

/// The canonical line of a stored row of `C` read with [`BookColumns::GUARDED_COLUMNS`] starting at
/// the place `at` of `row`.
pub fn stored_line<C: BookColumns>(row: &rusqlite::Row<'_>, at: usize) -> Result<Vec<u8>> {
    let mut columns = Vec::with_capacity(32);
    for (i, col) in C::guarded().enumerate() {
        columns.push((col.name, canon_of(col, row.get_ref(at + i)?)?));
    }
    canonical_line(C::TAG, &columns)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::typed::DataClass;

    fn line(columns: &[(&'static str, Option<CanonValue<'_>>)]) -> String {
        String::from_utf8(canonical_line("gl", columns).unwrap()).unwrap()
    }

    fn col(name: &'static str, logical: Logical) -> BookColumn {
        BookColumn {
            name,
            class: DataClass::ClosingInput,
            logical,
            nullable: true,
            rowid: false,
        }
    }

    /// The committed test vectors of the definition: escaping, control characters, U+2028,
    /// Cyrillic, emoji, `NULL` left out, the byte order of the pairs, canonical JSON whatever the
    /// order of the keys, the refusals.
    #[test]
    fn canonical_line_vectors() {
        let d = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        assert_eq!(
            line(&[
                ("content", Some(CanonValue::Text("Оплата \"№ 5\" \\ ok"))),
                ("amount", Some(CanonValue::Int(-120050))),
                ("dr_qty", None),
                ("date", Some(CanonValue::Date(d))),
            ]),
            r#"gl|amount:-120050|content:"Оплата \"№ 5\" \\ ok"|date:2026-01-15"#
        );
        // The controls as \u00XX (lowercase), U+2028 and emoji as their bytes.
        assert_eq!(
            line(&[("content", Some(CanonValue::Text("a\nb\t\u{1f}\u{2028}😀")))]),
            "gl|content:\"a\\u000ab\\u0009\\u001f\u{2028}😀\""
        );
        // `NULL` is not written: a line with no values is just the tag
        assert_eq!(line(&[("dr_dims", None), ("probe", None)]), "gl");
        // The byte order of the names, not the order given (`_` 0x5F < `a` 0x61).
        assert_eq!(
            line(&[
                ("dr_sub1", Some(CanonValue::Text("x"))),
                ("dr_account", Some(CanonValue::Text("23"))),
                ("dr_", Some(CanonValue::Int(0))),
            ]),
            r#"gl|dr_:0|dr_account:"23"|dr_sub1:"x""#
        );
        // Canonical JSON: the keys in byte order, no spaces, strings as text; the line is the same
        // whatever the order of the keys and the escapes in the source.
        let a = line(&[(
            "attrs",
            Some(CanonValue::Json(
                r#"{ "b": [1, -2, "x"], "a": {"z": null, "y": true}, "c": "А\n" }"#,
            )),
        )]);
        let b = line(&[(
            "attrs",
            Some(CanonValue::Json(
                r#"{"c":"А\u000a","a":{"y":true,"z":null},"b":[1,-2,"x"]}"#,
            )),
        )]);
        assert_eq!(a, b);
        assert_eq!(
            a,
            r#"gl|attrs:{"a":{"y":true},"b":[1,-2,"x"],"c":"А\u000a"}"#
        );
        // A member whose value is null is not written; null in an array stays.
        assert_eq!(
            line(&[(
                "attrs",
                Some(CanonValue::Json(r#"{"a":null,"b":{"c":null}}"#))
            )]),
            r#"gl|attrs:{"b":{}}"#
        );
        assert_eq!(
            line(&[("attrs", Some(CanonValue::Json(r#"{"a":null}"#)))]),
            line(&[("attrs", Some(CanonValue::Json("{}")))])
        );
        assert_ne!(
            line(&[("attrs", Some(CanonValue::Json("[null]")))]),
            line(&[("attrs", Some(CanonValue::Json("[]")))])
        );
        assert_eq!(
            line(&[("value", Some(CanonValue::Json("null")))]),
            "gl|value:null"
        );
        assert_eq!(
            line(&[("value", Some(CanonValue::Json("9223372036854775807")))]),
            "gl|value:9223372036854775807"
        );
        // Numbers of JSON: integers only.
        for bad in [
            "1E2",
            "1.0",
            "-0",
            "1e5",
            "01",
            "9223372036854775808",
            "[1.5]",
            "{\"a\":2E0}",
            "not json",
        ] {
            assert!(
                canonical_line("gl", &[("value", Some(CanonValue::Json(bad)))]).is_err(),
                "{bad}"
            );
        }
        // A number inside a string is text.
        assert_eq!(
            line(&[("value", Some(CanonValue::Json(r#"{"rate":"1.0E2"}"#)))]),
            r#"gl|value:{"rate":"1.0E2"}"#
        );
    }

    /// `canon_of` encodes by the logical type: a storage class that does not fit is an error.
    #[test]
    fn canon_of_refuses_a_storage_class_that_does_not_fit() {
        let money = col("amount", Logical::Money);
        let uuid = col("recorder_id", Logical::Uuid);
        let date = col("date", Logical::Date);
        let hash = col("dr_dims", Logical::Hash);
        assert!(canon_of(&money, ValueRef::Text(b"100")).is_err());
        assert!(canon_of(&money, ValueRef::Real(1.0)).is_err());
        assert!(canon_of(&uuid, ValueRef::Integer(7)).is_err());
        assert!(
            canon_of(
                &uuid,
                ValueRef::Text(b"0A1B2C3D-0000-4000-8000-000000000001")
            )
            .is_err()
        );
        assert!(canon_of(&date, ValueRef::Text(b"2026-1-5")).is_err());
        assert!(canon_of(&hash, ValueRef::Text(b"abc")).is_err());
        assert_eq!(
            canon_of(&money, ValueRef::Integer(5)).unwrap(),
            Some(CanonValue::Int(5))
        );
        assert_eq!(canon_of(&money, ValueRef::Null).unwrap(), None);
        assert_eq!(
            canon_of(
                &uuid,
                ValueRef::Text(b"0a1b2c3d-0000-4000-8000-000000000001")
            )
            .unwrap(),
            Some(CanonValue::Text("0a1b2c3d-0000-4000-8000-000000000001"))
        );
        assert_eq!(
            canon_of(&date, ValueRef::Text(b"2026-01-05")).unwrap(),
            Some(CanonValue::Date(
                NaiveDate::from_ymd_opt(2026, 1, 5).unwrap()
            ))
        );
    }
}
