//! `profitTax.declaration.get {org, year, quarter?}`: the profit tax return (J0100130) with its
//! lines, the appendix РІ and the DPS XML (regforms, XSD J0100130). Without `quarter` it covers the
//! year.

use engine::prelude::*;
use engine::usecase::Access;

use crate::reports::profit_tax_declaration::{ProfitTaxDeclaration, profit_tax_declaration};

engine::input! {
    #[derive(Debug)]
    pub struct ProfitTaxDeclarationInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
        quarter: ["positive_integer", {"max_number": 4}],
    }
}

pub struct ProfitTaxDeclarationGet;

impl Query for ProfitTaxDeclarationGet {
    const NAME: &'static str = "profitTax.declaration.get";
    /// The data of the report «Декларація з податку на прибуток».
    const ACCESS: Access = Access::report_of("closing.profit_tax_declaration");
    const DESCRIPTION: &'static str =
        "Декларація з податку на прибуток (J0100130): рядки, додаток РІ і XML для ДПС";
    /// An unknown organization; the declaration cannot be built (the regime, the year).
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ProfitTaxDeclarationInput;
    type Output = ProfitTaxDeclaration;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ProfitTaxDeclarationInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<ProfitTaxDeclaration> {
        let year = i32::try_from(input.year).map_err(|_| {
            Error::field(
                "year",
                format!("Рік {} поза допустимим діапазоном", input.year),
            )
        })?;
        // saturate: a quarter out of u32 is no quarter (the input is validated 1–4)
        let quarter = input.quarter.and_then(|q| u32::try_from(q).ok());
        profit_tax_declaration(ctx, &input.org, year, quarter)
    }
}
