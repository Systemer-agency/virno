//! `help.page.list {part?}`: lists the pages of the help «Можливості програми» and of the book of
//! accounting rules in table-of-contents order.

use engine::Error;
use schemars::JsonSchema;
use serde::Serialize;

use super::PageItem;
use crate::help::library::{self, Part};
use crate::usecases::{Ctx, Queue, ServerAccess, ServerUseCase};

engine::input! {
    pub struct HelpPageListInput {
        part: {"one_of": Part},
    }
}

/// The pages.
#[derive(Debug, Serialize, JsonSchema)]
pub struct HelpPages {
    pub pages: Vec<PageItem>,
}

#[derive(Default)]
pub struct HelpPageList;

impl ServerUseCase for HelpPageList {
    const NAME: &'static str = "help.page.list";
    const ACCESS: ServerAccess = ServerAccess::Base(engine::usecase::Access::Public);
    const DESCRIPTION: &'static str =
        "Сторінки довідки «Можливості програми» й книги облікових правил";
    const DETAILS: &'static str =
        "Текст сторінки — help.page.get {id}, пошук — help.search {query}.";
    const HINTS: &'static [(&'static str, &'static str)] = &[super::PART_HINT];
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const SINCE: &'static str = engine::usecase::API_NEXT;
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    const QUEUE: Queue = Queue::Help;
    type Input = HelpPageListInput;
    type Output = HelpPages;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: HelpPageListInput, ctx: &mut Ctx<'_>) -> Result<HelpPages, Error> {
        crate::help::library::prepare(ctx.app(), &ctx.services().jobs);
        let part = input.part.map(|p| p.get());
        Ok(HelpPages {
            pages: library::pages(part).map(PageItem::of).collect(),
        })
    }
}
