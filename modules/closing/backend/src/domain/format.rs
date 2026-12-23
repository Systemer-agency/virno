//! Human-readable formatting of amounts and periods for diagnostics and report texts.

use chrono::{DateTime, NaiveDateTime, Utc};
use kernel::Period;

/// Amount with thousands separated by spaces and a decimal comma (`-54 300,50`), in hryvnias
/// (`54 300,00 грн`), an exchange rate with a decimal comma (`41,2500`): the core's format of
/// messages (`engine::format`).
pub use engine::format::{amount as num, money, rate};
/// «Березень 2026», «листопада 2025»: the core's format of a month (`engine::format`).
pub use engine::format::{period_genitive, period_title};

/// Label of the profit tax period ending with `p`: «I квартал 2026», «2026 рік».
pub fn tax_period_label(p: Period, yearly: bool) -> String {
    if yearly {
        format!("{} рік", p.year())
    } else {
        // A period has its quarter 1–4.
        match u8::try_from(p.quarter()).map(engine::format::roman) {
            Ok(Some(q)) => format!("{q} квартал {}", p.year()),
            Ok(None) | Err(_) => format!("{} квартал {}", p.quarter(), p.year()),
        }
    }
}

/// `text` with its first letter capital: a caption at the start of a cell («Код за ЄДРПОУ»).
pub fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The Kyiv time of a UTC moment, by the program's shared rule (`kernel::business_time`, the IANA
/// zone `Europe/Kyiv`): EET (UTC+2) in winter, EEST (UTC+3) in summer.
pub fn kyiv_time(utc: DateTime<Utc>) -> NaiveDateTime {
    kernel::business_time::at(utc).naive_local()
}

/// A stored RFC 3339 timestamp (`2026-10-30T08:14:31.999Z`) as Kyiv time for people:
/// `30.10.2026 10:14`. A text that is not a timestamp is returned as is.
pub fn timestamp(text: &str) -> String {
    match DateTime::parse_from_rfc3339(text) {
        Ok(t) => kyiv_time(t.with_timezone(&Utc))
            .format("%d.%m.%Y %H:%M")
            .to_string(),
        // saturate: a text that is not a moment is shown as it is
        Err(_) => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::Amount;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn numbers_are_grouped() {
        assert_eq!(num(a("0")), "0,00");
        assert_eq!(num(a("5.5")), "5,50");
        assert_eq!(num(a("999.99")), "999,99");
        assert_eq!(num(a("1000")), "1 000,00");
        assert_eq!(num(a("54300")), "54 300,00");
        assert_eq!(num(a("1234567.89")), "1 234 567,89");
        assert_eq!(num(a("-120000.01")), "-120 000,01");
        assert_eq!(money(a("18000")), "18 000,00 грн");
    }

    #[test]
    fn periods_and_rates() {
        let p: Period = "2026-03".parse().unwrap();
        assert_eq!(period_title(p), "Березень 2026");
        assert_eq!(tax_period_label(p, false), "I квартал 2026");
        assert_eq!(
            tax_period_label("2026-12".parse().unwrap(), false),
            "IV квартал 2026"
        );
        assert_eq!(tax_period_label(p, true), "2026 рік");
        assert_eq!(rate("41.25".parse().unwrap()), "41,2500");
        assert_eq!(
            period_genitive("2025-11".parse().unwrap()),
            "листопада 2025"
        );
        assert_eq!(period_genitive("2026-01".parse().unwrap()), "січня 2026");
    }

    #[test]
    fn timestamps_in_kyiv_time() {
        // 2026: summer time from 29.03 01:00 UTC to 25.10 01:00 UTC (last Sundays).
        // 30.10.2026 is winter time: 08:14 UTC + 2 h = 10:14
        assert_eq!(timestamp("2026-10-30T08:14:31.999Z"), "30.10.2026 10:14");
        // 15.07.2026 is summer time: 21:30 UTC + 3 h = 00:30 of the next day
        assert_eq!(timestamp("2026-07-15T21:30:00.000Z"), "16.07.2026 00:30");
        // The switch to summer time: 29.03.2026 00:59 UTC → 02:59, 01:00 UTC → 04:00.
        assert_eq!(timestamp("2026-03-29T00:59:00Z"), "29.03.2026 02:59");
        assert_eq!(timestamp("2026-03-29T01:00:00Z"), "29.03.2026 04:00");
        // The switch back: 25.10.2026 00:59 UTC → 03:59, 01:00 UTC → 03:00.
        assert_eq!(timestamp("2026-10-25T00:59:00Z"), "25.10.2026 03:59");
        assert_eq!(timestamp("2026-10-25T01:00:00Z"), "25.10.2026 03:00");
        // 31.12.2025 23:30 UTC + 2 h = 01:30 of 01.01.2026
        assert_eq!(timestamp("2025-12-31T23:30:00Z"), "01.01.2026 01:30");
        // An offset other than Z is converted to UTC first: 12:00+05:00 = 07:00 UTC → 09:00.
        assert_eq!(timestamp("2026-01-10T12:00:00+05:00"), "10.01.2026 09:00");
        assert_eq!(timestamp("не дата"), "не дата");
    }
}
