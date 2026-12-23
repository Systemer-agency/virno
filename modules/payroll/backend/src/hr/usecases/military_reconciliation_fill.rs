//! `hr.militaryReconciliation.fill {doc}`: a command of the «Звіряння військового обліку» form. It
//! lists the discrepancies found in the cards of persons who are on military registration and
//! working on the document date (no military registration document, a document older than a year,
//! no number in the Register, no ТЦК or ВОС). A reconciliation with a ТЦК covers only the persons
//! of that ТЦК (пп. 34, 46 Порядку № 1487). Like the other form commands, it works on the unsaved
//! draft and writes nothing.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, InputCtx, Validate};

use crate::hr::documents::military_reconciliation::{FILL, MILITARY_RECONCILIATION, fill};

#[derive(Debug, Clone)]
pub struct MilitaryReconciliationFillInput {
    pub doc: DocInput,
}

impl Validate for MilitaryReconciliationFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        Ok(MilitaryReconciliationFillInput {
            doc: DocInput::validate_with(data, ctx, &json!({}))?,
        })
    }

    fn schema() -> Value {
        DocInput::schema()
    }
}

pub struct MilitaryReconciliationFill;

impl Query for MilitaryReconciliationFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки звіряння військового обліку з розбіжностей у картках осіб на обліку, без запису";
    const DETAILS: &'static str = "Заповнити звіряння військового обліку розбіжностями з карток осіб на обліку (без ВОД, ВОД старше року, без номера в Реєстрі, ТЦК або ВОС).";
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    /// A form command builds the document and stores nothing, so it is a read. It is a computation
    /// because it reads every person on the military register of the organization.
    type Speed = SlowOnLargeData;
    type Input = MilitaryReconciliationFillInput;
    type Output = Value;

    fn execute(&self, input: MilitaryReconciliationFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        input.doc.run_read(|mut doc| {
            if doc.doc_type != MILITARY_RECONCILIATION {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити можна лише звіряння військового обліку",
                ));
            }
            fill(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc)
        })
    }
}
