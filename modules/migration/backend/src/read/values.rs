//! Values of cells: amounts, quantities, dates, booleans, codes, IBAN.

use std::sync::LazyLock;

use chrono::NaiveDate;
use kernel::{Amount, Qty};
use regex::Regex;
use rust_decimal::Decimal;

use super::Cell;

/// A value that is not a number, an amount or a date of the expected format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadValue;

/// Digits of a number: spaces (also non-breaking) between thousands, a decimal comma or dot,
/// at most `scale` digits after it, an optional minus.
fn number(cell: &Cell, scale: u32) -> Option<Decimal> {
    match cell {
        Cell::Number(s) => {
            // A number in an XLSX cell is a binary double written in decimal (`1500.5`,
            // `0.30000000000000004`), rounded when the noise is below a millionth.
            let v: Decimal = s
                .trim()
                .parse()
                // saturate: a text that is not a number is none: the caller reports the cell
                .ok()
                // saturate: a text that is not a number is none: the caller reports the cell
                .or_else(|| Decimal::from_scientific(s.trim()).ok())?;
            // A value on a half of the last digit is not noise, so the rule never decides here.
            let r = v.round_dp_with_strategy(scale, kernel::ROUNDING);
            // not-a-norm: technical: the noise bound of a binary fraction read from a file
            ((v - r).abs() < Decimal::new(1, 6)).then_some(r)
        }
        Cell::Text(s) => {
            let t: String = s
                .trim()
                .chars()
                .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
                .collect();
            #[expect(
                clippy::expect_used,
                reason = "a constant pattern, compiled by the unit tests of this module"
            )]
            static RE: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"^-?\d+(?:[.,](\d+))?$").expect("valid regex"));
            let caps = RE.captures(&t)?;
            if caps.get(1).is_some_and(|m| {
                u32::try_from(m.as_str().len())
                    // saturate: a text that is not a number is none: the caller reports the cell
                    .ok()
                    .is_none_or(|n| n > scale)
            }) {
                return None;
            }
            // saturate: a text that is not a number is none: the caller reports the cell
            t.replace(',', ".").parse().ok()
        }
        Cell::Empty | Cell::Date(_) | Cell::Bool(_) => None,
    }
}

/// An amount with at most 2 decimals; `Ok(None)` for an empty cell.
pub fn amount(cell: &Cell) -> Result<Option<Amount>, BadValue> {
    if cell.is_empty() {
        return Ok(None);
    }
    let d = number(cell, 2).ok_or(BadValue)?;
    Amount::checked(d).map(Some).map_err(|_| BadValue)
}

/// A quantity with at most 3 decimals; `Ok(None)` for an empty cell.
pub fn qty(cell: &Cell) -> Result<Option<Qty>, BadValue> {
    if cell.is_empty() {
        return Ok(None);
    }
    let d = number(cell, 3).ok_or(BadValue)?;
    Qty::checked(d).map(Some).map_err(|_| BadValue)
}

/// A whole number (months, days); `Ok(None)` for an empty cell.
pub fn integer(cell: &Cell) -> Result<Option<i64>, BadValue> {
    if cell.is_empty() {
        return Ok(None);
    }
    let d = number(cell, 0).ok_or(BadValue)?;
    i64::try_from(d).map(Some).map_err(|_| BadValue)
}

/// A date: `ДД.ММ.РРРР`, `ДД.ММ.РР`, `РРРР-ММ-ДД` or an Excel date; `Ok(None)` for an empty
/// cell.
pub fn date(cell: &Cell) -> Result<Option<NaiveDate>, BadValue> {
    let d = match cell {
        Cell::Empty => return Ok(None),
        Cell::Date(d) => Some(*d),
        Cell::Number(s) => super::xlsx::excel_date(s, false),
        Cell::Text(s) => {
            let s = s.trim();
            if s.is_empty() {
                return Ok(None);
            }
            // «01.03.2025 0:00:00» is a date with time from BAS.
            // saturate: a one-word cell is that word
            let s = s.split_whitespace().next().unwrap_or(s);
            NaiveDate::parse_from_str(s, "%d.%m.%Y")
                // saturate: a text that is not a date is none: the caller reports the cell
                .ok()
                .filter(|_| s.len() >= 10)
                // saturate: a text that is not a date is none: the caller reports the cell
                .or_else(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
                // saturate: a text that is not a date is none: the caller reports the cell
                .or_else(|| NaiveDate::parse_from_str(s, "%d.%m.%y").ok())
        }
        Cell::Bool(_) => None,
    };
    d.filter(|d| kernel::date_in_range(*d))
        .map(Some)
        .ok_or(BadValue)
}

/// A code (ЄДРПОУ, РНОКПП, ІПН), always text, with leading zeros kept. A numeric XLSX cell has lost
/// them (00123456 → 123456), so it is padded with zeros to the first of `widths` that fits it (8
/// for ЄДРПОУ, 10 for РНОКПП). Spaces are removed.
pub fn code(cell: &Cell, widths: &[usize]) -> Option<String> {
    let text: String = cell.text().chars().filter(|c| !c.is_whitespace()).collect();
    if text.is_empty() {
        return None;
    }
    if let Cell::Number(_) = cell
        && text.chars().all(|c| c.is_ascii_digit())
        && let Some(w) = widths.iter().find(|w| text.len() <= **w)
    {
        return Some(format!("{text:0>w$}", w = *w));
    }
    Some(text)
}

/// The first IBAN in a text (`UA` + 27 characters, spaces inside allowed), without spaces.
pub fn iban(text: &str) -> Option<String> {
    #[expect(
        clippy::expect_used,
        reason = "a constant pattern, compiled by the unit tests of this module"
    )]
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)UA\d{2}(?:\s?[0-9A-Za-z]){25}").expect("valid regex"));
    RE.find(text)
        .map(|m| kernel::requisites::normalize_iban(m.as_str()))
}

/// The last four characters of a text (of an IBAN in the name of a bank account: «*0102»).
pub fn last_four(text: &str) -> String {
    let skip = text.chars().count().saturating_sub(4);
    text.chars().skip(skip).collect()
}

/// The first account code in a text («92», «Рахунок 92 «Адміністративні витрати»»).
pub fn account_code(text: &str) -> Option<String> {
    #[expect(
        clippy::expect_used,
        reason = "a constant pattern, compiled by the unit tests of this module"
    )]
    static RE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(\d{2,6})\b").expect("valid regex"));
    RE.captures(text).map(|c| c[1].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Cell {
        Cell::Text(s.into())
    }

    #[test]
    fn amounts() {
        let a = |s: &str| s.parse::<Amount>().unwrap();
        assert_eq!(amount(&t("1 500,00")), Ok(Some(a("1500"))));
        assert_eq!(amount(&t("1\u{a0}500.5")), Ok(Some(a("1500.5"))));
        assert_eq!(amount(&t("-20")), Ok(Some(a("-20"))));
        assert_eq!(amount(&t("12,3,4")), Err(BadValue));
        assert_eq!(amount(&t("1,234")), Err(BadValue));
        assert_eq!(amount(&t("абв")), Err(BadValue));
        assert_eq!(amount(&Cell::Empty), Ok(None));
        assert_eq!(
            amount(&Cell::Number("240000".into())),
            Ok(Some(a("240000")))
        );
        assert_eq!(
            amount(&Cell::Number("0.30000000000000004".into())),
            Ok(Some(a("0.3")))
        );
        assert_eq!(amount(&Cell::Number("0.305".into())), Err(BadValue));
        assert_eq!(qty(&t("100,125")), Ok(Some("100.125".parse().unwrap())));
    }

    #[test]
    fn dates() {
        let d = |y, m, dd| Ok(Some(NaiveDate::from_ymd_opt(y, m, dd).unwrap()));
        assert_eq!(date(&t("12.05.1985")), d(1985, 5, 12));
        assert_eq!(date(&t("2025-12-31")), d(2025, 12, 31));
        assert_eq!(date(&t("31.12.25")), d(2025, 12, 31));
        assert_eq!(date(&t("01.03.2025 0:00:00")), d(2025, 3, 1));
        assert_eq!(date(&Cell::Number("45901".into())), d(2025, 9, 1));
        assert_eq!(date(&t("32.13.2025")), Err(BadValue));
    }

    #[test]
    fn codes_keep_leading_zeros() {
        assert_eq!(code(&t("0402"), &[]), Some("0402".into()));
        assert_eq!(
            code(&Cell::Number("123456".into()), &[8, 10]),
            Some("00123456".into())
        );
        assert_eq!(
            code(&Cell::Number("310050011".into()), &[8, 10]),
            Some("0310050011".into())
        );
        assert_eq!(code(&t(" 452 001 14 "), &[8]), Some("45200114".into()));
        assert_eq!(code(&Cell::Empty, &[8]), None);
    }

    #[test]
    fn ibans() {
        assert_eq!(
            iban("UA55 3000 0100 0002 6001 0000 0010 3").as_deref(),
            Some("UA553000010000026001000000103")
        );
        assert_eq!(
            iban("UA283000010000026001000000104 в АТ «Тестбанк»").as_deref(),
            Some("UA283000010000026001000000104")
        );
        assert_eq!(iban("немає"), None);
        assert_eq!(
            account_code("92 Адміністративні витрати").as_deref(),
            Some("92")
        );
    }
}
