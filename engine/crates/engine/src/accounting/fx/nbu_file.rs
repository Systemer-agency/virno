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

use chrono::NaiveDate;
use kernel::Rate;
use serde_json::Value;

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
pub fn parse(bytes: &[u8]) -> Result<Vec<NbuRate>, String> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err("Файл порожній".into());
    }
    // The services of bank.gov.ua give the rate per one unit (`statdirectory/exchange`) or name the
    // units (`exchange_site`). CSV is not a format of the service, so it has to name them, or a
    // rate per 100 units would be taken for the rate of one.
    let (rows, units_required) = match text.chars().next() {
        Some('[' | '{') => (json_rows(text)?, false),
        Some('<') => (xml_rows(text), false),
        _ => (csv_rows(text)?, true),
    };
    if rows.is_empty() {
        return Err(NOT_NBU.into());
    }
    let mut out: Vec<NbuRate> = Vec::with_capacity(rows.len());
    let mut problems = Vec::new();
    // The record of each currency and date: the same rate twice counts once; two different rates
    // are an error.
    let mut seen: BTreeMap<(String, NaiveDate), (usize, Rate)> = BTreeMap::new();
    for (i, row) in rows.iter().enumerate() {
        let n = i + 1;
        let r = match rate_of(row, units_required) {
            Ok(r) => r,
            Err(e) => {
                problems.push(format!("запис {n}: {e}"));
                continue;
            }
        };
        match seen.get(&(r.currency.clone(), r.date)) {
            Some((_, rate)) if *rate == r.rate => {}
            Some((first, rate)) => problems.push(format!(
                "запис {n}: другий курс {} на {} — {}, у записі {first} — {}",
                r.currency,
                r.date.format("%d.%m.%Y"),
                r.rate,
                rate
            )),
            None => {
                seen.insert((r.currency.clone(), r.date), (n, r.rate));
                out.push(r);
            }
        }
    }
    if !problems.is_empty() {
        let shown: Vec<String> = problems.iter().take(5).cloned().collect();
        let more = problems.len().saturating_sub(shown.len());
        return Err(format!(
            "Файл не прочитано: {}{}",
            shown.join("; "),
            if more > 0 {
                format!(" і ще {more}")
            } else {
                String::new()
            }
        ));
    }
    Ok(out)
}

/// The message for a file that is not an НБУ rates file.
const NOT_NBU: &str = "Файл не схожий на курси НБУ: потрібен JSON, XML або CSV сервісу «Офіційний курс гривні щодо іноземних валют» bank.gov.ua (поля exchangedate, cc, rate)";

/// One record of the file: its fields by the lower-case name.
type Fields = BTreeMap<String, String>;

/// The names of a field in the НБУ formats (lower-case).
const DATE: &[&str] = &["exchangedate", "startdate", "date", "дата"];
const CODE: &[&str] = &[
    "cc",
    "currencycodel",
    "currency",
    "код",
    "код валюти",
    "валюта",
];
const PER_UNIT: &[&str] = &["rate_per_unit"];
const RATE: &[&str] = &["rate", "amount", "курс", "офіційний курс"];
const UNITS: &[&str] = &["units", "кількість", "кількість одиниць"];

fn field<'a>(row: &'a Fields, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|n| row.get(*n))
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
}

fn rate_of(row: &Fields, units_required: bool) -> Result<NbuRate, String> {
    let date_text = field(row, DATE).ok_or("немає дати курсу (exchangedate)")?;
    let date = parse_date(date_text)?;
    let code = field(row, CODE).ok_or("немає коду валюти (cc)")?;
    let code = code.to_uppercase();
    if code.len() != 3 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(format!("код валюти «{code}» — не трилітерний код"));
    }
    let rate = match field(row, PER_UNIT) {
        Some(v) => rate_text(v)?,
        None => {
            let v = field(row, RATE).ok_or("немає курсу (rate)")?;
            let rate = rate_text(v)?;
            let units = match field(row, UNITS) {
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
                .ok_or_else(|| format!("курс «{v}» не читається"))?
        }
    };
    if rate.is_negative() || rate.is_zero() {
        return Err(format!("курс {code} на {date_text} не більший за нуль"));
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
        .map_err(|_| format!("дата «{s}» не читається"))
}

/// A rate with a point or a comma (or in the exponent form), up to the bound of [`Rate`]; the
/// error names the text.
fn rate_text(s: &str) -> Result<Rate, String> {
    s.parse::<Rate>()
        .map_err(|_| format!("курс «{s}» не читається або поза межами"))
}

/// The number of units of the currency the rate is set for (1, 10, 100, …): a whole number
/// above zero.
fn units_text(s: &str) -> Result<u32, String> {
    match s.trim().parse::<u32>() {
        Ok(0) => Err(format!("кількість одиниць «{s}» не більша за нуль")),
        Ok(n) => Ok(n),
        Err(_) => Err(format!("кількість одиниць «{s}» не читається")),
    }
}

/// The records of a JSON file: an array of objects (or an object with such an array).
fn json_rows(text: &str) -> Result<Vec<Fields>, String> {
    let v: Value = serde_json::from_str(text).map_err(|_| NOT_NBU.to_string())?;
    let list = match v {
        Value::Array(a) => a,
        Value::Object(o) => o
            .into_iter()
            .find_map(|(_, v)| match v {
                Value::Array(a) => Some(a),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Object(_) => None,
            })
            .ok_or_else(|| NOT_NBU.to_string())?,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            return Err(NOT_NBU.into());
        }
    };
    Ok(list.into_iter().filter_map(json_fields).collect())
}

/// The scalar fields of an object of a JSON file (`None` if it is not an object).
fn json_fields(item: Value) -> Option<Fields> {
    let Value::Object(o) = item else {
        return None;
    };
    Some(
        o.into_iter()
            .filter_map(|(k, v)| {
                let text = match v {
                    Value::String(s) => s,
                    Value::Number(n) => n.to_string(),
                    Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => {
                        return None;
                    }
                };
                Some((k.to_lowercase(), text))
            })
            .collect(),
    )
}

/// The records of an XML file of the НБУ: the elements `<currency>` / `<ROW>`, each a flat list of
/// `<name>value</name>`.
fn xml_rows(text: &str) -> Vec<Fields> {
    for tag in ["currency", "ROW"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut out = Vec::new();
        let mut rest = text;
        while let Some((_, after)) = rest.split_once(open.as_str()) {
            let Some((block, tail)) = after.split_once(close.as_str()) else {
                break;
            };
            out.push(xml_fields(block));
            rest = tail;
        }
        if !out.is_empty() {
            return out;
        }
    }
    Vec::new()
}

/// `<name>value</name>` elements of a record (an empty or a nested element has no value).
fn xml_fields(block: &str) -> Fields {
    let mut fields = Fields::new();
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
            fields.insert(name.to_lowercase(), xml_text(value));
            rest = after;
        }
    }
    fields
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

/// The records of a CSV file with a header row: `;` when the header has it, else `,`.
fn csv_rows(text: &str) -> Result<Vec<Fields>, String> {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next().ok_or(NOT_NBU)?;
    let sep = if header.contains(';') { ';' } else { ',' };
    let names: Vec<String> = split_csv(header, sep)
        .into_iter()
        .map(|n| n.trim().to_lowercase())
        .collect();
    // The header must name the date, the code and the rate.
    let has = |set: &[&str]| set.iter().any(|n| names.iter().any(|h| h == n));
    if !(has(DATE) && has(CODE) && (has(RATE) || has(PER_UNIT))) {
        return Err(NOT_NBU.into());
    }
    Ok(lines
        .map(|line| {
            names
                .iter()
                .cloned()
                .zip(split_csv(line, sep))
                .collect::<Fields>()
        })
        .collect())
}

/// The cells of a line of CSV: `sep`-separated, a cell in double quotes may hold `sep` and `""`.
fn split_csv(line: &str, sep: char) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cell.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => cells.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    cells.push(cell);
    cells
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
        let fields = xml_fields("<a><rate>41.4</rate><b><c>1</b></c><cc>USD</cc>");
        assert_eq!(fields.get("rate").map(String::as_str), Some("41.4"));
        assert_eq!(fields.get("cc").map(String::as_str), Some("USD"));
        assert_eq!(fields.len(), 2);
        let started = std::time::Instant::now();
        let file = format!("<currency>{}</currency>", "<a>".repeat(3_000_000));
        assert!(parse(file.as_bytes()).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }
}
