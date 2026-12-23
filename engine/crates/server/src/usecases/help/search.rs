//! `help.search {query, part?, limit?}`: finds the pages of the help «Можливості програми» and of
//! the book of accounting rules that contain every word of the query, best match first, each with
//! excerpts around the matches and the section of each excerpt (`crate::help::search`: the same
//! rules as the client's help search, including the synonyms of `engine/docs/help/synonyms.yaml`,
//! which hold the BAS words). A query with no searchable word, or with more than
//! `search::MAX_WORDS` different words, gives 1001, as does an empty or too long query.

use engine::usecase::ErrorCode;
use engine::{Error, FieldError};
use schemars::JsonSchema;
use serde::Serialize;

use super::PageItem;
use crate::help::library::Part;
use crate::help::search::{self, Refusal};
use crate::usecases::{Ctx, Queue, ServerAccess, ServerUseCase};

engine::input! {
    pub struct HelpSearchInput {
        query: ["trim", "required", {"max_length": 200}],
        part: {"one_of": Part},
        limit: ["positive_integer", {"max_number": 50}],
    }
}

/// An abbreviation in the query that is also searched as its expansion.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HelpSynonym {
    pub abbreviation: String,
    pub expansion: String,
}

/// A fragment of a page around a match.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HelpExcerpt {
    /// The heading of the excerpt's section; absent before the first heading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// `anchor` of `help.page.get` for that section.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    /// The words that matched are in `**…**`.
    pub text: String,
}

/// A page found.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HelpHit {
    #[serde(flatten)]
    pub page: PageItem,
    pub score: u32,
    pub excerpts: Vec<HelpExcerpt>,
}

/// What the query found.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HelpFound {
    /// The words searched for.
    pub words: Vec<String>,
    pub synonyms: Vec<HelpSynonym>,
    /// The number of pages found; `hits` holds the first `limit` of them.
    pub total: usize,
    pub hits: Vec<HelpHit>,
}

/// Pages without `limit`.
const DEFAULT_LIMIT: usize = 10;

#[derive(Default)]
pub struct HelpSearch;

impl ServerUseCase for HelpSearch {
    const NAME: &'static str = "help.search";
    const ACCESS: ServerAccess = ServerAccess::Base(engine::usecase::Access::Public);
    const DESCRIPTION: &'static str =
        "Пошук у довідці «Можливості програми» й книзі облікових правил";
    const DETAILS: &'static str = "Кожне слово запиту (до 10 різних) — початок слова сторінки; код об'єкта з підкресленням і номер пункту з крапкою (198.5) — одне слово; скорочення BAS (ПН, ОСВ, ЗП) шукаються й розгорнутими. Розділ уривка — help.page.get {id, anchor}.";
    const HINTS: &'static [(&'static str, &'static str)] = &[
        (
            "query",
            "Слова бухгалтера: «податкова накладна», «ПН», «361»",
        ),
        super::PART_HINT,
        ("limit", "Типово 10"),
    ];
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [ErrorCode] = &[];
    const SINCE: &'static str = engine::usecase::API_NEXT;
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    const QUEUE: Queue = Queue::Help;
    type Input = HelpSearchInput;
    type Output = HelpFound;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: HelpSearchInput, ctx: &mut Ctx<'_>) -> Result<HelpFound, Error> {
        crate::help::library::prepare(ctx.app(), &ctx.services().jobs);
        let part = input.part.map(|p| p.get());
        let limit = match input.limit {
            Some(n) => usize::try_from(n)
                .map_err(|_| Error::internal(format!("help.search: limit {n} поза межами")))?,
            None => DEFAULT_LIMIT,
        };
        let found = search::search(&input.query, part, limit).map_err(|refusal| {
            let message = match refusal {
                Refusal::NoWords => "Поле «Запит»: немає слова для пошуку — потрібні щонайменше дві літери чи цифри поспіль".to_string(),
                Refusal::TooManyWords => format!(
                    "Поле «Запит»: забагато слів — не більше {} різних",
                    search::MAX_WORDS
                ),
            };
            Error::Validation {
                messages: vec![FieldError::new("query", message)],
            }
        })?;
        Ok(HelpFound {
            words: found.words,
            synonyms: found
                .synonyms
                .into_iter()
                .map(|(abbreviation, expansion)| HelpSynonym {
                    abbreviation,
                    expansion,
                })
                .collect(),
            total: found.total,
            hits: found
                .hits
                .into_iter()
                .map(|h| HelpHit {
                    page: PageItem::of(h.page),
                    score: h.score,
                    excerpts: h
                        .excerpts
                        .into_iter()
                        .map(|e| {
                            let (heading, anchor) = e.heading.unzip();
                            HelpExcerpt {
                                heading,
                                anchor,
                                text: e.text,
                            }
                        })
                        .collect(),
                })
                .collect(),
        })
    }
}
