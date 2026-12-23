//! The pages the API reads (`help.page.list`, `help.page.get`, `help.search`): the parts of the
//! help. Every page is either embedded into the binary or brought by a module of the build.
//!
//! * [`Part::Features`]: the «Можливості програми» help (`engine/docs/help/`, [`super::index`]).
//!   The id of a page is its `id` (`sales`), as in `GET /help/<id>.md`; the pages that the build's
//!   modules brought ([`super::module_pages`]) belong to this part too.
//! * [`Part::Book`]: the book of accounting rules; the open build has no page of it. A module of
//!   another edition (the Enterprise module of explanations) brings it whole
//!   ([`engine::platform::help_pages::HelpPart`], [`super::module_parts`]) with its ids (`book`,
//!   `book/trade`, `book/trade/trade-1`), its tree and its edition for the program. The help lists,
//!   serves and searches its pages like the pages of «Можливості програми».
//!
//! **What leaves the binary.** A page's text goes out through [`Page::markdown`], which drops the
//! tickets of the program's repository ([`without_tickets`]): the address of a ticket and the
//! mention «issue #N». «[експерт, issue #N](https://github.com/<owner>/<repo>/issues/N#…),
//! 25.11.2026, ABC-Q7» becomes «експерт, 25.11.2026, ABC-Q7»; the code of the question stays. The
//! paths of the accounting scenarios and of the code files stay too: they reveal nothing about
//! anybody.
//!
//! The list of the pages and their titles is read once per process ([`catalog`]): the pages are
//! embedded and do not change while the program runs (a debug build also reads the directories from
//! disk only once). The text is not copied for that: a release build borrows the embedded bytes.

use std::borrow::Cow;
use std::sync::{LazyLock, OnceLock};

use regex::Regex;
use schemars::JsonSchema;
use serde::Serialize;

use engine::platform::help_pages::HelpPart;

use super::{Heading, anchor_of, index, module_page, module_pages, module_parts, parse_page, read};

/// The part of the help a page belongs to.
/// The value of the param `part` (`FEATURES`, `BOOK`) is its code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema, engine::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Part {
    /// «Можливості програми»: what the program does, how to work in it, what to test.
    #[value(code = "FEATURES", label = "Можливості програми")]
    Features,
    /// «Книга облікових правил»: every accounting rule the tests check (entries, balances, reports,
    /// XML) with its norms; a module of another edition brings it, and the open build has none.
    #[value(code = "BOOK", label = "Книга облікових правил")]
    Book,
}

/// A help part brought by a module, as a source of [`Page`] pages.
#[derive(Clone, Copy)]
struct Held(&'static dyn HelpPart);

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HelpPart({})", self.0.code())
    }
}

/// How complete a page of «Можливості програми» is (`status` of its front matter).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PageStatus {
    Ready,
    Partial,
    /// Listed in the table of contents, not written yet: no text.
    Planned,
}

impl PageStatus {
    fn of(status: &str) -> PageStatus {
        match status {
            "planned" => PageStatus::Planned,
            "partial" => PageStatus::Partial,
            _ => PageStatus::Ready,
        }
    }
}

/// A page of either part.
#[derive(Debug, Clone)]
pub struct Page {
    pub id: String,
    pub part: Part,
    pub title: String,
    /// The page's section in the table of contents of «Можливості програми» (`section` of the front
    /// matter); `None` in the book.
    pub section: Option<String>,
    /// The parent page in a part brought by a module (`book/trade` for `book/trade/trade-1`, `book`
    /// for `book/trade`); `None` in «Можливості програми» and for the first page of a part.
    pub parent: Option<String>,
    /// `None` in a part brought by a module: all its pages are complete.
    pub status: Option<PageStatus>,
    /// Keywords from the front matter; the search weighs them above the text.
    pub keywords: Vec<String>,
    /// For a part of a book area: its number and how many parts the folder of its rules has
    /// («Торгівля і розрахунки з контрагентами — частина 1 з 6» is `(1, 6)`).
    pub part_of: Option<(u32, u32)>,
    /// The embedded file; `None` for a planned page without one and for a page of a module or of a
    /// part.
    file: Option<String>,
    /// The body of a page a module brought ([`super::module_pages`]): its text instead of a file.
    own: Option<&'static str>,
    /// The part, brought whole by a module, that provides the text of this page
    /// ([`super::module_parts`]).
    held: Option<Held>,
    /// The text of a page of a part, built on first read.
    reader: OnceLock<Box<str>>,
}

impl Page {
    /// The page's Markdown as it leaves the binary: without its front matter (the fields of
    /// [`Page`] carry it) and without the ticket addresses ([`without_tickets`]); `None` for a
    /// planned page.
    ///
    /// For a page of a part brought by a module, this is the text the part provides
    /// ([`HelpPart::markdown`]: its edition for the program), built once and kept.
    pub fn markdown(&self) -> Option<Cow<'_, str>> {
        if self.held.is_none() {
            return self.markdown_once();
        }
        // Two simultaneous first reads build the text once: the second waits for it.
        Some(Cow::Borrowed(self.reader.get_or_init(|| {
            self.markdown_once()
                // saturate: a page that the part does not provide has no text
                .unwrap_or_default()
                .into_owned()
                .into_boxed_str()
        })))
    }

    /// [`Page::markdown`] computed afresh and not kept (the search index reads every page once).
    pub fn markdown_once(&self) -> Option<Cow<'static, str>> {
        if let Some(Held(part)) = self.held {
            return part
                .markdown(&self.id)
                .map(|text| Cow::Owned(without_tickets(&text).into_owned()));
        }
        let text = self.text()?;
        // The program's edition: commands shown by their labels, the limitations summary assembled,
        // the item marks removed.
        Some(Cow::Owned(super::edition(
            &self.id,
            &without_tickets(&text),
        )))
    }

    /// The file text of a «Можливості програми» page without its front matter, borrowed in a
    /// release build (for a module page, its body as the module brought it). This is the source of
    /// [`Page::markdown`]; `None` for a planned page and for a page of a part.
    pub fn text(&self) -> Option<Cow<'static, str>> {
        if let Some(own) = self.own {
            return Some(trim_leading_newlines(Cow::Borrowed(own)));
        }
        let file = self.file.as_deref()?;
        let text = text_of(read(file)?)?;
        // The body of a page with a front matter.
        let start = match parse_page(&text) {
            Ok((_, body)) => text.len() - body.len(),
            // saturate: a page without one (warned by `super::index`) is shown whole
            Err(_) => 0,
        };
        Some(trim_leading_newlines(tail(text, start)))
    }
}

/// UTF-8 text of an embedded file, borrowed when the bytes are (a release build).
fn text_of(data: Cow<'static, [u8]>) -> Option<Cow<'static, str>> {
    // A file that is not UTF-8 reads as missing, as the help reads a broken page
    // (`super::read_text`; the lint of the pages writes UTF-8).
    match data {
        // saturate: as above
        Cow::Borrowed(b) => std::str::from_utf8(b).ok().map(Cow::Borrowed),
        // saturate: as above
        Cow::Owned(b) => String::from_utf8(b).ok().map(Cow::Owned),
    }
}

/// `text` from byte `start` (a boundary the callers took from the text itself).
fn tail(text: Cow<'static, str>, start: usize) -> Cow<'static, str> {
    match text {
        // saturate: `start` is a boundary of the text (the length of its own prefix)
        Cow::Borrowed(t) => Cow::Borrowed(t.get(start..).unwrap_or(t)),
        // saturate: as above
        Cow::Owned(t) => Cow::Owned(t.get(start..).unwrap_or(&t).to_string()),
    }
}

fn trim_leading_newlines(text: Cow<'static, str>) -> Cow<'static, str> {
    match text {
        Cow::Borrowed(t) => Cow::Borrowed(t.trim_start_matches(['\n', '\r'])),
        Cow::Owned(t) => Cow::Owned(t.trim_start_matches(['\n', '\r']).to_string()),
    }
}

/// The patterns of [`without_tickets`].
struct Tickets {
    /// A Markdown link to a ticket of a GitHub repository: its text stays.
    link: Regex,
    /// A bare address of a ticket, with the comma before it.
    bare: Regex,
    /// The patterns for «issue #N» mentions in the order they are tried, each with its replacement.
    mentions: Vec<(Regex, &'static str)>,
}

#[expect(
    clippy::expect_used,
    reason = "constant patterns, compiled by the unit tests of this module"
)]
static TICKETS: LazyLock<Tickets> = LazyLock::new(|| {
    let re = |p: &str| Regex::new(p).expect("a valid pattern");
    let n = r"issue #\d+";
    Tickets {
        link: re(r"\[([^\]]*)\]\(https?://github\.com/[\w.-]+/[\w.-]+/issues/\d+[^)\s]*\)"),
        bare: re(r",?[ \t]*https?://github\.com/[\w.-]+/[\w.-]+/issues/\d+[^)\s,;]*"),
        mentions: vec![
            (
                re(&format!("в {n}, у розділі «Затвердити»")),
                "на затвердження",
            ),
            (re(&format!("на затвердження в {n}")), "на затвердження"),
            (
                re(&format!("чекає відповіді в {n}")),
                "чекає відповіді експерта",
            ),
            (
                re(&format!(r"(коментар\w*)[ \t]+(?:до[ \t]+)?{n}")),
                "$1 експерта",
            ),
            (re(&format!("рецензія {n}")), "рецензія експерта"),
            (re(&format!(r"[ \t]+[ву] {n}")), ""),
            (re(&format!(r"\({n},[ \t]*")), "("),
            (re(&format!(r"\({n}[ \t]+")), "("),
            (re(&format!(r"[ \t]*\({n}\)")), ""),
            (re(&format!(r",[ \t]*{n}")), ""),
            (re(&format!(r";[ \t]*{n}\)")), ")"),
            (re(&format!(r";[ \t]*{n},[ \t]*")), "; "),
            (re(&format!(r"[ \t]*\b{n}")), ""),
        ],
    }
});

/// Returns `text` without the tickets of the program's repository: a link to a ticket becomes its
/// text, a bare address is removed with its comma, and an «issue #N» mention is removed along with
/// the words that join it to the sentence: «[експерт, issue #N](…), 25.11.2026, ABC-Q7» → «експерт,
/// 25.11.2026, ABC-Q7», «відповідь експерта (issue #N, п. 4, …)» → «відповідь експерта (п. 4, …)»,
/// «винесено в issue #N, у розділі «Затвердити»» → «винесено на затвердження». The code of the
/// question, where the text has one, stays. Borrows the input when there is nothing to change.
pub fn without_tickets(text: &str) -> Cow<'_, str> {
    if !text.contains("github.com/") && !text.contains("issue #") {
        return Cow::Borrowed(text);
    }
    let t = &*TICKETS;
    let mut out = t.link.replace_all(text, "$1").into_owned();
    out = t.bare.replace_all(&out, "").into_owned();
    for (pattern, with) in &t.mentions {
        out = pattern.replace_all(&out, *with).into_owned();
    }
    Cow::Owned(out)
}

/// Prepares the help for the methods of `app`: the parts brought by modules prepare their text
/// ([`HelpPart::prepare`]: the names of the program's codes), and the search index is built in the
/// background, once per process ([`super::search::warm`]). The first call of a help method means
/// somebody is reading the help, so their first search does not wait for the index. A server that
/// nobody asks for help does none of this.
pub fn prepare(app: &engine::App, jobs: &crate::jobs::JobQueue) {
    super::install(app);
    for part in module_parts() {
        part.prepare(app);
    }
    super::search::warm(jobs);
}

/// The pages of `part` (all parts if `None`) in table-of-contents order: «Можливості програми» by
/// `order`, then each part brought by a module, in the order it gives.
pub fn pages(part: Option<Part>) -> impl Iterator<Item = &'static Page> {
    catalog()
        .iter()
        .filter(move |p| part.is_none_or(|want| want == p.part))
}

/// The page `id` of either part.
pub fn page(id: &str) -> Option<&'static Page> {
    catalog().iter().find(|p| p.id == id)
}

/// Every page, read once ([`pages`]).
fn catalog() -> &'static [Page] {
    static CATALOG: OnceLock<Vec<Page>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut all: Vec<Page> = index()
            .into_iter()
            .map(|p| Page {
                // A page of a module has no file: its body is the module's.
                own: p
                    .file
                    .is_none()
                    .then(|| module_pages().iter().find(|m| m.slug == p.id))
                    .flatten()
                    .map(|m| module_page(m).1),
                status: Some(PageStatus::of(&p.status)),
                id: p.id,
                part: Part::Features,
                title: p.title,
                section: p.section,
                parent: None,
                keywords: p.keywords,
                part_of: None,
                file: p.file,
                held: None,
                reader: OnceLock::new(),
            })
            .collect();
        let parts = part_pages(&all);
        all.extend(parts);
        all
    })
}

/// A heading in the text the API returns, following the client's rules (`splitBlocks` of
/// `engine/app/lib/features/help/help_markdown.dart`): `#`…`######` at the start of a line outside
/// a fenced block; the anchor is `{#…}` or [`anchor_of`] the text; a repeated anchor on the same
/// page gets `-2`, `-3` …; `line` is its line in the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outlined {
    pub heading: Heading,
    pub line: usize,
}

/// The headings of `markdown` ([`Outlined`]).
pub fn outline(markdown: &str) -> Vec<Outlined> {
    let mut out: Vec<Outlined> = Vec::new();
    let mut fenced = false;
    for (line, text) in markdown.lines().enumerate() {
        if is_fence(text) {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        let Some((level, title)) = heading_of(text) else {
            continue;
        };
        // Keeps the anchors the same for the text with and without the ticket addresses (the search
        // reads the former, `help.page.get` returns the latter).
        let title = without_tickets(title);
        let title = title.as_ref();
        let (title, anchor) = match title.rsplit_once("{#") {
            Some((t, a)) if a.ends_with('}') && !a.contains(char::is_whitespace) => {
                (t.trim().to_string(), a.trim_end_matches('}').to_string())
            }
            _ => (title.to_string(), anchor_of(title)),
        };
        let mut unique = anchor.clone();
        let mut n = 2;
        while out.iter().any(|o| o.heading.anchor == unique) {
            unique = format!("{anchor}-{n}");
            n += 1;
        }
        out.push(Outlined {
            heading: Heading {
                level,
                text: title,
                anchor: unique,
            },
            line,
        });
    }
    out
}

/// A line that opens or closes a fenced block (`` ``` `` or `~~~`, spaces before allowed).
pub fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

/// `(level, text)` of a heading line: `#`…`######` from the first character, a space, the text
/// without closing `#`.
fn heading_of(line: &str) -> Option<(u8, &str)> {
    let after = line.trim_start_matches('#');
    let level = u8::try_from(line.len() - after.len()).ok()?;
    if level == 0 || level > 6 || !after.starts_with(char::is_whitespace) {
        return None;
    }
    let text = after.trim();
    let text = match text.trim_end_matches('#') {
        t if t.len() < text.len() && t.ends_with(char::is_whitespace) => t.trim_end(),
        _ => text,
    };
    Some((level, text))
}

/// The lines `[first, end)` of `markdown` that form the section under the heading with `anchor`
/// (the heading and everything up to the next heading of the same or a higher level); `None` if
/// there is no such heading.
pub fn section_lines(markdown: &str, anchor: &str) -> Option<(usize, usize)> {
    let all = outline(markdown);
    let at = all.iter().position(|o| o.heading.anchor == anchor)?;
    let level = all.get(at)?.heading.level;
    let first = all.get(at)?.line;
    let end = all
        .iter()
        .skip(at + 1)
        .find(|o| o.heading.level <= level)
        .map_or_else(|| markdown.lines().count(), |o| o.line);
    Some((first, end))
}

/// The pages of the parts brought by modules ([`super::module_parts`]), each part in its own order.
/// A part with a code the API does not know, or a page whose id another page already has, is left
/// out with a warning.
fn part_pages(features: &[Page]) -> Vec<Page> {
    let mut out: Vec<Page> = Vec::new();
    for part in module_parts() {
        let Some(code) = <Part as engine::codes::CodeEnum>::parse(part.code()) else {
            tracing::warn!(
                "частина довідки «{}»: такої частини API не знає",
                part.code()
            );
            continue;
        };
        for p in part.pages() {
            if out.iter().chain(features).any(|o| o.id == p.id) {
                tracing::warn!(
                    "сторінка «{}» частини «{}»: адресу вже зайнято",
                    p.id,
                    part.code()
                );
                continue;
            }
            out.push(Page {
                id: p.id,
                part: code,
                title: p.title,
                section: None,
                parent: p.parent,
                status: None,
                keywords: Vec::new(),
                part_of: p.part_of,
                file: None,
                own: None,
                held: Some(Held(*part)),
                reader: OnceLock::new(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_end_at_a_heading_of_their_level() {
        let md = "# Сторінка\n\n## Перша\n\nтекст\n\n### Глибше\n\nще\n\n```\n## не заголовок\n```\n\n## Друга\n\nінше\n";
        let lines: Vec<&str> = md.lines().collect();
        let (a, b) = section_lines(md, "перша").unwrap();
        assert_eq!(lines[a], "## Перша");
        assert_eq!(lines[b], "## Друга");
        let (a, b) = section_lines(md, "глибше").unwrap();
        assert_eq!((lines[a], lines[b]), ("### Глибше", "## Друга"));
        let (a, b) = section_lines(md, "друга").unwrap();
        assert_eq!((a, b), (lines.len() - 3, lines.len()));
        assert!(section_lines(md, "немає").is_none());
    }

    #[test]
    fn the_outline_follows_the_client() {
        let md = "## Огляд\n\n   ## з відступом — текст\n\n## Огляд\n\n### Код {#doc-trade.sales_invoice}\n\n####без пробілу\n\n## Огляд ##\n";
        let anchors: Vec<String> = outline(md).into_iter().map(|o| o.heading.anchor).collect();
        assert_eq!(
            anchors,
            ["огляд", "огляд-2", "doc-trade.sales_invoice", "огляд-3"]
        );
        assert_eq!(outline(md)[3].heading.text, "Огляд");
    }

    /// No page the API returns names a GitHub repository (its owner and name), in a ticket address
    /// or any other; neither does the raw help served by `GET /help/<id>.md`.
    #[test]
    fn no_embedded_page_names_a_repository() {
        let repo = Regex::new(r"(?:^|[^\w.])github\.com/[\w.-]+/[\w.-]+").unwrap();
        let ticket = Regex::new(r"github\.com/[\w.-]+/[\w.-]+/issues/\d+").unwrap();
        // A ticket mention, also one renamed to a question number.
        let mention = Regex::new(&format!(r"{} #\d|питання №\s?\d", "issue")).unwrap();
        let mut pages_read = 0;
        for p in pages(None) {
            let Some(text) = p.markdown() else { continue };
            pages_read += 1;
            assert!(!repo.is_match(&text), "{}: {:?}", p.id, repo.find(&text));
            assert!(
                !mention.is_match(&text),
                "{}: {:?}",
                p.id,
                mention.find(&text)
            );
            if p.part == Part::Features {
                let raw = crate::help::page(&p.id).unwrap();
                assert!(!ticket.is_match(&raw), "GET /help/{}.md", p.id);
            }
        }
        assert!(pages_read > 30, "{pages_read}");
    }

    /// The open build has no help part other than «Можливості програми»: the Enterprise module of
    /// explanations brings the book of accounting rules, and nothing in the open build reads
    /// `docs/accounting`.
    #[test]
    fn the_open_build_has_no_book() {
        assert!(module_parts().is_empty());
        assert_eq!(pages(Some(Part::Book)).count(), 0);
        assert!(page("book").is_none());
        assert!(pages(None).all(|p| p.part == Part::Features));
    }

    /// The help of the open build says nothing about what only the Enterprise module of
    /// explanations provides (the explanation card, opened by the «?» mark or Shift+F1 on a number,
    /// the calculation rules of the API, the book of accounting rules): no page, no section, no
    /// link. The page of that Enterprise module, `explanations`, describes them. The trace stays:
    /// the column «Розрахунок» and the printed calculations are in every build.
    #[test]
    fn the_open_help_tells_no_explanation_nor_book() {
        const WORDS: &[&str] = &[
            "Пояснення розрахунк",
            "пояснення розрахунк",
            "картка пояснення",
            "картку пояснення",
            "картці пояснення",
            "Shift+F1 на числі",
            "Shift+F1 на полі",
            "Shift+F1 на клітинці",
            "Облікові правила",
            "книга облікових правил",
            "Книга облікових правил",
            "книги облікових правил",
            "книзі правил",
            "Копіювати правило",
            "calcRule",
            "Правило розрахунку",
            "правила розрахунку",
            "explain_amount",
            "#explain",
            "book/",
        ];
        let mut found = Vec::new();
        for p in pages(Some(Part::Features)) {
            let Some(text) = p.markdown() else { continue };
            for (n, line) in text.lines().enumerate() {
                for w in WORDS.iter().filter(|w| line.contains(**w)) {
                    found.push(format!("{}:{}: «{w}»", p.id, n + 1));
                }
            }
        }
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    /// The program's edition of a «Можливості програми» page keeps the anchors of its file (the
    /// limitations summary adds a heading for every page whose section «Обмеження» it includes).
    #[test]
    fn the_anchors_of_the_features_are_those_of_the_files() {
        for p in pages(Some(Part::Features)) {
            let Some(raw) = p.text() else { continue };
            let edition = p.markdown_once().unwrap();
            let before: Vec<String> = outline(&raw)
                .into_iter()
                .map(|o| o.heading.anchor)
                .collect();
            let after: Vec<String> = outline(&edition)
                .into_iter()
                .map(|o| o.heading.anchor)
                .collect();
            if p.id == crate::help::limits::SUMMARY_PAGE {
                let groups: Vec<String> = crate::help::limitation_sources()
                    .into_iter()
                    .filter(|(_, _, _, s)| !s.items.is_empty())
                    .map(|(id, ..)| id)
                    .collect();
                let own: Vec<String> = after
                    .iter()
                    .filter(|a| !groups.contains(a))
                    .cloned()
                    .collect();
                assert_eq!(before, own, "{}", p.id);
                assert_eq!(after.len(), before.len() + groups.len(), "{}", p.id);
                continue;
            }
            assert_eq!(before, after, "{}", p.id);
        }
    }

    #[test]
    fn the_tickets_are_dropped() {
        let i = "issue";
        let url = "https://github.com/someone/somerepo/issues";
        for (text, clean) in [
            (
                format!(
                    "Підстава: [експерт, {i} #6]({url}/6#issuecomment-1), 25.11.2026, ABC-Q7: текст."
                ),
                "Підстава: експерт, 25.11.2026, ABC-Q7: текст.",
            ),
            (format!("Див. [відповідь]({url}/7)."), "Див. відповідь."),
            (
                format!("R-8 (відповідь експерта, {i} #6, п. 1, {url}/6)."),
                "R-8 (відповідь експерта, п. 1).",
            ),
            (
                format!("відповідь експерта ({i} #44, п. 15, 17.11.2026)"),
                "відповідь експерта (п. 15, 17.11.2026)",
            ),
            (
                format!(
                    "| середня | винесено в {i} #6, у розділі «Затвердити», З-31; реалізовано (а) |"
                ),
                "| середня | винесено на затвердження, З-31; реалізовано (а) |",
            ),
            (
                format!("на затвердження в {i} #26, З-19"),
                "на затвердження, З-19",
            ),
            (
                format!("ПЕ-5, чекає відповіді в {i} #9."),
                "ПЕ-5, чекає відповіді експерта.",
            ),
            (
                format!("Відповідь експерта INVR-8, {i} #6: 643 — лише"),
                "Відповідь експерта INVR-8: 643 — лише",
            ),
            (
                format!("(З-30 коментаря до {i} #4)."),
                "(З-30 коментаря експерта).",
            ),
            (
                format!("(ABC-Q8, впевненість висока; {i} #4): п."),
                "(ABC-Q8, впевненість висока): п.",
            ),
            (
                format!("Експерт у {i} #44, п. 3 (17.11.2026) обрав"),
                "Експерт, п. 3 (17.11.2026) обрав",
            ),
            (
                format!("(приклад п. 8 {i} #4): дохід"),
                "(приклад п. 8): дохід",
            ),
            (format!("({i} #60 п. 5): кошти"), "(п. 5): кошти"),
        ] {
            assert_eq!(without_tickets(&text), clean, "{text}");
        }
        assert!(matches!(
            without_tickets("[норма](https://zakon.rada.gov.ua/laws/show/2755-17)"),
            Cow::Borrowed(_)
        ));
    }
}
