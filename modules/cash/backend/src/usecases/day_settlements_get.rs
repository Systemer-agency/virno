//! `cash.daySettlements.get {org, date, counterparty?}`: a day's cash settlements per counterparty
//! and direction, with the limit of п. 6 розд. II Положення НБУ № 148 (10 000 грн with businesses,
//! 50 000 грн with individuals) and the amount still available. It lets the client warn before a
//! cash order is saved.

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::queries::limits::{DayTotal, day_totals};

engine::input! {
    #[derive(Debug)]
    pub struct DaySettlementsInput {
        org: ["required", "uuid"],
        date: ["required", "date"],
        counterparty: "uuid",
    }
}

pub struct DaySettlementsGet;

impl Query for DaySettlementsGet {
    const NAME: &'static str = "cash.daySettlements.get";
    /// The data of the report «Розрахунки готівкою з контрагентами (гранична сума)».
    const ACCESS: Access = Access::report_of("cash.settlements_limit");
    const DESCRIPTION: &'static str = "Розрахунки готівкою за день з контрагентами і гранична сума (п. 6 розд. II Положення НБУ № 148)";
    const LABELS: &'static [(&'static str, &'static str)] = &[("counterparty", "Контрагент")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = DaySettlementsInput;
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Output = Vec<DayTotal>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DaySettlementsInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Vec<DayTotal>> {
        ctx.catalog_item_of(Organization::CODE, &input.org)?;
        day_totals(
            ctx,
            &input.org,
            *input.date,
            input
                .counterparty
                .map(|c| engine::typed::Ref::new(Valid::into_inner(c))),
        )
    }
}
