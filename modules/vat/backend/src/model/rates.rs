//! Small helpers shared by the module: the rate codes of tax invoices and returns. Formatting
//! amounts in messages and calculating the VAT of an amount belong to the core (`engine::format`,
//! `engine::vat`); they are re-exported here under the names the module uses.

use engine::core_catalogs::{VAT_ZERO_DOMESTIC, VAT_ZERO_EXPORT};

/// Formats an amount the way Ukrainian accountants read it, with no-break spaces: `1 200,50 грн`;
/// a date as `DD.MM.YYYY` (the core's format of messages, `engine::format`).
pub use engine::format::{date as ua_date, money_nbsp as money};

/// VAT rate codes used in document rows (same as the `item.vatRate` enum of the engine):
/// `0_export` (код 901), `0_domestic` (902), `EXEMPT` (903).
pub const RATE_CODES: [&str; 6] = [
    "20",
    "14",
    "7",
    VAT_ZERO_EXPORT,
    VAT_ZERO_DOMESTIC,
    "EXEMPT",
];

/// Rates that carry VAT (20, 7, 14 %).
pub const TAXED_RATES: [&str; 3] = ["20", "7", "14"];

/// Whether a rate code is a zero rate (`0_export`, `0_domestic`).
pub fn is_zero_rate(code: &str) -> bool {
    engine::core_catalogs::is_zero_vat_rate(code)
}

/// The code of a rate in the tax invoice and the adjustment (графа 8, Порядок заповнення ПН, наказ
/// Мінфіну № 1307, п. 16): `20`, `7`, `14`; zero rate `901` for exported goods (пп. 195.1.1 ПКУ)
/// and `902` on the customs territory (пп. 195.1.2–195.1.4 ПКУ); `903` for supplies exempt from VAT
/// (ст. 197 ПКУ, розд. XX ПКУ). The code belongs to the rate, so a zero rate always says which one
/// it is.
pub fn invoice_rate_code(code: &str) -> &'static str {
    match code {
        "20" => "20",
        "7" => "7",
        "14" => "14",
        VAT_ZERO_EXPORT => "901",
        VAT_ZERO_DOMESTIC => "902",
        _ => "903",
    }
}

/// VAT included in a gross amount and VAT on top of a net amount, for a rate code at the percentage
/// in the list of rates on a date (the core's VAT math, `engine::vat`, over
/// [`engine::vat::VatRates`]).
pub use engine::vat::{in_gross as vat_in_gross, on_net as vat_on};

/// Human label of a rate code.
pub fn rate_label(code: &str) -> &'static str {
    match code {
        "20" => "20%",
        "14" => "14%",
        "7" => "7%",
        VAT_ZERO_EXPORT => "0% (експорт)",
        VAT_ZERO_DOMESTIC => "0% (митна територія)",
        engine::core_catalogs::VAT_NOT_OBJECT => "Не є об'єктом",
        _ => "Без ПДВ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::amount;
    use kernel::Amount;

    #[test]
    fn money_is_grouped_with_comma() {
        assert_eq!(money(amount("1200.5")), "1\u{a0}200,50\u{a0}грн");
        assert_eq!(
            money(amount("-1234567.01")),
            "-1\u{a0}234\u{a0}567,01\u{a0}грн"
        );
        assert_eq!(money(amount("0")), "0,00\u{a0}грн");
        assert_eq!(money(amount("999")), "999,00\u{a0}грн");
    }

    #[test]
    fn rate_codes() {
        let r = engine::testing::vat_rates_on(kernel::date!(2026, 1, 1));
        assert_eq!(r.code_from_bp(2000), Some("20"));
        assert_eq!(r.code_from_bp(700), Some("7"));
        assert_eq!(r.code_from_bp(1400), Some("14"));
        assert_eq!(r.code_from_bp(0), None);
        // 200 / 1000 = 20%
        assert_eq!(
            r.infer_code(amount("1200"), amount("200")).unwrap(),
            Some("20")
        );
        // 7 / 100 = 7%
        assert_eq!(r.infer_code(amount("107"), amount("7")).unwrap(), Some("7"));
        assert_eq!(r.infer_code(amount("100"), amount("0")).unwrap(), None);
        // 1200 × 20 / 120 = 200.00
        assert_eq!(vat_in_gross(&r, amount("1200"), "20"), amount("200"));
        // 1000 × 0.07 = 70.00
        assert_eq!(vat_on(&r, amount("1000"), "7"), amount("70"));
        assert_eq!(vat_on(&r, amount("1000"), "EXEMPT"), Amount::ZERO);
        assert_eq!(rate_label("EXEMPT"), "Без ПДВ");
        assert_eq!(rate_label("0_export"), "0% (експорт)");
    }

    #[test]
    fn invoice_rate_codes() {
        assert_eq!(invoice_rate_code("20"), "20");
        assert_eq!(invoice_rate_code("7"), "7");
        assert_eq!(invoice_rate_code("14"), "14");
        assert_eq!(invoice_rate_code("0_export"), "901");
        assert_eq!(invoice_rate_code("0_domestic"), "902");
        assert_eq!(invoice_rate_code("EXEMPT"), "903");
        assert!(is_zero_rate("0_export") && is_zero_rate("0_domestic"));
        assert!(!is_zero_rate("0") && !is_zero_rate("EXEMPT"));
        for code in RATE_CODES {
            assert!(
                engine::core_catalogs::VAT_RATES
                    .iter()
                    .any(|(c, _)| *c == code),
                "{code}"
            );
        }
    }
}
