//! «Встановлення роздрібних цін (акт переоцінки)» (`retail.price_setting`).
//!
//! A row sets the new price of an item of an itemised store and revalues the balance:
//!
//! * upward revaluation (`diff > 0`): Dt 282 Ct 285 = diff;
//! * уцінка (`diff < 0`) within the markup: Dt 285 Ct 282 = |diff|;
//! * уцінка below cost (П(С)БО 9 «Запаси», п. 25, 28: inventories are carried at the lower of cost
//!   and net realisable value): Dt 285 Ct 282 = the balance's markup and Dt 946 Ct 282 = cost − new
//!   sale value, with a warning.
//!
//! The balance's markup is `round2(oldSale × K_t)` (K at the moment of the document), or the item's
//! 285 balance when 285 is kept per item. A store without item accounting (НТТ) revalues by amount:
//! a row without an item, with `diff` entered by hand.

/// Print forms of the document.
pub mod print {
    pub mod retail_revaluation_act;
}

use engine::acc;
use engine::document::Phase;
use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};
use engine::typed::{DocFields, DocTables, DocTotals, FieldSet, Kind, Ref, TypedRow};

use super::common::{
    GOODS_LABEL, check_store_item, path, rate_before, row_msg, s282, s285, scope_of,
    store_field_name, store_for_recalc, store_for_validation, store_of,
};
use super::fields::{StoreField, store_item};
use crate::domain::balance::Balance;
use crate::domain::markup::split_markdown;
use crate::model::catalogs::Store;
use crate::model::items::WRITEDOWN_ITEM;
use crate::model::policy::RetailPolicy;
use crate::queries::markup::markup_balance;
use crate::queries::prices::price_before;
use crate::queries::stock::{doc_moment, stock_balances, stock_total};
use crate::registers::{RetailStockRecord, price_write, stock_movement};
use crate::rules::notices::RetailNotice;
use engine::notice::Notice;

engine::document_kind!(
    /// «Встановлення роздрібних цін».
    pub RetailPriceSetting = "retail.price_setting"
);
engine::typed_document!(
    RetailPriceSetting => header = PriceSettingHeader, tables = PriceSettingTables, totals = PriceSettingTotals
);

/// Code of the document type.
pub const RETAIL_PRICE_SETTING: &str = RetailPriceSetting::CODE;

/// The header: the store of the revaluation.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PriceSettingHeader {
    #[field(flatten)]
    pub store: StoreField,
}

/// The table parts: the revalued goods and the revaluation commission (employee records of the
/// organization, `engine::people::CommissionMember`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct PriceSettingTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<PriceSettingLine>,
    #[table(label = engine::people::COMMISSION_LABEL)]
    pub commission: Vec<engine::people::CommissionMember>,
}

/// A row: the new price of an item (АТТ) or the amount of a revaluation (НТТ).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PriceSettingLine {
    #[field(
        label = "Номенклатура",
        meta = store_item,
        hint = "Для магазину без обліку за номенклатурою (НТТ) не заповнюється: переоцінку вводять сумою"
    )]
    pub item: Option<Ref<Item>>,
    #[field(label = "Нова ціна", default)]
    pub new_price: Price,
    #[field(label = "Облікова ціна", read_only, default)]
    pub old_price: Price,
    #[field(label = "Залишок", read_only, default)]
    pub qty: Qty,
    #[field(label = "Сума за старими цінами", read_only, default)]
    pub old_sale: Amount,
    #[field(label = "Сума за новими цінами", read_only, default)]
    pub new_sale: Amount,
    #[field(
        label = "Дооцінка (+) / уцінка (−)",
        hint = "Для НТТ вводиться вручну; для АТТ розраховується",
        default
    )]
    pub diff: Amount,
    #[field(label = "Списано на 946", read_only, default)]
    pub writedown: Amount,
}

/// The totals (`fill`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct PriceSettingTotals {
    #[field(no_meta)]
    pub up: Amount,
    #[field(no_meta)]
    pub down: Amount,
    #[field(no_meta)]
    pub writedown: Amount,
    #[field(no_meta)]
    pub total: Amount,
}

/// One revalued row.
#[derive(Debug, Clone, PartialEq)]
pub struct Revaluation {
    pub item: Option<Ref<Item>>,
    pub qty: Qty,
    pub old_price: Price,
    pub new_price: Price,
    pub old_sale: Amount,
    pub new_sale: Amount,
    /// `new_sale − old_sale`.
    pub diff: Amount,
    /// Markup of the balance before the document (for a markdown).
    pub markup_on_hand: Amount,
    /// Part of a markdown charged to 285.
    pub markdown: Amount,
    /// Part of a markdown below cost charged to 946.
    pub writedown: Amount,
}

/// The revaluation of the rows at the document's moment (shared by `fill`, `post`, the print
/// form).
pub fn revaluations(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: &Store,
    policy: &RetailPolicy,
) -> Result<Vec<Revaluation>> {
    let at = MomentBound::Before(doc_moment(doc));
    let rows = doc.table_draft(PriceSettingTables::F.goods).strict()?;
    let mut out = Vec::new();
    if store.item_accounting {
        let balances = stock_balances(ctx, &doc.org, store.warehouse, at)?;
        let store_rate = rate_before(ctx, doc, policy, &scope_of(store, policy, None))?.rate;
        for row in &rows {
            let Some(item) = row.item else {
                continue;
            };
            // saturate: an item with no stock in the store has a zero balance, so there is nothing
            // to revalue
            let balance = balances.get(&Some(item)).copied().unwrap_or_default();
            let old_price = price_before(ctx, doc, store.warehouse, item, balance)?;
            // saturate: a blank new price is rejected by the row check (validate: not positive)
            let new_price = row.new_price.unwrap_or_default();
            let qty = balance.qty.max_of(Qty::ZERO);
            let old_sale = if balance.qty.is_positive() {
                balance.sale
            } else {
                Amount::ZERO
            };
            let new_sale = new_price * qty;
            let diff = new_sale - old_sale;
            let markup_on_hand = if policy.per_item(true) {
                markup_balance(ctx, &doc.org, &scope_of(store, policy, Some(item)), at)?
            } else {
                store_rate
                    .map(|k| k.markup_of(old_sale))
                    // saturate: no markup rate before the date (no goods at sale prices yet): no markup on hand
                    .unwrap_or_default()
            };
            let (markdown, writedown) = split_markdown(old_sale, new_sale, markup_on_hand);
            out.push(Revaluation {
                item: Some(item),
                qty,
                old_price,
                new_price,
                old_sale,
                new_sale,
                diff,
                markup_on_hand,
                markdown,
                writedown,
            });
        }
    } else {
        let total: Balance = stock_total(ctx, &doc.org, store.warehouse, at)?;
        let k = rate_before(ctx, doc, policy, &scope_of(store, policy, None))?.rate;
        for row in &rows {
            let old_sale = total.sale.max_of(Amount::ZERO);
            // saturate: a blank difference is rejected by the row check (validate: zero)
            let diff = row.diff.unwrap_or_default();
            let new_sale = old_sale + diff;
            // saturate: no markup rate before the date (no goods at sale prices yet): no markup on hand
            let markup_on_hand = k.map(|k| k.markup_of(old_sale)).unwrap_or_default();
            let (markdown, writedown) = split_markdown(old_sale, new_sale, markup_on_hand);
            out.push(Revaluation {
                item: None,
                qty: Qty::ZERO,
                old_price: Price::ZERO,
                new_price: Price::ZERO,
                old_sale,
                new_sale,
                diff,
                markup_on_hand,
                markdown,
                writedown,
            });
        }
    }
    Ok(out)
}

pub struct RetailPriceSettingType;

/// The store in a draft's header, for `fill` and the warnings.
fn draft_store(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Store>> {
    // saturate(input): `fill` and the form's warnings read the document while it is being typed;
    // the generic check on save reports a malformed store
    let h = PriceSettingHeader::read_draft(&doc.header).value;
    store_for_recalc(ctx, doc, h.store.store)
}

impl DocumentType for RetailPriceSettingType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_PRICE_SETTING,
            "Встановлення роздрібних цін",
            "Встановлення роздрібних цін",
        )
        .total_labels(&[
            ("up", "Дооцінка"),
            ("down", "Уцінка"),
            ("writedown", "Уцінка нижче собівартості"),
            engine::meta::total_labels::TOTAL,
        ])
        .moves(&[RetailStockRecord::CODE])
        .number_prefix("ПЦ-")
        .header_of::<PriceSettingHeader>()
        .tables_of::<PriceSettingTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let Some(store) = draft_store(ctx, doc)? else {
            return Ok(());
        };
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let lines = revaluations(ctx, doc, &store, &policy)?;
        let (mut up, mut down, mut writedown) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        let mut lines = lines.into_iter();
        let f = PriceSettingLine::F;
        for row in doc.rows_mut(PriceSettingTables::F.goods.name()) {
            if store.item_accounting && row.read(f.item)?.is_none() {
                continue;
            }
            let Some(l) = lines.next() else { break };
            if store.item_accounting {
                row.write(f.old_price, l.old_price);
                row.write(f.qty, l.qty);
                row.write(f.diff, l.diff);
            }
            row.write(f.old_sale, l.old_sale);
            row.write(f.new_sale, l.new_sale);
            row.write(f.writedown, l.writedown);
            if l.diff.is_positive() {
                up += l.diff;
            } else {
                down -= l.diff;
            }
            writedown += l.writedown;
        }
        let t = PriceSettingTotals::F;
        doc.totals.write(t.up, up);
        doc.totals.write(t.down, down);
        doc.totals.write(t.writedown, writedown);
        doc.totals.write(t.total, up - down);
        Ok(())
    }

    /// The row warnings read the store's average markup, that is, the store's stock on 282, where
    /// the store is the second subconto (there is no bounded read until the totals by subconto), so
    /// they are reported when the document is posted, not in its form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        out.notices(edit_warnings(ctx, doc)?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = PriceSettingHeader::read(&doc.header)?;
        let store = store_of(ctx, doc, h.store.store)?;
        store.require_sale_prices(store_field_name())?;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let writedown_item = ctx.require_catalog_by_code(ExpenseItem::CODE, WRITEDOWN_ITEM)?;
        let mut set = MovementSet::new();
        for l in revaluations(ctx, doc, &store, &policy)? {
            if l.diff.is_positive() {
                set.entry(
                    acc::entry(s282(&store, l.item), s285(&store, &policy, l.item), l.diff)
                        .content(format!("Дооцінка товарів, {}", doc.number)),
                );
            } else {
                set.entry(
                    acc::entry(
                        s285(&store, &policy, l.item),
                        s282(&store, l.item),
                        l.markdown,
                    )
                    .content(format!(
                        "Уцінка товарів за рахунок торгової націнки, {}",
                        doc.number
                    )),
                );
                set.entry(
                    acc::entry(
                        acc::INVENTORY_IMPAIRMENT.with(Some(Ref::new(writedown_item.id))),
                        s282(&store, l.item),
                        l.writedown,
                    )
                    .content(format!(
                        "Уцінка товарів нижче собівартості (НП(С)БО 9 п. 25), {}",
                        doc.number
                    )),
                );
            }
            if !l.diff.is_zero() {
                set.movement(stock_movement(
                    store.warehouse,
                    l.item,
                    1,
                    Qty::ZERO,
                    l.diff,
                ));
            }
            if let Some(item) = l.item {
                set.info(price_write(
                    doc,
                    store.warehouse,
                    item,
                    l.new_price,
                    doc.seq,
                ));
            }
        }
        Ok(set)
    }
}

/// The warnings of the document ([`Phase::Edit`]).
fn edit_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let Some(store) = draft_store(ctx, doc)? else {
        return Ok(Vec::new());
    };
    let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
    let (goods, f) = (PriceSettingTables::F.goods, PriceSettingLine::F);
    let mut out = Vec::new();
    for (i, l) in revaluations(ctx, doc, &store, &policy)?.iter().enumerate() {
        if l.writedown.is_positive() {
            out.push(Notice::on(RetailNotice::NewPriceBelowCost, FieldError::new(
                if store.item_accounting {
                    path(goods, i, f.new_price)
                } else {
                    path(goods, i, f.diff)
                },
                row_msg(
                    GOODS_LABEL,
                    i,
                    &format!(
                        "Нова ціна нижча за собівартість: різницю {} списано на 946 (НП(С)БО 9 п. 25)",
                        kernel::format_amount_ua(l.writedown)
                    ),
                ),
            )));
        }
    }
    Ok(out)
}

/// The invariants of «Переоцінка товарів у магазині» (`engine::typed::DocInvariants`):
/// the store at sale prices, the rows, a markdown of an amount-only store within its sale value.
impl DocInvariants for RetailPriceSetting {
    type Reading = DocDraft<RetailPriceSetting>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let h = &draft.header;
        let store = store_for_validation(ctx, doc, h.store.store, errors)?;
        // The store's materially responsible person signs separately, not as a member (Положення
        // № 879 розд. II п. 2.4).
        engine::people::check_commission(
            PriceSettingTables::F.commission,
            &draft.tables.commission,
            store.as_ref().and_then(|s| s.responsible),
            errors,
        );
        if let Some(s) = &store
            && let Err(Error::Validation { messages }) = s.require_sale_prices(store_field_name())
        {
            errors.extend(messages);
        }
        let goods = PriceSettingTables::F.goods;
        let f = PriceSettingLine::F;
        let rows = &draft.tables.goods;
        if rows.is_empty() {
            errors.push(FieldError::new(
                goods.name(),
                "Додайте хоча б один рядок товарів",
            ));
        }
        let itemised = store.as_ref().is_none_or(|s| s.item_accounting);
        let mut seen: Vec<(Ref<Item>, usize)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let msg = |m: &str| row_msg(GOODS_LABEL, i, m);
            if itemised {
                match row.item {
                    Some(item) => {
                        check_store_item(ctx, item, path(goods, i, f.item), msg, errors)?;
                        if let Some((_, first)) = seen.iter().find(|(id, _)| *id == item) {
                            errors.push(FieldError::new(
                                path(goods, i, f.item),
                                msg(&format!(
                                    "номенклатура «{}» уже є в рядку {}",
                                    ctx.repr(&item.to_string())?,
                                    first + 1
                                )),
                            ));
                        } else {
                            seen.push((item, i));
                        }
                    }
                    None => errors.push(FieldError::new(
                        path(goods, i, f.item),
                        msg("не заповнено поле «Номенклатура»"),
                    )),
                }
                // saturate: a blank new price is zero here and rejected just below as not positive
                if !row.new_price.unwrap_or_default().is_positive() {
                    errors.push(FieldError::new(
                        path(goods, i, f.new_price),
                        msg("нова ціна має бути більшою за нуль"),
                    ));
                }
            // saturate: a blank difference is zero here and rejected just below
            } else if row.diff.unwrap_or_default().is_zero() {
                errors.push(FieldError::new(
                    path(goods, i, f.diff),
                    msg("вкажіть суму дооцінки (+) або уцінки (−)"),
                ));
            }
        }
        if let Some(s) = &store
            && !s.item_accounting
            && rows.iter().any(|r| r.item.is_some())
        {
            errors.push(FieldError::new(
                goods.name(),
                "Магазин без обліку за номенклатурою (НТТ): переоцінку вводять сумою, без номенклатури",
            ));
        }
        if !errors.is_empty() {
            return Ok(());
        }
        // In an amount-only store, a markdown cannot exceed the store's sale value.
        if let Some(s) = &store
            && !s.item_accounting
        {
            let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
            for (i, l) in revaluations(ctx, doc, s, &policy)?.iter().enumerate() {
                if l.new_sale.is_negative() {
                    return Err(Error::field(
                        path(goods, i, f.diff),
                        row_msg(
                            GOODS_LABEL,
                            i,
                            &format!(
                                "уцінка більша за продажну вартість товарів магазину ({})",
                                kernel::format_amount_ua(l.old_sale)
                            ),
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(RetailPriceSettingType)
        .place(crate::model::MODULE, 30)
        .typed::<RetailPriceSetting>()
        .invariants();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_revaluation_act::RevaluationAct);
}
