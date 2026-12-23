//! The tax payment (`cash.bank_payment`, «Сплата податків і зборів») consumes the optional
//! extension point [`BudgetPayee`]: a module that keeps its own settlements with a budget (the
//! local taxes of the communities) supplies the payee for payments of its taxes. What it adds to
//! the payment itself (its field, check and movements) is its own extension of bank payments.
//! `mod-cash` knows nothing about communities, and without that module the payee comes from the
//! `tax` catalog.

use engine::ports::BudgetPayee;
use engine::prelude::*;

use crate::documents::bank_payment::tax_payee::TaxPayee;

fn port(ctx: &dyn engine::BoundedReads) -> Option<&dyn BudgetPayee> {
    ctx.port::<dyn BudgetPayee>()
}

/// Returns the payee that the module gives, if it knows it.
pub fn payee(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    tax: &CatalogItem,
) -> Result<Option<TaxPayee>> {
    match port(ctx) {
        Some(p) => p.payee(ctx, doc, tax),
        None => Ok(None),
    }
}

/// Whether the module settles the payee of the payment.
pub fn payee_known(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    tax: &CatalogItem,
) -> Result<bool> {
    match port(ctx) {
        Some(p) => p.payee_known(ctx, doc, tax),
        None => Ok(false),
    }
}
