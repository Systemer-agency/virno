//! `fuel.waybill.fill {doc}` — the command «Заповнити» of the waybill form: takes the driver and
//! the expense account from the vehicle card and the odometer on departure from the previous
//! waybill, and adds one city segment for the whole mileage when the route is empty; returns the
//! recalculated document (not saved).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::DocInput;
use engine::usecase::{Access, Rule, Target};

use super::{FilledDocument, WAYBILL_FILL};
use crate::documents::waybill::{self, DOC_TYPE};

pub struct WaybillFill;

impl Query for WaybillFill {
    const NAME: &'static str = WAYBILL_FILL;
    /// A command of the form: needs `EDIT` on the document's type, or `CREATE` for an unsaved
    /// document. A document the body newly refers to needs its own `READ` (checked at the object
    /// stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Подорожній лист з картки ТЗ і попереднього листа (водій, одометр, рахунок витрат, маршрут), без запису";
    /// A form command that builds the document and stores nothing is a read; reading the previous
    /// waybill and the fuel balance of the tank without the waybill makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledDocument;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        input.run_read(|mut doc| {
            if doc.doc_type != DOC_TYPE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити так можна лише подорожній лист",
                ));
            }
            waybill::fill(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
