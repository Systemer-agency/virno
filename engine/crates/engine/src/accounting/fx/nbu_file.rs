//! The official exchange rates of the НБУ from a file that the accountant downloaded from
//! bank.gov.ua, without the network. The program has no access to the internet: the accountant
//! saves the file of the НБУ service and gives it to `rates.import`
//! ([`crate::accounting::usecases::rates`]).
//!
//! The formats of the service «Офіційний курс гривні щодо іноземних валют» (all of them use the
//! same field names):
//!
//! * JSON: `NBUStatService/v1/statdirectory/exchange?json[&date=…]` (all the currencies of a day,
//!   `rate` per one unit) and `NBU_Exchange/exchange_site?…&json` (a period of one currency, with
//!   `units` and `rate_per_unit`): an array of objects
//!   `{exchangedate, cc, rate[, units, rate_per_unit]}`;
//! * XML: the same services without `json` (`<exchange><currency>…</currency></exchange>`) and
//!   `NBU_Exchange/exchange?date=…`
//!   (`<CURRENCYCOURSE><ROW><StartDate>, <CurrencyCodeL>, <Units>, <Amount>`);
//! * CSV: a table with a header row naming the same fields (`exchangedate`, `cc`, `rate`, `units`,
//!   `rate_per_unit`; or «Дата», «Код», «Курс», «Кількість»), separated by `,` or `;` (with `;`, a
//!   decimal comma).
//!
//! The rate of a row is per one unit of the currency: `rate_per_unit`, otherwise `rate` / `units`
//! (the official rate of some currencies is set per 10 or 100 units). Law: operations in a foreign
//! currency are recorded at the official rate of the НБУ (П(С)БО 21 п. 5; ПКУ п. 14.1.209
//! (unverified): the official rate is the one the НБУ sets).

use std::collections::BTreeMap;
use std::fmt;

use chrono::NaiveDate;
use kernel::Rate;
use serde::Deserialize;
use serde::de::{
    DeserializeSeed, Deserializer, Error as _, IgnoredAny, MapAccess, SeqAccess, Visitor,
};

/// One official rate of the file: UAH per one unit of `currency` from `date`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NbuRate {
    /// The letter code of the currency (`USD`), upper-case.
    pub currency: String,
    pub date: NaiveDate,
    pub rate: Rate,
}

/// The rates of an НБУ file in the order of the file, or the reason it is not one: an unknown
/// format, or a row without the date, the code or the rate («рядок 3: …»).
///
/// A record is read, checked and dropped before the next one: a file of 16 MiB keeps no more than
/// the [`MAX_RECORDS`] rates it may hold, whatever else is written in it.
pub fn parse(bytes: &[u8]) -> Result<Vec<NbuRate>, String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}').trim();
    let mut read = Reading::default();
    match text.chars().next() {
        None => return Err("Файл порожній".into()),
        Some('[' | '{') => json_records(text, &mut read)?,
        Some('<') => xml_records(text, &mut read)?,
        // The services of bank.gov.ua give the rate per one unit (`statdirectory/exchange`) or name
        // the units (`exchange_site`). CSV is not a format of the service, so it has to name them,
        // or a rate per 100 units would be taken for the rate of one.
        Some(_) => {
            read.units_required = true;
            csv_records(text, &mut read)?;
        }
    }
    read.finish()
}

/// The most records of a file: thirty years of one currency are 11 thousand records, five years of
/// every currency of the НБУ — 80 thousand.
const MAX_RECORDS: usize = 200_000;

/// The errors of records an answer names; the rest are counted.
const SHOWN_PROBLEMS: usize = 5;

/// The characters of a cell an error quotes: a rate, a date and a code are shorter.
const QUOTED_CHARS: usize = 40;

/// The message for a file that is not an НБУ rates file.
const NOT_NBU: &str = "Файл не схожий на курси НБУ: потрібен JSON, XML або CSV сервісу «Офіційний курс гривні щодо іноземних валют» bank.gov.ua (поля exchangedate, cc, rate)";

/// The message for a file over [`MAX_RECORDS`].
const TOO_MANY: &str =
    "У файлі понад 200 000 записів — розділіть його на кілька файлів, наприклад за роками";

/// What the records read so far gave.
#[derive(Default)]
struct Reading {
    units_required: bool,
    records: usize,
    rates: Vec<NbuRate>,
    /// The first [`SHOWN_PROBLEMS`] errors.
    problems: Vec<String>,
    /// The number of all the errors.
    failed: usize,
    /// The record of each currency and date: the same rate twice counts once; two different rates
    /// are an error.
    seen: BTreeMap<(String, NaiveDate), (usize, Rate)>,
}

impl Reading {
    /// Takes the next record of the file; an error when there are too many.
    fn take(&mut self, record: &Record) -> Result<(), String> {
        if self.records >= MAX_RECORDS {
            return Err(TOO_MANY.into());
        }
        self.records += 1;
        if let Err(e) = rate_of(record, self.units_required).and_then(|r| self.keep(r)) {
            self.failed += 1;
            if self.problems.len() < SHOWN_PROBLEMS {
                self.problems.push(format!("запис {}: {e}", self.records));
            }
        }
        Ok(())
    }

    /// Keeps a rate unless the file has given it; another rate of the same day is an error.
    fn keep(&mut self, r: NbuRate) -> Result<(), String> {
        let n = self.records;
        match self.seen.get(&(r.currency.clone(), r.date)) {
            Some((_, rate)) if *rate == r.rate => Ok(()),
            Some((first, rate)) => Err(format!(
                "другий курс {} на {} — {}, у записі {first} — {}",
                r.currency,
                r.date.format("%d.%m.%Y"),
                r.rate,
                rate
            )),
            None => {
                self.seen.insert((r.currency.clone(), r.date), (n, r.rate));
                self.rates.push(r);
                Ok(())
            }
        }
    }

    /// The rates, or the errors of the records.
    fn finish(self) -> Result<Vec<NbuRate>, String> {
        if self.records == 0 {
            return Err(NOT_NBU.into());
        }
        if self.failed == 0 {
            return Ok(self.rates);
        }
        let more = match self.failed.saturating_sub(self.problems.len()) {
            0 => String::new(),
            n => format!(" і ще {n}"),
        };
        Err(format!(
            "Файл не прочитано: {}{more}",
            self.problems.join("; ")
        ))
    }
}

/// A field of a rate; the names it has in the НБУ formats ([`Field::names`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Date,
    Code,
    PerUnit,
    Rate,
    Units,
}

impl Field {
    /// The names of the field (lower-case), the first one a record has wins.
    const fn names(self) -> &'static [&'static str] {
        match self {
            Field::Date => &["exchangedate", "startdate", "date", "дата"],
            Field::Code => &[
                "cc",
                "currencycodel",
                "currency",
                "код",
                "код валюти",
                "валюта",
            ],
            Field::PerUnit => &["rate_per_unit"],
            Field::Rate => &["rate", "amount", "курс", "офіційний курс"],
            Field::Units => &["units", "кількість", "кількість одиниць"],
        }
    }
}

/// The name of a column, a key or an element as the reader knows it; `None` for one it does not
/// need.
fn known(name: &str) -> Option<&'static str> {
    let name = name.trim().to_lowercase();
    [
        Field::Date,
        Field::Code,
        Field::PerUnit,
        Field::Rate,
        Field::Units,
    ]
    .into_iter()
    .flat_map(Field::names)
    .copied()
    .find(|n| *n == name)
}

/// One record of the file: the text of the fields the reader needs, by their [`known`] names.
#[derive(Debug, Default)]
struct Record(Vec<(&'static str, String)>);

impl Record {
    /// Puts the value of a [`known`] name; a name given twice keeps the last value.
    fn put(&mut self, name: &'static str, value: String) {
        match self.0.iter_mut().find(|(n, _)| *n == name) {
            Some((_, held)) => *held = value,
            None => self.0.push((name, value)),
        }
    }

    /// The text of a field, `None` when it is blank or absent.
    fn text(&self, field: Field) -> Option<&str> {
        field
            .names()
            .iter()
            .find_map(|n| self.0.iter().find(|(name, _)| name == n))
            .map(|(_, v)| v.trim())
            .filter(|v| !v.is_empty())
    }
}

/// The text of a cell as an error quotes it: its beginning when it is long.
fn quoted(text: &str) -> String {
    let mut chars = text.chars();
    let start: String = chars.by_ref().take(QUOTED_CHARS).collect();
    match chars.next() {
        Some(_) => format!("«{start}…»"),
        None => format!("«{start}»"),
    }
}

fn rate_of(row: &Record, units_required: bool) -> Result<NbuRate, String> {
    let date_text = row
        .text(Field::Date)
        .ok_or("немає дати курсу (exchangedate)")?;
    let date = parse_date(date_text)?;
    let code = row.text(Field::Code).ok_or("немає коду валюти (cc)")?;
    let code = code.to_uppercase();
    if code.len() != 3 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(format!("код валюти {} — не трилітерний код", quoted(&code)));
    }
    let rate = match row.text(Field::PerUnit) {
        Some(v) => rate_text(v)?,
        None => {
            let v = row.text(Field::Rate).ok_or("немає курсу (rate)")?;
            let rate = rate_text(v)?;
            let units = match row.text(Field::Units) {
                Some(u) => units_text(u)?,
                None if units_required => {
                    return Err(format!(
                        "немає кількості одиниць валюти {code} (units, «Кількість»): курс НБУ деяких валют встановлено за 10 чи 100 одиниць"
                    ));
                }
                None => 1,
            };
            // The rate per one unit, kept to the 8 digits of `Rate` (27,50 за 100 JPY → 0,275).
            rate.div_dec(units.into())
                .ok_or_else(|| format!("курс {} не читається", quoted(v)))?
        }
    };
    if rate.is_negative() || rate.is_zero() {
        return Err(format!(
            "курс {code} на {} не більший за нуль",
            date.format("%d.%m.%Y")
        ));
    }
    Ok(NbuRate {
        currency: code,
        date,
        rate,
    })
}

/// `04.12.2026`, `2026-12-04` or `20261204`; the error names the text.
fn parse_date(s: &str) -> Result<NaiveDate, String> {
    let t = s.trim();
    NaiveDate::parse_from_str(t, "%d.%m.%Y")
        .or_else(|_| NaiveDate::parse_from_str(t, "%Y-%m-%d"))
        .or_else(|_| NaiveDate::parse_from_str(t, "%Y%m%d"))
        .map_err(|_| format!("дата {} не читається", quoted(s)))
}

/// A rate with a point or a comma (or in the exponent form), up to the bound of [`Rate`]; the
/// error names the text.
fn rate_text(s: &str) -> Result<Rate, String> {
    s.parse::<Rate>()
        .map_err(|_| format!("курс {} не читається або поза межами", quoted(s)))
}

/// The number of units of the currency the rate is set for (1, 10, 100, …): a whole number
/// above zero.
fn units_text(s: &str) -> Result<u32, String> {
    match s.trim().parse::<u32>() {
        Ok(0) => Err(format!("кількість одиниць {} не більша за нуль", quoted(s))),
        Ok(n) => Ok(n),
        Err(_) => Err(format!("кількість одиниць {} не читається", quoted(s))),
    }
}

/// Reads the records of a JSON file: an array of objects, or an object with such an array.
fn json_records(text: &str, read: &mut Reading) -> Result<(), String> {
    let mut list = JsonList {
        read,
        found: false,
        inside: false,
        refused: None,
    };
    let mut file = serde_json::Deserializer::from_str(text);
    let parsed = list.deserialize(&mut file).and_then(|()| file.end());
    match (list.refused, parsed) {
        (Some(e), _) => Err(e),
        (None, Ok(())) if list.found => Ok(()),
        (None, Ok(()) | Err(_)) => Err(NOT_NBU.into()),
    }
}

/// The list of records of a JSON file, read one by one into [`Reading`] without a tree of the file:
/// the file itself, or the first array among the values of its object.
struct JsonList<'r> {
    read: &'r mut Reading,
    /// The array was met: the rest of the file is passed over.
    found: bool,
    /// The parser is inside the object of the file: an object there is no list.
    inside: bool,
    /// The refusal of [`Reading::take`], which stopped the parser.
    refused: Option<String>,
}

impl<'de> DeserializeSeed<'de> for &mut JsonList<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, value: D) -> Result<(), D::Error> {
        value.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for &mut JsonList<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of rates or an object with one")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<(), A::Error> {
        self.found = true;
        while let Some(item) = items.next_element()? {
            if let JsonValue::Record(record) = item
                && let Err(e) = self.read.take(&record)
            {
                self.refused = Some(e);
                return Err(A::Error::custom("the file is refused"));
            }
        }
        Ok(())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<(), A::Error> {
        let ignored = self.inside;
        self.inside = true;
        while fields.next_key::<IgnoredAny>()?.is_some() {
            if ignored || self.found {
                fields.next_value::<IgnoredAny>()?;
            } else {
                fields.next_value_seed(&mut *self)?;
            }
        }
        Ok(())
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }

    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }
}

/// A value of a JSON file as the reader takes it.
enum JsonValue {
    /// A string or a number.
    Text(String),
    /// An object: only its fields of a rate.
    Record(Record),
    /// `null`, a boolean or an array, passed over.
    Other,
}

impl<'de> Deserialize<'de> for JsonValue {
    fn deserialize<D: Deserializer<'de>>(value: D) -> Result<Self, D::Error> {
        value.deserialize_any(JsonValueVisitor)
    }
}

struct JsonValueVisitor;

impl<'de> Visitor<'de> for JsonValueVisitor {
    type Value = JsonValue;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a JSON value")
    }

    fn visit_str<E>(self, v: &str) -> Result<JsonValue, E> {
        Ok(JsonValue::Text(v.to_string()))
    }

    fn visit_u64<E>(self, v: u64) -> Result<JsonValue, E> {
        Ok(JsonValue::Text(v.to_string()))
    }

    fn visit_i64<E>(self, v: i64) -> Result<JsonValue, E> {
        Ok(JsonValue::Text(v.to_string()))
    }

    fn visit_f64<E>(self, v: f64) -> Result<JsonValue, E> {
        Ok(JsonValue::Text(v.to_string()))
    }

    fn visit_unit<E>(self) -> Result<JsonValue, E> {
        Ok(JsonValue::Other)
    }

    fn visit_bool<E>(self, _: bool) -> Result<JsonValue, E> {
        Ok(JsonValue::Other)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<JsonValue, A::Error> {
        while items.next_element::<IgnoredAny>()?.is_some() {}
        Ok(JsonValue::Other)
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<JsonValue, A::Error> {
        let mut record = Record::default();
        while let Some(name) = fields.next_key::<String>()? {
            let Some(name) = known(&name) else {
                fields.next_value::<IgnoredAny>()?;
                continue;
            };
            if let JsonValue::Text(text) = fields.next_value()? {
                record.put(name, text);
            }
        }
        Ok(JsonValue::Record(record))
    }
}

/// Reads the records of an XML file of the НБУ: the elements `<currency>` / `<ROW>`, each a flat
/// list of `<name>value</name>`.
fn xml_records(text: &str, read: &mut Reading) -> Result<(), String> {
    for tag in ["currency", "ROW"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut rest = text;
        while let Some((_, after)) = rest.split_once(open.as_str()) {
            let Some((block, tail)) = after.split_once(close.as_str()) else {
                break;
            };
            read.take(&xml_record(block))?;
            rest = tail;
        }
        if read.records > 0 {
            break;
        }
    }
    Ok(())
}

/// The `<name>value</name>` elements of a record (an empty or a nested element has no value).
fn xml_record(block: &str) -> Record {
    let mut record = Record::default();
    let mut rest = block;
    while let Some((_, tail)) = rest.split_once('<') {
        let Some((name, body)) = tail.split_once('>') else {
            break;
        };
        rest = body;
        if name.starts_with('/') || name.ends_with('/') || name.contains(' ') || name.is_empty() {
            continue;
        }
        // The value ends at the next tag: an element with elements inside has none.
        if let Some((value, after)) = body.split_once('<')
            && let Some(after) = after
                .strip_prefix('/')
                .and_then(|a| a.strip_prefix(name))
                .and_then(|a| a.strip_prefix('>'))
        {
            if let Some(name) = known(name) {
                record.put(name, xml_text(value));
            }
            rest = after;
        }
    }
    record
}

/// The text of an element with the XML entities resolved.
fn xml_text(s: &str) -> String {
    s.trim()
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Reads the records of a CSV file with a header row: `;` when the header has it, else `,`.
fn csv_records(text: &str, read: &mut Reading) -> Result<(), String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().ok_or(NOT_NBU)?;
    let sep = if header.contains(';') { ';' } else { ',' };
    // The columns the reader needs, by their place (the last one of a name given twice): the names
    // of the others are not kept.
    let mut places: BTreeMap<&'static str, usize> = BTreeMap::new();
    for (i, name) in cells(header, sep).enumerate() {
        if let Some(name) = known(&name) {
            places.insert(name, i);
        }
    }
    let mut columns: Vec<(usize, &'static str)> =
        places.into_iter().map(|(name, i)| (i, name)).collect();
    columns.sort_unstable();
    // The header must name the date, the code and the rate.
    let has = |field: Field| columns.iter().any(|(_, n)| field.names().contains(n));
    if !(has(Field::Date) && has(Field::Code) && (has(Field::Rate) || has(Field::PerUnit))) {
        return Err(NOT_NBU.into());
    }
    for line in lines {
        let mut wanted = columns.iter().peekable();
        let mut record = Record::default();
        for (i, cell) in cells(line, sep).enumerate() {
            let Some((at, name)) = wanted.peek() else {
                break;
            };
            if i == *at {
                record.put(name, cell);
                wanted.next();
            }
        }
        read.take(&record)?;
    }
    Ok(())
}

/// The cells of a line of CSV one by one: `sep`-separated, a cell in double quotes may hold `sep`
/// and `""`.
fn cells(line: &str, sep: char) -> impl Iterator<Item = String> {
    let mut chars = line.chars().peekable();
    let mut ended = false;
    std::iter::from_fn(move || {
        if ended {
            return None;
        }
        let mut cell = String::new();
        let mut quoted = false;
        loop {
            match chars.next() {
                Some('"') if quoted && chars.peek() == Some(&'"') => {
                    cell.push('"');
                    chars.next();
                }
                Some('"') => quoted = !quoted,
                Some(c) if c == sep && !quoted => return Some(cell),
                Some(c) => cell.push(c),
                None => {
                    ended = true;
                    return Some(cell);
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().expect("date")
    }

    fn r(s: &str) -> Rate {
        s.parse().expect("rate")
    }

    /// `statdirectory/exchange?json`: every currency of a day, the rate per one unit.
    #[test]
    fn the_json_of_a_day() {
        let file = r#"[
{ "r030":12,"txt":"Алжирський динар","rate":0.32777,"cc":"DZD","exchangedate":"04.12.2026","special":null },
{ "r030":840,"txt":"Долар США","rate":41.4,"cc":"USD","exchangedate":"04.12.2026","special":null }
]"#;
        let rates = parse(file.as_bytes()).unwrap();
        assert_eq!(
            rates,
            vec![
                NbuRate {
                    currency: "DZD".into(),
                    date: d("2026-12-04"),
                    rate: r("0.32777"),
                },
                NbuRate {
                    currency: "USD".into(),
                    date: d("2026-12-04"),
                    rate: r("41.4"),
                },
            ]
        );
    }

    /// `exchange_site?…&json`: a period of one currency; `rate_per_unit` wins over `rate` /
    /// `units`.
    #[test]
    fn the_json_of_a_period_with_units() {
        let file = r#"[
{ "exchangedate":"04.12.2026","r030":978,"cc":"EUR","txt":"Євро","rate":49.0608,"units":1,"rate_per_unit":49.0608 },
{ "exchangedate":"04.12.2026","r030":392,"cc":"JPY","txt":"Єна","rate":27.5,"units":100 }
]"#;
        let rates = parse(file.as_bytes()).unwrap();
        assert_eq!(rates[0].rate, r("49.0608"));
        // 27,50 грн per 100 yen is 0,275 per yen.
        assert_eq!(rates[1].rate, r("0.275"));
    }

    #[test]
    fn the_xml_of_both_services() {
        let site = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\r\n<exchange>\r\n  <currency>\r\n    <exchangedate>03.12.2026</exchangedate>\r\n    <r030>978</r030>\r\n    <cc>EUR</cc>\r\n    <txt>Євро</txt>\r\n    <rate>49.1148</rate>\r\n    <units>1</units>\r\n    <rate_per_unit>49.1148</rate_per_unit>\r\n    <special>\r\n    </special>\r\n  </currency>\r\n</exchange>";
        assert_eq!(
            parse(site.as_bytes()).unwrap(),
            vec![NbuRate {
                currency: "EUR".into(),
                date: d("2026-12-03"),
                rate: r("49.1148"),
            }]
        );
        let course = "<?xml version=\"1.0\" encoding=\"windows-1251\"?>\r\n<CURRENCYCOURSE>\r\n  <ROW>\r\n    <StartDate>04.12.2026</StartDate>\r\n    <TimeSign>0000</TimeSign>\r\n    <CurrencyCode>036</CurrencyCode>\r\n    <CurrencyCodeL>AUD</CurrencyCodeL>\r\n    <Units>1</Units>\r\n    <Amount>30.015</Amount>\r\n  </ROW>\r\n</CURRENCYCOURSE>";
        assert_eq!(
            parse(course.as_bytes()).unwrap(),
            vec![NbuRate {
                currency: "AUD".into(),
                date: d("2026-12-04"),
                rate: r("30.015"),
            }]
        );
    }

    #[test]
    fn the_csv_with_a_header() {
        let comma = "exchangedate,cc,rate,units\n04.12.2026,USD,41.4,1\n04.12.2026,JPY,27.5,100\n";
        let rates = parse(comma.as_bytes()).unwrap();
        assert_eq!(rates.len(), 2);
        assert_eq!(rates[1].rate, r("0.275"));
        // A decimal comma with `;`, the Ukrainian names, a BOM.
        let semicolon = "\u{feff}Дата;Код;Курс;Кількість\n04.12.2026;EUR;\"49,0608\";1\n";
        assert_eq!(
            parse(semicolon.as_bytes()).unwrap(),
            vec![NbuRate {
                currency: "EUR".into(),
                date: d("2026-12-04"),
                rate: r("49.0608"),
            }]
        );
    }

    #[test]
    fn a_file_that_is_not_one_of_rates() {
        assert!(parse(b"").unwrap_err().contains("порожній"));
        assert!(
            parse(b"hello")
                .unwrap_err()
                .contains("не схожий на курси НБУ")
        );
        assert!(parse(b"{\"a\": 1}").unwrap_err().contains("не схожий"));
        let bad = r#"[{"cc":"USD","rate":41.4,"exchangedate":"32.12.2026"},{"cc":"EURO","rate":1,"exchangedate":"04.12.2026"}]"#;
        let e = parse(bad.as_bytes()).unwrap_err();
        assert!(e.contains("запис 1: дата «32.12.2026» не читається"), "{e}");
        assert!(e.contains("запис 2: код валюти «EURO»"), "{e}");
    }

    /// A CSV has to name the units, so that a rate of 27,50 per 100 JPY is not taken for the rate
    /// of one (the services of bank.gov.ua give them, and CSV is not one of their formats).
    #[test]
    fn a_csv_without_the_units_is_an_error_of_the_record() {
        let e = parse("exchangedate,cc,rate\n04.12.2026,JPY,27.5\n".as_bytes()).unwrap_err();
        assert!(
            e.contains("запис 1: немає кількості одиниць валюти JPY"),
            "{e}"
        );
        // The per-unit rate of the CSV needs no units.
        let per_unit = "exchangedate,cc,rate_per_unit\n04.12.2026,JPY,0.275\n";
        assert_eq!(parse(per_unit.as_bytes()).unwrap().len(), 1);
    }

    /// Two rates of one currency on one date are an error of the second record; the same rate
    /// twice is one rate.
    #[test]
    fn two_rates_of_a_currency_on_a_date() {
        let same = r#"[{"cc":"USD","rate":41.4,"exchangedate":"04.12.2026"},{"cc":"USD","rate":41.4,"exchangedate":"04.12.2026"}]"#;
        assert_eq!(parse(same.as_bytes()).unwrap().len(), 1);
        let two = r#"[{"cc":"USD","rate":41.4,"exchangedate":"04.12.2026"},{"cc":"USD","rate":41.5,"exchangedate":"04.12.2026"}]"#;
        let e = parse(two.as_bytes()).unwrap_err();
        assert!(e.contains("запис 2: другий курс USD на 04.12.2026"), "{e}");
        assert!(e.contains("у записі 1"), "{e}");
    }

    /// A record is read once, whatever its tags: a tag without its end has no value and does not
    /// send the reader through the rest of the file.
    #[test]
    fn a_record_of_unclosed_tags_is_read_once() {
        let record = xml_record("<a><rate>41.4</rate><b><c>1</b></c><cc>USD</cc>");
        assert_eq!(record.text(Field::Rate), Some("41.4"));
        assert_eq!(record.text(Field::Code), Some("USD"));
        assert_eq!(record.0.len(), 2);
        let started = std::time::Instant::now();
        let file = format!("<currency>{}</currency>", "<a>".repeat(3_000_000));
        assert!(parse(file.as_bytes()).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    const MIB: u64 = 1024 * 1024;

    /// The memory of a small file: what a row keeps does not grow with the names and the cells the
    /// reader does not need.
    fn within_memory(file: &str, bound: u64) -> Result<Vec<NbuRate>, String> {
        let (out, peak) = crate::testing::peak_memory_of(|| parse(file.as_bytes()));
        eprintln!("file {} KiB, peak {peak:?}", file.len() / 1024);
        assert!(peak.is_none_or(|p| p < bound), "{peak:?} of {bound}");
        out
    }

    #[test]
    fn a_long_name_of_a_column_is_not_kept_by_every_row() {
        let name = "x".repeat(1024 * 1024);
        let rows = "04.12.2026,USD,41.4,1,\n".repeat(400);
        let file = format!("exchangedate,cc,rate,units,{name}\n{rows}");
        assert_eq!(within_memory(&file, 100 * MIB).unwrap().len(), 1);
    }

    #[test]
    fn a_json_record_keeps_only_the_fields_of_a_rate() {
        let rate = r#"{"cc":"USD","rate":41.4,"exchangedate":"04.12.2026"}"#;
        let other = r#"{"a":1,"b":2,"c":3,"d":[{},{},{}]},"#.repeat(MAX_RECORDS - 1);
        let e = within_memory(&format!("[{other}{rate}]"), 100 * MIB).unwrap_err();
        assert!(e.contains("запис 1: немає дати курсу"), "{e}");
    }

    #[test]
    fn a_file_of_too_many_records_is_refused_by_every_format() {
        let n = MAX_RECORDS + 1;
        let files = [
            format!(
                "exchangedate,cc,rate,units\n{}",
                "04.12.2026,USD,41.4,1\n".repeat(n)
            ),
            format!(
                "[{}{{}}]",
                r#"{"cc":"USD","rate":41.4,"exchangedate":"04.12.2026"},"#.repeat(n)
            ),
            "<currency><cc>USD</cc><rate>41.4</rate><exchangedate>04.12.2026</exchangedate></currency>"
                .repeat(n),
        ];
        for file in files {
            let e = within_memory(&file, 100 * MIB).unwrap_err();
            assert!(e.contains("понад 200 000 записів"), "{e}");
        }
    }

    /// The text of an error quotes the beginning of a long cell, not the whole of it.
    #[test]
    fn the_text_of_an_error_is_short() {
        let long = "9".repeat(100_000);
        for file in [
            format!("exchangedate,cc,rate,units\n{long},USD,41.4,1\n"),
            format!("exchangedate,cc,rate,units\n04.12.2026,{long},41.4,1\n"),
            format!("exchangedate,cc,rate,units\n04.12.2026,USD,{long},1\n"),
            format!("exchangedate,cc,rate,units\n04.12.2026,USD,41.4,{long}\n"),
        ] {
            let e = parse(file.as_bytes()).unwrap_err();
            assert!(e.contains("«999"), "{e:.200}");
            assert!(e.chars().count() < 300, "{}", e.chars().count());
        }
    }
}
