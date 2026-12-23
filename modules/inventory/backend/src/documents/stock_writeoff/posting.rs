//! Posting of «Списання товарів»: one costing request per row, Dt the account of the row (with its
//! subconto) Ct the stock account of the item; the VAT of a conditional supply as attributes of the
//! request (the calculator `inventory.conditional`); Dt 072 of the cost of a shortage or spoilage
//! without a culpable person (an attribute of the request, the calculator `inventory.off_balance`;
//! П(С)БО 9 п. 27); and Dt 375 Ct 716 of the amount a culpable person repays. The reason «Природний
//! убуток у межах норм» splits each row at the norm of the count ([`natural_loss`]): the natural
//! loss within the norm carries no VAT and no 072, and the rest is a shortage beyond the norms (the
//! expense item «Нестачі», the VAT by the mark, 072).

use engine::acc;
use engine::analytics::{Analytics, LineRef};
use engine::core_catalogs::{Item, Term};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{Account, FieldSet, Kind, Ref, TableSet};

use super::model::{
    AccountAnalytics, StockWriteoffHeader, StockWriteoffTables, WriteoffLine, WriteoffReason,
};
use super::{natural_loss, reason_label};
use crate::calculators::inventory_conditional as conditional;
use crate::model::accounts::StockAccounts;
use crate::model::items;

/// What part of a row a costing request writes off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// The whole row, by the reason of the document.
    Whole,
    /// The natural loss within the norms (the reason «Природний убуток у межах норм»): no VAT,
    /// no 072.
    Natural,
    /// The shortage beyond the norms in a natural loss write-off: the expense item «Нестачі», the
    /// VAT of the conditional supply by the mark, and 072 (Положення № 879, розд. IV п. 4).
    Beyond,
}

/// The cost address of a goods row.
const ADDRESS: &str = WriteoffLine::F.expense.name();

/// The movements of the posted document.
pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let h = StockWriteoffHeader::read(&doc.header)?;
    let goods = StockWriteoffTables::read(&doc.tables)?.goods;
    let reason = Some(h.reason);
    let content = format!("Списання {}: {}", doc.number, reason_label(reason));
    let beyond_content = format!(
        "Списання {}: нестача понад норми природного убутку",
        doc.number
    );
    let stock = StockAccounts::for_posting(ctx)?;
    let chart = ctx.chart()?;
    let charge_vat =
        // saturate: a blank mark means no conditional supply: on save, a VAT payer is warned about
        // it (`vat_warnings`)
        h.conditional_supply.unwrap_or(false) && WriteoffReason::conditional_supply(reason);
    // П(С)БО 9 п. 27; Положення № 879 розд. IV п. 4 абз. 5; МР № 2 п. 5.7 абз. 3; Інструкція № 291,
    // субрах. 072: until a decision on the culprits, shortages beyond the norms of natural loss and
    // losses from spoilage are kept off-balance on 072. With a culpable person, the amount to
    // recover is booked Dt 375 Ct 716 instead. The natural loss within the norms is not a loss
    // awaiting culprits and never goes to 072.
    let off_balance = h.culpable_person.is_none();
    // The reason «Природний убуток у межах норм» writes off as natural loss only what the norms of
    // the count allow; the rest of each row is a shortage beyond the norms (Положення № 879,
    // розд. IV п. 4: «За відсутності норм природного убутку втрата розглядається як нестача понад
    // норму»).
    let rows: Vec<(Ref<Item>, Qty)> = goods.iter().map(|r| (r.item, r.qty)).collect();
    let splits = match h.reason {
        WriteoffReason::NaturalLoss => {
            let calc = natural_loss::calculate(ctx, doc, h.warehouse, &rows)?.ok_or_else(|| {
                Error::field(StockWriteoffHeader::F.reason.name(), natural_loss::NO_COUNT)
            })?;
            Some(calc.split(&rows))
        }
        WriteoffReason::Shortage
        | WriteoffReason::Spoilage
        | WriteoffReason::Admin
        | WriteoffReason::Selling
        | WriteoffReason::Production
        | WriteoffReason::Overhead
        | WriteoffReason::MartialDestruction
        | WriteoffReason::DefenseTransfer => None,
    };
    let shortage_item = match splits {
        Some(_) => ExpenseItem::SHORTAGE.find(ctx)?,
        None => None,
    };
    let goods_key = StockWriteoffTables::F.goods.name();
    // The rate of an item without one on its card: the basic rate on the date of the write-off.
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let mut set = MovementSet::new();
    for (i, row) in goods.iter().enumerate() {
        let item = row.item.id();
        let parts: Vec<(Part, Qty)> = match splits.as_ref().and_then(|s| s.get(i)) {
            None => vec![(Part::Whole, row.qty)],
            Some(split) => [(Part::Natural, split.natural), (Part::Beyond, split.beyond)]
                .into_iter()
                .filter(|(_, q)| q.is_positive())
                .collect(),
        };
        // The request of each part has the line of the row's part in the cost table: the cost
        // column of the row is the sum of its parts (`cost_columns::cost_line`).
        for (n, (part, qty)) in parts.into_iter().enumerate() {
            // The cost address of the row (23 = [expense item, division, product], 24 =
            // [division, product], 91 = [expense item, division], 92 / 93 / 947 / 949 / 80x / 84 =
            // [expense item], 15x = [object], 47x = [term of the provision]). The part of a natural
            // loss beyond the norms takes the item «Нестачі».
            let account = row.account().ok_or_else(|| {
                Error::field(
                    LineRef::new(goods_key, i).path(ADDRESS),
                    format!(
                        "Рахунок {} не підходить для списання запасів",
                        row.expense.account.code()
                    ),
                )
            })?;
            let mut analytics = row.expense.analytics.clone();
            if account.needs_expense_item() {
                let expense = match part {
                    Part::Beyond => shortage_item.map(|s| s.id()),
                    Part::Whole | Part::Natural => analytics.get(ExpenseItem::CODE),
                }
                .ok_or_else(|| {
                    Error::field(
                        LineRef::new(goods_key, i).path(&format!(
                            "{ADDRESS}.{}",
                            engine::meta::address_part_name(ExpenseItem::CODE)
                        )),
                        "Не заповнено поле «Стаття витрат»",
                    )
                })?;
                analytics = Analytics::of([(ExpenseItem::CODE, expense)])?.over(&analytics);
            }
            if account.analytics() == AccountAnalytics::Provision
                && analytics.get(Term::CODE).is_none()
                && let Some(t) = items::CURRENT_TERM.find(ctx)?
            {
                analytics = Analytics::of([(Term::CODE, t.id())])?.over(&analytics);
            }
            let line_no = engine::document::cost_columns::cost_line(goods.len(), i, n)?;
            let mut request = CostingRequest::of_stock(
                h.warehouse,
                row.item,
                qty,
                Account::parse(account.code(), &chart)?,
            )
            .dr_analytics(&chart, &analytics)
            .from_line(LineRef::new(goods_key, i))
            .cr_account(&stock.of(ctx, &item)?)
            .content(match part {
                Part::Beyond => beyond_content.clone(),
                Part::Whole | Part::Natural => content.clone(),
            })
            .line(line_no);
            let (vat, off) = match part {
                Part::Whole => (
                    charge_vat,
                    off_balance && WriteoffReason::chargeable(reason),
                ),
                Part::Natural => (false, false),
                Part::Beyond => (charge_vat, off_balance),
            };
            if vat {
                // The VAT of the conditional supply follows the final cost (the calculator
                // `inventory.conditional`); part of a row takes its share of the base.
                let base = match (part, row.vat_base) {
                    (Part::Beyond, Some(b)) if qty != row.qty => Some(share(b, qty, row.qty)?),
                    (Part::Whole | Part::Natural | Part::Beyond, b) => b,
                };
                // Uses the shared rule for the rate of an item (`engine::vat::item_rate`, пп. «а»
                // п. 193.1 ПКУ).
                let rate = engine::vat::item_rate_of(ctx, row.item, &rates)?;
                request = request.with(&conditional::attrs(rate, base));
            }
            if off {
                request.attrs = Some(engine::stock::with_off_balance(request.attrs.take()));
            }
            set.cost(request);
        }
    }
    if let Some(person) = h.culpable_person {
        let f = StockWriteoffHeader::F;
        let income_item = h.recovery_income_item.ok_or_else(|| {
            Error::field(
                f.recovery_income_item.name(),
                format!("Не заповнено поле «{}»", f.recovery_income_item.label()),
            )
        })?;
        let recovery = h.recovery_amount.ok_or_else(|| {
            Error::field(
                f.recovery_amount.name(),
                format!("Не заповнено поле «{}»", f.recovery_amount.label()),
            )
        })?;
        set.entry(
            acc::entry(
                acc::DAMAGES_RECEIVABLE.with(person),
                acc::WRITTEN_OFF_ASSETS_RECOVERED.with(Some(income_item)),
                recovery,
            )
            .content(format!(
                "Відшкодування збитку винною особою: {} {}",
                reason_label(reason).to_lowercase(),
                doc.number
            )),
        );
    }
    Ok(set)
}

/// The share `part / whole` of `amount` (the VAT base of the part of a row beyond the norms), to
/// kopecks.
fn share(amount: Amount, part: Qty, whole: Qty) -> Result<Amount> {
    let k = part
        .decimal()
        .checked_div(whole.decimal())
        .ok_or_else(|| Error::internal("частка рядка з нульовою кількістю"))?;
    Ok(amount.mul_dec(k))
}
