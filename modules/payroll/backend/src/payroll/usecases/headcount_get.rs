//! `payroll.headcount.get {org, period}`: the headcount of a month: the average number of staff
//! (Інструкція № 286; J0500111 рядок 091), staff on the last day, persons with a disability,
//! employees and civil-law contractors.

use engine::access::CatAction;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::Access;

use crate::hr::{Headcount, headcount};

engine::input! {
    #[derive(Debug)]
    pub struct HeadcountInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
    }
}

pub struct HeadcountGet;

impl Query for HeadcountGet {
    const NAME: &'static str = "payroll.headcount.get";
    /// The headcount is counted over the cards of the employees.
    const ACCESS: Access = Access::cat::<engine::kinds::Employee>(CatAction::Read);
    const DESCRIPTION: &'static str = "Чисельність працівників за місяць";
    const DETAILS: &'static str = "Чисельність працівників за місяць: середньооблікова кількість штатних працівників (Інструкція № 286), на кінець місяця, з інвалідністю, за ЦПХ.";
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = HeadcountInput;
    type Output = Headcount;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: HeadcountInput, ctx: &engine::ReadCtx<'_>) -> Result<Headcount> {
        ctx.catalog_item_of(Organization::CODE, &input.org)
            .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
        headcount(ctx, &input.org, *input.period)
    }
}
