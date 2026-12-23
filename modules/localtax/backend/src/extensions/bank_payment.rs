//! Payment of a local tax: the module's extension of every bank payment (`ByCap<TaxPaymentBank>`).
//! Local taxes and fees are paid to the budget of the territorial community where the object is
//! (п. 266.9.1, 287.3, пп. 267.8.2 ПКУ), so a local tax payment names the community. The extension
//! adds the field «Громада» after the payment's tax, requires it for a local tax and reduces the
//! community's debt in `localtax.settlements`. The payee of such a payment (the community's
//! Treasury account) comes from the module's service `crate::ports::budget_payee`. Without the
//! module a payment has no such field.

use engine::extension::{Anchor, Checks, Draft, Extension, Moves, Phase, Read, RegisterKey};
use engine::kinds::Tax;
use engine::meta::Condition;
use engine::ports::{TaxPaymentBank, TaxPaymentOp, TaxPaymentView};
use engine::prelude::*;
use engine::typed::{ByCap, CapSource, DocFields, Kind, NoTables, Ref, RegisterRecord};

use super::tax::is_local;
use crate::model::catalogs::TerritorialCommunity;
use crate::registers::localtax_settlements::{LocalTaxSettlement, SettlementMove};

/// The module's field on a bank payment (read with `doc.ext_draft::<LocalTaxOnBankPayment>()`): the
/// community whose budget receives a local tax. The payment itself does not know it; without the
/// module there is no such field.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct LocalTaxOnBankPayment {
    #[field(
        label = "Громада (місцевий бюджет)",
        hint = "Для місцевих податків і зборів: громада за місцезнаходженням об'єкта оподаткування",
        visible_when(Condition::field_in(TaxPaymentView::F.operation, &[TaxPaymentOp::TaxPayment.code()]))
    )]
    pub community: Option<Ref<TerritorialCommunity>>,
}

/// The payment's community, read as a draft field: `None` if blank, an error if malformed (as with
/// `Fields::get_id`).
pub(crate) fn community(doc: &Document) -> Result<Option<Ref<TerritorialCommunity>>> {
    Ok(doc.ext_draft::<LocalTaxOnBankPayment>().strict()?.community)
}

/// The local tax that a payment pays; `None` for another operation, another tax or no tax.
fn local_tax(
    r: &dyn engine::BoundedReads,
    on: &CapSource<TaxPaymentView>,
) -> Result<Option<CatalogItem>> {
    if on.view.operation != Some(TaxPaymentOp::TaxPayment) {
        return Ok(None);
    }
    let Some(tax) = &on.view.tax else {
        return Ok(None);
    };
    // The payment itself reports a tax that is not in the catalog.
    match r.catalog_item_opt(&tax.id())? {
        Some(t) if t.catalog_type == Tax::CODE && is_local(&t)? => Ok(Some(t)),
        _ => Ok(None),
    }
}

impl Extension for LocalTaxOnBankPayment {
    type On = ByCap<TaxPaymentBank>;
    type Fields = Self;
    type Tables = NoTables;
    // After the tax of the payment.
    const ANCHOR: Anchor = Anchor::After(TaxPaymentView::F.tax.name());
    const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<LocalTaxSettlement>()];

    /// Posting: the community of a local tax is required and is a territorial community.
    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        let Some(tax) = local_tax(r, on)? else {
            return Ok(());
        };
        let f = Self::F;
        match &ext.community {
            None => {
                out.error(
                    f.community,
                    format!(
                        "Для місцевого податку «{}» вкажіть громаду: податок сплачується до бюджету за місцезнаходженням об'єкта (п. 266.9.1, 287.3 ПКУ)",
                        tax.name
                    ),
                );
            }
            Some(c) => {
                if r.catalog_item_opt(&c.id())?
                    .is_none_or(|c| c.catalog_type != TerritorialCommunity::CODE)
                {
                    out.error(
                        f.community,
                        "Оберіть територіальну громаду з довідника «Територіальні громади»",
                    );
                }
            }
        }
        Ok(())
    }

    /// The payment of a local tax lowers the debt of its community (the hryvnias of the payment).
    fn contribute(
        r: &PostingCtx<'_>,
        on: &Read<Self>,
        ext: &Draft<Self>,
        out: &mut Moves<Self>,
    ) -> Result<()> {
        let Some(community) = ext.community else {
            return Ok(());
        };
        let Some(tax) = local_tax(r.reads(), on)? else {
            return Ok(());
        };
        // The amount in hryvnias: the amount in the account's currency at the rate of the payment
        // date, as the payment's posting computes it. A blank amount does not post: the payment
        // rejects it («Сума має бути більшою за нуль»).
        let Some(amount) = on.view.amount else {
            return Ok(());
        };
        let holder =
            engine::cash::Holder::of_doc(r.reads(), engine::cash::HolderKind::Bank, &on.doc)?;
        // The payment plan's amount in hryvnias: the amount in the account's currency at the rate
        // of the date (the same conversion as in the payment's posting).
        let currency = holder.iso_currency()?;
        let amount = if holder.is_foreign() {
            kernel::FxRate::entered(currency, r.rate(&holder.currency)?)
                .map_err(|e| Error::validation(e.to_string()))?
                .convert(kernel::CurAmount::new(amount, currency))?
        } else {
            amount
        };
        out.movement(
            SettlementMove {
                tax: Ref::new(tax.id),
                community,
                amount,
            }
            .expense(),
        )?;
        Ok(())
    }
}
