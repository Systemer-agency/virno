//! How every text search of the server compares (`catalog.list {search}`, `doc.list {search}`,
//! `meta.accounts {search}`, the change journal, the report builder, `api.search`): letter case is
//! ignored, and so is the way the apostrophe is written.
//!
//! Ukrainian text carries the apostrophe as `ʼ` (U+02BC, the orthographic apostrophe of the
//! spelling rules and of a Ukrainian keyboard layout), `’` (U+2019, inserted by word processors and
//! phones) or the typewriter `'` (U+0027, used in the classifiers: «Комп'ютерне програмування» of
//! КВЕД). An accountant does not see the difference, so «Компʼютерне», «Комп’ютерне» and
//! «Комп'ютерне» find the same items.
//!
//! The client folds its own searches by the same rule (`searchFold`,
//! `engine/app/lib/core/format/search_text.dart`); both sides are tested on the shared examples in
//! `engine/crates/kernel/data/search-fold.json`.
//!
//! In SQL the rule is the function `usearch(text)` (registered by the engine on every connection)
//! compared with [`like_contains`] / [`like_prefix`] under `LIKE … ESCAPE '\'` or with [`fold`]
//! under `=`; `%` and `_` typed by the user are searched literally.

/// Every character used as an apostrophe in Ukrainian text: `'` (U+0027), `ʼ` (U+02BC), `’`
/// (U+2019), `‘` (U+2018), `` ` `` (U+0060), `´` (U+00B4), `ʹ` (U+02B9), `′` (U+2032). The client
/// has the same set, `apostrophes`.
pub const APOSTROPHES: [char; 8] = [
    '\'', '\u{02BC}', '\u{2019}', '\u{2018}', '`', '\u{00B4}', '\u{02B9}', '\u{2032}',
];

/// Folds `text` to the form that searches compare: lower case (Unicode), with every apostrophe of
/// [`APOSTROPHES`] written as `'` (U+0027). Idempotent.
#[must_use]
pub fn fold(text: &str) -> String {
    // Makes a single pass, because SQL calls it for every searched cell of every row (`usearch`).
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\'' | '`' | '\u{02BC}' | '\u{2019}' | '\u{2018}' | '\u{00B4}' | '\u{02B9}'
            | '\u{2032}' => out.push('\''),
            c if c.is_ascii() => out.push(c.to_ascii_lowercase()),
            // A final sigma depends on its neighbours: the whole-text rule of the standard library.
            'Σ' => return text.to_lowercase().replace(APOSTROPHES, "'"),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Whether `text` contains `query` after [`fold`]; every text contains an empty (or blank) query.
#[must_use]
pub fn contains(text: &str, query: &str) -> bool {
    let q = fold(query.trim());
    q.is_empty() || fold(text).contains(&q)
}

/// Whether `text` starts with `query` by [`fold`].
#[must_use]
pub fn starts_with(text: &str, query: &str) -> bool {
    fold(text).starts_with(&fold(query))
}

/// The words of a search query: split at white space, empty pieces dropped. A catalog search finds
/// an item if every word occurs somewhere in its searched texts, so «м. Києві» finds «ГУ ДПС У
/// М.КИЄВІ», although the official name has no space after «М.». Punctuation stays inside a word:
/// «62.01» is one word, as the code is written.
#[must_use]
pub fn words(query: &str) -> Vec<&str> {
    query.split_whitespace().collect()
}

/// Whether every word of `query` ([`words`]) occurs in `text` as a whole word after [`fold`]: there
/// is no letter or digit right before it, nor right after it if the word itself ends with a letter
/// or a digit. «Київ» is a whole word of «М.КИЇВ» but not of «КИЇВСЬКА»; «м.» is one of «У
/// М.КИЄВІ». The apostrophe counts as a letter («об'єкт» does not contain «єкт»). A blank query has
/// no words and matches no text.
#[must_use]
pub fn has_words(text: &str, query: &str) -> bool {
    let text = fold(text);
    let query = fold(query);
    let words = words(&query);
    !words.is_empty() && words.iter().all(|w| has_word(&text, w))
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\''
}

/// Whether the folded `word` occurs in the folded `text` as a whole word ([`has_words`]).
fn has_word(text: &str, word: &str) -> bool {
    let edge_start = word.chars().next().is_some_and(is_word_char);
    let edge_end = word.chars().next_back().is_some_and(is_word_char);
    text.match_indices(word).any(|(at, found)| {
        // A match starts and ends on character boundaries, so `get` always returns the text.
        let before = text.get(..at).and_then(|s| s.chars().next_back());
        let after = text.get(at + found.len()..).and_then(|s| s.chars().next());
        (!edge_start || !before.is_some_and(is_word_char))
            && (!edge_end || !after.is_some_and(is_word_char))
    })
}

/// Escapes `%`, `_` and `\` of a `LIKE` pattern (the escape character is `\`).
#[must_use]
pub fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The pattern of `usearch(column) LIKE ? ESCAPE '\'` that finds `query` anywhere.
#[must_use]
pub fn like_contains(query: &str) -> String {
    format!("%{}%", like_escape(&fold(query)))
}

/// The pattern of `usearch(column) LIKE ? ESCAPE '\'` that finds texts starting with `query`.
#[must_use]
pub fn like_prefix(query: &str) -> String {
    format!("{}%", like_escape(&fold(query)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn every_apostrophe_folds_to_the_typewriter_one() {
        for a in APOSTROPHES {
            assert_eq!(
                fold(&format!("Комп{a}ютерне")),
                "комп'ютерне",
                "U+{:04X}",
                a as u32
            );
        }
        assert!(contains("Комп'ютерне програмування", "КОМПʼЮТЕРНЕ"));
        assert!(contains("ТОВ «Обʼєднання»", "об'єднання"));
        assert!(!contains("Комп'ютерне", "компютерне"));
        assert!(starts_with("Комп’ютерне програмування", "компʼю"));
        assert!(contains("anything", "  "));
    }

    #[test]
    fn whole_words_of_a_search() {
        assert_eq!(words("  м.  Києві "), vec!["м.", "Києві"]);
        // The official name has no space after «М.»
        assert!(has_words("ГОЛОВНЕ УПРАВЛІННЯ ДПС У М.КИЄВІ", "м. Києві"));
        assert!(has_words("М.КИЇВ", "Київ"));
        assert!(!has_words("КИЇВСЬКА", "Київ"));
        assert!(!has_words(
            "ГОЛОВНЕ УПРАВЛІННЯ ДПС У КИЇВСЬКІЙ ОБЛАСТІ",
            "Київ"
        ));
        assert!(has_words("ТОВ «Альфа»", "альфа"));
        assert!(has_words("Агро-Альфа", "АЛЬФА"));
        assert!(!has_words("Альфабет", "альфа"));
        assert!(!has_words("Фарба біла 2100", "100"));
        // The apostrophe is a letter, whichever is typed.
        assert!(has_words("Комп'ютерне програмування", "КОМПʼЮТЕРНЕ"));
        assert!(!has_words("Об'єкт", "єкт"));
        assert!(!has_words("anything", "  "));
    }

    #[test]
    fn like_patterns_take_percent_and_underscore_literally() {
        assert_eq!(like_contains("50%"), "%50\\%%");
        assert_eq!(like_contains("Р_1"), "%р\\_1%");
        assert_eq!(like_prefix("a\\b"), "a\\\\b%");
        assert_eq!(like_prefix("Обʼєкт"), "об'єкт%");
    }

    /// The client and the server fold the same examples
    /// (`engine/app/test/core/format/search_text_test.dart` reads the same file), which is the
    /// contract between them.
    #[test]
    fn shared_examples_of_the_client_and_the_server() {
        let v: serde_json::Value = serde_json::from_str(include_str!("../data/search-fold.json"))
            .expect("engine/crates/kernel/data/search-fold.json is JSON");
        let set: Vec<char> = v["apostrophes"]
            .as_array()
            .expect("apostrophes")
            .iter()
            .filter_map(|a| a.as_str()?.chars().next())
            .collect();
        assert_eq!(set, APOSTROPHES, "the set of the apostrophes");
        let str_of = |e: &serde_json::Value, k: &str| e[k].as_str().expect(k).to_string();
        for e in v["fold"].as_array().expect("fold") {
            assert_eq!(fold(&str_of(e, "text")), str_of(e, "folded"), "{e}");
        }
        for (key, f) in [
            ("contains", contains as fn(&str, &str) -> bool),
            ("startsWith", starts_with),
        ] {
            for e in v[key].as_array().expect(key) {
                let found = e["found"].as_bool().expect("found");
                assert_eq!(
                    f(&str_of(e, "text"), &str_of(e, "query")),
                    found,
                    "{key}: {e}"
                );
            }
        }
    }

    /// One apostrophe, upper or lower case: the variants of one text.
    fn variant(s: &str, pick: &[u8]) -> String {
        s.chars()
            .zip(pick.iter().cycle())
            .map(|(c, p)| {
                if APOSTROPHES.contains(&c) {
                    APOSTROPHES[*p as usize % APOSTROPHES.len()].to_string()
                } else if p % 2 == 0 {
                    c.to_uppercase().collect()
                } else {
                    c.to_lowercase().collect()
                }
            })
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        #[test]
        fn fold_is_idempotent(s in "\\PC{0,40}") {
            let once = fold(&s);
            prop_assert_eq!(fold(&once), once.clone());
        }

        /// The single pass gives the lower case of the standard library with one kind of
        /// apostrophe.
        #[test]
        fn fold_is_lower_case_with_one_apostrophe(s in "\\PC{0,40}|[Σσa-zΑ-Ω 'ʼ’]{0,20}") {
            prop_assert_eq!(fold(&s), s.to_lowercase().replace(APOSTROPHES, "'"));
        }

        /// Texts that differ only in the case of Ukrainian letters and the kind of apostrophe fold
        /// to the same value.
        #[test]
        fn case_and_apostrophe_do_not_matter(
            s in "[а-щьюяґєіїА-ЩЬЮЯҐЄІЇa-zA-Z0-9 '\u{02BC}\u{2019}\u{2018}`\u{00B4}\u{02B9}\u{2032}]{0,30}",
            a in proptest::collection::vec(any::<u8>(), 1..8),
            b in proptest::collection::vec(any::<u8>(), 1..8),
        ) {
            prop_assert_eq!(fold(&variant(&s, &a)), fold(&variant(&s, &b)));
            prop_assert!(contains(&variant(&s, &a), &variant(&s, &b)));
        }

        /// A pattern matches exactly the folded text: nothing the user types acts as a wildcard.
        #[test]
        fn like_escape_keeps_every_character(s in "[a-z%_\\\\]{0,20}") {
            let escaped = like_escape(&s);
            let mut back = String::new();
            let mut chars = escaped.chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    let next = chars.next();
                    prop_assert!(matches!(next, Some('%' | '_' | '\\')));
                    back.extend(next);
                } else {
                    prop_assert!(c != '%' && c != '_');
                    back.push(c);
                }
            }
            prop_assert_eq!(back, s);
        }
    }
}
