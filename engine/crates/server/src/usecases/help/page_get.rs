//! `help.page.get {id, anchor?, from?}`: returns the Markdown and headings of a page of the help or
//! of the book of accounting rules, or of the section under the heading `anchor` (a book page holds
//! dozens of rules, and each rule is the section under its heading). Text over [`PART_BYTES`] comes
//! in parts of whole lines: the response gives `next`, the line to pass as `from` for the rest, so
//! one call never carries hundreds of kilobytes (the largest book page is ≈ 490 КБ). An unknown
//! page, a planned page without text and an unknown section give 1004; `from` past the end gives
//! 1001.

use engine::usecase::ErrorCode;
use engine::{Error, FieldError};
use schemars::JsonSchema;
use serde::Serialize;

use super::PageItem;
use crate::help::Heading;
use crate::help::library;
use crate::usecases::{Ctx, Queue, ServerAccess, ServerUseCase};

engine::input! {
    pub struct HelpPageGetInput {
        id: ["trim", "required", {"max_length": 200}],
        anchor: ["trim", {"max_length": 200}],
        from: ["integer", {"min_number": 0}],
    }
}

/// The most bytes of Markdown of one answer (≈ 32 КБ; at least one line).
pub const PART_BYTES: usize = 32 * 1024;

/// A page or one section of it, whole or a part.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HelpPage {
    #[serde(flatten)]
    pub page: PageItem,
    /// The section that was read (the call's `anchor`); absent for the whole page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    /// The Markdown from the line `from`, at most ≈ 32 КБ of whole lines.
    pub markdown: String,
    /// The headings of the whole page or section; `anchor` reads the section under any one of them.
    pub headings: Vec<Heading>,
    /// The size of the whole page or section in bytes.
    pub size: usize,
    /// The line of the page or section at which `markdown` starts.
    pub from: usize,
    /// The `from` value for the rest; absent if `markdown` reaches the end.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<usize>,
}

#[derive(Default)]
pub struct HelpPageGet;

impl ServerUseCase for HelpPageGet {
    const NAME: &'static str = "help.page.get";
    const ACCESS: ServerAccess = ServerAccess::Base(engine::usecase::Access::Public);
    const DESCRIPTION: &'static str = "Текст сторінки довідки або книги облікових правил";
    const DETAILS: &'static str = "Понад 32 КБ текст іде частинами: next — from наступного виклику. Розділ (правило книги) — anchor з headings або з help.search.";
    const HINTS: &'static [(&'static str, &'static str)] = &[
        ("id", "id з help.page.list або help.search"),
        ("anchor", "Якір заголовка: лише цей розділ"),
        ("from", "next попередньої відповіді"),
    ];
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    const SINCE: &'static str = engine::usecase::API_NEXT;
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    const QUEUE: Queue = Queue::Help;
    type Input = HelpPageGetInput;
    type Output = HelpPage;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: HelpPageGetInput, ctx: &mut Ctx<'_>) -> Result<HelpPage, Error> {
        crate::help::library::prepare(ctx.app(), &ctx.services().jobs);
        let page = library::page(&input.id).ok_or_else(|| {
            Error::not_found(
                "help_page",
                &input.id,
                format!(
                    "Сторінку довідки «{}» не знайдено. Перелік — help.page.list, пошук — help.search",
                    input.id
                ),
            )
        })?;
        let Some(whole) = page.markdown() else {
            return Err(Error::not_found(
                "help_page",
                &input.id,
                format!("Сторінку «{}» ще не написано", page.title),
            ));
        };
        let lines: Vec<&str> = whole.lines().collect();
        let anchor = input.anchor.filter(|a| !a.is_empty());
        let (first, end) = match &anchor {
            Some(a) => library::section_lines(&whole, a).ok_or_else(|| {
                Error::not_found(
                    "help_section",
                    a,
                    format!(
                        "Розділу «{a}» на сторінці «{}» немає. Розділи — headings у help.page.get {{id}}",
                        page.title
                    ),
                )
            })?,
            None => (0, lines.len()),
        };
        // saturate: the lines of a section are lines of the page (`section_lines`)
        let selected = lines.get(first..end).unwrap_or_default();
        let from = match input.from.map(usize::try_from) {
            None => 0,
            Some(Ok(n)) if n == 0 || n < selected.len() => n,
            Some(_) => {
                return Err(Error::Validation {
                    messages: vec![FieldError::new(
                        "from",
                        format!(
                            "Поле «З рядка»: за межами тексту — у ньому {}",
                            engine::kernel::words::counted(
                                selected.len(),
                                ["рядок", "рядки", "рядків"]
                            )
                        ),
                    )],
                });
            }
        };
        // saturate: `from` is within the lines (checked above)
        let rest = selected.get(from..).unwrap_or_default();
        let mut taken = 0;
        let mut bytes = 0;
        for line in rest {
            if taken > 0 && bytes + line.len() + 1 > PART_BYTES {
                break;
            }
            bytes += line.len() + 1;
            taken += 1;
        }
        // saturate: `taken` counts lines of `rest`
        let mut markdown = rest.get(..taken).unwrap_or_default().join("\n");
        markdown.push('\n');
        let next = (from + taken < selected.len()).then_some(from + taken);
        let headings = library::outline(&whole)
            .into_iter()
            .filter(|o| (first..end).contains(&o.line))
            .map(|o| o.heading)
            .collect();
        Ok(HelpPage {
            page: PageItem::of(page),
            anchor,
            size: selected.iter().map(|l| l.len() + 1).sum(),
            markdown,
            headings,
            from,
            next,
        })
    }
}
