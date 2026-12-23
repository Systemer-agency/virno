//! `closing.doubtfulDebtAssessment.fill {doc}`: a command of the form «Оцінка сумнівної
//! дебіторської заборгованості». It fills the act with every debtor that has a balance on the
//! receivable accounts of the reserve on the act's date and returns it recalculated without saving
//! it.

use engine::access::DocAction;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::{Access, DocInput, Rule, Target};
use serde::Serialize;

use crate::documents::doubtful_debt_assessment::{
    DoubtfulDebtAssessment, FILL_ASSESSMENT, fill_assessment,
};

/// The document filled, recalculated, not saved (the shape of `doc.get`).
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct FilledAssessment(pub Value);

pub struct DoubtfulDebtAssessmentFill;

impl Query for DoubtfulDebtAssessmentFill {
    const NAME: &'static str = FILL_ASSESSMENT;
    /// A form command: it needs `EDIT` on the type of the document in the body, or `CREATE` for an
    /// unsaved one; a document that the body newly points to needs its `READ`.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки акта оцінки сумнівної заборгованості з сальдо дебіторів на дату оцінки, без запису";
    /// A form command builds the document and stores nothing, so it is a read; the balances of
    /// every debtor on the accounts of the reserve make it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledAssessment;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledAssessment> {
        input.run_read(|mut doc| {
            if doc.doc_type != DoubtfulDebtAssessment::CODE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити дебіторами можна лише акт оцінки сумнівної дебіторської заборгованості",
                ));
            }
            fill_assessment(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledAssessment)
        })
    }
}
