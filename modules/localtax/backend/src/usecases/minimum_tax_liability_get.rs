//! `localtax.minimumTaxLiability.get {org, year}` — the minimum tax liability of the agricultural plots (ст. 38-1
//! ПКУ): the source of the annex МПЗ of the profit tax return (п. 141.9 ПКУ).

use engine::notice::Notices;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use schemars::JsonSchema;
use serde::Serialize;

use crate::queries::land::mpz_rows;

engine::input! {
    #[derive(Debug)]
    pub struct MpzInput {
        org: ["required", "uuid"],
        year: ["required", "positive_integer"],
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LocalTaxMpzLine")]
pub struct MpzLine {
    pub object: Id,
    pub name: String,
    pub cadastral_number: String,
    pub purpose: String,
    /// НГО of the plot (НГОд).
    pub ngo: Amount,
    pub months: u32,
    pub mpz: Amount,
    /// The minimum of п. 74 підрозд. 10 розд. XX ПКУ (700 / 1 400 грн з 1 га × S × М / 12) when
    /// it is the МПЗ of the plot.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum: Option<Amount>,
    /// The plot's land payment for the year.
    pub land_tax: Amount,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LocalTaxMpz")]
pub struct MpzOutput {
    pub rows: Vec<MpzLine>,
    pub total: Amount,
    pub land_tax: Amount,
    /// The plots that cannot be calculated: the notices of the catalogue `localtax`.
    #[serde(default, skip_serializing_if = "Notices::is_empty")]
    pub problems: Notices,
}

pub struct MinimumTaxLiabilityGet;

impl Query for MinimumTaxLiabilityGet {
    const NAME: &'static str = "localtax.minimumTaxLiability.get";
    /// The data of the report «Мінімальне податкове зобов'язання (МПЗ)».
    const ACCESS: Access = Access::report_of("localtax.mpz");
    const DESCRIPTION: &'static str = "Мінімальне податкове зобов'язання за земельними ділянками сільськогосподарських угідь (ст. 38-1 ПКУ)";
    const LABELS: &'static [(&'static str, &'static str)] = &[("year", "Рік")];
    /// An unknown organization or community; the coefficient of МПЗ not set on 1 January.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = MpzInput;
    type Output = MpzOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: MpzInput, ctx: &engine::ReadCtx<'_>) -> Result<MpzOutput> {
        super::require_org(ctx, &input.org)?;
        let (rows, problems) = mpz_rows(ctx, &input.org, super::year(input.year)?)?;
        let total = rows.iter().fold(Amount::ZERO, |a, r| a + r.mpz);
        let land_tax = rows.iter().fold(Amount::ZERO, |a, r| a + r.land_tax);
        Ok(MpzOutput {
            rows: rows
                .into_iter()
                .map(|r| MpzLine {
                    object: r.plot.id.id(),
                    name: r.plot.name,
                    cadastral_number: r.plot.cadastral,
                    purpose: r.plot.purpose,
                    ngo: r.ngo,
                    months: r.months,
                    mpz: r.mpz,
                    minimum: r.minimum,
                    land_tax: r.land_tax,
                })
                .collect(),
            total,
            land_tax,
            problems: problems.into_iter().collect(),
        })
    }
}
