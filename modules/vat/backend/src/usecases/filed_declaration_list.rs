//! `vat.filedDeclaration.list {org, from?, to?}`: the filed revisions of the VAT return, read back
//! from the journal of submissions: returns and clarifying calculations with their main lines.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use schemars::JsonSchema;
use serde::Serialize;

use crate::vat_return::queries::filed::{Filed, Source};

engine::input! {
    #[derive(Debug)]
    pub struct FiledReturnsInput {
        org: ["required", "uuid"],
        from: "period",
        to: "period",
    }
}

/// One filed file.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatFiledReturn")]
pub struct FiledReturn {
    pub period: Period,
    pub source: Source,
    #[schemars(with = "String", extend("enum" = <engine::platform::api::target::RegformState as engine::codes::CodeEnum>::CODES))]
    pub state: regforms::DocState,
    pub file_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document: Option<Id>,
    pub filed_at: Date,
    #[schemars(with = "String", extend("enum" = <regforms::journal::Status as engine::codes::CodeEnum>::CODES))]
    pub status: regforms::journal::Status,
    /// Lines 9, 17, 18, 19, 20.2, 21 (column 5 of a calculation).
    pub lines: serde_json::Map<String, Value>,
    /// The latest revision of its period.
    pub current: bool,
}

pub struct FiledDeclarationList;

impl Query for FiledDeclarationList {
    const NAME: &'static str = "vat.filedDeclaration.list";
    /// A screen of the «Декларація з ПДВ» processor: `VIEW`.
    const ACCESS: Access = Access::processor("vat.declaration.get", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Подані редакції декларації з ПДВ (декларації й уточнюючі розрахунки)";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("from", "Перший місяць"), ("to", "Останній місяць")];
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::Fast;
    type Input = FiledReturnsInput;
    type Output = Vec<FiledReturn>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: FiledReturnsInput,
        ctx: &dyn engine::InteractiveReads,
    ) -> Result<Vec<FiledReturn>> {
        super::require_org(ctx, &input.org)?;
        let filed = Filed::load(ctx, &input.org, None)?;
        let mut out = Vec::new();
        for r in &filed.revisions {
            if input.from.is_some_and(|f| r.period < *f) || input.to.is_some_and(|t| r.period > *t)
            {
                continue;
            }
            let mut lines = serde_json::Map::new();
            {
                use crate::vat_return::domain::lines::{L9, L17, L18, L19, L20_2, L21};
                for code in [L9, L17, L18, L19, L20_2, L21] {
                    lines.insert(code.to_string(), json!(r.vat(&code)));
                }
            }
            let current = filed
                .latest(r.period)
                .is_some_and(|l| l.submission.id == r.submission.id);
            out.push(FiledReturn {
                period: r.period,
                source: r.source,
                state: r.submission.state,
                file_name: r.submission.file_name.clone(),
                document: r.document,
                filed_at: r.submission.d_fill,
                status: r.submission.status,
                lines,
                current,
            });
        }
        Ok(out)
    }
}
