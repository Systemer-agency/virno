//! `fop.status.get {org, date?}` — the tax status of a single tax payer on a date
//!  with the use of the income limit (п. 291.4 ПКУ).

use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use kernel::OnDate;
use schemars::JsonSchema;
use serde::Serialize;

use crate::model::rates::YearRates;
use crate::model::status::Timeline;
use crate::queries::limit::{self, LimitState};

engine::input! {
    #[derive(Debug)]
    pub struct StatusInput {
        org: ["required", "uuid"],
        date: ["date"],
    }
}

/// The tax status on a date.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FopStatus")]
pub struct StatusOutput {
    pub date: Date,
    /// `false` if there is no status on the date (not a payer, before registration, after
    /// termination).
    pub payer: bool,
    /// `SINGLE` (the single tax) or `GENERAL` (the general system).
    pub system: Option<String>,
    /// The group of the single tax: 1, 2 or 3.
    pub group: Option<u8>,
    /// The rate of the 3rd group: `WITH_VAT` (with the VAT paid separately) or `WITHOUT_VAT`.
    pub rate: Option<String>,
    pub vat_payer: bool,
    /// The monthly rate of groups 1–2 set by the local council.
    pub fixed_rate: Option<Amount>,
    /// The status in words.
    pub label: Option<String>,
    /// The date the status is valid from.
    pub valid_from: Option<Date>,
    /// The document «Податковий статус».
    pub document: Option<Id>,
    /// The use of the income limit (a single tax payer only).
    pub limit: Option<LimitState>,
}

pub struct StatusGet;

impl Query for StatusGet {
    const NAME: &'static str = "fop.status.get";
    /// The status and the limit of the payer are one screen: the right of the report «Ліміт доходу
    /// платника єдиного податку».
    const ACCESS: Access = Access::report_of("fop.limit_monitor");
    const DESCRIPTION: &'static str =
        "Податковий статус платника єдиного податку на дату і використання ліміту доходу";
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    /// The answer remembered (M3 Memo, [`super::kept`]); a computation only when it must be
    /// computed again.
    type Speed = engine::usecase::FastOrComputes;
    type Input = StatusInput;
    /// [`StatusOutput`] as kept.
    type Output = Value;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<StatusOutput>()
    }

    fn execute<'c>(
        &self,
        input: StatusInput,
        phase: &'c engine::usecase::Phase<'c>,
    ) -> Result<engine::usecase::FastOrComputesAnswer<Value>> {
        engine::verdict::escalation::fast_or_computes(phase, |ctx| {
            super::require_org(ctx, &input.org)?;
            let date = input
                .date
                .map(Valid::into_inner)
                .unwrap_or_else(|| ctx.today());
            super::kept::status(ctx, &input.org, date)
        })
    }
}

/// The status of `org` on `date` and the use of its limit (the answer of `fop.status.get`).
pub(crate) fn status_on(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<StatusOutput> {
    let t = Timeline::load(ctx, org)?;
    let s = t.on(date).map(OnDate::into_value);
    let limit = match s {
        Some(st) if st.is_single() => {
            let rates = YearRates::load(ctx, kernel::Year::of(date))?;
            Some(limit::limit_state(
                ctx,
                org,
                &t,
                &rates,
                kernel::Year::of(date),
                date,
            )?)
        }
        _ => None,
    };
    Ok(StatusOutput {
        date,
        payer: s.is_some(),
        system: s.map(|s| {
            if s.is_single() {
                "SINGLE".into()
            } else {
                "GENERAL".into()
            }
        }),
        group: s.and_then(|s| s.group).map(|g| g.number()),
        rate: s.and_then(|s| s.rate).map(|r| r.code().to_string()),
        vat_payer: s.is_some_and(|s| s.vat_payer),
        fixed_rate: s
            .filter(|s| s.group.is_some_and(crate::model::status::Group::is_fixed))
            .map(|s| s.fixed_rate),
        label: s.map(|s| s.label_on(ctx, date)).transpose()?,
        valid_from: s.map(|s| s.valid_from),
        document: s.map(|s| s.doc),
        limit,
    })
}
