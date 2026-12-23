//! «Можливості програми»: the help pages of `engine/docs/help/`.
//!
//! `index.yaml` lists the pages in table-of-contents order with their owners; each page
//! `NN-<id>.md` starts with a YAML front matter (`id`, `title`, `section`, `order`, `status`,
//! `modules`, `orgKinds`, `keywords`, `updated`). `GET /help/index.json` returns the pages with
//! their headings (for the client's table of contents and search); a page listed in `index.yaml`
//! but not yet written is returned with `status: planned`. `GET /help/<id>.md` returns the Markdown
//! of a page.
//!
//! Heading anchors: an explicit `{#anchor}` at the end of the heading; otherwise the text in lower
//! case, keeping letters and digits (Cyrillic too), with spaces turned into `-` and other
//! characters dropped. The client builds the same anchors.
//!
//! The `help.*` methods (`crate::usecases::help`) read the same pages and the help parts that
//! modules bring whole, such as the Enterprise book of accounting rules ([`library`], [`search`]).
//!
//! **The pages of the modules.** A module brings its pages itself (`ModuleBuilder::help_page`,
//! `App::module_help_pages`), not in `engine/docs/help/` of the open build: [`install`] takes them
//! from the application, and they are listed, served, searched and edited (the markers `{cmd:…}`)
//! like the pages from files. A module page is Markdown, with or without its own front matter: the
//! address and the title are the ones it registered, its module is that module, and a page without
//! `order` comes after the program's pages ([`MODULE_PAGE_ORDER`]). A page whose address a page of
//! `engine/docs/help/` already has is left out (with a warning). A build without modules (the open
//! one) serves exactly the files.

pub mod library;
pub mod limits;
pub mod search;

use std::borrow::Cow;
use std::sync::OnceLock;

use engine::meta::command_marks::{self, CommandLabels};
use engine::platform::help_pages::{HelpPage, HelpPart};

use serde::{Deserialize, Serialize};

use crate::web::EmbeddedHelp;

/// A page entry of `index.yaml`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexEntry {
    id: String,
    file: String,
    title: String,
    order: i64,
    #[serde(default)]
    section: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IndexFile {
    pages: Vec<IndexEntry>,
}

/// The front matter of a page.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontMatter {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub section: Option<String>,
    #[serde(default)]
    pub order: i64,
    #[serde(default = "default_status")]
    pub status: String,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub org_kinds: Vec<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub updated: Option<String>,
}

fn default_status() -> String {
    "ready".into()
}

/// A heading of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Heading {
    /// 1 — `#`, 2 — `##` …
    pub level: u8,
    pub text: String,
    /// Its `{#anchor}`, otherwise its text in lower case, keeping letters and digits, with spaces
    /// as `-`; a repeat on the page gets `-2`, `-3`. A rule of the book takes it from its code
    /// (`trade/x` gives `tradex`).
    pub anchor: String,
}

/// An entry of `/help/index.json`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageInfo {
    pub id: String,
    pub title: String,
    pub section: Option<String>,
    pub order: i64,
    /// `ready` | `partial` | `planned`.
    pub status: String,
    pub modules: Vec<String>,
    pub org_kinds: Vec<String>,
    pub keywords: Vec<String>,
    pub updated: Option<String>,
    /// File name in `engine/docs/help/` (`null` for a planned page without a file yet).
    pub file: Option<String>,
    pub headings: Vec<Heading>,
}

/// Splits `---\n<yaml>\n---\n<body>`; `None` when the text has no front matter.
pub fn split_front_matter(text: &str) -> Option<(&str, &str)> {
    // saturate: the byte order mark is optional
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" {
            // `offset` is the sum of whole lines: a boundary of a character
            let (front, after) = rest.split_at_checked(offset)?;
            return Some((front, after.strip_prefix(line)?));
        }
        offset += line.len();
    }
    None
}

/// Parses the front matter of a page.
pub fn parse_page(text: &str) -> Result<(FrontMatter, &str), String> {
    let (yaml, body) =
        split_front_matter(text).ok_or_else(|| "немає YAML-шапки (---)".to_string())?;
    let fm: FrontMatter = serde_yaml::from_str(yaml).map_err(|e| e.to_string())?;
    Ok((fm, body))
}

/// The anchor of a heading text.
pub fn anchor_of(text: &str) -> String {
    let mut out = String::new();
    for c in text.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '_' {
            out.push(c);
        } else if (c.is_whitespace() || c == '-') && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

/// The headings of a Markdown body (outside fenced code blocks) for `GET /help/index.json`, by the
/// server's single anchor rule ([`library::outline`], the same one `help.page.get` uses): an
/// explicit `{#anchor}`, otherwise [`anchor_of`] the text, with `-2`, `-3` for repeats on the page.
/// A repeated heading of a «Можливості програми» page has its `{#…-2}` in the file, so the anchors
/// the client has for these pages do not change (the test
/// `the_anchors_of_the_pages_did_not_change`).
pub fn headings(body: &str) -> Vec<Heading> {
    library::outline(body)
        .into_iter()
        .map(|o| o.heading)
        .collect()
}

fn read(file: &str) -> Option<Cow<'static, [u8]>> {
    EmbeddedHelp::get(file).map(|f| f.data)
}

fn read_text(file: &str) -> Option<String> {
    // saturate: a page that is not UTF-8 reads as missing (the page lint, tests help_pages, reads
    // every file as text)
    read(file).and_then(|b| String::from_utf8(b.into_owned()).ok())
}

/// Every page file (`NN-<id>.md`, not the template).
fn page_files() -> Vec<String> {
    let mut files: Vec<String> = EmbeddedHelp::iter()
        .map(|f| f.into_owned())
        .filter(|f| f.ends_with(".md") && !f.starts_with('_') && !f.contains('/'))
        .collect();
    files.sort();
    files
}

/// The pages `index.yaml` lists; none (warned) when it does not read.
fn listed() -> Vec<IndexEntry> {
    read_text("index.yaml")
        .and_then(|t| match serde_yaml::from_str::<IndexFile>(&t) {
            Ok(i) => Some(i.pages),
            Err(e) => {
                tracing::warn!("engine/docs/help/index.yaml не прочитано: {e}");
                None
            }
        })
        // saturate: without a readable index.yaml (warned above), `index` lists every page file by
        // its own front matter, and the summary of the limitations has no items
        .unwrap_or_default()
}

/// The table of contents: the pages of `index.yaml` (planned ones included), any other page file
/// and the module pages of the build ([`install`]), sorted by `order`.
pub fn index() -> Vec<PageInfo> {
    index_of(module_pages())
}

/// [`index`] with the pages of the modules `modules` (`App::module_help_pages`).
pub fn index_of(modules: &[HelpPage]) -> Vec<PageInfo> {
    let listed = listed();
    let mut pages: Vec<PageInfo> = Vec::new();
    let mut seen_files: Vec<String> = Vec::new();
    for entry in &listed {
        seen_files.push(entry.file.clone());
        match read_text(&entry.file) {
            Some(text) => pages.push(page_info(&entry.file, &text, Some(entry))),
            None => pages.push(PageInfo {
                id: entry.id.clone(),
                title: entry.title.clone(),
                section: entry.section.clone(),
                order: entry.order,
                status: "planned".into(),
                modules: Vec::new(),
                org_kinds: Vec::new(),
                keywords: Vec::new(),
                updated: None,
                file: None,
                headings: Vec::new(),
            }),
        }
    }
    for file in page_files() {
        if !seen_files.contains(&file)
            && let Some(text) = read_text(&file)
        {
            pages.push(page_info(&file, &text, None));
        }
    }
    for page in modules {
        if pages.iter().any(|p| p.id == page.slug) {
            tracing::warn!(
                "сторінку довідки «{}» модуля «{}» пропущено: ця адреса вже є в engine/docs/help",
                page.slug,
                page.module
            );
            continue;
        }
        let (fm, body) = module_page(page);
        pages.push(PageInfo {
            headings: headings(&edition(&fm.id, body)),
            id: fm.id,
            title: fm.title,
            section: fm.section,
            order: fm.order,
            status: fm.status,
            modules: fm.modules,
            org_kinds: fm.org_kinds,
            keywords: fm.keywords,
            updated: fm.updated,
            // Not a file of engine/docs/help: the text is the module's ([`module_text`]).
            file: None,
        });
    }
    pages.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
    pages
}

fn page_info(file: &str, text: &str, listed: Option<&IndexEntry>) -> PageInfo {
    match parse_page(text) {
        Ok((fm, body)) => PageInfo {
            // The headings of the page as served, with the summary of the limitations assembled.
            headings: headings(&edition(&fm.id, body)),
            id: fm.id,
            title: fm.title,
            section: fm.section,
            order: fm.order,
            status: fm.status,
            modules: fm.modules,
            org_kinds: fm.org_kinds,
            keywords: fm.keywords,
            updated: fm.updated,
            file: Some(file.to_string()),
        },
        Err(e) => {
            tracing::warn!("сторінка довідки {file}: {e}");
            // A page with a broken front matter (warned above) is still shown, named by index.yaml
            // or by its file, last in the table of contents.
            let id = listed.map(|l| l.id.clone()).unwrap_or_else(|| {
                file.trim_end_matches(".md")
                    .split_once('-')
                    // saturate: a file name without `NN-` is the id itself
                    .map_or(file, |(_, id)| id)
                    .to_string()
            });
            PageInfo {
                title: listed
                    .map(|l| l.title.clone())
                    .unwrap_or_else(|| id.clone()),
                section: listed.and_then(|l| l.section.clone()),
                // saturate: unlisted pages go last (see above)
                order: listed.map_or(i64::MAX, |l| l.order),
                id,
                status: "partial".into(),
                modules: Vec::new(),
                org_kinds: Vec::new(),
                keywords: Vec::new(),
                updated: None,
                file: Some(file.to_string()),
                headings: headings(text),
            }
        }
    }
}

/// The position of a module page without its own `order`: after the program's pages (≤ 195), and
/// before the scenarios, the summary of the limitations and the norms (≥ 900).
pub const MODULE_PAGE_ORDER: i64 = 800;

/// The front matter and body of a module page. If the Markdown starts with its own front matter,
/// that is used, with the address, the title and the module the page registered; otherwise the
/// fields of the registration alone ([`MODULE_PAGE_ORDER`], `ready`).
pub fn module_page(page: &HelpPage) -> (FrontMatter, &str) {
    let (mut fm, body) = match split_front_matter(&page.markdown) {
        // The address and the title are the registration's: a front matter of a module needs
        // neither.
        Some((yaml, body)) => {
            match serde_yaml::from_str::<serde_yaml::Mapping>(yaml).and_then(|mut front| {
                front.insert("id".into(), page.slug.clone().into());
                front.insert("title".into(), page.title.clone().into());
                serde_yaml::from_value::<FrontMatter>(front.into())
            }) {
                Ok(fm) => (fm, body),
                Err(e) => {
                    tracing::warn!(
                        "сторінка довідки «{}» модуля «{}»: {e}",
                        page.slug,
                        page.module
                    );
                    // A page with a broken front matter is shown by its registration, like a file.
                    (FrontMatter::default(), body)
                }
            }
        }
        None => (FrontMatter::default(), page.markdown.as_str()),
    };
    fm.id.clone_from(&page.slug);
    fm.title.clone_from(&page.title);
    if fm.order == 0 {
        fm.order = MODULE_PAGE_ORDER;
    }
    if fm.status.is_empty() {
        fm.status = default_status();
    }
    if !fm.modules.contains(&page.module) {
        fm.modules.insert(0, page.module.clone());
    }
    (fm, body)
}

/// A module page as `GET /help/<id>.md` serves it: the front matter of [`module_page`] and the
/// body, in the same form as a file of `engine/docs/help/`.
fn module_text(page: &HelpPage) -> String {
    let (fm, body) = module_page(page);
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Front<'a> {
        id: &'a str,
        title: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        section: Option<&'a str>,
        order: i64,
        status: &'a str,
        modules: &'a [String],
        #[serde(skip_serializing_if = "<[String]>::is_empty")]
        org_kinds: &'a [String],
        #[serde(skip_serializing_if = "<[String]>::is_empty")]
        keywords: &'a [String],
        #[serde(skip_serializing_if = "Option::is_none")]
        updated: Option<&'a str>,
    }
    let front = Front {
        id: &fm.id,
        title: &fm.title,
        section: fm.section.as_deref(),
        order: fm.order,
        status: &fm.status,
        modules: &fm.modules,
        org_kinds: &fm.org_kinds,
        keywords: &fm.keywords,
        updated: fm.updated.as_deref(),
    };
    // saturate: the fields are strings and numbers, so they always serialize; with an empty front
    // matter the client could still read the page (it fills what is missing from the index)
    let yaml = serde_yaml::to_string(&front).unwrap_or_default();
    format!(
        "---\n{yaml}---\n\n{}",
        body.trim_start_matches(['\n', '\r'])
    )
}

static LABELS: OnceLock<CommandLabels> = OnceLock::new();
static MODULE_PAGES: OnceLock<Vec<HelpPage>> = OnceLock::new();
static MODULE_PARTS: OnceLock<Vec<&'static dyn HelpPart>> = OnceLock::new();

/// Gives the page edition the commands of `app` (the markers `{cmd:…}`), the pages its modules
/// brought (`App::module_help_pages`) and the help parts they brought whole
/// (`App::module_help_parts`, the Enterprise book of accounting rules). Called when the server
/// builds its application and by the help methods; the first call wins, since there is one
/// application per process.
pub fn install(app: &engine::App) {
    LABELS.get_or_init(|| command_marks::labels(app));
    MODULE_PAGES.get_or_init(|| app.module_help_pages().to_vec());
    MODULE_PARTS.get_or_init(|| {
        app.module_help_parts()
            .into_iter()
            .map(|(_, part)| part)
            .collect()
    });
}

/// The help parts of the modules that [`install`] provided; none before it runs, and none in the
/// open build, whose help is «Можливості програми» alone.
pub fn module_parts() -> &'static [&'static dyn HelpPart] {
    // saturate: before `install` and in the open build no module brought a part
    MODULE_PARTS.get().map_or(&[], Vec::as_slice)
}

/// The pages of the modules [`install`] gave; none before it (and in the open build).
pub fn module_pages() -> &'static [HelpPage] {
    // saturate: before `install` and in the open build no module brought a page
    MODULE_PAGES.get().map_or(&[], Vec::as_slice)
}

/// The commands [`install`] gave; none before it.
fn labels() -> &'static CommandLabels {
    static NONE: OnceLock<CommandLabels> = OnceLock::new();
    // saturate: before `install` no command is known, so a marker shows its key in «…»
    LABELS
        .get()
        .unwrap_or_else(|| NONE.get_or_init(CommandLabels::default))
}

/// `text` with the command markers replaced by the labels of the commands in «…» (a marker with no
/// command, on which the golden test `help_commands` fails, shows its key).
fn expand_commands(text: &str) -> String {
    let labels = labels();
    let mut out = String::with_capacity(text.len());
    for piece in command_marks::pieces(text) {
        match piece {
            command_marks::Piece::Text(t) => out.push_str(t),
            command_marks::Piece::Mark(key) => {
                out.push('«');
                // saturate: an unknown marker (the test reports it) shows its key
                out.push_str(labels.label(key).unwrap_or(key));
                out.push('»');
            }
        }
    }
    out
}

/// The pages whose «Обмеження» sections make up the summary, in table-of-contents order
/// (`index.yaml`), without the summary itself.
pub fn limitation_sources() -> Vec<(String, String, String, limits::Section)> {
    let mut listed = listed();
    listed.sort_by_key(|e| e.order);
    let mut out = Vec::new();
    for e in listed.into_iter().filter(|e| e.id != limits::SUMMARY_PAGE) {
        let Some(text) = read_text(&e.file) else {
            continue;
        };
        let body = match parse_page(&text) {
            Ok((_, body)) => body,
            Err(problem) => {
                // The page is listed without its items (`page_info` warns too; the golden
                // help_limitations reads every page).
                tracing::warn!("сторінка довідки {}: {problem}", e.file);
                continue;
            }
        };
        if let Some(section) = limits::section(body) {
            out.push((e.id, e.title, e.file, section));
        }
    }
    out
}

/// A «Можливості програми» page as the program serves it: the summary «Відомі обмеження і
/// спрощення» assembled from the «Обмеження» sections of the pages, command markers shown as their
/// labels, and the «Обмеження» item marks removed.
pub fn edition(id: &str, text: &str) -> String {
    let text = if id == limits::SUMMARY_PAGE {
        let sources = limitation_sources();
        let sources: Vec<limits::Source<'_>> = sources
            .iter()
            .map(|(id, title, file, section)| limits::Source {
                id,
                title,
                file,
                section: section.clone(),
            })
            .collect();
        limits::assemble(text, &sources)
    } else {
        text.to_string()
    };
    limits::strip_marks(&expand_commands(&text))
}

/// `GET /help/synonyms.yaml`: the search synonyms of the help (`engine/docs/help/synonyms.yaml`:
/// abbreviation → expansion), `None` while the file does not exist (the client then uses its
/// built-in list).
pub fn synonyms() -> Option<String> {
    read_text("synonyms.yaml")
}

/// The Markdown of page `id`, its front matter included, in the edition of the program
/// ([`edition`]): a file of `engine/docs/help/` or a page of a module of the build ([`install`]).
pub fn page(id: &str) -> Option<String> {
    page_of(module_pages(), id)
}

/// [`page`] with the pages of the modules `modules` (`App::module_help_pages`).
pub fn page_of(modules: &[HelpPage], id: &str) -> Option<String> {
    let info = index_of(modules).into_iter().find(|p| p.id == id)?;
    match info.file {
        Some(file) => read_text(&file).map(|t| edition(id, &t)),
        None => modules
            .iter()
            .find(|p| p.slug == id)
            .map(|p| edition(id, &module_text(p))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_and_headings() {
        let text = "---\nid: sales\ntitle: Продаж\norder: 30\nkeywords: [реалізація, накладна]\n---\n\n## Призначення\n\n### Реалізація товарів і послуг {#doc-trade.sales_invoice}\n\n```\n## not a heading\n```\n#### Дт 361 / Кт 702\n";
        let (fm, body) = parse_page(text).unwrap();
        assert_eq!(fm.id, "sales");
        assert_eq!(fm.order, 30);
        assert_eq!(fm.status, "ready");
        assert_eq!(fm.keywords, vec!["реалізація", "накладна"]);
        let h = headings(body);
        assert_eq!(
            h,
            vec![
                Heading {
                    level: 2,
                    text: "Призначення".into(),
                    anchor: "призначення".into()
                },
                Heading {
                    level: 3,
                    text: "Реалізація товарів і послуг".into(),
                    anchor: "doc-trade.sales_invoice".into()
                },
                Heading {
                    level: 4,
                    text: "Дт 361 / Кт 702".into(),
                    anchor: "дт-361-кт-702".into()
                },
            ]
        );
        assert!(parse_page("# no front matter").is_err());
    }

    /// The headings by the old rule of `/help/index.json`, which did not number repeated anchors:
    /// the oracle of [`the_anchors_of_the_pages_did_not_change`].
    fn legacy_headings(body: &str) -> Vec<Heading> {
        let mut out = Vec::new();
        let mut fenced = false;
        for line in body.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
                fenced = !fenced;
                continue;
            }
            if fenced {
                continue;
            }
            let after = trimmed.trim_start_matches('#');
            let Ok(level) = u8::try_from(trimmed.len() - after.len()) else {
                continue;
            };
            if level == 0 || level > 6 || !after.starts_with(' ') {
                continue;
            }
            let raw = after.trim().trim_end_matches('#').trim();
            let (text, anchor) = match raw.rsplit_once("{#") {
                Some((t, a)) if a.ends_with('}') => {
                    (t.trim().to_string(), a.trim_end_matches('}').to_string())
                }
                _ => (raw.to_string(), anchor_of(raw)),
            };
            out.push(Heading {
                level,
                text,
                anchor,
            });
        }
        out
    }

    /// Every «Можливості програми» page gets the same anchors from the old rule and the current
    /// one: a repeated heading has its explicit `{#…-2}`, so no two headings of a page share an
    /// anchor, and the old rule (no numbering of repeats) gives the same anchors as the current
    /// one.
    #[test]
    fn the_anchors_of_the_pages_did_not_change() {
        let mut pages = 0;
        for p in index() {
            let Some(file) = &p.file else { continue };
            let text = read_text(file).unwrap();
            let body = parse_page(&text).map_or(text.as_str(), |(_, b)| b);
            let legacy = legacy_headings(body);
            let mut anchors: Vec<&str> = legacy.iter().map(|h| h.anchor.as_str()).collect();
            anchors.sort_unstable();
            let count = anchors.len();
            anchors.dedup();
            assert_eq!(
                anchors.len(),
                count,
                "{}: a repeated heading without its {{#…-2}}",
                p.id
            );
            assert_eq!(headings(body), legacy, "{}", p.id);
            pages += 1;
        }
        assert!(pages > 20, "{pages}");
    }

    /// A module that brings a page of help with itself, as a module over the
    /// books does through `module-sdk`.
    struct WithHelp;

    /// The [`WithHelp`] page: a command marker and the mandatory blocks.
    const PROBE_PAGE: &str = "## Призначення\n\nПлан витрат за об'єктами: {cmd:help}.\n\n\
        ## Як перевірити результат\n\n- план і факт\n\n## Обмеження і спрощення\n\n- приклад\n";

    impl engine::Module for WithHelp {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("help_probe", "Модуль з довідкою")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .of_tests()
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            m.help_page("help-probe", "План витрат (приклад)", PROBE_PAGE);
            m.help_page(
                "help-probe-front",
                "Сторінка з шапкою",
                "---\nid: whatever\nsection: reporting\norder: 197\nkeywords: [план]\n---\n\n## Призначення\n",
            );
            // The address of an engine/docs/help page: the file stays and the module page is left
            // out.
            m.help_page("admin", "Чужа адреса", "## Призначення\n");
        }
    }

    fn app(with_module: bool) -> engine::App {
        let mut b = engine::AppBuilder::new().platform(engine::EngineModule);
        if with_module {
            b.add_module(&WithHelp);
        }
        b.db_path(":memory:")
            .build()
            .expect("the application builds")
    }

    #[test]
    fn the_pages_of_a_module_are_listed_and_served_as_the_files() {
        let app = app(true);
        let modules = app.module_help_pages();
        assert_eq!(modules.len(), 3);
        let index = index_of(modules);
        let probe = index
            .iter()
            .find(|p| p.id == "help-probe")
            .expect("the page of the module is listed");
        assert_eq!(probe.title, "План витрат (приклад)");
        assert_eq!(probe.status, "ready");
        assert_eq!(probe.modules, ["help_probe"]);
        assert_eq!(probe.order, MODULE_PAGE_ORDER);
        assert_eq!(probe.file, None);
        let headings: Vec<&str> = probe.headings.iter().map(|h| h.text.as_str()).collect();
        assert_eq!(
            headings,
            [
                "Призначення",
                "Як перевірити результат",
                "Обмеження і спрощення"
            ]
        );
        // Its own front matter gives the section, the order and the search keywords; the address
        // and the title are the registered ones.
        let front = index.iter().find(|p| p.id == "help-probe-front").unwrap();
        assert_eq!(front.title, "Сторінка з шапкою");
        assert_eq!(front.section.as_deref(), Some("reporting"));
        assert_eq!(front.order, 197);
        assert_eq!(front.keywords, ["план"]);
        assert!(index.iter().all(|p| p.id != "whatever"));
        // The file keeps its address.
        let admin: Vec<&PageInfo> = index.iter().filter(|p| p.id == "admin").collect();
        assert_eq!(admin.len(), 1);
        assert_eq!(admin[0].file.as_deref(), Some("19-admin.md"));
        // Table-of-contents order: after the program's pages, before the scenarios.
        let at = |id: &str| index.iter().position(|p| p.id == id).unwrap();
        assert!(at("admin") < at("help-probe") && at("help-probe") < at("scenarios"));

        // Served as a file: its front matter and its body, the marker as the label in «…»
        let text = page_of(modules, "help-probe").expect("the page of the module is served");
        let (fm, body) = parse_page(&text).expect("a front matter of a page");
        assert_eq!(fm.id, "help-probe");
        assert_eq!(fm.title, "План витрат (приклад)");
        assert_eq!(fm.modules, ["help_probe"]);
        assert!(body.trim_start().starts_with("## Призначення"), "{body}");
        assert!(!body.contains("{cmd:"), "{body}");
        assert!(body.contains("за об'єктами: «"), "{body}");
        assert!(
            page_of(modules, "admin")
                .unwrap()
                .contains("## Обмеження і спрощення")
        );
        assert_ne!(page_of(modules, "admin"), page_of(modules, "help-probe"));
    }

    #[test]
    fn without_the_module_its_pages_are_not_there() {
        let app = app(false);
        let modules = app.module_help_pages();
        assert!(modules.is_empty());
        assert!(index_of(modules).iter().all(|p| p.id != "help-probe"));
        assert_eq!(page_of(modules, "help-probe"), None);
        // The open build serves exactly the files.
        let files: Vec<(String, String)> = index().into_iter().map(|p| (p.id, p.title)).collect();
        let open: Vec<(String, String)> =
            index_of(&[]).into_iter().map(|p| (p.id, p.title)).collect();
        assert_eq!(files, open);
        assert_eq!(page_of(&[], "admin"), page("admin"));
    }

    #[test]
    fn anchors_keep_cyrillic() {
        assert_eq!(anchor_of("Перевірити результат"), "перевірити-результат");
        assert_eq!(anchor_of("Обмеження і спрощення"), "обмеження-і-спрощення");
        assert_eq!(anchor_of("  ПДВ: 20 %  "), "пдв-20");
    }
}
