//! `org.diiaCityStatus.get {org, date?}` returns the status of a Дія Сіті resident in force on a
//! date (today by default), with `isResident`, which tells whether the status is acquired on that
//! date.

use super::{DiiaCityStatusRecord, status_json};
use crate::accounting::tax_profile::TaxProfileReadExt;
use crate::accounting::tax_profile::diia_city::DiiaCityReadExt;
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct DiiaCityStatusInput {
        org: ["required", "uuid"],
        date: "date",
    }
}

pub struct OrgDiiaCityStatusGet;

impl Query for OrgDiiaCityStatusGet {
    const NAME: &'static str = "org.diiaCityStatus.get";
    /// Reading the status of the organization requires reading its card (everyone has that right,
    /// the brick `base`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Read,
        crate::usecase::Target::Id("org"),
    );
    const DESCRIPTION: &'static str = "Статус Дія Сіті на дату";
    type Speed = crate::usecase::Fast;
    type Input = DiiaCityStatusInput;
    type Output = DiiaCityStatusRecord;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DiiaCityStatusInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<DiiaCityStatusRecord> {
        let date = input.date.map_or_else(|| ctx.today(), |d| d.into_inner());
        ctx.catalog_item_of("organization", &input.org)?;
        let (from, status) = ctx
            .diia_city_status(&input.org, date)?
            // saturate: no record: no date and the default status
            .map_or((None, Default::default()), |(f, s)| (Some(f), s));
        let mut v = status_json(&input.org, from, &status);
        v.record.is_resident = Some(ctx.tax_regime(&input.org, date)?.is_resident());
        Ok(v)
    }
}
