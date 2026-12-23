//! The word matching of `api.search`: how the words of an accountant's question («Який у мене дохід
//! з початку року для ліміту єдиного податку?») match the words of the API description (labels,
//! summaries, keywords, codes). There is no dictionary and no external dependency, only a few rules
//! that give the same answer every time:
//!
//! * both sides are folded by [`kernel::search::fold`] (case, the apostrophe variant) and split
//!   into words at anything that is not a letter, a digit or an apostrophe;
//! * query words that do not name a thing are dropped ([`STOP_WORDS`]: «скільки», «який», «зараз»,
//!   «нам» …), as are numbers and month names: they are the data of the question (`361`,
//!   «жовтень»), not words of the API;
//! * an accountant's abbreviations become words of the labels ([`ABBREVIATIONS`]: «ПН» is
//!   «податкова накладна»); other words shorter than 3 letters are dropped;
//! * a query word matches a description word ([`word_match`]) when it is the same word
//!   ([`Match::Same`]) or another form of it ([`Match::Form`]): the beginning of the word typed in
//!   part (≥ 3 letters); a common beginning at least as long as the shorter word minus 2 letters
//!   and at least 4 letters («рахунку» matches «рахунок», «відпустку» matches «відпустка»); the
//!   same stem after one of the endings of [`ENDINGS`] («касі» matches «каса»); and the і/о
//!   alternation in the last syllable («дохід» matches «доходу»).

/// Words of a question that name nothing in the API.
pub const STOP_WORDS: &[&str] = &[
    "скільки",
    "який",
    "яка",
    "яке",
    "які",
    "якого",
    "якої",
    "яких",
    "якому",
    "якій",
    "якими",
    "яку",
    "якою",
    "чий",
    "чому",
    "чи",
    "що",
    "як",
    "де",
    "коли",
    "хто",
    "кому",
    "кого",
    "мені",
    "мене",
    "мій",
    "моя",
    "моє",
    "мої",
    "нам",
    "нас",
    "наш",
    "наша",
    "наше",
    "наші",
    "нашому",
    "нашим",
    "нашій",
    "ми",
    "ви",
    "вам",
    "вас",
    "ваш",
    "він",
    "вона",
    "воно",
    "вони",
    "їх",
    "його",
    "її",
    "зараз",
    "вже",
    "ще",
    "саме",
    "усі",
    "всі",
    "усе",
    "все",
    "весь",
    "всього",
    "усього",
    "разом",
    "від",
    "для",
    "про",
    "при",
    "без",
    "через",
    "після",
    "перед",
    "до",
    "за",
    "на",
    "по",
    "під",
    "над",
    "між",
    "із",
    "зі",
    "та",
    "або",
    "але",
    "теж",
    "також",
    "це",
    "цей",
    "ця",
    "ці",
    "той",
    "треба",
    "потрібно",
    "можна",
    "є",
    "був",
    "була",
    "було",
    "були",
    "буде",
    "дай",
    "покажи",
    "скажи",
    "будь",
    "ласка",
    "року",
    "році",
    "взяли",
    "отримали",
];

/// The beginnings of month names: a month is part of the question's data («за жовтень»).
const MONTHS: &[&str] = &[
    "січ",
    "лют",
    "берез",
    "квіт",
    "травн",
    "травен",
    "черв",
    "лип",
    "серп",
    "верес",
    "жовт",
    "листопад",
    "груд",
];

/// Abbreviations an accountant types instead of the words of the labels.
pub const ABBREVIATIONS: &[(&str, &str)] = &[
    ("пн", "податкова накладна"),
    ("рк", "розрахунок коригування"),
    ("осв", "оборотно-сальдова відомість"),
    ("оз", "основні засоби"),
    ("нма", "нематеріальні активи"),
    ("тмц", "товари"),
    ("зп", "зарплата"),
];

/// Endings of Ukrainian nouns and adjectives, the longest first: «каса», «касі», «касою» have
/// the stem «кас».
pub const ENDINGS: &[&str] = &[
    "ами", "ями", "ові", "еві", "ого", "ому", "ими", "ах", "ях", "ам", "ям", "ом", "ем", "ою",
    "ею", "ів", "їв", "ий", "ій", "ої", "ей", "им", "их", "а", "я", "о", "е", "і", "и", "у", "ю",
    "ь", "й",
];

const VOWELS: &str = "аеєиіїоуюяaeiouy";

/// How a word of the query meets a word of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Match {
    No,
    /// Another form of the word or its beginning.
    Form,
    /// The same word.
    Same,
}

/// The words of a text as the search compares them: folded, cut by everything but letters,
/// digits and the apostrophe; `fopLimit` and `fop_limit` give `fop`, `limit`.
pub fn words(text: &str) -> Vec<String> {
    let mut spaced = String::with_capacity(text.len() + 8);
    let mut prev_lower = false;
    for c in text.chars() {
        if c.is_uppercase() && prev_lower {
            spaced.push(' ');
        }
        prev_lower = c.is_lowercase();
        spaced.push(c);
    }
    kernel::search::fold(&spaced)
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// The words of a query that the search looks for: without [`STOP_WORDS`], numbers and months,
/// abbreviations spelt out, each word once.
pub fn query_words(query: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let add = |w: String, out: &mut Vec<String>| {
        if !out.contains(&w) {
            out.push(w);
        }
    };
    for w in words(query) {
        if STOP_WORDS.contains(&w.as_str())
            || w.chars().all(|c| c.is_ascii_digit())
            || MONTHS.iter().any(|m| w.starts_with(m))
        {
            continue;
        }
        if let Some((_, full)) = ABBREVIATIONS.iter().find(|(a, _)| *a == w) {
            for f in words(full) {
                add(f, &mut out);
            }
        } else if w.chars().count() >= 3 {
            add(w, &mut out);
        }
    }
    out
}

fn common_prefix(a: &str, b: &str) -> usize {
    a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count()
}

/// «дохід» → «доход»: the і of the last syllable before its closing consonants as о (the
/// alternation of a closed syllable). Other words as they are.
fn alternate(w: &str) -> String {
    let mut c: Vec<char> = w.chars().collect();
    let Some(i) = c.iter().rposition(|x| VOWELS.contains(*x)) else {
        return w.to_string();
    };
    if i > 0 && i + 1 < c.len() && c[i] == 'і' {
        c[i] = 'о';
    }
    c.into_iter().collect()
}

/// The word without one of [`ENDINGS`] (the stem keeps at least 3 letters).
fn stem(w: &str) -> &str {
    ENDINGS
        .iter()
        .find_map(|e| w.strip_suffix(e).filter(|s| s.chars().count() >= 3))
        // saturate: no ending to drop, so the word is its own stem
        .unwrap_or(w)
}

/// Whether the folded word of a query `q` meets the folded word of a text `w` (the rule of the
/// module).
pub fn word_match(q: &str, w: &str) -> Match {
    if q == w {
        return Match::Same;
    }
    let (ql, wl) = (q.chars().count(), w.chars().count());
    if ql >= 3 && w.starts_with(q) {
        return Match::Form;
    }
    if ql >= 4 && wl >= 4 {
        let need = 4.max(ql.min(wl) - 2);
        if common_prefix(q, w) >= need
            || common_prefix(&alternate(q), &alternate(w)) >= need
            || stem(q) == stem(w)
        {
            return Match::Form;
        }
    }
    Match::No
}

/// Whether query word `q` is the word `w` or a close form of it, stricter than [`word_match`]: the
/// same word, its beginning (at least three letters), or a word of about the same length (two
/// letters more or fewer) that differs only in its last two letters, also allowing the і / о
/// alternation of a closed syllable («премії» matches «премія», «собівартість» matches
/// «собівартості»; «платіжка» is not «плата»). This is the rule of the client's search
/// (`searchSameWord` of `search_text.dart`): an `api.search` hit whose every word matches this way
/// is [`super::discovery::SearchItem::whole`].
pub fn close_match(q: &str, w: &str) -> bool {
    if q == w {
        return true;
    }
    let (ql, wl) = (q.chars().count(), w.chars().count());
    if ql >= 3 && w.starts_with(q) {
        return true;
    }
    if ql < 4 || wl < 4 || ql.abs_diff(wl) > 2 {
        return false;
    }
    let need = 4.max(ql.max(wl) - 2);
    common_prefix(q, w) >= need || common_prefix(&alternate(q), &alternate(w)) >= need
}

/// The best match of `q` among `words`.
pub fn best_match(q: &str, words: &[String]) -> Match {
    let mut best = Match::No;
    for w in words {
        best = best.max(word_match(q, w));
        if best == Match::Same {
            break;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_of_a_word_meet() {
        for (q, w) in [
            ("доходу", "дохід"),
            ("рахунку", "рахунок"),
            ("рахунку", "рахунків"),
            ("відпустку", "відпустка"),
            ("відпускних", "відпускні"),
            ("оплати", "оплата"),
            ("касі", "каса"),
            ("закрито", "закриття"),
            ("податку", "податкова"),
            ("покупці", "покупців"),
            ("грошей", "гроші"),
            ("ліміту", "ліміт"),
            ("реаліз", "реалізація"),
            ("звірки", "звірка"),
        ] {
            assert_eq!(word_match(q, w), Match::Form, "{q} — {w}");
        }
        assert_eq!(word_match("пдфо", "пдфо"), Match::Same);
    }

    #[test]
    fn close_forms_meet_and_loose_ones_do_not() {
        assert!(close_match("премії", "премія"));
        assert!(close_match("собівартість", "собівартості"));
        assert!(close_match("податкові", "податковий"));
        assert!(close_match("відп", "відпусток"));
        assert!(!close_match("платіжка", "плата"));
        assert!(!close_match("звітдос", "звіт"));
        assert!(!close_match("звітдос", "звіти"));
    }

    #[test]
    fn different_words_do_not_meet() {
        for (q, w) in [
            ("звірки", "звіт"),
            ("рахунку", "розрахунки"),
            ("каса", "касовий"),
            ("акт", "ак"),
            ("доходу", "довідка"),
            ("сальдо", "салон"),
            // Different words with one root: «відпускні» (the pay) is not «відпустка» (the leave),
            // so a recipe's keywords name both.
            ("відпускні", "відпустка"),
        ] {
            assert_eq!(word_match(q, w), Match::No, "{q} — {w}");
        }
    }

    #[test]
    fn a_question_keeps_the_words_that_name_things() {
        assert_eq!(
            query_words("Який у мене дохід з початку 2026 року для ліміту єдиного податку?"),
            ["дохід", "початку", "ліміту", "єдиного", "податку"]
        );
        assert_eq!(
            query_words("Яке сальдо рахунку 361 на 30 вересня?"),
            ["сальдо", "рахунку"]
        );
        assert_eq!(query_words("ПН"), ["податкова", "накладна"]);
        assert_eq!(query_words("Компʼютерне"), ["комп'ютерне"]);
        assert_eq!(
            words("fop.incomeLimit.get"),
            ["fop", "income", "limit", "get"]
        );
        assert_eq!(
            words("report:fop.limit_monitor"),
            ["report", "fop", "limit", "monitor"]
        );
    }
}
