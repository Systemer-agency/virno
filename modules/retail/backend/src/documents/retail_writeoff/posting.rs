//! Posting of a write-off (the table of entries is in the document type's documentation): 947 at
//! cost, 285 for the markup, 072 / 375 by row kind, the VAT of a conditional supply (п. 198.5 ПКУ)
//! on flagged rows, `retail.stock`.

use std::collections::BTreeMap;

use engine::acc;
use engine::core_catalogs::IncomeItem;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{FieldSet, Kind, Ref};
use kernel::Rounding;

use super::{LossKind, WriteoffHeader, off_lines};
use crate::documents::common::{s282, s285, store_field_name, store_of, with_qty_282};
use crate::model::items::{NATURAL_LOSS_ITEM, RECOVERY_ITEM, SHORTAGE_ITEM};
use crate::model::policy::RetailPolicy;
use crate::registers::stock_movement;

/// The movements of a write-off.
pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let h = WriteoffHeader::read(&doc.header)?;
    let store = store_of(ctx, doc, h.store.store)?;
    store.require_sale_prices(store_field_name())?;
    let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
    let natural = ctx.require_catalog_by_code(ExpenseItem::CODE, NATURAL_LOSS_ITEM)?;
    let shortage = ctx.require_catalog_by_code(ExpenseItem::CODE, SHORTAGE_ITEM)?;
    let recovery_item = ctx.require_catalog_by_code(IncomeItem::CODE, RECOVERY_ITEM)?;
    // The flag of each row is set by its kind (`fill_marks`) or by the accountant.
    let conditional_vat = ctx.is_vat_payer(&doc.org, doc.date)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    // VAT rate → (base, VAT) of the conditional supply, for the `vat_events` of the consolidated
    // tax invoice of type 13 (п. 198.5 ПКУ); keyed by rate code, in its order.
    let mut conditional: BTreeMap<engine::vat::VatRate, (Amount, Amount)> = BTreeMap::new();
    let mut set = MovementSet::new();
    for l in off_lines(ctx, doc, &store, &policy)? {
        let qty = if store.item_accounting {
            l.qty
        } else {
            Qty::ZERO
        };
        let expense: Ref<ExpenseItem> = Ref::new(if l.kind == LossKind::NaturalLoss {
            natural.id
        } else {
            shortage.id
        });
        let what = l.kind.label();
        set.entry(with_qty_282(
            acc::entry(
                acc::SHORTAGES_AND_SPOILAGE.with(Some(expense)),
                s282(&store, l.item),
                l.cost,
            )
            .content(format!("{what}, {}", doc.number)),
            &store,
            qty,
            false,
        ));
        set.entry(
            acc::entry(
                s285(&store, &policy, l.item),
                s282(&store, l.item),
                l.markup,
            )
            .content(format!(
                "Списання торгової націнки на нестачу, {}",
                doc.number
            )),
        );
        match (l.kind, l.person) {
            (LossKind::Unknown, _) | (LossKind::Spoilage, None) => {
                // П(С)БО 9 п. 27: «Суми нестач і втрат від псування цінностей до прийняття рішення
                // про конкретних винуватців відображаються на позабалансових рахунках»; Положення
                // № 879, розд. IV п. 4 абз. 5; МР № 2 п. 5.7. So the off-balance account 072 is
                // used, for spoilage too.
                let what = if l.kind == LossKind::Spoilage {
                    "Втрати від псування до встановлення винних"
                } else {
                    "Нестача до встановлення винних"
                };
                set.entry(
                    GlEntry::debit_only(acc::UNCOMPENSATED_SHORTAGES.code(), l.cost)
                        .content(format!("{what}, {}", doc.number)),
                );
            }
            (LossKind::Culpable | LossKind::Spoilage, Some(person)) => {
                // The culprit is known: the amount to recover (КМУ № 116), no 072.
                if l.recovery.is_positive() {
                    set.entry(
                        acc::entry(
                            acc::DAMAGES_RECEIVABLE.with(person),
                            acc::WRITTEN_OFF_ASSETS_RECOVERED
                                .with(Some(Ref::<IncomeItem>::new(recovery_item.id))),
                            l.recovery,
                        )
                        .content(format!(
                            "Збиток, що відшкодовує винна особа, {}",
                            doc.number
                        )),
                    );
                }
            }
            (LossKind::Culpable, None) | (LossKind::NaturalLoss, _) => {}
        }
        if conditional_vat && l.conditional && l.kind != LossKind::NaturalLoss {
            let rate = match l.item {
                Some(i) => engine::vat::item_rate_of(ctx, i, &rates)?,
                // A row without an item: the basic rate on the date (the list `vat_rates`).
                None => rates.standard()?,
            };
            if let Some(percent) = rates.percent(rate)
                && !percent.is_zero()
            {
                // The row is marked as a conditional supply (п. 198.5 ПКУ): the liabilities of the
                // event go to 641 (`engine::vat::liability`), and the consolidated tax invoice of
                // type 13 books nothing, like a stock write-off. The VAT is calculated on the cost,
                // to the kopeck (п. 4 абз. 2 Порядку № 1307).
                let vat = l.cost.percent(percent, Rounding::Kopeck);
                set.entry(engine::vat::liability::direct(
                    acc::entry(
                        acc::OTHER_OPERATING_EXPENSE_ITEMS
                            .with(Some(Ref::<ExpenseItem>::new(shortage.id))),
                        acc::TAX_LIABILITIES.with((
                            None,
                            None,
                            engine::vat::balance_kind::tax_invoice_scheme_kind(ctx)?,
                        )),
                        vat,
                    )
                    .content(format!("ПДВ на нестачу (п. 198.5 ПКУ), {}", doc.number)),
                    engine::vat::liability::vat_tax_id(ctx)?.as_deref(),
                ));
                let e = conditional
                    .entry(rate)
                    .or_insert((Amount::ZERO, Amount::ZERO));
                e.0 += l.cost;
                e.1 += vat;
            }
        }
        set.movement(stock_movement(store.warehouse, l.item, -1, qty, l.sale));
    }
    for (rate, (base, vat)) in conditional {
        if vat.is_zero() {
            continue;
        }
        set.movement(engine::vat::conditional::event(
            &rates,
            rate,
            base,
            vat,
            &doc.doc_type,
        ));
    }
    Ok(set)
}
