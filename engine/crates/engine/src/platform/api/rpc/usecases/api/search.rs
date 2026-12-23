//! `api.search {query, limit?, kinds?, module?}` finds methods, document and catalog types, reports
//! and recipes by the words of their names and labels, in Ukrainian or English, with the usual
//! abbreviations («ПН», «ОСВ»). A hit's `ref` is what the next call takes: `api.method {name}`,
//! `api.schema {ref}` or `api.guide {topic}`. For «Де це в програмі» it also finds screens
//! (sections, processors, settings, help pages, with the BAS words of the help), and every hit that
//! has a screen carries its `target` (`ui.target.resolve` gives its link).

use crate::app::App;
use crate::error::Result;
use crate::platform::api::openrpc::caller::Sight;
use crate::platform::api::openrpc::discovery::{self, SearchKind, SearchResult};
use crate::platform::api::openrpc::document;
use crate::platform::artifacts::{Artifact, OfCaller, Src};
use crate::usecase::result_schema_of;

crate::input! {
    #[derive(Debug)]
    pub struct ApiSearchInput {
        query: ["trim", "required", "string", {"max_length": 200}],
        limit: [{"default": 10}, "positive_integer", {"number_between": [1, 50]}],
        kinds: {"list_of": ["required", {"one_of": SearchKind}]},
        module: ["trim", "string"],
    }
}

pub struct ApiSearch;

impl Artifact for ApiSearch {
    const NAME: &'static str = "api.search";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str =
        "Пошук методів, типів документів, довідників, звітів, форм ДПС і рецептів за словами назв";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("query", "Запит"),
        ("limit", "Скільки знайдених показати"),
        ("kinds", "Види"),
        ("module", "Модуль"),
    ];
    type Scope = OfCaller;
    type Speed = crate::usecase::Fast;
    type Input = ApiSearchInput;
    type Output = SearchResult;

    fn build(&self, input: ApiSearchInput, src: Src<'_>) -> Result<SearchResult> {
        let doc = document(src.app());
        let kinds: Vec<SearchKind> = input
            .kinds
            // saturate: an optional parameter; no kinds means every kind
            .unwrap_or_default()
            .iter()
            .map(|k| k.get())
            .collect();
        // saturate: the limit is bounded by the schema of the input; it always fits usize
        let limit = usize::try_from(input.limit).unwrap_or(10);
        let module = input.module.as_deref().filter(|m| !m.is_empty());
        Ok(match super::caller(&src)? {
            None => discovery::search(&doc, &input.query, limit, &kinds, module),
            Some(caller) => Sight::new(&doc, caller).search(&input.query, limit, &kinds, module),
        })
    }

    fn result_schema() -> Option<serde_json::Value> {
        result_schema_of::<SearchResult>()
    }

    fn fingerprint(&self, app: &App) -> Result<Option<serde_json::Value>> {
        super::fingerprint(app)
    }
}
