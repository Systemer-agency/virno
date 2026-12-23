//! `retail.writeoff.fillNaturalLoss {doc}` is a command of the retail write-off form. It calculates
//! the natural loss within the norms on the turnover between two counts (наказ Мінторгу СРСР від
//! 02.04.1987 № 88, п. 5–9 Інструкції), splits the shortage rows into natural loss and the rest,
//! and returns the recalculated document (not saved).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, ErrorCode};

use super::FilledDocument;
use crate::documents::codes::RETAIL_WRITEOFF;
use crate::documents::retail_writeoff::{CALC_NATURAL_LOSS, apply_natural_loss};

pub struct WriteoffFillNaturalLoss;

impl Query for WriteoffFillNaturalLoss {
    const NAME: &'static str = CALC_NATURAL_LOSS;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str =
        "Рядки природного убутку за нормами для списання товарів у роздробі, без запису";
    /// No such store, count or item (1004); the store has no sale value to compute the average
    /// markup percentage from (1006).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    /// A form command builds the document and stores nothing, so it is a read; the turnover between
    /// two counts reads the movements of `retail.sales` for a period, so it is a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|doc| {
            if doc.doc_type != RETAIL_WRITEOFF {
                return Err(Error::field(
                    "doc.type",
                    "Природний убуток розраховується лише в документі «Списання товарів у роздробі»",
                ));
            }
            let mut doc = ctx.draft_recalc(doc, &[])?.0;
            apply_natural_loss(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
