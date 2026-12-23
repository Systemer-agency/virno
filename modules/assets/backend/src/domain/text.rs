//! Amounts in the messages of the module (diagnostics, errors, warnings).

use engine::prelude::*;

/// Formats an amount for messages: `36 000,00 грн`.
pub fn fmt_uah(a: Amount) -> String {
    let s = a.abs().to_string();
    // saturate: a whole number has no fraction: «00» kopecks
    let (int, frac) = s.split_once('.').unwrap_or((s.as_str(), "00"));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i).is_multiple_of(3) {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    let sign = if a.is_negative() { "−" } else { "" };
    format!("{sign}{grouped},{frac} грн")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_formatted_for_people() {
        assert_eq!(fmt_uah("36000".parse().unwrap()), "36 000,00 грн");
        assert_eq!(fmt_uah("1234567.5".parse().unwrap()), "1 234 567,50 грн");
        assert_eq!(fmt_uah("999.99".parse().unwrap()), "999,99 грн");
        assert_eq!(fmt_uah("-1000".parse().unwrap()), "−1 000,00 грн");
        assert_eq!(fmt_uah(Amount::ZERO), "0,00 грн");
    }
}
