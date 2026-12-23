//! `statements.mapping.get`: the mapping of accounts to the lines of the financial statements
//! (forms 1-м, 2-м and 2-мс) and its version.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::model::edition::Element;
use crate::model::mapping::{
    BS_EXCLUDED, BS_LINES, BS_MEMOS, BS_RULES, ELEMENT_ACCOUNTS_8, ELEMENT_COST_ACCOUNTS,
    ELEMENT_INTERNAL, EditionPart, IS_LINES, IS_LINES_MICRO, MAPPING_VERSION,
};

/// The mapping of the chart of accounts to the lines of the forms 1-м, 2-м and 2-мс.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StatementsMapping")]
pub struct MappingOutput {
    pub version: &'static str,
    /// `{lines, rules, memos, excluded}`: the lines and rules of the form 1-м edition (for their
    /// shape, see `statements.edition.list`) and the accounts left out of the balance sheet.
    pub balance_sheet: Value,
    /// `{lines, micro: {form, lines}, elements: {class8, costAccounts, internal}}` for forms 2-м
    /// and 2-мс and for the elements of operating expenses.
    pub income_statement: Value,
}

/// The mapping of the balance sheet (form 1-м).
#[derive(Serialize)]
struct BalanceSheetMapping {
    lines: &'static EditionPart,
    rules: &'static EditionPart,
    memos: &'static EditionPart,
    excluded: &'static [&'static str],
}

/// The lines of form 2-мс.
#[derive(Serialize)]
struct MicroMapping {
    form: &'static str,
    lines: &'static EditionPart,
}

/// The elements of operating expenses (section II of 2-м, section III of form 2).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ElementsMapping {
    class8: &'static [(&'static str, Element)],
    cost_accounts: &'static [&'static str],
    internal: &'static [&'static str],
}

/// The mapping of the income statement.
#[derive(Serialize)]
struct IncomeStatementMapping {
    lines: &'static EditionPart,
    micro: MicroMapping,
    elements: ElementsMapping,
}

fn value_of<T: Serialize>(t: &T) -> Result<Value> {
    serde_json::to_value(t).map_err(|e| Error::internal(e.to_string()))
}

pub struct MappingGet;

impl Query for MappingGet {
    const NAME: &'static str = "statements.mapping.get";
    /// A method of the screen «Фінансова звітність: комплект і затвердження». It writes nothing, so
    /// it needs `VIEW` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Відповідність рахунків рядкам фінансової звітності (форми 1-м і 2-м) з версією";
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = MappingOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        _input: NoInput,
        _ctx: &dyn engine::InteractiveReads,
    ) -> Result<MappingOutput> {
        Ok(MappingOutput {
            version: MAPPING_VERSION,
            balance_sheet: value_of(&BalanceSheetMapping {
                lines: &BS_LINES,
                rules: &BS_RULES,
                memos: &BS_MEMOS,
                excluded: BS_EXCLUDED,
            })?,
            income_statement: value_of(&IncomeStatementMapping {
                lines: &IS_LINES,
                micro: MicroMapping {
                    form: "2-мс",
                    lines: &IS_LINES_MICRO,
                },
                elements: ElementsMapping {
                    class8: ELEMENT_ACCOUNTS_8,
                    cost_accounts: ELEMENT_COST_ACCOUNTS,
                    internal: ELEMENT_INTERNAL,
                },
            })?,
        })
    }
}
