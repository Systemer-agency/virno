//! The February bank statement: current account operations in the client-bank exchange format
//! (`1CClientBankExchange`, UTF-8), as the bank sends it. `cash.bankStatement.import` imports it
//! with posting, so the month's payments are recognized from the file: the January wages (by
//! РНОКПП; the «Виплата зарплати» of 5 February has already entered them, and each transfer matches
//! the employee's row of it) and their taxes (by the purpose «101;…» of наказ Мінфіну № 148 and the
//! payee's Treasury account of the tax), suppliers and customers (by ЄДРПОУ) and the bank fee (by
//! the purpose).
//!
//! Balances of the file: opening 783 940.00 (the ledger on 31 January), in 417 600.00, out
//! 399 740.00, closing 801 800.00, computed by hand.

use base64::Engine as _;

/// The statement file of February 2026.
pub const STATEMENT_FEBRUARY: &str = include_str!("../../../fixtures/statement_2026_02.txt");

/// Year of the dates in the fixture.
const FIXTURE_YEAR: &str = "2026";

/// Base64 content of the February statement for a demo year: the year of the fixture's dates
/// and texts is replaced (the amounts of February do not depend on the calendar).
pub fn statement_for_year(year: i32) -> String {
    let text = STATEMENT_FEBRUARY.replace(FIXTURE_YEAR, &year.to_string());
    base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(b64: &str) -> String {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn the_year_appears_only_in_dates_and_texts() {
        // Every «2026» is the year of a date (dd.mm.2026) or of a text («січень 2026 р.»), never
        // part of an IBAN, a code or an amount.
        for (i, _) in STATEMENT_FEBRUARY.match_indices(FIXTURE_YEAR) {
            let before = STATEMENT_FEBRUARY[..i].chars().last().unwrap();
            assert!(
                before == '.' || before == ' ',
                "position {i}: «{before}2026»"
            );
        }
        let text = decode(&statement_for_year(2027));
        assert!(!text.contains("2026"));
        assert!(text.contains("Дата=05.02.2027"));
        assert!(text.contains("ПДФО із заробітної плати за січень 2027 р."));
        assert_eq!(decode(&statement_for_year(2026)), STATEMENT_FEBRUARY);
    }

    #[test]
    fn balances_of_the_file_add_up() {
        let value = |key: &str| -> i64 {
            let line = STATEMENT_FEBRUARY
                .lines()
                .find(|l| l.starts_with(key))
                .unwrap();
            let (int, frac) = line[key.len()..].split_once('.').unwrap();
            int.parse::<i64>().unwrap() * 100 + frac.parse::<i64>().unwrap()
        };
        let (opening, total_in, total_out, closing) = (
            value("НачальныйОстаток="),
            value("ВсегоПоступило="),
            value("ВсегоСписано="),
            value("КонечныйОстаток="),
        );
        // 783 940.00 + 417 600.00 − 399 740.00 = 801 800.00
        assert_eq!(opening, 78_394_000);
        assert_eq!(opening + total_in - total_out, closing);
        let mut sum_in = 0;
        let mut sum_out = 0;
        let mut amount = 0;
        for line in STATEMENT_FEBRUARY.lines() {
            if let Some(v) = line.strip_prefix("Сумма=") {
                let (int, frac) = v.split_once('.').unwrap();
                amount = int.parse::<i64>().unwrap() * 100 + frac.parse::<i64>().unwrap();
            } else if line.starts_with("ДатаПоступило=") {
                sum_in += amount;
            } else if line.starts_with("ДатаСписано=") {
                sum_out += amount;
            }
        }
        assert_eq!((sum_in, sum_out), (total_in, total_out));
        assert_eq!(STATEMENT_FEBRUARY.matches("СекцияДокумент=").count(), 13);
    }

    proptest::proptest! {
        #[test]
        fn any_year_keeps_the_file_well_formed(year in 2000i32..2100) {
            let text = decode(&statement_for_year(year));
            let y = year.to_string();
            // Lines without the year (amounts, IBANs, codes) are untouched; in the others only the
            // year changes.
            let lines: Vec<&str> = text.split("\r\n").collect();
            let original: Vec<&str> = STATEMENT_FEBRUARY.split("\r\n").collect();
            proptest::prop_assert_eq!(lines.len(), original.len());
            for (new, old) in lines.iter().zip(&original) {
                if old.contains(FIXTURE_YEAR) {
                    proptest::prop_assert_eq!(new.to_string(), old.replace(FIXTURE_YEAR, &y));
                } else {
                    proptest::prop_assert_eq!(new, old);
                }
            }
            let date = format!("Дата=05.02.{year}");
            proptest::prop_assert!(text.contains(date.as_str()));
        }
    }
}
