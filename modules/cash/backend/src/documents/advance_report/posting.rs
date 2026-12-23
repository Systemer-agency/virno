//! What «Авансовий звіт» posts: the expenses as Дт рахунок рядка Кт 372 on the amount without VAT;
//! a payment to a supplier split by the `settlements` balance (Дт 631 / 371); the input VAT (Дт 644
//! Кт 372 and a `vat_events` event); the stock received on 281 / 20x; the per diem; and the expense
//! of the report total in the `accountable` register.

use chrono::Datelike;
use engine::accounting::registers::vat_events::VatEventKind;
use engine::analytics::{Analytics, LineRef};
use engine::prelude::*;
use engine::settlements::{self, Side};
use engine::vat::VatEvent;

use engine::acc;
use engine::kinds::{Contract, Counterparty, ExpenseItem, Item, Tax, Warehouse};
use engine::stock::StockMove;
use engine::typed::{Currencies, FieldSet, Kind, Ref};

use super::is_supplier_settlement;
use super::model::{AdvanceReportHeader, AdvanceReportTables, VatCreditDocument};
use super::per_diem::per_diem;
use crate::documents::common::seeded_ref;
use crate::documents::currency_exchange::ChartSides;

/// The entries and the movements of the report.
pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let chart = ctx.chart()?;
    let h = AdvanceReportHeader::read_in(&doc.header, &Currencies::of(ctx))?;
    let employee = h.employee;
    // The credit side of every entry is 372 of the accountable person.
    let accountable = acc::ACCOUNTABLE_PERSONS.with(employee);
    let vat_payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let mut set = MovementSet::new();
    let mut total = Amount::ZERO;
    // The supplier debt still open before this report, per contract, less what earlier rows of the
    // report have covered: the balance before the report and the part of its debt that earlier rows
    // covered.
    let mut open_debt: std::collections::BTreeMap<(Id, Id), (settlements::Balance, Amount)> =
        Default::default();
    // The cash receipts of a day give the credit without a tax invoice up to the daily limit.
    let mut receipts = DailyReceipts::load(ctx, doc)?;
    // VAT and its settlement account come from the tax card (the ПДВ card holds 641).
    let vat_tax = engine::core_catalogs::require_tax_settlement(ctx, Tax::VAT.code())?;
    for (i, row) in doc
        .table(AdvanceReportTables::F.expenses)?
        .iter()
        .enumerate()
    {
        let amount = row.amount;
        // A row without a document date counts as dated the day of the report.
        let day = match row.doc_date {
            Some(d) => d,
            None => doc.date,
        };
        // Only a VAT payer has the tax credit (п. 198.1 ПКУ); for a non-payer the VAT paid to the
        // supplier is not recoverable and stays in the expense or in the cost of the inventories
        // (П(С)БО 9 п. 9). A seller who is not a VAT payer on the date of its document gives no
        // credit either (ст. 180, п. 201.1, 198.6 ПКУ): the «VAT» on its bill is no tax
        // ([`credit_vat`]).
        let vat = if vat_payer {
            credit_vat(ctx, row.counterparty.map(|r| r.id()), day, row.vat_amount)?
        } else {
            Amount::ZERO
        };
        let net = amount - vat;
        total += amount;
        let account = row.expense.account.code().to_string();
        let item = row.item.map(|r| r.id());
        let warehouse = row.warehouse.map(|r| r.id());
        let cp = row.counterparty.map(|r| r.id());
        let contract = row.contract.map(|r| r.id());
        // The accountant chooses the account of the row. The item, warehouse, supplier and contract
        // of the row fill the slots of a stock or settlement account; the cost address of the row
        // gives the item of expenses and the organization's types.
        let subs = engine::analytics::resolve::slots_of(
            &chart,
            &account,
            &[
                (Item::CODE, item),
                (Warehouse::CODE, warehouse),
                (Counterparty::CODE, cp),
                (Contract::CODE, contract),
            ],
        )
        .map(Option::unwrap_or_default)
        .to_vec();
        let description = row.description.clone();
        if is_supplier_settlement(&account)
            && let (Some(cp), Some(contract)) = (cp, contract)
        {
            let (balance, covered_before) = match open_debt.entry((cp, contract)) {
                std::collections::btree_map::Entry::Occupied(o) => o.into_mut(),
                std::collections::btree_map::Entry::Vacant(v) => v.insert((
                    settlements::balance(
                        ctx,
                        engine::typed::Ref::new(cp),
                        engine::typed::Ref::new(contract),
                        Side::Supplier,
                    )?,
                    Amount::ZERO,
                )),
            };
            // The debt on 631 / 632 in the ledger: an overpayment entered on debit 631 is no debt
            // to settle.
            let open = (balance.ledger_split_uah().0.max_of(Amount::ZERO) - *covered_before)
                .max_of(Amount::ZERO);
            let split = settlements::split_valued(
                kernel::Valued::in_uah(net),
                kernel::CurAmount::uah(open),
                &kernel::FxRate::uah(),
            )?;
            // A payment takes out the VAT inside the debt it settles, in proportion, because the
            // VAT inside a debt does not outlive the debt. The rows of one report share the debt
            // without kopecks drifting.
            let settled_vat = balance.debt_vat_share(*covered_before + split.covered.uah())
                - balance.debt_vat_share(*covered_before);
            *covered_before += split.covered.uah();
            let subs = vec![cp.to_string(), contract.to_string()];
            // The debt of a nonresident supplier is on 632, whichever of 631 / 632 the row names.
            let party = settlements::foreign_accounts(ctx, &cp)?;
            for (acc, part) in [
                (Side::Supplier.debt_account(party), split.covered.uah()),
                (Side::Supplier.advance_account(), split.rest.uah()),
            ] {
                if !part.is_zero() {
                    set.entry(
                        GlEntry::debit_only(acc, part)
                            .dr_subs(subs.clone())
                            .cr_side(&accountable)
                            .content(description.clone()),
                    );
                }
            }
            set.movement(
                settlements::SettlementMove::new(Side::Supplier, cp, contract)
                    .sign(-1)
                    .valued(kernel::Valued::in_uah(net))
                    .vat(settled_vat)
                    // A payment through the accountable person records no first event.
                    .settles(Amount::ZERO)
                    .movement(),
            );
        } else {
            let mut e = GlEntry::debit_only(&account, net)
                .dr_subs(subs)
                .dr_analytics(&chart, &row.expense.analytics)
                .from_line(LineRef::new(AdvanceReportTables::F.expenses.name(), i))
                .cr_side(&accountable)
                .content(description.clone());
            let quantitative = chart.get(&account).is_some_and(|a| a.quantitative);
            if quantitative {
                // saturate: the check of the row (validate.rs) refuses a quantity that is not positive before posting
                e = e.dr_qty(row.qty.unwrap_or(Qty::ZERO));
            }
            set.entry(e);
        }
        // Stock bought by the accountable person is received into the `stock` register on its
        // warehouse whatever the stock account (281 goods, 20x materials, such as fuel into a
        // vehicle's tank on 203; 22, 25, 26): the cost of goods calculation issues it later. Goods
        // of a shop at sale prices (282) are kept by `mod-retail`.
        let stock_account = chart.get(&account).is_some_and(|a| {
            a.quantitative
                && a.subconto_index(Item::CODE).is_some()
                && a.subconto_index(Warehouse::CODE).is_some()
        }) && !account.starts_with(acc::GOODS_IN_RETAIL.code());
        if stock_account && let (Some(item), Some(warehouse)) = (item, warehouse) {
            set.movement(
                StockMove::receipt(warehouse, item)
                    .batch(doc.id)
                    // saturate: the check of the row (validate.rs) refuses a quantity that is not positive before posting
                    .qty(row.qty.unwrap_or(Qty::ZERO))
                    .amount(net)
                    .movement(),
            );
        }
        if vat.is_positive()
            && let Some(kind) = row.vat_document.filter(|k| k.without_invoice())
            && receipts.credits(kind, day, net)
        {
            // п. 201.11 ПКУ: the document itself is the basis of the tax credit, so Дт 641 on the
            // date of the report and no tax invoice is waited for (a provisional decision: the date
            // of the credit is the date of the advance report).
            let cp = cp.ok_or_else(|| Error::validation("Не вказано постачальника для ПДВ"))?;
            set.entry(
                acc::entry(vat_tax.side(), accountable.clone(), vat).content(format!(
                    "Податковий кредит без ПН (п. 201.11 ПКУ): {description}"
                )),
            );
            // A positive VAT always has a nearest rate of the list (E8d6: no bare «0»).
            let code = rates.infer_code(amount, vat)?.ok_or_else(|| {
                Error::internal(format!("ставка ПДВ {vat} на {net} не визначена"))
            })?;
            set.movement(
                VatEvent::credit(VatEventKind::DocumentCredit.code())
                    .party(cp, contract)
                    .amounts(amount, vat)
                    .rate(&rates, code)
                    // The VAT return and the daily limit of receipts read these attributes. The
                    // fiscal number of a cash receipt (пп. «б» п. 201.11 ПКУ) goes to the register
                    // of п. 201.11-1 and is absent when not entered.
                    .attrs(engine::vat::attrs::VatEventAttrs {
                        vat_rate: engine::vat::attrs::VatEventAttrs::rate_of(code)?,
                        base: Some(net),
                        doc_type: Some(doc.doc_type.clone()),
                        vat_document: Some(kind.code().to_string()),
                        doc_number: row.doc_number.clone(),
                        doc_date: Some(day),
                        description: Some(description.clone()),
                        fiscal_number: row
                            .fiscal_number
                            .as_deref()
                            .map(str::trim)
                            .filter(|n| !n.is_empty())
                            .map(str::to_string),
                        ..Default::default()
                    })
                    .movement(),
            );
        } else if vat.is_positive() {
            let cp = cp.ok_or_else(|| Error::validation("Не вказано постачальника для ПДВ"))?;
            set.entry(
                acc::entry(
                    acc::TAX_CREDIT.with((Some(Ref::<Counterparty>::new(cp)), row.contract)),
                    accountable.clone(),
                    vat,
                )
                .content(format!("Податковий кредит: {description}")),
            );
            set.movement(
                VatEvent::credit("SHIPMENT")
                    .party(cp, contract)
                    .amounts(amount, vat)
                    .rate_bp(infer_rate_bp(&rates, net, vat)?)
                    .movement(),
            );
        }
    }
    let pd = per_diem(ctx, doc)?;
    if pd.amount.is_positive() {
        // The cost address of the per diem is the accountant's: 92 and «Добові» by default.
        let (account, mut analytics) = match &h.per_diem_expense {
            Some(a) => (a.account.code().to_string(), a.analytics.clone()),
            None => (
                acc::ADMINISTRATIVE_EXPENSES.code().to_string(),
                Analytics::new(),
            ),
        };
        if analytics.get(ExpenseItem::CODE).is_none()
            && let Some(item) = seeded_ref::<ExpenseItem>(ctx, ExpenseItem::PER_DIEM.code())?
        {
            analytics = Analytics::of([(ExpenseItem::CODE, item.id())])?.over(&analytics);
        }
        let trip = match (h.trip_from, h.trip_to) {
            (Some(f), Some(t)) => format!(
                " ({}–{})",
                kernel::format_date_ua(f),
                kernel::format_date_ua(t)
            ),
            _ => String::new(),
        };
        let rate_text = match &pd.abroad {
            Some(a) => format!(
                "{} {} ({} грн)",
                ::print::format::amount(a.rate_cur.amount()),
                a.currency,
                ::print::format::amount(pd.rate)
            ),
            None => ::print::format::amount(pd.rate),
        };
        set.entry(
            GlEntry::debit_only(&account, pd.amount)
                .dr_analytics(&chart, &analytics)
                .cr_side(&accountable)
                .content(format!("Добові: {} дн. × {rate_text}{trip}", pd.days.get())),
        );
        total += pd.amount;
    }
    if total.is_positive() {
        set.movement(
            engine::accountable::movement(-1, employee.id(), total).attrs(attrs_json(
                &AccountableAttrs {
                    excess_per_diem: pd.excess,
                    period: format!("{}-{:02}", doc.date.year(), doc.date.month()),
                },
            )?),
        );
    }
    Ok(set)
}

/// The seller of a row who is not a VAT payer on `day`, the date of the row's document (axis (а) of
/// `engine::vat::vat_treatment`, [`engine::vat::counterparty_vat_payer_on`]: a nonresident is never
/// a payer); `None` if the seller is a payer or none is chosen.
pub(super) fn non_payer_seller(
    ctx: &dyn engine::BoundedReads,
    counterparty: Option<Id>,
    day: chrono::NaiveDate,
) -> Result<Option<CatalogItem>> {
    let Some(cp) = counterparty else {
        return Ok(None);
    };
    match ctx
        .catalog_item_opt(&cp)?
        .filter(|c| c.catalog_type == Counterparty::CODE)
    {
        Some(c) if !engine::vat::counterparty_vat_payer_on(&c.data, day)? => Ok(Some(c)),
        Some(_) | None => Ok(None),
    }
}

/// The part of a row's VAT that is a tax credit of the organization (a VAT payer): the VAT of the
/// row, or none if the seller is not a VAT payer on `day`. A seller not registered as a payer
/// charges no VAT and draws up no tax documents (ст. 180, п. 201.1 ПКУ), and its bill is no basis
/// of the credit (п. 198.6, пп. «а» п. 201.11 ПКУ); the whole amount of the row is the expense.
pub(super) fn credit_vat(
    ctx: &dyn engine::BoundedReads,
    counterparty: Option<Id>,
    day: chrono::NaiveDate,
    vat: Option<Amount>,
) -> Result<Amount> {
    // saturate: a blank VAT on a row means no VAT (the seller is not a payer)
    let vat = vat.unwrap_or(Amount::ZERO);
    if vat.is_zero() || non_payer_seller(ctx, counterparty, day)?.is_some() {
        return Ok(Amount::ZERO);
    }
    Ok(vat)
}

/// The attributes of the report's movement in the `accountable` register: the per diem above the
/// tax-free norm and the month of the report.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountableAttrs {
    excess_per_diem: Amount,
    period: String,
}

/// The attributes of a movement as JSON.
fn attrs_json(a: &impl serde::Serialize) -> Result<serde_json::Value> {
    serde_json::to_value(a).map_err(|e| {
        Error::internal(format!(
            "атрибути руху авансового звіту не записуються ({e})"
        ))
    })
}

/// The organization's cash receipts by the day they are dated. Cash receipts give a tax credit
/// without a tax invoice for at most `limit` a day without VAT (пп. «б» п. 201.11 ПКУ, the norm
/// [`crate::setup::norms::RECEIPT_CREDIT_DAILY_LIMIT`]). Тимчасово: the limit applies to the
/// organization per calendar day. The receipts of the organization's earlier documents count first,
/// then the rows of the report in their order; a receipt that would take the day above the limit
/// gives no credit at all and waits for a tax invoice.
pub(super) struct DailyReceipts {
    /// The limit on the report date, or `None` if the report has no cash receipt with VAT that
    /// could take the credit (the norm is not read then).
    limit: Option<Amount>,
    /// The amount without VAT already credited by cash receipts, per day.
    used: std::collections::BTreeMap<chrono::NaiveDate, Amount>,
}

impl DailyReceipts {
    pub(super) fn load(ctx: &dyn PostingReads, doc: &Document) -> Result<Self> {
        // The norm is read only when a row is a cash receipt with VAT: a version must exist then.
        let receipts = doc
            .table(super::model::AdvanceReportTables::F.expenses)?
            .iter()
            .any(|r| {
                r.vat_document == Some(VatCreditDocument::CashReceipt)
                    && r.vat_amount.is_some_and(|v| v.is_positive())
            });
        let mut used = std::collections::BTreeMap::new();
        if !receipts {
            return Ok(DailyReceipts { limit: None, used });
        }
        let limit = Some(crate::setup::norms::RECEIPT_CREDIT_DAILY_LIMIT.on(ctx, doc.date)?);
        for m in ctx.movements(
            &MovementQuery::new(engine::vat::VAT_EVENTS, doc.org)
                .filter(
                    DimFilter::new()
                        .eq("direction", engine::vat::IN)
                        .eq("event", VatEventKind::DocumentCredit.code()),
                )
                .through(MomentBound::end_of_day(doc.date))
                .exclude_recorder(doc.id),
        )? {
            let a = m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?;
            if a.vat_document.as_deref() != Some(VatCreditDocument::CashReceipt.code()) {
                continue;
            }
            // The event of this calculator always carries the day and the base.
            if let (Some(day), Some(base)) = (a.doc_date, a.base) {
                let e: &mut Amount = used.entry(day).or_insert(Amount::ZERO);
                *e += if m.sign < 0 { -base } else { base };
            }
        }
        Ok(DailyReceipts { limit, used })
    }

    /// Whether a row of `kind` dated `day` with `net` without VAT gives the credit without a tax
    /// invoice. A cash receipt does while the day stays within the limit, and is then counted.
    pub(super) fn credits(
        &mut self,
        kind: VatCreditDocument,
        day: chrono::NaiveDate,
        net: Amount,
    ) -> bool {
        if kind != VatCreditDocument::CashReceipt {
            return true;
        }
        let Some(limit) = self.limit else {
            return false;
        };
        let used = self.used.entry(day).or_insert(Amount::ZERO);
        if *used + net > limit {
            return false;
        }
        *used += net;
        true
    }

    /// The amount without VAT the receipts of `day` already took.
    pub(super) fn used(&self, day: chrono::NaiveDate) -> Amount {
        match self.used.get(&day) {
            Some(a) => *a,
            None => Amount::ZERO,
        }
    }

    pub(super) fn limit(&self) -> Option<Amount> {
        self.limit
    }
}

/// The VAT rate in basis points that best matches `vat` charged on `net`: the nearest of the rates
/// in force on the report date ([`engine::vat::VatRates::infer_code`]).
fn infer_rate_bp(rates: &engine::vat::VatRates, net: Amount, vat: Amount) -> Result<i64> {
    if !net.is_positive() || !vat.is_positive() {
        return Ok(0);
    }
    // A positive VAT over a positive net always has a nearest rate of the list.
    let code = rates
        .infer_code(net + vat, vat)?
        .ok_or_else(|| Error::internal(format!("ставка ПДВ {vat} на {net} не визначена")))?;
    Ok(rates.bp_of(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_vat_rate() {
        let a = |s: &str| s.parse::<Amount>().unwrap();
        let r = engine::testing::vat_rates_on(kernel::date!(2026, 1, 1));
        let infer_rate_bp = |net, vat| super::infer_rate_bp(&r, net, vat).unwrap();
        // 100.00 net, 20.00 VAT → 20%
        assert_eq!(infer_rate_bp(a("100.00"), a("20.00")), 2000);
        // 100.00 net, 7.00 VAT → 7%
        assert_eq!(infer_rate_bp(a("100.00"), a("7.00")), 700);
        // 100.00 net, 13.90 → closest is 14%
        assert_eq!(infer_rate_bp(a("100.00"), a("13.90")), 1400);
        assert_eq!(infer_rate_bp(a("100.00"), Amount::ZERO), 0);
    }
}
