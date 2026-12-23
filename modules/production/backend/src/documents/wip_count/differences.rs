//! The differences of a WIP count: a shortage or surplus in a row whose «Кількість за обліком»
//! differs from the actual quantity. Covers its valuation at the planned cost, the entries, the
//! conditional supply of the materials of a shortage and its warning.
//!
//! * Shortage: Дт 91 [«Нестачі…», division] (НП(С)БО 16 п. 15.9) or Дт 947 [«Нестачі…»] Кт 23
//!   [article, division, product] by articles; Дт 072 for its cost while the culprits are unknown
//!   (Положення № 879 розд. IV п. 4; НП(С)БО 9 п. 27); with the mark, Дт 949 Кт 641 on the material
//!   articles (пп. «г» п. 198.5, п. 189.1 ПКУ).
//! * Surplus: Дт 23 [article, division, product] Кт 719 [«Оприбуткування лишків»] (Положення № 879
//!   розд. IV п. 4: «лишки … підлягають оприбуткуванню … із зарахуванням на … доходи»).

use engine::core_catalogs::IncomeItem;
use engine::kinds::{Division, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{DocFields, FieldSet, Kind, Ref, TypedRow};
use kernel::Share;

use super::{
    Completion, ITEMS, ShortageAccount, WipCountHeader, WipLine, WipLineDraft, planned_part,
};
use crate::documents::conditional::{self, Supply};
use crate::model::articles::Attrs;
use crate::model::divisions::{self, WipMethod};
use crate::model::plan::planned;
use crate::rules::notices::ProductionNotice;
use engine::acc;
use engine::notice::Notice;

/// The method that values a difference: the WIP method of the division. A division that values no
/// WIP (or values it by hand) values a difference at the planned cost: materials in full, the other
/// articles by the degree of completion (МР 373 п. 578).
fn valuation_method(method: WipMethod) -> WipMethod {
    match method {
        WipMethod::None | WipMethod::Manual | WipMethod::PlannedCost => WipMethod::PlannedCost,
        WipMethod::DirectPlanned => WipMethod::DirectPlanned,
        WipMethod::Materials => WipMethod::Materials,
    }
}

/// The amounts of a difference by costing article.
pub(crate) type ArticleAmounts = Vec<(Ref<ExpenseItem>, Amount)>;

/// The planned cost of `qty` units of `product` at the degree of completion by articles (the
/// articles with a zero amount left out); `None` without a planned cost on the date.
pub(crate) fn difference_amounts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
    method: WipMethod,
    (product, qty, completion): (Ref<Item>, Qty, Share),
) -> Result<Option<ArticleAmounts>> {
    let Some(plan) = planned(ctx, org, product, date)? else {
        return Ok(None);
    };
    let method = valuation_method(method);
    let mut attrs = Attrs::new(ctx);
    let mut out = Vec::new();
    for l in &plan.lines {
        let a = attrs.of(Some(&l.article.to_string()))?.cost_article;
        let amount = planned_part(method, a, l.amount, qty, completion);
        if !amount.is_zero() {
            out.push((l.article, amount));
        }
    }
    Ok(Some(out))
}

/// The difference of a row: actual minus the records; `None` without «Кількість за обліком».
fn difference_of(row: &WipLineDraft) -> Option<Qty> {
    // A row not counted yet (no actual quantity) has no difference.
    row.book_qty
        .zip(row.qty)
        .map(|(book, actual)| actual - book)
}

/// Whether some row of the count is a shortage.
pub(crate) fn has_shortage(doc: &Document) -> Result<bool> {
    Ok(doc
        .table_draft(ITEMS)
        .strict()?
        .iter()
        .any(|r| difference_of(r).is_some_and(|d| d.is_negative())))
}

/// Recalculates the differences: the difference of every row and its amount. The account of a
/// shortage (91 by default) and the mark of the conditional supply are derived fields (see below):
/// the mark is set for a VAT payer with a shortage, and what the accountant sets afterwards stays.
pub(super) fn fill(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    method: WipMethod,
) -> Result<()> {
    let w = WipLine::F;
    let (org, date) = (doc.org, doc.date);
    for row in doc.rows_mut(ITEMS.name()) {
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let draft = WipLine::read_draft(row).value;
        let Some(diff) = difference_of(&draft) else {
            row.unset(w.deviation);
            row.unset(w.difference_amount);
            continue;
        };
        row.write(w.deviation, diff);
        let mut amount = Amount::ZERO;
        if let Some(p) = draft.product
            && !diff.is_zero()
        {
            let c = Completion::of_row(draft.completion).share();
            // Without a planned cost the posting rejects the row; here the amount stays 0.
            if let Some(amounts) = difference_amounts(ctx, &org, date, method, (p, diff.abs(), c))?
            {
                for (_, a) in amounts {
                    amount += a;
                }
            }
        }
        row.write(
            w.difference_amount,
            if diff.is_negative() { -amount } else { amount },
        );
        // The account of a shortage is a derived field (`documents::derived::SHORTAGE_ACCOUNT`).
    }
    // The conditional supply mark is a derived field
    // (`documents::derived::WIP_CONDITIONAL_SUPPLY`).
    Ok(())
}

/// Warns about a shortage without the conditional supply mark.
pub(super) fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mark = WipCountHeader::F.conditional_supply;
    if doc.header.read_or_default(mark)?
        || !has_shortage(doc)?
        || !ctx.is_vat_payer(&doc.org, doc.date)?
    {
        return Ok(Vec::new());
    }
    Ok(vec![Notice::on(
        ProductionNotice::WipShortageNoVat,
        FieldError::new(
            mark.name(),
            "Позначку «Нараховувати ПЗ з ПДВ на нестачу» знято. Нестача НЗВ без документів про знищення, крадіжку чи форс-мажор — використання не в господарській діяльності (пп. «г» п. 198.5 ПКУ): ПЗ з ПДВ від вартості матеріалів у нестачі і зведена ПН типу 13. Без позначки — лише якщо причину нестачі підтверджено документами",
        ),
    )])
}

/// The entries for the differences of a posted count.
pub(super) fn post(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    h: &WipCountHeader,
    set: &mut MovementSet,
) -> Result<()> {
    let chart = ctx.chart()?;
    let division = h.division;
    let method = divisions::settings(ctx, &doc.org, Some(division), doc.date)?.wip_method;
    let charge_vat = h.conditional_supply == Some(true) && ctx.is_vat_payer(&doc.org, doc.date)?;
    let shortage_item = ExpenseItem::SHORTAGE.find(ctx)?;
    let surplus_item = IncomeItem::SURPLUS.find(ctx)?;
    let mut supplies: Vec<Supply> = Vec::new();
    for (i, row) in doc.table(ITEMS)?.into_iter().enumerate() {
        let Some(book) = row.book_qty else {
            continue;
        };
        let diff = row.qty - book;
        if diff.is_zero() {
            continue;
        }
        let product = row.product;
        let c = Completion::of_row(row.completion).share();
        let Some(amounts) =
            difference_amounts(ctx, &doc.org, doc.date, method, (product, diff.abs(), c))?
        else {
            return Err(Error::field(
                format!("{}[{i}].{}", ITEMS.name(), WipLine::F.book_qty.name()),
                format!(
                    "Незавершене виробництво, рядок {}: немає планової собівартості «{}» на дату опису — розбіжність не оцінити. Задайте планову собівартість документом «Встановлення планової собівартості»",
                    i + 1,
                    ctx.repr(&product.to_string())?
                ),
            ));
        };
        let line_no = kernel::count::line_no(i);
        let subs23 = |article: &Ref<ExpenseItem>| {
            [
                (ExpenseItem::CODE, article.to_string()),
                (Division::CODE, division.to_string()),
                (Item::CODE, product.to_string()),
            ]
        };
        if diff.is_negative() {
            let account = ShortageAccount::of_row(row.shortage_account);
            let mut dr: Vec<(&str, String)> = Vec::new();
            if let Some(it) = shortage_item {
                dr.push((ExpenseItem::CODE, it.to_string()));
            }
            dr.push((Division::CODE, division.to_string()));
            let mut cost = Amount::ZERO;
            for (article, amount) in &amounts {
                cost += *amount;
                set.entry(
                    GlEntry::between(account.account(), acc::PRODUCTION.account(), *amount)
                        .dr_by_kind(&chart, crate::domain::calc::sub_ids(&dr)?)
                        .cr_by_kind(&chart, crate::domain::calc::sub_ids(&subs23(article))?)
                        // A shortage left on 23 is a turnover of 23 between its keys.
                        .internal_turnover()
                        .content(format!("Нестача незавершеного виробництва, {}", doc.number))
                        .line(line_no),
                );
            }
            // No culprit: off-balance until one is found or the case is closed.
            if !cost.is_zero() {
                set.entry(
                    GlEntry::debit_only(acc::UNCOMPENSATED_SHORTAGES.code(), cost)
                        .content(format!(
                            "Нестача незавершеного виробництва до встановлення винних, {}",
                            doc.number
                        ))
                        .line(line_no),
                );
            }
            if charge_vat {
                let base = conditional::materials_base(ctx, &amounts)?;
                if let Some(s) = conditional::of_materials(ctx, doc.date, product, base)? {
                    supplies.push(s);
                }
            }
        } else {
            for (article, amount) in &amounts {
                let mut entry = GlEntry::between(
                    acc::PRODUCTION.account(),
                    acc::OTHER_OPERATING_INCOME_ITEMS.account(),
                    *amount,
                )
                .dr_by_kind(&chart, crate::domain::calc::sub_ids(&subs23(article))?)
                .content(format!("Лишок незавершеного виробництва, {}", doc.number))
                .line(line_no);
                if let Some(it) = surplus_item {
                    entry = entry.cr_subs([it.to_string()]);
                }
                set.entry(entry);
            }
        }
    }
    conditional::book(ctx, set, &supplies, shortage_item, doc)
}

/// A goods row of a count's conditional supply (`engine::vat::conditional::SupplyRows`: `item` and
/// `qty`).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct SupplyRow {
    #[field(no_meta)]
    item: Option<Ref<Item>>,
    #[field(no_meta, default)]
    qty: Qty,
}

/// The goods of the consolidated tax invoice of type 13 of a count: the products of its
/// shortages in the quantity of the shortage.
pub(super) fn supply_rows(doc: &Document) -> Result<Vec<Row>> {
    let mut out = Vec::new();
    for r in doc.table_draft(ITEMS).strict()? {
        let Some(diff) = difference_of(&r) else {
            continue;
        };
        if !diff.is_negative() {
            continue;
        }
        let mut row = Row::new();
        SupplyRow {
            item: r.product,
            qty: diff.abs(),
        }
        .write(&mut row);
        out.push(row);
    }
    Ok(out)
}
