//! `production.costArticle.set {items:[{expenseItem, costArticle, overheadBehavior, element}]}`
//! stores the attributes of expense items as cost articles in their cards (the fields of the
//! module's extension; written through the catalog API, so every change is a version of the card).
//! It reports all errors together and writes nothing if there is any.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::{Access, DryRun};

use super::ARTICLES_SET;
use crate::model::articles::{ArticleChange, Behavior, CostArticle, Element, set};

engine::input! {
    #[derive(Debug)]
    pub struct ArticlesSetInput {
        items: ["required", {"list_of_objects": {
            expenseItem: ["required", "uuid"],
            costArticle: ["required", {"one_of": CostArticle}],
            overheadBehavior: ["required", {"one_of": Behavior}],
            element: ["required", {"one_of": Element}],
        }}],
    }
}

pub struct CostArticleSet;

impl Command for CostArticleSet {
    const NAME: &'static str = ARTICLES_SET;
    /// The writing method of the processor «Статті калькуляції»: `RUN`.
    const ACCESS: Access = Access::processor("production.costArticle.list", ProcAction::Run);
    const DESCRIPTION: &'static str = "Записати атрибути статей калькуляції";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("items", "Статті"),
        ("items.expenseItem", "Стаття витрат"),
        ("items.costArticle", "Стаття калькуляції"),
        ("items.overheadBehavior", "Поведінка ЗВВ"),
        ("items.element", "Елемент витрат"),
    ];
    type Input = ArticlesSetInput;
    /// It saves the cards of the expense items.
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    /// The method answers with a receipt: the expense items whose cards were changed. The table of
    /// articles is read again with `production.costArticle.list`.
    type Output = Vec<Id>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ArticlesSetInput, ctx: &mut WriteCtx<'_>) -> Result<Vec<Id>> {
        let mut changes = Vec::new();
        for i in input.items {
            changes.push(ArticleChange {
                expense_item: *i.expense_item,
                cost_article: i.cost_article.get(),
                overhead_behavior: i.overhead_behavior.get(),
                element: i.element.get(),
            });
        }
        set(ctx, &changes)
    }
}
