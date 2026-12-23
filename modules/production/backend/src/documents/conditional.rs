//! The conditional supply of the materials of a lost product (п. 198.5 «г» ПКУ): a shortage of work
//! in progress (`production.wip_count`) and a defect returned by the customer
//! (`production.defect_act`; a provisional decision, the question is open) are goods used outside
//! the business activity. The base is the purchase price of the goods whose input VAT was in the
//! tax credit (п. 189.1 ПКУ): the material articles of the planned cost of the lost units, not the
//! whole cost (the salary and the overhead had no input VAT). The liability is posted as Дт 949 Кт
//! 641 (ПДВ), since Інструкція № 291 has no Дт 91 / 23 / 24 Кт 64, together with the event of the
//! consolidated tax invoice of type 13 (`engine::vat::conditional`).

use std::collections::BTreeMap;

use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::Ref;
use engine::vat::conditional::{self, ConditionalLine};

use crate::model::articles::Attrs;
use engine::acc;

/// The liabilities of one conditional supply: the VAT rate of the product, the base and the VAT.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Supply {
    pub rate: engine::vat::VatRate,
    pub base: Amount,
    pub vat: Amount,
}

/// The total of the material articles in `amounts` (by costing article): the purchase price of the
/// goods in the loss (п. 189.1 ПКУ).
pub(crate) fn materials_base(
    ctx: &dyn PostingReads,
    amounts: &[(Ref<ExpenseItem>, Amount)],
) -> Result<Amount> {
    let mut attrs = Attrs::new(ctx);
    let mut base = Amount::ZERO;
    for (article, amount) in amounts {
        if attrs
            .of(Some(&article.to_string()))?
            .cost_article
            .is_material()
        {
            base += *amount;
        }
    }
    Ok(base)
}

/// The supply of the materials `base` of `product` on `date` at the product's VAT rate (the basic
/// rate of the date if it has none); `None` for a zero or exempt rate or a zero base.
pub(crate) fn of_materials(
    ctx: &dyn PostingReads,
    date: Date,
    product: Ref<Item>,
    base: Amount,
) -> Result<Option<Supply>> {
    let rates = engine::vat::VatRates::on(ctx, date)?;
    // Uses the shared item rate rule (`engine::vat::item_rate`, пп. «а» п. 193.1 ПКУ).
    let vat_rate = engine::vat::item_rate_of(ctx, product, &rates)?;
    let line = ConditionalLine {
        rate: vat_rate,
        min_base: None,
    };
    Ok(conditional::liability(&rates, &line, base)
        .filter(|(_, vat)| !vat.is_zero())
        .map(|(base, vat)| Supply {
            rate: vat_rate,
            base,
            vat,
        }))
}

/// Books the supplies: per supply Дт 949 [expense item] Кт 641 (ПДВ)
/// (`engine::vat::liability::direct`), per VAT rate the `vat_events` event of the consolidated tax
/// invoice of type 13.
pub(crate) fn book(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    supplies: &[Supply],
    expense_item: Option<Ref<ExpenseItem>>,
    doc: &Document,
) -> Result<()> {
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let mut by_rate: BTreeMap<engine::vat::VatRate, (Amount, Amount)> = BTreeMap::new();
    for supply in supplies {
        let mut entry = GlEntry::between(
            acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),
            acc::TAX_LIABILITIES.account(),
            supply.vat,
        )
        .content(format!(
            "Податкові зобов'язання з ПДВ за пп. «г» п. 198.5 ПКУ, {}",
            doc.number
        ));
        if let Some(e) = expense_item {
            entry = entry.dr_subs([e.to_string()]);
        }
        set.entry(engine::vat::liability::direct(entry, tax.as_deref()));
        let e = by_rate
            .entry(supply.rate)
            .or_insert((Amount::ZERO, Amount::ZERO));
        e.0 += supply.base;
        e.1 += supply.vat;
    }
    for (rate, (base, vat)) in by_rate {
        set.movement(conditional::event(&rates, rate, base, vat, &doc.doc_type));
    }
    Ok(())
}
