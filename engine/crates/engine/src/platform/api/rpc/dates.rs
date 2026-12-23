//! Dates in a call's params: a date outside the supported years is rejected before the method sees
//! its params.

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use serde_json::Value;

use crate::error::{Error, Result};

/// The year of a string shaped like an ISO date (`[+-]YYYY…-MM-DD`), `None` for other strings.
fn iso_date_year(s: &str) -> Option<i64> {
    let s = s.trim();
    let (head, day) = s.rsplit_once('-')?;
    let (year, month) = head.rsplit_once('-')?;
    let digits = |t: &str, n: usize| t.len() == n && t.bytes().all(|b| b.is_ascii_digit());
    if !digits(day, 2) || !digits(month, 2) {
        return None;
    }
    // saturate: a year is written with or without its sign
    let unsigned = year.strip_prefix(['+', '-']).unwrap_or(year);
    if unsigned.len() < 4 || !unsigned.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Absurdly long years are out of range anyway.
    // saturate: a year of digits too long for i64 is out of range anyway (the check below refuses it)
    let magnitude: i64 = unsigned.parse().unwrap_or(i64::MAX);
    Some(if year.starts_with('-') {
        -magnitude
    } else {
        magnitude
    })
}

/// Rejects dates outside the supported years (`kernel::MIN_YEAR..=MAX_YEAR`) anywhere in the
/// parameters, before typed deserialization: chrono accepts years down to −262143, and date
/// arithmetic of reports and closings near those bounds would panic.
pub(super) fn check_dates(v: &Value, path: &str) -> Result<()> {
    match v {
        Value::String(s) => match iso_date_year(s) {
            Some(year)
                if !(i64::from(kernel::MIN_YEAR)..=i64::from(kernel::MAX_YEAR)).contains(&year) =>
            {
                Err(Error::field(
                    path,
                    kernel::KernelError::DateOutOfRange {
                        input: s.trim().to_string(),
                        min: kernel::MIN_YEAR,
                        max: kernel::MAX_YEAR,
                    }
                    .to_string(),
                ))
            }
            _ => Ok(()),
        },
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                check_dates(item, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        Value::Object(map) => {
            for (k, item) in map {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                check_dates(item, &p)?;
            }
            Ok(())
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn date_shaped_strings_are_recognized() {
        assert_eq!(iso_date_year("2026-03-15"), Some(2026));
        assert_eq!(iso_date_year(" -262143-01-05 "), Some(-262_143));
        assert_eq!(iso_date_year("+12345-01-01"), Some(12_345));
        assert_eq!(iso_date_year("2026-03"), None);
        assert_eq!(iso_date_year("РН-000012"), None);
        assert_eq!(iso_date_year("01-02-03"), None);
        assert_eq!(iso_date_year("abcd-01-01"), None);
    }

    #[test]
    fn out_of_range_dates_are_found_anywhere_in_the_params() {
        let ok = json!({"date": "2026-03-15", "doc": {"tables": {"goods": [{"d": "2200-12-31"}]}}});
        assert!(check_dates(&ok, "").is_ok());
        let bad = json!({"doc": {"tables": {"goods": [{"d": "2026-01-01"}, {"d": "1899-12-31"}]}}});
        let err = check_dates(&bad, "").unwrap_err();
        assert_eq!(err.code(), 1001);
        let Error::Validation { messages } = err else {
            panic!("validation error expected")
        };
        assert_eq!(messages[0].field, "doc.tables.goods[1].d");
        assert!(messages[0].message.contains("від 1900 до 2200"));
        assert!(check_dates(&json!({"date": "-262143-01-05"}), "").is_err());
        assert!(check_dates(&json!(["99999999999999999999999-01-01"]), "").is_err());
    }
}
