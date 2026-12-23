//! The search of `help.search`: the rules of the search of the help in the client (platform-ux
//! §5.5, `engine/app/lib/features/help/help_search.dart`), over both parts of [`super::library`].
//!
//! * **Words** ([`tokens`]). Lower case, apostrophes dropped, words shorter than two characters
//!   dropped; a word is letters, digits and `_` inside it, so the code of an object
//!   (`sales_invoice`, `trade.sales_invoice` → `trade`, `sales_invoice`) is one word, and digits
//!   joined by dots stay one word (`198.5` of «п. 198.5 ПКУ», `01.03.2026`). The client follows the
//!   same rule (`help_search.dart` `helpTokens`).
//! * **Match.** A query word matches a word of the page that starts with it («накладн» —
//!   «накладна», «накладної»). Every word of the query must match (AND); repeated words count once,
//!   at most [`MAX_WORDS`] different ones.
//! * **Synonyms** (`engine/docs/help/synonyms.yaml`, the words of BAS: «ПН» — «податкова
//!   накладна»): an abbreviation matches itself or every word of its expansion; with the same
//!   weight the abbreviation itself wins, as in the client.
//! * **Weight** of the best place of a word: 10 — the title, 6 — the keywords, 4 — a heading (`##`
//!   and deeper), 1 — the text; the score of a page is the sum over the query words, twice that
//!   where the words of a query of several words stand together. Of equal scores, first the page
//!   with the words together in a heading (the name of a rule: «Залік авансу покупця …»), then
//!   «Можливості програми» before the book, then the page with more headings of the words (the
//!   parts of the book among themselves), then the order of the table of contents.
//! * **Excerpts**: up to three fragments of about 160 characters around the matches, the words that
//!   matched in `**bold**`, each with the heading and the anchor of its section
//!   ([`library::outline`]; `help.page.get {id, anchor}` reads that section alone).
//!
//! **The index** holds no text: every word of every page once, sorted ([`Index::vocabulary`]), and
//! for each page the numbers of its words by place, sorted — a word with a prefix is a range of
//! numbers, a page has it when one of its numbers is in the range. It is built once per process, by
//! the first search (the others wait for it: `OnceLock`); the excerpts are cut from the text of the
//! pages found.

use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, OnceLock};

use regex::Regex;

use super::Heading;
use super::library::{self, Page, PageStatus, Part};

/// The synonyms when `engine/docs/help/synonyms.yaml` is missing: the mandatory abbreviations,
/// the list the client keeps for the same case.
const DEFAULT_SYNONYMS: &[(&str, &str)] = &[
    ("ПН", "податкова накладна"),
    ("РК", "розрахунок коригування"),
    ("ОСВ", "оборотно-сальдова відомість"),
    ("ОЗ", "основні засоби"),
    ("НМА", "нематеріальні активи"),
    ("ЄСВ", "єдиний соціальний внесок"),
    ("ПДФО", "податок на доходи фізичних осіб"),
    ("ВЗ", "військовий збір"),
    ("ЄП", "єдиний податок"),
    ("СЕА", "система електронного адміністрування"),
    ("МД", "митна декларація"),
    ("ЗП", "зарплата"),
];

/// The most different words of a query.
pub const MAX_WORDS: usize = 10;

/// Apostrophe characters (`'`, `ʼ`, `’`, …), which are removed from words.
const APOSTROPHES: &[char] = &['\'', 'ʼ', '’', '‘', '`', '´', 'ʹ', '′'];

/// The words of `text` (see the module).
pub fn tokens(text: &str) -> Vec<String> {
    let lower: Vec<char> = text
        .to_lowercase()
        .chars()
        .filter(|c| !APOSTROPHES.contains(c))
        .collect();
    let mut out = Vec::new();
    let mut word = String::new();
    let mut prev = ' ';
    for (i, &c) in lower.iter().enumerate() {
        // saturate: past the last character counts as a separator
        let next = lower.get(i + 1).copied().unwrap_or(' ');
        let dot_in_number = c == '.' && prev.is_numeric() && next.is_numeric();
        if c.is_alphanumeric() || c == '_' || dot_in_number {
            word.push(c);
        } else {
            finish(&mut word, &mut out);
        }
        prev = c;
    }
    finish(&mut word, &mut out);
    out
}

fn finish(word: &mut String, out: &mut Vec<String>) {
    let w = word.trim_matches('_');
    if w.chars().count() >= 2 {
        out.push(w.to_string());
    }
    word.clear();
}

/// The patterns of [`plain_line`] and of the excerpts.
struct Patterns {
    link: Regex,
    list_mark: Regex,
    emphasis: Regex,
    table_rule: Regex,
    spaces: Regex,
    word: Regex,
}

#[expect(
    clippy::expect_used,
    reason = "constant patterns, compiled by the unit tests of this module"
)]
static RE: LazyLock<Patterns> = LazyLock::new(|| {
    let re = |p: &str| Regex::new(p).expect("a valid pattern");
    Patterns {
        link: re(r"!?\[([^\]]*)\]\([^)]*\)"),
        list_mark: re(r"^\s*(>+|[-*+]|\d+[.)])\s+"),
        // `_` stays: it is a part of the codes (`sales_invoice`), see [`tokens`]
        emphasis: re(r"[*`]+"),
        table_rule: re(r"^\s*\|?\s*:?-{2,}"),
        spaces: re(r"\s+"),
        word: re(r"[\p{L}\p{N}_ʼ’'`]+(?:\.\p{N}+)*"),
    }
});

/// A Markdown line as plain text (the client's `markdownToPlain`, keeping `_`): links become their
/// text, and list, quote and emphasis markers, table rules and pipes and HTML comments are removed.
fn plain_line(line: &str) -> Option<String> {
    let t = line.trim();
    // The line of a part of the book that names its area: the area is in the page title.
    if t.starts_with("Частина книги облікових правил:") {
        return None;
    }
    if RE.table_rule.is_match(line) || (t.starts_with("<!--") && t.ends_with("-->")) {
        return None;
    }
    let line = RE.link.replace_all(line, "$1");
    let line = RE.list_mark.replace(&line, "");
    let line = RE.emphasis.replace_all(&line, "");
    let line = line.replace('|', " ");
    let line = RE.spaces.replace_all(&line, " ");
    let line = line.trim();
    (!line.is_empty()).then(|| line.to_string())
}

/// The lines of a page grouped by section: `(heading, lines)`; the text before the first heading
/// has no heading. A fence line is not text, but the lines inside a fenced block are (as in the
/// client).
fn sections<'a>(markdown: &'a str, outline: &'a [library::Outlined]) -> Vec<Section<'a>> {
    let mut out = vec![Section {
        heading: None,
        lines: Vec::new(),
    }];
    let mut next = outline.iter().peekable();
    for (no, line) in markdown.lines().enumerate() {
        if let Some(o) = next.next_if(|o| o.line == no) {
            out.push(Section {
                heading: Some(&o.heading),
                lines: Vec::new(),
            });
            continue;
        }
        if library::is_fence(line) {
            continue;
        }
        if let Some(last) = out.last_mut() {
            last.lines.push(line);
        }
    }
    out
}

struct Section<'a> {
    heading: Option<&'a Heading>,
    lines: Vec<&'a str>,
}

/// The word numbers of one page by place; each list is sorted and has no repeats.
struct Indexed {
    page: &'static Page,
    /// The place in the tables of contents (ties of the score).
    order: usize,
    title: Vec<u32>,
    keywords: Vec<u32>,
    headings: Vec<u32>,
    /// For each word of [`Indexed::headings`], at the same position: how many headings contain it
    /// (with equal weights, a page with many rules about the word ranks above a page with one).
    heading_hits: Vec<u16>,
    body: Vec<u32>,
}

/// Whether `ids` (sorted) has a number of `[lo, hi)`.
fn has_in(ids: &[u32], (lo, hi): (u32, u32)) -> bool {
    let at = ids.partition_point(|&id| id < lo);
    ids.get(at).is_some_and(|&id| id < hi)
}

impl Indexed {
    /// How many headings have a word of `range`.
    fn heading_hits(&self, (lo, hi): (u32, u32)) -> u32 {
        let from = self.headings.partition_point(|&id| id < lo);
        let to = self.headings.partition_point(|&id| id < hi);
        self.heading_hits
            .get(from..to)
            // saturate: `from..to` are positions of the headings (partition points): never out of range
            .map_or(0, |hits| hits.iter().map(|&h| u32::from(h)).sum())
    }

    /// The weight of the best place where words of `range` occur (0 if none).
    fn score(&self, range: (u32, u32)) -> u32 {
        if has_in(&self.title, range) {
            10
        } else if has_in(&self.keywords, range) {
            6
        } else if has_in(&self.headings, range) {
            4
        } else if has_in(&self.body, range) {
            1
        } else {
            0
        }
    }
}

/// The index (see the module).
struct Index {
    /// Every word of the pages, once, sorted; a page refers to a word by its position here.
    vocabulary: Vec<Box<str>>,
    pages: Vec<Indexed>,
    /// The words of an abbreviation → the words of its expansion, with the text of both.
    synonyms: BTreeMap<String, Synonym>,
}

impl Index {
    /// The numbers `[lo, hi)` of the words that start with `prefix`: they are together, right
    /// where `prefix` would be inserted.
    fn range(&self, prefix: &str) -> (u32, u32) {
        let lo = self.vocabulary.partition_point(|w| &**w < prefix);
        let len = self
            .vocabulary
            .get(lo..)
            // saturate: `lo` is at most the length: an empty rest
            .map_or(0, |rest| rest.partition_point(|w| w.starts_with(prefix)));
        // saturate: the vocabulary has far fewer than 2³² words
        let at = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        (at(lo), at(lo + len))
    }

    /// The numbers of the words that the query word `word` matches: the words that start with it
    /// and its other forms ([`same_word`]: «покупця» — «покупець»), among the words that share its
    /// first letters.
    fn ranges(&self, word: &str) -> Vec<(u32, u32)> {
        let own = self.range(word);
        let mut out = vec![own];
        let letters = word.chars().count();
        if letters < FORM_LETTERS || word.chars().any(|c| c.is_ascii_digit()) {
            return out;
        }
        let need = 4.max(letters - 2);
        let stem: String = word.chars().take(need).collect();
        let (lo, hi) = self.range(&stem);
        for id in lo..hi {
            if (own.0..own.1).contains(&id) {
                continue;
            }
            let candidate = usize::try_from(id)
                // saturate: a number of the vocabulary is a place in it
                .ok()
                .and_then(|i| self.vocabulary.get(i));
            if candidate.is_some_and(|w| same_word(word, w)) {
                match out.last_mut() {
                    Some(last) if last.1 == id && last != &own => last.1 = id + 1,
                    _ => out.push((id, id + 1)),
                }
            }
        }
        out
    }
}

/// A query word of at least this many letters is also searched in its other forms (the common
/// beginning is then at least 5 letters: «покупця» — «покупець»).
const FORM_LETTERS: usize = 7;

/// Whether a word of the text is another form of the query word `query` (the word form rule of
/// `api.search`, `engine::platform::api::openrpc::words::word_match`: a common beginning of the
/// shorter word minus 2 letters, at least 4; one stem after an ending; і/о of the last syllable). A
/// query word shorter than [`FORM_LETTERS`] or with digits (`281`, `q79`) matches only words that
/// start with it: a short word has too short a common beginning («звірки» would match «звірено»).
fn same_word(query: &str, word: &str) -> bool {
    query.chars().count() >= FORM_LETTERS
        && !query.chars().any(|c| c.is_ascii_digit())
        && engine::platform::api::openrpc::words::word_match(query, word)
            != engine::platform::api::openrpc::words::Match::No
}

/// Words → numbers while the index is built; sorted at the end.
#[derive(Default)]
struct Words {
    numbers: HashMap<String, u32>,
}

impl Words {
    fn number(&mut self, word: String) -> u32 {
        // saturate: the vocabulary has far fewer than 2³² words
        let next = u32::try_from(self.numbers.len()).unwrap_or(u32::MAX);
        *self.numbers.entry(word).or_insert(next)
    }

    fn of(&mut self, text: &str) -> Vec<u32> {
        tokens(text).into_iter().map(|w| self.number(w)).collect()
    }
}

fn index() -> &'static Index {
    INDEX.get_or_init(build)
}

static INDEX: OnceLock<Index> = OnceLock::new();

/// Builds the index in the background, once per process ([`super::library::prepare`]); a
/// search meanwhile waits for it, as it would for its own build.
pub fn warm(jobs: &crate::jobs::JobQueue) {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        // saturate: a stopping queue builds nothing, and the first search builds the index itself
        if !jobs.submit(Warm) {
            tracing::debug!("покажчик пошуку довідки не поставлено в чергу");
        }
    });
}

/// The build of the help index, a job of the process queue (`crate::jobs`).
struct Warm;

impl crate::jobs::ServiceJob for Warm {
    fn kind(&self) -> crate::jobs::JobKind {
        crate::jobs::JobKind::Warmup
    }
    fn base(&self) -> Option<String> {
        None
    }
    fn run(&mut self, _env: &crate::jobs::JobEnv<'_>) -> crate::jobs::Progress {
        index();
        crate::jobs::Progress::Done
    }
}

fn build() -> Index {
    let mut words = Words::default();
    // A planned page has no text to find nor to read.
    let mut pages: Vec<Indexed> = library::pages(None)
        .filter(|p| p.status != Some(PageStatus::Planned))
        .enumerate()
        .map(|(order, page)| {
            // The edition the reader gets, made for the index and not kept
            // saturate: a page without text (none here: planned pages are left out) has no words.
            let markdown = page.markdown_once().unwrap_or_default();
            let outline = library::outline(&markdown);
            let mut headings: HashMap<u32, u16> = HashMap::new();
            let mut body = Vec::new();
            for section in sections(&markdown, &outline) {
                // A heading and the code of its rule weigh as a heading, each word once.
                let mut heading = Vec::new();
                if let Some(h) = section.heading.filter(|h| h.level >= 2) {
                    heading.extend(words.of(&h.text));
                }
                for line in section.lines {
                    if let Some(code) = line.strip_prefix(CODE_LINE) {
                        heading.extend(words.of(code));
                    } else if let Some(plain) = plain_line(line) {
                        body.extend(words.of(&plain));
                    }
                }
                heading.sort_unstable();
                heading.dedup();
                for id in heading {
                    let hits = headings.entry(id).or_default();
                    *hits = hits.saturating_add(1);
                }
            }
            let mut headings: Vec<(u32, u16)> = headings.into_iter().collect();
            headings.sort_unstable();
            Indexed {
                page,
                order,
                title: words.of(own_title(page)),
                keywords: words.of(&page.keywords.join(" ")),
                heading_hits: headings.iter().map(|&(_, h)| h).collect(),
                headings: headings.into_iter().map(|(id, _)| id).collect(),
                body,
            }
        })
        .collect();
    // The numbers in the order of the words: a prefix is a range.
    let mut sorted: Vec<(String, u32)> = words.numbers.into_iter().collect();
    sorted.sort_unstable();
    let mut renumber = vec![0_u32; sorted.len()];
    for (new, (_, old)) in sorted.iter().enumerate() {
        // saturate: every old number is below the count (they were assigned in order)
        if let Some(slot) = usize::try_from(*old).ok().and_then(|o| renumber.get_mut(o)) {
            // saturate: the vocabulary has far fewer than 2³² words
            *slot = u32::try_from(new).unwrap_or(u32::MAX);
        }
    }
    let vocabulary = sorted
        .into_iter()
        .map(|(w, _)| w.into_boxed_str())
        .collect();
    let renumbered = |id: u32| -> u32 {
        // saturate: as above
        usize::try_from(id)
            // saturate: every old number is below the count (they were assigned in order)
            .ok()
            .and_then(|i| renumber.get(i))
            .copied()
            // saturate: as above
            .unwrap_or(id)
    };
    for p in &mut pages {
        for ids in [&mut p.title, &mut p.keywords, &mut p.body] {
            for id in ids.iter_mut() {
                *id = renumbered(*id);
            }
            ids.sort_unstable();
            ids.dedup();
            ids.shrink_to_fit();
        }
        // The headings keep their counts in step (each word there once already).
        let mut pairs: Vec<(u32, u16)> = p
            .headings
            .iter()
            .zip(&p.heading_hits)
            .map(|(&id, &h)| (renumbered(id), h))
            .collect();
        pairs.sort_unstable();
        p.headings = pairs.iter().map(|&(id, _)| id).collect();
        p.heading_hits = pairs.into_iter().map(|(_, h)| h).collect();
    }
    Index {
        vocabulary,
        pages,
        synonyms: synonyms(),
    }
}

#[derive(Debug, Clone)]
struct Synonym {
    abbreviation: String,
    expansion: String,
    words: Vec<String>,
    /// The key of the next synonym, set when the expansion is one word that is itself an
    /// abbreviation in the file («ЦПХ: ЦПД», «ЦПД: цивільно-правовий договір»): the query is also
    /// searched by that expansion. Only one step: [`link`] rejects a longer chain or a cycle.
    then: Option<String>,
}

/// Links the synonyms whose expansion is one word that is another key of the file: a former
/// abbreviation leads to the current one and, through it, to its expansion («ЦПХ» → «ЦПД» →
/// «цивільно-правовий договір»). Only one step: a chain of three keys or a cycle («А: Б», «Б: А»)
/// is an error of the file that names the key.
fn link(mut synonyms: BTreeMap<String, Synonym>) -> Result<BTreeMap<String, Synonym>, String> {
    let next_of = |s: &Synonym, all: &BTreeMap<String, Synonym>| -> Option<String> {
        match s.words.as_slice() {
            [w] if all.contains_key(w) => Some(w.clone()),
            _ => None,
        }
    };
    let mut links = Vec::new();
    for (key, s) in &synonyms {
        let Some(next) = next_of(s, &synonyms) else {
            continue;
        };
        if &next == key {
            return Err(format!(
                "синонім «{}» розгортається сам у себе",
                s.abbreviation
            ));
        }
        // The next one must expand into words, not into a third abbreviation (or back).
        if let Some(further) = synonyms.get(&next).and_then(|n| next_of(n, &synonyms)) {
            let what = if &further == key {
                "цикл"
            } else {
                "ланцюжок довший за два кроки"
            };
            return Err(format!(
                "синонім «{}» → «{}» → «{further}»: {what}; дозволено один крок до ключа, що розгортається словами",
                s.abbreviation, s.expansion
            ));
        }
        links.push((key.clone(), next));
    }
    for (key, next) in links {
        if let Some(s) = synonyms.get_mut(&key) {
            s.then = Some(next);
        }
    }
    Ok(synonyms)
}

/// The start of a book rule's code line ([`super::reader`]): the words of that line weigh as a
/// heading.
const CODE_LINE: &str = "Код правила: ";

/// The page title as the search weighs it. In a part brought by a module, a page whose parent is
/// not the first page of the part (a part of a book area) loses the parent's title, which all its
/// sibling pages repeat («Зарплата і кадри — Кадри, частина 1 з 2» → «Кадри, частина 1 з 2»). So a
/// word of the area does not rank all of its parts above the rest.
fn own_title(page: &Page) -> &str {
    page.parent
        .as_deref()
        .and_then(library::page)
        .filter(|area| area.parent.is_some())
        .and_then(|area| {
            page.title
                .strip_prefix(area.title.as_str())
                .and_then(|t| t.strip_prefix(" — "))
        })
        // saturate: a page of the book without the title of its area keeps its title whole
        .unwrap_or(&page.title)
}

/// The synonyms of `engine/docs/help/synonyms.yaml` (abbreviation → expansion), or
/// [`DEFAULT_SYNONYMS`] while there is no such file, linked by [`link`]. A chain error is logged
/// and the file is searched without its chains.
fn synonyms() -> BTreeMap<String, Synonym> {
    let listed: Vec<(String, String)> =
        match super::synonyms().map(|t| serde_yaml::from_str::<BTreeMap<String, String>>(&t)) {
            Some(Ok(map)) => map.into_iter().collect(),
            Some(Err(e)) => {
                tracing::warn!("engine/docs/help/synonyms.yaml не прочитано: {e}");
                Vec::new()
            }
            None => DEFAULT_SYNONYMS
                .iter()
                .map(|(a, e)| ((*a).to_string(), (*e).to_string()))
                .collect(),
        };
    let parsed = parse_synonyms(listed);
    link(parsed.clone()).unwrap_or_else(|e| {
        tracing::warn!("engine/docs/help/synonyms.yaml: {e}");
        parsed
    })
}

/// The alternatives for a word of a query: the word itself and, for an abbreviation, the words of
/// its expansion; for a former abbreviation ([`Synonym::then`]), also the expansion words of the
/// one it leads to («цпх» → «цпд» → «цивільно-правовий договір»).
fn alternatives(w: &str, synonyms: &BTreeMap<String, Synonym>) -> Vec<Vec<String>> {
    let mut all = vec![vec![w.to_string()]];
    if let Some(s) = synonyms.get(w) {
        all.push(s.words.clone());
        if let Some(next) = s.then.as_ref().and_then(|k| synonyms.get(k)) {
            all.push(next.words.clone());
        }
    }
    all
}

/// Builds synonyms from (abbreviation, expansion) pairs, not linked yet.
fn parse_synonyms(listed: Vec<(String, String)>) -> BTreeMap<String, Synonym> {
    listed
        .into_iter()
        .filter_map(|(abbreviation, expansion)| {
            let key = tokens(&abbreviation).join(" ");
            // Only the meaningful words of the expansion: «податок на доходи фізичних осіб» is not
            // searched for «на» (it would match the start of every «належить», «нарахування»).
            let words: Vec<String> = tokens(&expansion)
                .into_iter()
                .filter(|w| !is_stop_word(w))
                .collect();
            (!key.is_empty() && !words.is_empty()).then_some((
                key,
                Synonym {
                    abbreviation,
                    expansion,
                    words,
                    then: None,
                },
            ))
        })
        .collect()
}

/// A page found.
pub struct Hit {
    pub page: &'static Page,
    pub score: u32,
    pub excerpts: Vec<Excerpt>,
}

/// A fragment of the text around a match.
pub struct Excerpt {
    /// The heading of the fragment's section and its anchor; `None` before the first heading.
    pub heading: Option<(String, String)>,
    /// The fragment, the matched words in `**…**`.
    pub text: String,
}

/// What a query found.
pub struct Found {
    /// The words searched for, each once.
    pub words: Vec<String>,
    /// The abbreviations of the query and the expansions they were also searched as.
    pub synonyms: Vec<(String, String)>,
    /// How many pages matched (more than [`Found::hits`] when cut by the limit).
    pub total: usize,
    pub hits: Vec<Hit>,
}

/// Why a query is not searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No word of two letters or digits.
    NoWords,
    /// More than [`MAX_WORDS`] different words.
    TooManyWords,
}

/// The words of a query, each once, in their order; the refusal of a query without words or
/// with too many.
pub fn query_words(query: &str) -> Result<Vec<String>, Refusal> {
    let mut words: Vec<String> = Vec::new();
    for w in tokens(query) {
        if !words.contains(&w) {
            words.push(w);
        }
    }
    // In «повернення від покупця», «від» means nothing on its own and would match the start of
    // «відображається»; a query made only of function words is searched as it is.
    if words.iter().any(|w| !is_stop_word(w)) {
        words.retain(|w| !is_stop_word(w));
    }
    match words.len() {
        0 => Err(Refusal::NoWords),
        n if n > MAX_WORDS => Err(Refusal::TooManyWords),
        _ => Ok(words),
    }
}

/// Whether a query word carries no meaning (a preposition, a pronoun, a question word: the
/// [`engine::platform::api::openrpc::words::STOP_WORDS`] of `api.search`), or is a very short word
/// that only joins the others («на», «по», «та»).
fn is_stop_word(word: &str) -> bool {
    engine::platform::api::openrpc::words::STOP_WORDS.contains(&word)
}

/// One way a query word matches: its words (the word itself or the expansion of an abbreviation);
/// for each of them the vocabulary ranges it matches ([`Index::ranges`]: its own range first, then
/// its other forms); and the phrase that an expansion of several words is looked for as on the
/// page.
type Alternative = (Vec<String>, Vec<Vec<(u32, u32)>>, Option<Regex>);

/// Scores a page for one variant of the query (`groups`: the alternatives of each word). Returns
/// the sum of the best alternative of each word, how many headings have the words, and the words
/// matched; `None` if the page lacks a word. A word in another form weighs half of the word itself
/// (at least 1), so a page with the words as typed goes first.
fn score_page<'a>(
    doc: &Indexed,
    groups: &'a [Vec<Alternative>],
) -> Option<(u32, u32, Vec<Vec<&'a String>>)> {
    let mut total = 0;
    let mut hits = 0;
    let mut used = Vec::new();
    for alternatives in groups {
        // Keep the first best alternative: the word itself before its expansion of the same weight
        // (the client's `sum > best`).
        let mut best: Option<(u32, u32, &Vec<String>)> = None;
        for (ws, ranges, phrase) in alternatives {
            let scores: Vec<u32> = ranges
                .iter()
                .map(|forms| {
                    // saturate: a word has its own range first ([`Index::ranges`])
                    let own = forms.first().map_or(0, |r| doc.score(*r));
                    let other = forms
                        .iter()
                        .skip(1)
                        .map(|r| doc.score(*r))
                        .max()
                        // saturate: a word without other forms has only its own range
                        .unwrap_or(0);
                    own.max(other.div_ceil(2))
                })
                .collect();
            if scores.contains(&0) {
                continue;
            }
            // An expansion of several words is a phrase: where its words are not together
            // («тимчасово» … «непрацездатність»), the page is still found, with a quarter of the
            // weight.
            let apart = phrase.as_ref().is_some_and(|phrase| {
                !doc.page
                    .markdown()
                    .is_some_and(|text| phrase.is_match(&text))
            });
            let sum: u32 = scores.iter().sum();
            let sum = if apart { sum.div_ceil(4) } else { sum };
            if best.is_none_or(|(b, _, _)| sum > b) {
                let in_headings = ranges.iter().flatten().map(|r| doc.heading_hits(*r)).sum();
                best = Some((sum, in_headings, ws));
            }
        }
        let (score, in_headings, ws) = best?;
        total += score;
        hits += in_headings;
        used.push(ws.iter().collect());
    }
    Some((total, hits, used))
}

/// The phrase of the words `ws` («тимчасова непрацездатність»): each the start of a word of the
/// text, next to each other, in their order, in any case.
fn words_phrase(ws: &[String]) -> Option<Regex> {
    let pattern = ws
        .iter()
        .map(|w| format!("{}[\\p{{L}}\\p{{N}}_'’ʼ]*", regex::escape(w)))
        .collect::<Vec<_>>()
        .join("[^\\p{L}\\p{N}]{1,3}");
    // saturate: the words are escaped, so the pattern compiles; a failure only means no phrase
    Regex::new(&format!("(?i)(?:^|[^\\p{{L}}\\p{{N}}_]){pattern}")).ok()
}

/// Whether `heading` begins with the words of the query together (`phrase`, in any of their forms):
/// «Повернення товару: без оплати …» and «Акт звірки не показує …» name their subject, while
/// «Уцінка … без повернення товару» or «Рахунок, акт, накладна й акт звірки …» name it among other
/// things.
fn leads(phrase: &Regex, heading: &str) -> bool {
    phrase
        .find(heading.trim_start())
        .is_some_and(|m| m.start() == 0)
}

/// How many excerpts a page gets.
const EXCERPTS: usize = 3;
/// The length of an excerpt, in characters.
const EXCERPT_CHARS: usize = 160;
/// The context before the first match of an excerpt, in characters.
const EXCERPT_BEFORE: usize = 40;

/// A page found, as [`search`] orders them.
struct Ranked<'i, 'q> {
    doc: &'i Indexed,
    score: u32,
    /// A heading of the page has the words of the query together (compared on equal scores).
    named: bool,
    /// A heading of the page begins with them ([`leads`]; equal scores and `named`).
    leads: bool,
    /// How many headings have the words (equal scores still).
    hits: u32,
    /// For each query word, the words it matched (for the excerpts).
    used: Vec<Vec<&'q String>>,
}

/// Searches `query` in `part` (both when `None`): the `limit` best pages.
pub fn search(query: &str, part: Option<Part>, limit: usize) -> Result<Found, Refusal> {
    let words = query_words(query)?;
    let index = index();
    // The variants of the query: its words and, for a query that is the expansion of an
    // abbreviation («єдиний соціальний внесок»), that abbreviation (`ЄСВ`), which matches itself or
    // the phrase of its expansion. A page gets the score of its best variant; the response names
    // the words of the query as they were.
    let mut variants: Vec<Vec<String>> = vec![words.clone()];
    if let Some((key, _)) = index.synonyms.iter().find(|(_, s)| s.words == words) {
        variants.push(vec![key.clone()]);
    }
    // The alternatives of every word: itself and, for an abbreviation, its expansion. Each is its
    // words, the vocabulary ranges they match and, for an expansion of several words, the phrase it
    // is searched as («тимчасова непрацездатність», not «тимчасово»).
    let variant_groups: Vec<Vec<Vec<Alternative>>> = variants
        .iter()
        .map(|searched| {
            searched
                .iter()
                .map(|w| {
                    alternatives(w, &index.synonyms)
                        .into_iter()
                        .map(|ws| {
                            let ranges = ws.iter().map(|w| index.ranges(w)).collect();
                            let phrase = (ws.len() > 1).then(|| words_phrase(&ws)).flatten();
                            (ws, ranges, phrase)
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    // Both steps of a chain: «ЦПХ → ЦПД», «ЦПД → цивільно-правовий договір».
    let applied = variants
        .iter()
        .flatten()
        .filter_map(|w| index.synonyms.get(w))
        .flat_map(|s| {
            let next = s.then.as_ref().and_then(|k| index.synonyms.get(k));
            std::iter::once(s).chain(next)
        })
        .map(|s| (s.abbreviation.clone(), s.expansion.clone()))
        .fold(Vec::new(), |mut all: Vec<(String, String)>, pair| {
            // «ЦПХ ЦПД» names the second synonym once
            if !all.contains(&pair) {
                all.push(pair);
            }
            all
        });
    let mut matched: Vec<Ranked<'_, '_>> = Vec::new();
    // A long word is matched in its other forms by its start (the two-letter ending cut off).
    let query_phrase = (words.len() > 1)
        .then(|| {
            let starts: Vec<String> = words
                .iter()
                .map(|w| {
                    let n = w.chars().count();
                    if n >= FORM_LETTERS {
                        w.chars().take(n - 2).collect()
                    } else {
                        w.clone()
                    }
                })
                .collect();
            words_phrase(&starts)
        })
        .flatten();
    for doc in index
        .pages
        .iter()
        .filter(|d| part.is_none_or(|p| p == d.page.part))
    {
        // The abbreviation of the query (`МЗП` for «мінімальна заробітна плата») stands for all its
        // words, so its weight is multiplied by their number.
        let best = variant_groups
            .iter()
            .zip(&variants)
            .filter_map(|(groups, searched)| {
                let (total, hits, used) = score_page(doc, groups)?;
                // saturate: a query has a handful of words, never more than u32
                let weight = u32::try_from(words.len() / searched.len().max(1)).unwrap_or(1);
                Some((total.saturating_mul(weight), hits, used))
            })
            .max_by_key(|(total, hits, _)| (*total, *hits));
        if let Some((total, hits, used)) = best {
            // The words of a multi-word query together, in any of their forms («мінімальної
            // заробітної плати»): such a page goes before the pages that have them apart.
            let text = doc.page.markdown();
            let together = query_phrase
                .as_ref()
                .zip(text.as_deref())
                .is_some_and(|(p, text)| p.is_match(text));
            let total = if together {
                total.saturating_mul(2)
            } else {
                total
            };
            // The words together in a heading name a rule or a section («Залік авансу покупця …»
            // for «аванс покупця»): among pages with the same score, the page that names the query
            // goes first. It matters whether it does, not how many times: the parts of a book area
            // hold as many rules as fit, so a count would depend on where the parts happen to split
            //
            // Among those, a page with a heading that begins with the words (the rule on that
            // subject, «Повернення товару: …») goes before the count of headings with the words,
            // for the same reason: that count depends on how many rules merely mentioning the words
            // a part happens to hold (otherwise a part on trade with «Уцінка … без повернення
            // товару» and an export with returns would outnumber the rule on the return of goods).
            let outline = text
                .as_deref()
                .filter(|_| together)
                .map(library::outline)
                // saturate: with no text, or with the words apart, no heading names the query
                .unwrap_or_default();
            let rules = || outline.iter().filter(|o| o.heading.level >= 2);
            let named = query_phrase
                .as_ref()
                .is_some_and(|p| rules().any(|o| p.is_match(&o.heading.text)));
            let leads = query_phrase
                .as_ref()
                .is_some_and(|p| rules().any(|o| self::leads(p, &o.heading.text)));
            matched.push(Ranked {
                doc,
                score: total,
                named,
                leads,
                hits,
                used,
            });
        }
    }
    // A code joined by punctuation («ABC-Q9», `trade/advance-…`) is a phrase: its words stand
    // together in the text, in its order.
    let phrases = phrases(query);
    if !phrases.is_empty() {
        matched.retain(|r| {
            r.doc.page.markdown().is_some_and(|text| {
                let text = text.to_lowercase();
                phrases.iter().all(|p| p.is_match(&text))
            })
        });
    }
    // On equal scores: first the page naming the query in a heading, then «Можливості програми»
    // before the book. The count of headings with the words compares the parts of the book with
    // each other (a part holds dozens of rules, a page of the program a few sections), not a page
    // of the program with a part of the book.
    let program = |r: &Ranked| r.doc.page.part == Part::Features;
    matched.sort_by(|a, b| {
        ranked_before(
            (b.score, b.named, program(b), b.leads, b.hits),
            (a.score, a.named, program(a), a.leads, a.hits),
        )
        .then(a.doc.order.cmp(&b.doc.order))
    });
    let total = matched.len();
    let hits = matched
        .into_iter()
        .take(limit)
        .map(|r| Hit {
            excerpts: excerpts(r.doc.page, &r.used, query_phrase.as_ref()),
            page: r.doc.page,
            score: r.score,
        })
        .collect();
    Ok(Found {
        words,
        synonyms: applied,
        total,
        hits,
    })
}

/// Orders two pages by `(score, named, of the program, leads, headings of the words)`: `b` before
/// `a` is [`Ordering::Less`], so the greater key goes first ([`search`]).
fn ranked_before(
    b: (u32, bool, bool, bool, u32),
    a: (u32, bool, bool, bool, u32),
) -> std::cmp::Ordering {
    b.cmp(&a)
}

/// The phrases of a query. Each piece without spaces that is a code of more than one word (Latin or
/// with digits, joined by `-`, `/`, `.`: «ABC-Q9» is `abc`, `q9`) becomes a pattern of its words
/// next to each other, in their order, each matching the start of a word of the text (lower case).
fn phrases(query: &str) -> Vec<Regex> {
    query
        .split_whitespace()
        .filter_map(|piece| {
            let words = tokens(piece);
            // A code: latin letters or digits («ПН/РК» is two abbreviations, not a code).
            let code = piece.is_ascii() || piece.chars().any(|c| c.is_ascii_digit());
            if words.len() < 2 || !code {
                return None;
            }
            let pattern = words
                .iter()
                .map(|w| format!("{}[\\p{{L}}\\p{{N}}_]*", regex::escape(w)))
                .collect::<Vec<_>>()
                .join("[^\\p{L}\\p{N}]{1,3}");
            // saturate: the words are escaped, so the pattern compiles; a failure only means no
            // phrase condition
            Regex::new(&format!("(?:^|[^\\p{{L}}\\p{{N}}_]){pattern}")).ok()
        })
        .collect()
}

/// Whether a word of the text is one the query matched: it starts with a query word, or is
/// another form of it ([`same_word`], as the index matched it).
fn matches(word: &str, used: &[&String]) -> bool {
    let lower: String = word
        .chars()
        .filter(|c| !APOSTROPHES.contains(c))
        .flat_map(char::to_lowercase)
        .collect();
    let w = lower.trim_matches('_');
    w.chars().count() >= 2
        && used
            .iter()
            .any(|u| w.starts_with(u.as_str()) || same_word(u, w))
}

/// The byte offset `n` (≥ 1) characters before `at` in `text`.
fn back(text: &str, at: usize, n: usize) -> usize {
    text.get(..at)
        .and_then(|t| t.char_indices().rev().nth(n.saturating_sub(1)))
        // saturate: with fewer than `n` characters before `at`, the start of the text
        .map_or(0, |(i, _)| i)
}

/// The byte offset `n` characters after `at` in `text`.
fn forward(text: &str, at: usize, n: usize) -> usize {
    text.get(at..)
        .and_then(|t| t.char_indices().nth(n))
        // saturate: with fewer than `n` characters after `at`, the end of the text
        .map_or(text.len(), |(i, _)| at + i)
}

/// `text[from..to]`, empty outside a boundary of a character.
fn slice(text: &str, from: usize, to: usize) -> &str {
    // saturate: the callers give boundaries of matches and characters; an excerpt never panics
    text.get(from..to).unwrap_or_default()
}

/// A word of the text a query word matched: its place and the query words (bits by their
/// order) it matched.
struct Matched {
    start: usize,
    end: usize,
    groups: u32,
}

/// A bit mask of the query words that `word` matches (`used`: the words of each query word).
fn groups_of(word: &str, used: &[Vec<&String>]) -> u32 {
    used.iter()
        .enumerate()
        .filter(|(_, ws)| matches(word, ws))
        // saturate: at most MAX_WORDS (10) query words — far below 32 bits
        .fold(0, |bits, (k, _)| {
            bits | u32::try_from(k)
                // saturate: at most MAX_WORDS (10) query words — far below 32 bits
                .ok()
                .and_then(|k| 1_u32.checked_shl(k))
                // saturate: as above
                .unwrap_or(0)
        })
}

/// Whether two matches are adjacent and in the order of the query («ABC-Q9» for the query
/// «ABC-Q9»), with only a separator between them.
fn in_order(text: &str, a: &Matched, b: &Matched) -> bool {
    let between = slice(text, a.end, b.start);
    between.chars().count() <= 2
        && !between.chars().any(char::is_alphanumeric)
        && (a.groups << 1) & b.groups != 0
}

/// The best place for an excerpt in a section: the match that starts the fragment with the most
/// different query words (then with words in the order of the query), the first among equals.
/// Returns `(different words, words in order, at)`.
fn best_window(text: &str, found: &[Matched]) -> (u32, u32, usize) {
    let mut best = (0, 0, 0);
    for (k, m) in found.iter().enumerate() {
        let end = forward(text, m.start, EXCERPT_CHARS - EXCERPT_BEFORE);
        let inside: Vec<&Matched> = found
            .get(k..)
            // saturate: `k` is a place in `found`
            .unwrap_or_default()
            .iter()
            .take_while(|o| o.start < end)
            .collect();
        let words = inside
            .iter()
            .fold(0, |bits, o| bits | o.groups)
            .count_ones();
        let ordered = inside
            .windows(2)
            .filter(|w| matches!(w, [a, b] if in_order(text, a, b)))
            .count();
        // saturate: a section of the help has far fewer than 2³² matches
        let ordered = u32::try_from(ordered).unwrap_or(u32::MAX);
        if (words, ordered) > (best.0, best.1) {
            best = (words, ordered, k);
        }
    }
    best
}

/// The excerpts of a page, one per section. The sections with the most different query words come
/// first (then those with the words in the order of the query, then with them in the heading, then
/// in page order), so the first excerpt of «ABC-Q9» is the rule that has this code, not the first
/// section with «TRD». Ahead of all of them come the sections where the words of a multi-word query
/// are together (`phrase`, in any of their forms): for «мінімальна заробітна плата» that is the
/// rule of the minimum wage, not a section with «заробітку».
fn excerpts(page: &Page, used: &[Vec<&String>], phrase: Option<&Regex>) -> Vec<Excerpt> {
    let Some(markdown) = page.markdown() else {
        return Vec::new();
    };
    let outline = library::outline(&markdown);
    // (the phrase, different words, words in order, words of the heading, the heading begins
    // with the phrase, order, heading, text, at)
    let mut candidates = Vec::new();
    for (order, section) in sections(&markdown, &outline).into_iter().enumerate() {
        let text = section
            .lines
            .iter()
            .filter_map(|l| plain_line(l))
            .collect::<Vec<_>>()
            .join(" ");
        let found: Vec<Matched> = RE
            .word
            .find_iter(&text)
            .filter_map(|m| {
                let groups = groups_of(m.as_str(), used);
                (groups != 0).then(|| Matched {
                    start: m.start(),
                    end: m.end(),
                    groups,
                })
            })
            .collect();
        let in_heading = section
            .heading
            .map(|h| {
                RE.word
                    .find_iter(&h.text)
                    .fold(0, |bits, w| bits | groups_of(w.as_str(), used))
                    .count_ones()
            })
            // saturate: a section without a heading has no words of the heading
            .unwrap_or(0);
        if found.is_empty() {
            // The words are only in the heading of the section: the heading is the excerpt (but not
            // the title of the page, which the hit already names); it goes after an excerpt of the
            // text with as many words.
            if let Some(h) = section.heading.filter(|h| in_heading > 0 && h.level > 1) {
                let together = phrase.is_some_and(|p| p.is_match(&h.text));
                candidates.push((
                    together,
                    in_heading,
                    0,
                    0,
                    phrase.is_some_and(|p| leads(p, &h.text)),
                    order,
                    Some(h),
                    h.text.clone(),
                    0,
                ));
            }
            continue;
        }
        let (words, ordered, at) = best_window(&text, &found);
        // saturate: `at` is a place in `found`
        let mut start = found.get(at).map_or(0, |m| m.start);
        let heading_together = section
            .heading
            .is_some_and(|h| phrase.is_some_and(|p| p.is_match(&h.text)));
        let heading_leads = section
            .heading
            .is_some_and(|h| phrase.is_some_and(|p| leads(p, &h.text)));
        let text_at = phrase.and_then(|p| p.find(&text)).map(|m| m.start());
        if let Some(at) = text_at {
            start = at;
        }
        candidates.push((
            heading_together || text_at.is_some(),
            words,
            ordered,
            in_heading,
            heading_leads,
            order,
            section.heading,
            text,
            start,
        ));
    }
    // Among sections equal in all of that, one whose heading begins with the words of the query
    // («Акт звірки не показує …») goes before those that name them among other things («Рахунок,
    // акт, накладна й акт звірки нерезиденту …»), then the order of the page ([`leads`]).
    candidates.sort_by(|a, b| {
        (b.0, b.1, b.2, b.3, b.4)
            .cmp(&(a.0, a.1, a.2, a.3, a.4))
            .then(a.5.cmp(&b.5))
    });
    let flat: Vec<&String> = used.iter().flatten().copied().collect();
    candidates
        .into_iter()
        .take(EXCERPTS)
        .map(|(_, _, _, _, _, _, heading, text, at)| Excerpt {
            heading: heading.map(|h| (h.text.clone(), h.anchor.clone())),
            text: fragment(&text, at, &flat),
        })
        .collect()
}

/// The fragment of `text` around the match at `at`, the matched words in `**…**`.
fn fragment(text: &str, at: usize, used: &[&String]) -> String {
    let mut start = back(text, at, EXCERPT_BEFORE);
    if start > 0 {
        // saturate: with no space before it, the excerpt starts at the beginning of the text
        start = slice(text, 0, start).rfind(' ').map_or(0, |i| i + 1);
    }
    let mut end = forward(text, start, EXCERPT_CHARS);
    if end < text.len()
        && let Some(space) = slice(text, 0, end).rfind(' ')
        && space > at
    {
        end = space;
    }
    let fragment = slice(text, start, end);
    let mut marked = String::new();
    let mut last = 0;
    for w in RE.word.find_iter(fragment) {
        if matches(w.as_str(), used) {
            marked.push_str(slice(fragment, last, w.start()));
            marked.push_str("**");
            marked.push_str(w.as_str());
            marked.push_str("**");
            last = w.end();
        }
    }
    marked.push_str(slice(fragment, last, fragment.len()));
    let prefix = if start > 0 { "…" } else { "" };
    let suffix = if end < text.len() { "…" } else { "" };
    format!("{prefix}{}{suffix}", marked.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_text() {
        assert_eq!(
            tokens("Обов'язкові ПН/РК — 361, а ще ʼзвіт’"),
            vec!["обовязкові", "пн", "рк", "361", "ще", "звіт"]
        );
        // Codes and numbers with dots are one word; emphasis by `_` is not a part of it.
        assert_eq!(
            tokens("trade.sales_invoice, п. 198.5 ПКУ від 01.03.2026, _курсив_, кінець."),
            vec![
                "trade",
                "sales_invoice",
                "198.5",
                "пку",
                "від",
                "01.03.2026",
                "курсив",
                "кінець"
            ]
        );
    }

    #[test]
    fn query_words_once_and_not_too_many() {
        assert_eq!(query_words("пн ПН пн"), Ok(vec!["пн".to_string()]));
        assert_eq!(query_words("а !"), Err(Refusal::NoWords));
        let many = (1..=MAX_WORDS + 1)
            .map(|i| format!("слово{i}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(query_words(&many), Err(Refusal::TooManyWords));
        assert_eq!(query_words(&"по ".repeat(66)).map(|w| w.len()), Ok(1));
    }

    #[test]
    fn markdown_as_text() {
        assert_eq!(
            plain_line("- **Реалізація** — [сторінка](03-sales.md), `код`").as_deref(),
            Some("Реалізація — сторінка, код")
        );
        assert_eq!(
            plain_line("| Документ | `trade.sales_invoice` |").as_deref(),
            Some("Документ trade.sales_invoice")
        );
        assert_eq!(plain_line("|---|:---:|"), None);
        assert_eq!(plain_line("<!-- auto:documents -->"), None);
    }

    #[test]
    fn offsets_by_characters() {
        let t = "абв где";
        assert_eq!(back(t, t.len(), 3), "абв ".len());
        assert_eq!(forward(t, 0, 2), "аб".len());
        assert_eq!(forward(t, 0, 50), t.len());
        assert_eq!(back(t, 4, 50), 0);
    }

    #[test]
    fn ranges_of_numbers() {
        let ids = [2, 5, 9];
        assert!(has_in(&ids, (5, 6)));
        assert!(has_in(&ids, (3, 10)));
        assert!(!has_in(&ids, (6, 9)));
        assert!(!has_in(&ids, (10, 20)));
        assert!(!has_in(&[], (0, 1)));
    }

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(a, e)| ((*a).to_string(), (*e).to_string()))
            .collect()
    }

    /// A former abbreviation leads to the current one and one step further, to its expansion; a
    /// longer chain or a cycle is an error of the file that names the key; the repository's file
    /// links without an error.
    #[test]
    fn a_synonym_leads_one_step_to_another() {
        let linked = link(parse_synonyms(pairs(&[
            ("ЦПХ", "ЦПД"),
            ("ЦПД", "цивільно-правовий договір"),
        ])))
        .unwrap();
        assert_eq!(linked["цпх"].then.as_deref(), Some("цпд"));
        assert_eq!(linked["цпд"].then, None);
        // The words of the full name as the index has them («цивільно», «правовий», «договір»).
        let full = tokens("цивільно-правовий договір");
        assert_eq!(
            alternatives("цпх", &linked),
            vec![
                vec!["цпх".to_string()],
                vec!["цпд".to_string()],
                full.clone()
            ]
        );
        // The current abbreviation gives itself and its expansion.
        assert_eq!(
            alternatives("цпд", &linked),
            vec![vec!["цпд".to_string()], full]
        );
        for (bad, key, what) in [
            (pairs(&[("АА", "ББ"), ("ББ", "АА")]), "АА", "цикл"),
            (
                pairs(&[("АА", "ББ"), ("ББ", "ВВ"), ("ВВ", "слово і ще слово")]),
                "АА",
                "ланцюжок",
            ),
            (pairs(&[("АА", "АА")]), "АА", "сам у себе"),
        ] {
            let e = link(parse_synonyms(bad)).unwrap_err();
            assert!(e.contains(&format!("«{key}»")) && e.contains(what), "{e}");
        }
        let file: BTreeMap<String, String> =
            serde_yaml::from_str(&crate::help::synonyms().unwrap()).unwrap();
        let file = link(parse_synonyms(file.into_iter().collect())).unwrap();
        assert_eq!(file["цпх"].then.as_deref(), Some("цпд"));
    }

    /// «ЦПХ» finds every page that «ЦПД» finds and every page with the full name «цивільно-правовий
    /// договір», through the chain «ЦПХ → ЦПД → цивільно-правовий договір»; the response names both
    /// of its steps.
    #[test]
    fn the_former_abbreviation_finds_the_current_one_and_its_expansion() {
        let ids = |query: &str| -> std::collections::BTreeSet<&'static str> {
            search(query, None, 1000)
                .unwrap()
                .hits
                .iter()
                .map(|h| h.page.id.as_str())
                .collect()
        };
        let former = ids("ЦПХ");
        let current = ids("ЦПД");
        let expansion = ids("цивільно-правовий договір");
        assert!(!current.is_empty() && !expansion.is_empty());
        assert!(
            current.is_subset(&former),
            "{:?}",
            current.difference(&former)
        );
        assert!(
            expansion.is_subset(&former),
            "{:?}",
            expansion.difference(&former)
        );
        let found = search("ЦПХ", None, 1).unwrap();
        let steps: Vec<&str> = found.synonyms.iter().map(|(a, _)| a.as_str()).collect();
        assert_eq!(steps, ["ЦПХ", "ЦПД"]);
    }

    /// The tie-break for a heading that begins with the query: of two pages with the same score
    /// that both name the words together in a heading, the page whose heading begins with them goes
    /// first, even though the other has more headings with the words (that count depends on where
    /// the parts of the book split). A heading begins with the words in any of their forms, not
    /// when it names them among other things.
    #[test]
    fn a_heading_that_begins_with_the_query_goes_first_of_equals() {
        // The phrase of «повернення товару» as `search` makes it: a long word by its start.
        let phrase = words_phrase(&["повернен".to_string(), "товару".to_string()]).unwrap();
        assert!(leads(
            &phrase,
            "Повернення товару: без оплати — РК датою повернення"
        ));
        assert!(leads(&phrase, " «Повернення товару» постачальнику"));
        assert!(!leads(
            &phrase,
            "Уцінка через низьку якість без повернення товару"
        ));
        assert!(!leads(&phrase, "Повернення авансу покупцю"));
        assert!(!leads(&phrase, "Рахунок і повернення товару"));
        // (score, named, of the program, leads, headings of the words)
        let rule = (16, true, false, true, 3);
        let mentions = (16, true, false, false, 12);
        assert_eq!(ranked_before(rule, mentions), std::cmp::Ordering::Greater);
        let mut pages = [mentions, rule];
        pages.sort_by(|a, b| ranked_before(*b, *a));
        assert_eq!(pages, [rule, mentions]);
        // A higher score, a heading with the words together, a page of the program still go before
        // it.
        for over in [(17, false, false, false, 0), (16, true, true, false, 0)] {
            let mut pages = [rule, over];
            pages.sort_by(|a, b| ranked_before(*b, *a));
            assert_eq!(pages, [over, rule]);
        }
        let mut pages = [rule, (16, false, false, false, 40)];
        pages.sort_by(|a, b| ranked_before(*b, *a));
        assert_eq!(pages[0], rule);
    }
}
