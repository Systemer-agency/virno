//! Name helpers: the parts of a full name and the person behind an entrepreneur. The name printed
//! under a signature is [`kernel::SignatoryName`].

/// Splits a full name written «Прізвище Ім'я По батькові» into its parts.
pub fn split_full_name(full: &str) -> (String, String, String) {
    let mut words = full.split_whitespace();
    // saturate: a name with fewer words leaves this part blank
    let last = words.next().unwrap_or_default().to_string();
    // saturate: a name with fewer words leaves this part blank
    let first = words.next().unwrap_or_default().to_string();
    let middle = words.collect::<Vec<_>>().join(" ");
    (last, first, middle)
}

/// Builds the [`PersonName`](kernel::PersonName) from «Прізвище Ім'я По батькові» by words
/// ([`split_full_name`]: the first word, the second, the rest), not from «Власне ім'я ПРІЗВИЩЕ»
/// (`PersonName::parse_text` tells the two apart; a card names the person in the first order).
pub fn person_name_of_full(full: &str) -> kernel::PersonName {
    let (last, first, middle) = split_full_name(full);
    kernel::PersonName::new(&last, &first, &middle)
}

/// The entrepreneur's own name, taken from the organization name by removing the organizational
/// form in front («ФОП», «Фізична особа — підприємець», «Фізична особа-підприємець», any dash or
/// case). A name without such a prefix is returned as is. ФОП forms name the person («прізвище,
/// ім'я, по батькові» of the payer).
pub fn entrepreneur_person(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    // saturate: a name with fewer words leaves this part blank
    let low = |i: usize| words.get(i).map(|w| w.to_lowercase()).unwrap_or_default();
    let dash = |w: &str| matches!(w, "-" | "—" | "–" | "‑");
    let skip = if low(0) == "фоп" {
        1
    } else if low(0) == "фізична" {
        let w1 = low(1);
        if w1.starts_with("особа") && w1.len() > "особа".len() {
            // «особа-підприємець», «особа—підприємець»
            2
        } else if w1 == "особа" && dash(&low(2)) && low(3) == "підприємець" {
            4
        } else if w1 == "особа" && low(2) == "підприємець" {
            3
        } else if w1 == "особа" && low(2).starts_with(['-', '—', '–']) {
            // «особа -підприємець»
            3
        } else {
            0
        }
    } else {
        0
    };
    if skip == 0 || skip >= words.len() {
        return name.trim().to_string();
    }
    words[skip..].join(" ")
}

/// Whether a name is already written for a signature, «Власне ім'я ПРІЗВИЩЕ»: at least two words,
/// and the signature [`kernel::SignatoryName::of`] composes from it is the name itself. This is the
/// only rule of the format, so the card never accepts as a signature a name that the forms print
/// differently («ОЛЕГ БОНДАРЕНКО» → «Бондаренко ОЛЕГ»).
pub(super) fn official_name_ok(name: &str) -> bool {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.len() >= 2 && kernel::SignatoryName::of(name).as_str() == words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(
            split_full_name("Бондаренко Олег Іванович"),
            ("Бондаренко".into(), "Олег".into(), "Іванович".into())
        );
        assert!(official_name_ok("Олег БОНДАРЕНКО"));
        assert!(official_name_ok("Анна-Марія Д'ЯЧЕНКО-КОВАЛЬ"));
        assert!(!official_name_ok("Олег Бондаренко"));
        assert!(!official_name_ok("БОНДАРЕНКО"));
        // Capitals alone: the forms read the first word as the surname.
        assert!(!official_name_ok("ОЛЕГ БОНДАРЕНКО"));
        assert!(official_name_ok("  Олег   БОНДАРЕНКО "));
    }

    /// The person name of a ФОП comes without the organizational form.
    #[test]
    fn the_person_of_an_entrepreneur() {
        let p = "Ковальчук Марина Петрівна";
        for name in [
            "Фізична особа — підприємець Ковальчук Марина Петрівна",
            "Фізична особа-підприємець Ковальчук Марина Петрівна",
            "ФІЗИЧНА ОСОБА-ПІДПРИЄМЕЦЬ Ковальчук Марина Петрівна",
            "Фізична особа - підприємець Ковальчук Марина Петрівна",
            "ФОП Ковальчук Марина Петрівна",
            "Ковальчук Марина Петрівна",
        ] {
            assert_eq!(entrepreneur_person(name), p, "{name}");
        }
        assert_eq!(entrepreneur_person("ФОП"), "ФОП");
        assert_eq!(entrepreneur_person("Фізична культура"), "Фізична культура");
    }
}
