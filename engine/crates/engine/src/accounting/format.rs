//! Numbers and dates in messages for the user (errors, warnings, closing diagnostics): the only
//! place for the Ukrainian format, `engine::format::…`.
//!
//! * [`amount`] `1 200,00`, [`money`] `1 200,00 грн`: digits grouped by spaces, a decimal comma,
//!   always two decimals;
//! * [`amount_nbsp`], [`money_nbsp`]: the same with no-break spaces, for texts where the client
//!   must not break a number (payroll payment warnings, VAT messages);
//! * [`amount_exact`] `657,534246…`, [`amount_exact_nbsp`]: an amount not rounded to the kopeck
//!   (the daily average a payment is multiplied from, `MONEY_EXACT` of a trace): cut to six
//!   decimals with «…», and a whole number of kopecks is shown as by [`amount`]. The one-line
//!   calculation (`explain::text`) and the payroll notes share this rule;
//! * [`qty`] `1 250,5`, [`price`] `33,33`: no trailing zeros from the scale;
//! * [`rate`] `41,2500`: an exchange rate with a decimal comma;
//! * [`date`] `15.03.2026`;
//! * [`period_title`] «Березень 2026», [`period_genitive`] «листопада 2025»: a month in closing
//!   texts.
//!
//! Print forms use the formatter of the `print` crate (`print::format`), which gives the same
//! amounts.

use kernel::{Amount, Period, Rate};

pub use kernel::{
    format_amount_exact_ua as amount_exact, format_amount_ua as amount, format_date_ua as date,
    format_price_ua as price, format_qty_ua as qty,
};

/// No-break space.
const NBSP: char = '\u{a0}';

/// An amount in hryvnias: `54 300,00 грн`.
pub fn money(a: Amount) -> String {
    format!("{} грн", amount(a))
}

/// An amount with no-break spaces between the groups of digits: `1 200,50`.
pub fn amount_nbsp(a: Amount) -> String {
    amount(a).replace(' ', &NBSP.to_string())
}

/// [`amount_exact`] with no-break spaces: `1 023,255813…`.
pub fn amount_exact_nbsp(d: kernel::Decimal) -> String {
    amount_exact(d).replace(' ', &NBSP.to_string())
}

/// An amount in hryvnias with no-break spaces: `1 200,50 грн`.
pub fn money_nbsp(a: Amount) -> String {
    format!("{}{NBSP}грн", amount_nbsp(a))
}

/// An exchange rate with a decimal comma: `41,2500`.
pub fn rate(r: Rate) -> String {
    r.to_string().replace('.', ",")
}

/// Capitalized Ukrainian month label: «Березень 2026».
pub fn period_title(p: Period) -> String {
    let label = p.label_ua();
    let mut chars = label.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => label,
    }
}

/// Month in the genitive case: «листопада 2025» (for «з листопада 2025»).
pub fn period_genitive(p: Period) -> String {
    const MONTHS: [&str; 12] = [
        "січня",
        "лютого",
        "березня",
        "квітня",
        "травня",
        "червня",
        "липня",
        "серпня",
        "вересня",
        "жовтня",
        "листопада",
        "грудня",
    ];
    format!(
        "{} {}",
        MONTHS[usize::from(p.month_of().index0())],
        p.year()
    )
}

/// The Roman numeral for `n` from 1 to 12, used to number the sections and summary rows of forms
/// (the tax invoice, «Розділ III»); `None` outside that range.
pub const fn roman(n: u8) -> Option<&'static str> {
    Some(match n {
        1 => "I",
        2 => "II",
        3 => "III",
        4 => "IV",
        5 => "V",
        6 => "VI",
        7 => "VII",
        8 => "VIII",
        9 => "IX",
        10 => "X",
        11 => "XI",
        12 => "XII",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::{Price, Qty};

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn messages_use_the_ukrainian_format() {
        assert_eq!(amount(a("-54300.5")), "-54 300,50");
        assert_eq!(money(a("54300")), "54 300,00 грн");
        assert_eq!(amount_nbsp(a("1200.5")), "1\u{a0}200,50");
        assert_eq!(money_nbsp(a("1200.5")), "1\u{a0}200,50\u{a0}грн");
        assert_eq!(money_nbsp(a("-7")), "-7,00\u{a0}грн");
        let d = |s: &str| s.parse::<kernel::Decimal>().unwrap();
        assert_eq!(amount_exact(d("44000") / d("43")), "1 023,255813…");
        assert_eq!(
            amount_exact_nbsp(d("44000") / d("43")),
            "1\u{a0}023,255813…"
        );
        assert_eq!(amount_exact_nbsp(d("23000.00")), "23\u{a0}000,00");
        assert_eq!(qty("1250.125".parse::<Qty>().unwrap()), "1 250,125");
        assert_eq!(price("33.33".parse::<Price>().unwrap()), "33,33");
        assert_eq!(rate("41.25".parse().unwrap()), "41,2500");
        assert_eq!(
            date(kernel::Date::from_ymd_opt(2026, 3, 15).unwrap()),
            "15.03.2026"
        );
    }

    #[test]
    fn months() {
        let p: Period = "2026-03".parse().unwrap();
        assert_eq!(period_title(p), "Березень 2026");
        assert_eq!(
            period_genitive("2025-11".parse().unwrap()),
            "листопада 2025"
        );
        assert_eq!(period_genitive("2026-01".parse().unwrap()), "січня 2026");
    }

    /// The output matches what the modules' own formatters produced (mod-vat `money`, mod-payroll
    /// `fmt_amount`: no-break spaces).
    #[test]
    fn the_former_copies_agree() {
        let grouped = |a: Amount, sep: char| {
            let s = a.to_string();
            let (int, frac) = s.split_once('.').unwrap_or((&s, "00"));
            let (sign, digits) = match int.strip_prefix('-') {
                Some(d) => ("-", d),
                None => ("", int),
            };
            let mut g = String::new();
            for (i, c) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i) % 3 == 0 {
                    g.push(sep);
                }
                g.push(c);
            }
            format!("{sign}{g},{frac}")
        };
        for s in ["0", "0.07", "-1", "999.99", "1000", "-1234567.89", "207000"] {
            assert_eq!(amount(a(s)), grouped(a(s), ' '), "{s}");
            assert_eq!(amount_nbsp(a(s)), grouped(a(s), NBSP), "{s}");
            assert_eq!(
                money_nbsp(a(s)),
                format!("{}{NBSP}грн", grouped(a(s), NBSP))
            );
        }
    }
}
