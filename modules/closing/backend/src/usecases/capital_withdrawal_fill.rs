//! `closing.capitalWithdrawal.fill {doc}`: a command of the form «Операція з виведення капіталу
//! (Дія Сіті)». It computes the amounts from the history of the books (the payment of dividends by
//! the decisions, the reduction of the base by п. 60 підрозд. 4 розд. XX ПКУ, the base of the
//! payments to the payers of the single tax) and returns the recalculated document without saving
//! it. The form runs it on a new draft (`onNew`) and on an accepted change of the kind, the basis
//! or the date (`onChange`).

use engine::access::DocAction;
use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use engine::usecase::{Access, DocInput, Rule, Target};
use serde::Serialize;

use crate::documents::capital_withdrawal::{
    CapitalWithdrawal, FILL_WITHDRAWAL, WithdrawalHeader, choose_dividends_basis, fill_amounts,
};

/// The document filled, recalculated, not saved (the shape of `doc.get`).
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct FilledWithdrawal(pub Value);

pub struct CapitalWithdrawalFill;

impl Query for CapitalWithdrawalFill {
    const NAME: &'static str = FILL_WITHDRAWAL;
    /// A form command: it needs `EDIT` on the type of the document in the body, or `CREATE` for an
    /// unsaved one; a document that the body newly points to needs its `READ`.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Суми операції з виведення капіталу з даних обліку: виплата дивідендів, зменшення за п. 60, база, без запису";
    /// A form command builds the document and stores nothing, so it is a read; the dividend
    /// payments of the whole history make it a computation.
    type Speed = SlowOnLargeData;
    type Input = DocInput;
    type Output = FilledWithdrawal;

    fn execute(&self, input: DocInput, ctx: &ReadCtx<'_>) -> Result<FilledWithdrawal> {
        input.run_read(|mut doc| {
            if doc.doc_type != CapitalWithdrawal::CODE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити можна лише операцію з виведення капіталу",
                ));
            }
            // Choosing the basis fills the header fields from it (date, kind, participant) through
            // `fields_changed`, so only a draft with no kind chosen yet gets them here. The command
            // also runs when the kind or the date changes (`onChange`), and it neither turns a kind
            // the accountant chose back into the dividends (scenario
            // `closing/diia-city-one-basis-max-base`) nor moves a date the accountant has entered
            // since.
            let h = WithdrawalHeader::read_draft(&doc.header).strict()?;
            if h.kind.is_none()
                && let Some(basis) = h.basis
                && let Some(src) = ctx.document_opt(&basis.id())?
            {
                choose_dividends_basis(ctx, &mut doc, &src)?;
            }
            fill_amounts(ctx, &mut doc)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledWithdrawal)
        })
    }
}
