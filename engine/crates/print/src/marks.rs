//! The internal mark «(перевірити)» never reaches a printed form. It flags a norm or layout not yet
//! checked against the primary source («Закон»). The mark stays in the code, the metadata,
//! on-screen reports and the help, but a form signed by the head and handed to an employee,
//! counterparty or tax office must carry no developer remarks. [`crate::render`] strips it from
//! every text of a form's data, which covers every template of every module in one place; the test
//! that prints all forms of the demo year (`server` tests,
//! `every_print_form_prints_on_the_demo_year`) checks the PDFs. Texts for the accountant spell it
//! out, «(норму ще звіряємо)», «(абзац ще звіряємо)»…, and [`WORDED`] is stripped the same way.

use serde_json::Value;

const MARK: &str = "перевірити";

/// The mark spelled out, as texts for the accountant say it (term `perevirity` in the glossary).
const WORDED: [&str; 6] = [
    "норму ще звіряємо",
    "застосовність норми ще звіряємо",
    "абзац ще звіряємо",
    "пункт ще звіряємо",
    "редакцію ще звіряємо",
    "тлумачення ще звіряємо",
];

/// Strips the mark from every text in `v`.
pub fn strip_unverified(v: &mut Value) {
    match v {
        Value::String(s) => {
            if s.to_lowercase().contains(MARK) || s.contains("ще звіряємо") {
                *s = strip_text(s);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_unverified),
        Value::Object(map) => map.values_mut().for_each(strip_unverified),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// Removes the mark from a text. A parenthesis that is the mark («(перевірити)», «(перевірити
/// статтю)») is dropped with the space before it. A mark that closes a parenthesis («(…,
/// перевірити)», «(… — перевірити)») is removed from it, and so is Markdown bold around the mark.
/// Other words are unchanged.
pub fn strip_text(s: &str) -> String {
    let mut out = s.to_string();
    for w in WORDED {
        out = out.replace(&format!("({w}"), &format!("({MARK}"));
        for sep in ["; ", ", "] {
            out = out.replace(&format!("{sep}{w})"), &format!("{sep}{MARK})"));
        }
    }
    out = out.replace("**(перевірити)**", "(перевірити)");
    out = out.replace("**перевірити**", "перевірити");
    // The mark closing a parenthesis.
    for sep in [", ", "; ", " — ", " - "] {
        for word in [MARK, "Перевірити"] {
            out = out.replace(&format!("{sep}{word})"), ")");
        }
    }
    // A parenthesis that is the mark.
    let mut result = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some((head, after)) = find_mark_paren(rest).and_then(|i| rest.split_at_checked(i)) {
        result.push_str(head.trim_end_matches([' ', '\u{a0}']));
        // saturate: if the mark's parenthesis is never closed, the rest of the text is dropped
        rest = after.split_once(')').map_or("", |(_, tail)| tail);
    }
    result.push_str(rest);
    result
}

/// The position of «(перевірити» (any case of the first letter) in `s`.
fn find_mark_paren(s: &str) -> Option<usize> {
    [format!("({MARK}"), "(Перевірити".to_string()]
        .iter()
        .filter_map(|m| s.find(m.as_str()))
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_mark_goes_with_its_parenthesis_and_space() {
        assert_eq!(
            strip_text("Довільна форма (ст. 9 Закону № 996-XIV, ДСТУ 4163:2020) (перевірити)"),
            "Довільна форма (ст. 9 Закону № 996-XIV, ДСТУ 4163:2020)"
        );
        assert_eq!(
            strip_text("ст. 24 (перевірити статтю); ст. 41"),
            "ст. 24; ст. 41"
        );
        assert_eq!(
            strip_text("НП(С)БО 26 п. 4 (поточні виплати — витрати періоду, перевірити)"),
            "НП(С)БО 26 п. 4 (поточні виплати — витрати періоду)"
        );
        assert_eq!(strip_text("норма **(перевірити)**"), "норма");
        assert_eq!(strip_text("Перевірте суму"), "Перевірте суму");
    }

    #[test]
    fn the_mark_in_words_goes_too() {
        assert_eq!(
            strip_text("КЗпП, ст. 108 (норму ще звіряємо); ст. 41 (абзац ще звіряємо)"),
            "КЗпП, ст. 108; ст. 41"
        );
        assert_eq!(
            strip_text("НП(С)БО 26 п. 4 (поточні виплати; норму ще звіряємо)"),
            "НП(С)БО 26 п. 4 (поточні виплати)"
        );
        assert_eq!(
            strip_text("НП(С)БО 9 (норму ще звіряємо: прямої норми немає)"),
            "НП(С)БО 9"
        );
        let mut v = Value::String("ЦКУ ст. 953 (норму ще звіряємо)".into());
        strip_unverified(&mut v);
        assert_eq!(v, Value::String("ЦКУ ст. 953".into()));
    }

    #[test]
    fn every_text_of_the_data_is_cleaned() {
        let mut v = json!({"subtitle": "Довільна форма (перевірити)", "rows": [["ПДФО (перевірити)", 1]], "n": 2});
        strip_unverified(&mut v);
        assert_eq!(
            v,
            json!({"subtitle": "Довільна форма", "rows": [["ПДФО", 1]], "n": 2})
        );
    }
}
