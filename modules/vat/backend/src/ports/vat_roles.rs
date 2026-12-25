//! The module's `engine::ports::VatPostingRoles`: the roles of the VAT entries of those tax
//! documents whose shape alone does not tell their role or the return period they belong to
//! (`engine::vat::role`):
//!
//! * a tax invoice of type 14 (services of a nonresident, ПКУ п. 208.2): its liability Дт 644 Кт
//!   641 on its date (`engine::vat::liability::reverse_charge_on_644`) has the role «зобов'язання»,
//!   not a decrease of the credit; its credit Дт 641 Кт 644 on the registration is «кредит» of the
//!   month it was drawn up if registered in time, and of the month of the registration otherwise
//!   (ПКУ п. 198.2, 201.10);
//! * an adjustment of a tax invoice of type 14 books its liability and its credit between 641 and
//!   644: its kind tells them apart (an increase: Кт 641 — the liability, Дт 641 — the credit;
//!   a decrease: Кт 641 — the credit falls, Дт 641 — the liability falls);
//! * a registered decreasing adjustment Дт 641 Кт 643 — the adjustment of the liabilities of the
//!   period it is declared in ([`crate::vat_return::queries::declaration::decrease_declared_on`]);
//! * the calculator of line 15 (`vat.line15`, Дт 644 Кт 641): an adjustment of the credit; its
//!   line of a refund of a prepayment past the term (ПН «на себе») and of a payable written off
//!   under the same option (Дт 949 Кт 641) — the liability of line 4.1.

use engine::accounting::vat::role::{SideKind, VatPosting, VatPostingRole};
use engine::platform::ledger::gl::StoredGlEntry;
use engine::ports::VatPostingRoles;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::calculators::vat_line15;
use crate::invoices::documents::{TAX_ADJUSTMENT, is_reverse_charge};

/// The roles of the entries of the module's tax documents.
pub struct TaxDocumentRoles;

/// Which side of an entry is 641 «ПДВ»: `Some(true)` — the credit, `Some(false)` — the debit.
fn vat_on_credit(ctx: &dyn PostingReads, e: &StoredGlEntry) -> Result<Option<bool>> {
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    let g = &e.entry;
    let dr = SideKind::of(&g.dr, g.dr_sub[0].as_deref(), tax.as_deref());
    let cr = SideKind::of(&g.cr, g.cr_sub[0].as_deref(), tax.as_deref());
    Ok(match (dr, cr) {
        (SideKind::Vat641, SideKind::Credit644) => Some(false),
        (SideKind::Credit644, SideKind::Vat641) => Some(true),
        (SideKind::Vat641, SideKind::Liabilities643) => Some(false),
        _ => None,
    })
}

impl VatPostingRoles for TaxDocumentRoles {
    fn role(
        &self,
        ctx: &dyn PostingReads,
        doc: Option<&Document>,
        e: &StoredGlEntry,
    ) -> Result<Option<VatPosting>> {
        let date = e.moment.date;
        // These are entries of the line 15 calculator, whatever document it is recorded on.
        if e.source == vat_line15::CODE {
            let role = if e.line_no == vat_line15::SELF_INVOICE_LINE
                || vat_line15::is_write_off_liability(e.line_no)
            {
                VatPostingRole::Liability
            } else {
                VatPostingRole::CreditAdjustment
            };
            return Ok(Some(VatPosting::new(role, date)));
        }
        let Some(d) = doc else {
            return Ok(None);
        };
        let Some(on_credit) = vat_on_credit(ctx, e)? else {
            return Ok(None);
        };
        let reverse_charge = engine::vat::liability::reverse_charge_on_644();
        if is_reverse_charge(d)? && reverse_charge {
            return Ok(Some(if on_credit {
                // This is the liability of the invoice on its date (п. 208.2).
                VatPosting::new(VatPostingRole::Liability, date)
            } else {
                // The credit: the month of the invoice when registered in time (п. 198.2).
                let deadline =
                    crate::domain::rules::DeadlineRules::load(ctx, d.date)?.deadline(d.date);
                let declared = if date <= deadline { d.date } else { date };
                VatPosting::new(VatPostingRole::Credit, declared)
            }));
        }
        // A registration that charges the liabilities of п. 198.5 ПКУ of an assignment of the right
        // to the goods of its advance in the locked period: its Дт 644 Кт 641 is a liability of the
        // registration's date, like the assignment's own (`mod-trade`).
        if d.doc_type == crate::invoices::documents::INCOMING
            && on_credit
            && ctx.recorder_movements(&d.id)?.iter().any(|m| {
                m.attrs
                    .as_ref()
                    .is_some_and(|a| a.get(engine::ports::ASSIGNMENT_ATTR).is_some())
            })
        {
            return Ok(Some(VatPosting::new(VatPostingRole::Liability, date)));
        }
        if d.doc_type != TAX_ADJUSTMENT {
            return Ok(None);
        }
        let h = crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader::F;
        let increase = crate::invoices::documents::tax_adjustment::is_increase(d)?;
        let adjusts_reverse_charge = match d.header.read(h.tax_invoice)? {
            Some(ti) => {
                ctx.document_opt(&ti.id())?
                    .map(|t| is_reverse_charge(&t))
                    .transpose()?
                    == Some(true)
            }
            None => false,
        };
        if adjusts_reverse_charge && reverse_charge {
            let role = match (on_credit, increase) {
                (true, true) | (false, false) => VatPostingRole::Liability,
                (true, false) | (false, true) => VatPostingRole::Credit,
            };
            return Ok(Some(VatPosting::new(role, date)));
        }
        let closes_decrease =
            !on_credit && !increase && engine::acc::TAX_LIABILITIES.covers(&e.entry.cr);
        if closes_decrease {
            let declared =
                crate::vat_return::queries::declaration::decrease_declared_on(ctx, d, date)?;
            return Ok(Some(VatPosting::new(
                VatPostingRole::LiabilityAdjustment,
                declared,
            )));
        }
        Ok(None)
    }
}
