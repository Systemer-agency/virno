//! The payee of a local tax payment (the extension point `engine::ports::BudgetPayee`): the
//! Treasury account of the payment's community, which is the field of the module's bank payment
//! extension (`crate::extensions::bank_payment`).

use engine::ports::{BudgetPayee, TaxPayee};
use engine::prelude::*;

use crate::extensions::bank_payment::community;
use crate::extensions::tax::is_local;
use crate::model::catalogs::CommunityData;

/// The payee of a local tax: the budget of the payment's community.
pub struct LocalTaxPayee;

impl BudgetPayee for LocalTaxPayee {
    fn payee(
        &self,
        ctx: &dyn BoundedReads,
        doc: &Document,
        tax: &CatalogItem,
    ) -> Result<Option<TaxPayee>> {
        if !is_local(tax)? {
            return Ok(None);
        }
        let Some(r) = community(doc)? else {
            return Ok(None);
        };
        let Some(c) = ctx.catalog_item_opt(&r.id())? else {
            return Ok(None);
        };
        let d = c.data_draft::<CommunityData>().strict()?;
        let p = TaxPayee {
            // saturate: a blank budget payee stays blank; the payment order asks for it
            name: d.budget_payee.unwrap_or_default().trim().to_string(),
            // saturate: a blank budget payee stays blank; the payment order asks for it
            code: d.budget_payee_code.unwrap_or_default().trim().to_string(),
            // saturate: a blank budget payee stays blank; the payment order asks for it
            iban: d.budget_iban.unwrap_or_default().trim().to_string(),
        };
        Ok((!p.name.is_empty() && !p.code.is_empty() && !p.iban.is_empty()).then_some(p))
    }

    fn payee_known(
        &self,
        _ctx: &dyn BoundedReads,
        doc: &Document,
        tax: &CatalogItem,
    ) -> Result<bool> {
        // The payee is the community's budget: its Treasury details are printed if the community
        // card has them.
        Ok(is_local(tax)? && community(doc)?.is_some())
    }
}
