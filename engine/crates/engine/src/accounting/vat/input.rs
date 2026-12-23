//! The input VAT of a document that is the basis of an incoming tax invoice without being a
//! purchase of its rows ([`crate::caps::Cap::VatInput`]): the fee of a commission agent in «Звіт
//! комісіонера», the services of a processor in «Надходження з переробки» (пп. 14.1.185, п. 198.1,
//! 198.6 ПКУ: the tax credit follows the registered tax invoice of the supplier of the services).
//! The module of the type tells the VAT module which rows of its document the supplier's tax
//! invoice has (a contribution to [`VatInputRows`]); the incoming tax invoice entered «на підставі»
//! the document takes them instead of the item rows of every table of the document (`mod-vat`).

use kernel::Amount;

use crate::error::Result;
use crate::fields::Row;
use crate::platform::app::{
    App, BuildView, ByDocType, Contribution, Many, Point, by_doc_type_of, verify_doc_types,
};
use crate::platform::declare::Findings;
use crate::platform::document::Document;

/// The input VAT of a document: the rows of the supplier's tax invoice (`item`, `qty`,
/// `price`, `amount` without VAT, `vatRate`, `vatAmount`), the amount with VAT and the VAT.
#[derive(Debug, Clone, PartialEq)]
pub struct VatInput {
    pub rows: Vec<Row>,
    pub gross: Amount,
    pub vat: Amount,
}

/// The rows of the input VAT of a document (a contribution to [`VatInputRows`]).
pub type InputRows = fn(&dyn crate::posting::BoundedReads, &Document) -> Result<VatInput>;

/// The extension point for the rows of the input VAT (`Many`): the [`InputRows`] of a document
/// type, one per type (a type given twice is D02).
pub struct VatInputRows;

// surface: the point VatInputRows — The extension point for the rows of the input VAT (`Many`).
impl Point for VatInputRows {
    type Item = ByDocType<InputRows>;
    type Arity = Many;
    const NAME: &'static str = "vat_input_rows";

    fn verify(items: &[Contribution<Self::Item>], view: &BuildView<'_>, out: &mut Findings) {
        verify_doc_types(Self::NAME, items, view, out);
    }
}

/// Returns the input VAT of `doc` if its module provides it. `None` means a purchase, whose item
/// rows are the rows of the supplier's tax invoice.
pub fn input_rows(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
) -> Option<Result<VatInput>> {
    let app: &App = ctx.app();
    by_doc_type_of(app.contributions::<VatInputRows>(), &doc.doc_type)
        .map(|c| c.run(|rows| (rows.item())(ctx, doc)))
}
