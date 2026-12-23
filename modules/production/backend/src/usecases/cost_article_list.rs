//! `production.costArticle.list {}` returns the expense items with their attributes as cost
//! articles of production: the costing article, the overhead behaviour (variable / fixed, НП(С)БО
//! 16 п. 16) and the element of operating costs (НП(С)БО 16 п. 21–26).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use super::ARTICLES;
use crate::model::articles::{ArticleRow, list};

/// No parameters.
pub type ArticlesListInput = NoInput;

pub struct CostArticleList;

impl Query for CostArticleList {
    const NAME: &'static str = ARTICLES;
    /// A method of the «Статті калькуляції» processor.
    const ACCESS: Access = Access::processor("production.costArticle.list", ProcAction::View);
    const DESCRIPTION: &'static str = "Статті калькуляції: статті витрат з атрибутами виробництва (стаття калькуляції, поведінка ЗВВ, елемент витрат)";
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ArticlesListInput;
    type Output = Vec<ArticleRow>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        _input: ArticlesListInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Vec<ArticleRow>> {
        list(ctx)
    }
}
