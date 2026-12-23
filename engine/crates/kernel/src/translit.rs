//! Ukrainian to Latin transliteration by the official table of the Cabinet of Ministers (постанова
//! КМУ від 27.01.2010 № 55 «Про впорядкування транслітерації українського алфавіту латиницею»,
//! <https://zakon.rada.gov.ua/laws/show/55-2010-п>). Used for names of people and organizations
//! printed in English when the card has no English name.
//!
//! The table: Є, Ї, Й, Ю, Я are `Ye`, `Yi`, `Y`, `Yu`, `Ya` at the beginning of a word and `ie`,
//! `i`, `i`, `iu`, `ia` elsewhere; «зг» is `zgh` (to tell it from «ж»); the soft sign and the
//! apostrophe are not rendered. A word written in capitals («КРАВЕЦЬ») stays in capitals
//! («KRAVETS»). Other characters are kept as they are.

/// `text` in Latin letters: `latin("Андрій КРАВЕЦЬ")` → `Andrii KRAVETS`.
pub fn latin(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (i, &c) in chars.iter().enumerate() {
        let lower = to_lower(c);
        let prev = i.checked_sub(1).map(|j| chars[j]);
        // An apostrophe inside a word is not a word boundary («Знам'янка» — «Znamianka»).
        let start = chars[..i]
            .iter()
            .rev()
            .find(|p| !is_apostrophe(**p))
            .is_none_or(|p| !is_letter(*p));
        let next = chars.get(i + 1).copied();
        let latin: &str = match lower {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            // «зг» — «zgh»
            'г' if prev.is_some_and(|p| to_lower(p) == 'з') => "gh",
            'г' => "h",
            'ґ' => "g",
            'д' => "d",
            'е' => "e",
            'є' if start => "ye",
            'є' => "ie",
            'ж' => "zh",
            'з' => "z",
            'и' => "y",
            'і' => "i",
            'ї' if start => "yi",
            'ї' => "i",
            'й' if start => "y",
            'й' => "i",
            'к' => "k",
            'л' => "l",
            'м' => "m",
            'н' => "n",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'у' => "u",
            'ф' => "f",
            'х' => "kh",
            'ц' => "ts",
            'ч' => "ch",
            'ш' => "sh",
            'щ' => "shch",
            'ь' => "",
            'ю' if start => "yu",
            'ю' => "iu",
            'я' if start => "ya",
            'я' => "ia",
            // The apostrophe inside a word is not rendered.
            '\'' | '’' | 'ʼ' if prev.is_some_and(is_letter) && next.is_some_and(is_letter) => "",
            _ => {
                out.push(c);
                continue;
            }
        };
        if lower == c {
            out.push_str(latin);
        } else if word_in_capitals(&chars, i) {
            out.push_str(&latin.to_uppercase());
        } else {
            let mut it = latin.chars();
            if let Some(first) = it.next() {
                out.extend(first.to_uppercase());
                out.push_str(it.as_str());
            }
        }
    }
    out
}

/// Organizational and legal forms in English (КОПФГ, ДК 002:2004; the English names are those of
/// the Unified State Register's English extracts, unverified): the full form first, then its
/// abbreviation. Longer forms come before the forms they contain.
const LEGAL_FORMS_EN: &[(&str, &str)] = &[
    (
        "товариство з обмеженою відповідальністю",
        "Limited Liability Company",
    ),
    (
        "товариство з додатковою відповідальністю",
        "Additional Liability Company",
    ),
    (
        "приватне акціонерне товариство",
        "Private Joint Stock Company",
    ),
    (
        "публічне акціонерне товариство",
        "Public Joint Stock Company",
    ),
    ("акціонерне товариство", "Joint Stock Company"),
    ("приватне підприємство", "Private Enterprise"),
    ("державне підприємство", "State Enterprise"),
    ("комунальне підприємство", "Municipal Enterprise"),
    ("фізична особа — підприємець", "Individual Entrepreneur"),
    ("фізична особа - підприємець", "Individual Entrepreneur"),
    ("фізична особа-підприємець", "Individual Entrepreneur"),
    ("повне товариство", "General Partnership"),
    ("командитне товариство", "Limited Partnership"),
    ("громадська організація", "Public Organization"),
    ("благодійна організація", "Charitable Organization"),
    ("ПрАТ", "PrJSC"),
    ("ПАТ", "PJSC"),
    ("ТОВ", "LLC"),
    ("ТДВ", "ALC"),
    ("ПП", "PE"),
    ("АТ", "JSC"),
    ("ДП", "SE"),
    ("КП", "ME"),
    ("ФОП", "Individual Entrepreneur"),
];

/// An organization's name in English letters when its card has no English name: the legal form is
/// translated, the rest is transliterated (постанова КМУ № 55). «ТОВАРИСТВО З ОБМЕЖЕНОЮ
/// ВІДПОВІДАЛЬНІСТЮ «ПІКСЕЛЬ ЛАБ»» → «LIMITED LIABILITY COMPANY «PIKSEL LAB»», «ТОВ «Приклад Софт»»
/// → «LLC «Pryklad Soft»» (the form is not transliterated into «TOVARYSTVO Z OBMEZHENOIU
/// VIDPOVIDALNISTIU»). A form written in capitals stays in capitals; an abbreviation counts only as
/// a whole word.
pub fn latin_organization(name: &str) -> String {
    for (uk, en) in LEGAL_FORMS_EN {
        let abbreviation = uk.chars().any(char::is_uppercase);
        let found = if abbreviation {
            find_word(name, uk)
        } else {
            find_ignoring_case(name, uk)
        };
        let Some((from, to)) = found else { continue };
        // Both finders give boundaries of characters of `name`.
        let (Some(head), Some(form), Some(tail)) =
            (name.get(..from), name.get(from..to), name.get(to..))
        else {
            continue;
        };
        let capitals = !abbreviation
            && form
                .chars()
                .filter(|c| c.is_alphabetic())
                .all(char::is_uppercase);
        let en = if capitals {
            en.to_uppercase()
        } else {
            (*en).to_string()
        };
        return format!("{}{en}{}", latin(head), latin(tail));
    }
    latin(name)
}

/// The byte range in `text` of the first occurrence of the lower-case `phrase`, ignoring the letter
/// case of `text`. The range refers to `text` itself, so a letter whose lower case is longer in
/// bytes («İ» → «i̇») does not shift it, unlike a position found in `text.to_lowercase()`.
fn find_ignoring_case(text: &str, phrase: &str) -> Option<(usize, usize)> {
    text.char_indices().find_map(|(from, _)| {
        let mut want = phrase.chars().peekable();
        for (i, c) in text.get(from..)?.char_indices() {
            for lower in c.to_lowercase() {
                if want.next() != Some(lower) {
                    return None;
                }
            }
            if want.peek().is_none() {
                return Some((from, from + i + c.len_utf8()));
            }
        }
        None
    })
}

/// The byte range of `word` in `text` as a whole word.
fn find_word(text: &str, word: &str) -> Option<(usize, usize)> {
    text.match_indices(word).find_map(|(from, found)| {
        let to = from + found.len();
        // A match starts and ends on character boundaries, so `get` always returns the text.
        let before = text
            .get(..from)
            .and_then(|s| s.chars().next_back())
            .is_none_or(|c| !is_letter(c));
        let after = text
            .get(to..)
            .and_then(|s| s.chars().next())
            .is_none_or(|c| !is_letter(c));
        (before && after).then_some((from, to))
    })
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '’' | 'ʼ')
}

fn is_letter(c: char) -> bool {
    c.is_alphabetic()
}

fn to_lower(c: char) -> char {
    // saturate: a letter without a lower case keeps itself
    c.to_lowercase().next().unwrap_or(c)
}

/// Whether the capital letter at `i` belongs to a word written in capitals: a neighbouring
/// letter is a capital too (the next one, else the previous one).
fn word_in_capitals(chars: &[char], i: usize) -> bool {
    let neighbour = chars
        .get(i + 1)
        .copied()
        .filter(|c| is_letter(*c) && to_lower(*c) != 'ь')
        .or_else(|| i.checked_sub(1).map(|j| chars[j]).filter(|c| is_letter(*c)));
    neighbour.is_some_and(char::is_uppercase)
}

#[cfg(test)]
mod tests {
    use super::{latin, latin_organization};

    #[test]
    fn the_legal_form_in_english() {
        assert_eq!(
            latin_organization("ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ «ПІКСЕЛЬ ЛАБ»"),
            "LIMITED LIABILITY COMPANY «PIKSEL LAB»"
        );
        assert_eq!(
            latin_organization("Товариство з обмеженою відповідальністю «Код і Крапка»"),
            "Limited Liability Company «Kod i Krapka»"
        );
        assert_eq!(
            latin_organization("ТОВ «Приклад Софт»"),
            "LLC «Pryklad Soft»"
        );
        assert_eq!(
            latin_organization("Приватне акціонерне товариство «Обрій»"),
            "Private Joint Stock Company «Obrii»"
        );
        assert_eq!(latin_organization("ПрАТ «Обрій»"), "PrJSC «Obrii»");
        assert_eq!(
            latin_organization("Фізична особа — підприємець Бондар Олена"),
            "Individual Entrepreneur Bondar Olena"
        );
        // An abbreviation only as a whole word: «ПП» inside «ППК» is no form.
        assert_eq!(latin_organization("ППК «Ліс»"), "PPK «Lis»");
        assert_eq!(
            latin_organization("Fabrikam Digital Ltd"),
            "Fabrikam Digital Ltd"
        );
    }

    /// A letter before the legal form whose lower case is longer in bytes (the Turkish «İ» → «i̇»,
    /// the Kelvin sign «K» → «k»). The form must be located in the name itself, not in its lower
    /// case; otherwise the name would be cut in the middle of a letter, which panics.
    #[test]
    fn a_letter_that_changes_its_length_in_lower_case() {
        assert_eq!(
            latin_organization("İ Товариство з обмеженою відповідальністю «Обрій»"),
            "İ Limited Liability Company «Obrii»"
        );
        assert_eq!(
            latin_organization("\u{212a}2 Приватне підприємство «Обрій»"),
            "\u{212a}2 Private Enterprise «Obrii»"
        );
    }

    /// The examples from the table in постанова КМУ № 55.
    #[test]
    fn the_examples_of_the_official_table() {
        for (uk, en) in [
            ("Алушта", "Alushta"),
            ("Борщагівка", "Borshchahivka"),
            ("Вишгород", "Vyshhorod"),
            ("Гадяч", "Hadiach"),
            ("Ґорґани", "Gorgany"),
            ("Дон", "Don"),
            ("Рівне", "Rivne"),
            ("Єнакієве", "Yenakiieve"),
            ("Наталія", "Nataliia"),
            ("Житомир", "Zhytomyr"),
            ("Запоріжжя", "Zaporizhzhia"),
            ("Медвин", "Medvyn"),
            ("Іршава", "Irshava"),
            ("Їжакевич", "Yizhakevych"),
            ("Кадиївка", "Kadyivka"),
            ("Йосипівка", "Yosypivka"),
            ("Стрий", "Stryi"),
            ("Київ", "Kyiv"),
            ("Харків", "Kharkiv"),
            ("Біла Церква", "Bila Tserkva"),
            ("Чернівці", "Chernivtsi"),
            ("Шостка", "Shostka"),
            ("Гоща", "Hoshcha"),
            ("Юрій", "Yurii"),
            ("Корюківка", "Koriukivka"),
            ("Яготин", "Yahotyn"),
            ("Ічня", "Ichnia"),
            ("Згорани", "Zghorany"),
            ("Розгон", "Rozghon"),
            ("Знам'янка", "Znamianka"),
            ("Феодосія", "Feodosiia"),
        ] {
            assert_eq!(latin(uk), en, "{uk}");
        }
    }

    #[test]
    fn names_for_signatures_keep_the_capitals() {
        assert_eq!(latin("Андрій КРАВЕЦЬ"), "Andrii KRAVETS");
        assert_eq!(latin("Олена ЩУР"), "Olena SHCHUR");
        assert_eq!(latin("ТОВ «Приклад Софт»"), "TOV «Pryklad Soft»");
        assert_eq!(latin("Fabrikam Digital Ltd"), "Fabrikam Digital Ltd");
        assert_eq!(latin(""), "");
    }
}
