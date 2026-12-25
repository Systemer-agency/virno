//! Posting of «Звіт комісіонера» (see the documentation of the type).

use engine::acc;
use engine::accounting::registers::vat_events::VatDirection;
use engine::core_catalogs::ExpenseItemData;
use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;
use engine::settlements::{
    SettlementAccounts, SettlementMove, Side, advance_offset_in, load_document_deal, net,
    offset_advance_valued,
};
use engine::stock::{GlSide, Valuation, ValueExt, item_accounts};
use engine::typed::{FieldSet, Kind, Ref, TableSet, TypedRow};
use engine::vat::VatRate;
use engine::vat::min_base::ByRate;
use kernel::{Percent, Rounding};

use super::{ConsignmentReportHeader, ConsignmentReportTables, fee_rate};
use crate::documents::codes::{ConsignmentReport, ConsignmentTransfer};
use crate::documents::common::{
    EventExtra, PRICE_INCREASE_EVENT, Prices, RETURN, SHIPMENT, VatEvents, load_agent,
    priced_lines, prices,
};
use crate::documents::min_base::Part;
use crate::model::COMMISSION_FEE;
use crate::queries::transfers::{open_layers, take};

/// The fee `round(total × percent / 100, 2)`, rounded to the kopeck: document amounts are in
/// hryvnias with kopecks (`Rounding::Kopeck`, the general rule of the program).
pub(super) fn fee_of(total: Amount, percent: Percent) -> Amount {
    total.percent(percent, Rounding::Kopeck)
}

/// The expense item of the fee and its account (93 by default).
fn fee_expense(
    ctx: &dyn PostingReads,
    item: Option<Ref<ExpenseItem>>,
) -> Result<(Option<Ref<ExpenseItem>>, String)> {
    let item = match item {
        Some(r) => Some(r),
        None => COMMISSION_FEE.find(ctx)?,
    };
    let account = match item {
        Some(r) => match ctx.catalog_item_opt(&r.id())? {
            Some(it) => it
                .data
                .read(ExpenseItemData::F.account)?
                .map(|a| a.code().to_string())
                .filter(|a| !a.is_empty()),
            None => None,
        },
        None => None,
    };
    Ok((
        item,
        account.unwrap_or_else(|| acc::SELLING_EXPENSES.code().to_string()),
    ))
}

/// A change that a sale makes to the price of a transfer: the transfer, the rate, the difference
/// with VAT and its VAT.
type PriceChange = (Ref<ConsignmentTransfer>, Option<VatRate>, Amount, Amount);

/// The money the agent paid above the goods transferred to it, whose VAT the payments booked (Дт 643
/// Кт 641, «ПДВ авансу»).
struct PaidAhead {
    /// The money not taken yet, with VAT.
    gross: Amount,
    /// Its VAT on 643 not taken yet.
    held: Amount,
    /// The VAT taken by the increases of the price.
    taken: Amount,
}

impl PaidAhead {
    fn read(
        ctx: &PostingCtx<'_>,
        doc: &Document,
        agent: &crate::documents::common::Agent,
        payer: bool,
    ) -> Result<Self> {
        let mut ahead = PaidAhead {
            gross: Amount::ZERO,
            held: Amount::ZERO,
            taken: Amount::ZERO,
        };
        if !payer {
            return Ok(ahead);
        }
        let before = kernel::MomentBound::Before(doc.moment());
        let (counterparty, contract) = (agent.counterparty.id(), agent.contract.id());
        ahead.held = engine::vat::balance_kind::kind_balance(
            ctx,
            &doc.org,
            &counterparty.to_string(),
            &contract.to_string(),
            engine::vat::Kind643::Advance,
            before,
        )?
        .max_of(Amount::ZERO);
        if ahead.held.is_positive() {
            ahead.gross = engine::vat::liability::first_event_advance(
                ctx,
                &doc.org,
                (
                    &counterparty,
                    &contract,
                    engine::settlements::invoice_key(ctx, doc, agent.counterparty)?,
                ),
                before,
            )?;
        }
        Ok(ahead)
    }

    /// Takes an increase `gross` with the VAT `vat`: the VAT that the money of the agent bore.
    fn take(&mut self, gross: Amount, vat: Amount, vat_in: impl Fn(Amount) -> Amount) -> Amount {
        let part = gross.min_of(self.gross);
        if !part.is_positive() {
            return Amount::ZERO;
        }
        let covered = if part == gross { vat } else { vat_in(part) }.min_of(self.held);
        self.gross -= part;
        self.held -= covered;
        self.taken += covered;
        covered
    }
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let h = ConsignmentReportHeader::read(&doc.header)?;
    let goods = ConsignmentReportTables::read(&doc.tables)?.goods;
    let agent = load_agent(ctx, h.counterparty, h.contract, doc.date)?;
    let deal = load_document_deal(ctx, doc, Side::Customer)?;
    let policy = ctx.policy()?;
    let accounts = SettlementAccounts::from_policy(&policy)?;
    let chart = ctx.chart()?;
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let parties = agent.parties();
    let receivable = accounts
        .customer_account(deal.foreign_accounts())
        .to_string();
    let payable = accounts
        .supplier_account(deal.foreign_accounts())
        .to_string();
    let lines = priced_lines(
        ctx,
        &vat_rates,
        prices(ctx, &doc.org, doc.date, Some(h.contract))?,
        &goods,
    )?;
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    // рядок 15 of the declaration: the report closes «товари в комісіонера»
    let consignment = engine::vat::balance_kind::subs(
        parties[0],
        parties[1],
        &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::Consignment)?,
    );
    let mut set = MovementSet::new();
    let mut total = Amount::ZERO;
    let mut vat_total = Amount::ZERO;
    let mut increase: Vec<PriceChange> = Vec::new();
    let mut decrease: Vec<PriceChange> = Vec::new();
    let mut min_base = ByRate::new();
    // The money of the agent above the transferred goods was a first event on its date (п. 187.1 «а»
    // ПКУ): an increase of the price takes it first, and only the rest is a new liability.
    let mut paid_ahead = PaidAhead::read(ctx, doc, &agent, payer)?;
    for l in &lines {
        let mut line_increase = Amount::ZERO;
        let item = ctx.catalog_item_of(Item::CODE, &l.item.id())?;
        let acc = item_accounts(&item, &policy)?;
        // Books the proceeds of the agent's sale (НП(С)БО 15 п. 8; Інструкція № 291 субрах. 702).
        set.entry(
            GlEntry::between(
                engine::typed::Account::parse(&receivable, &ctx.chart()?)?,
                engine::typed::Account::parse(&acc.revenue, &ctx.chart()?)?,
                l.gross,
            )
            .dr_subs(parties)
            .cr_by_kind(&chart, [(Item::CODE, l.item.id())])
            .content(format!(
                "Дохід від продажу товарів комісіонером, {}",
                doc.number
            ))
            .line(l.line_no()),
        );
        // The cost of the layers at the agent (НП(С)БО 9 п. 16).
        set.value(
            &chart,
            Valuation::Issue {
                from: agent.place(),
                item: l.item.id(),
                qty: l.qty,
                dr: GlSide::new(&acc.cost).sub(Item::CODE, l.item.id()),
                content: format!(
                    "Собівартість товарів, проданих комісіонером, {}",
                    doc.number
                ),
                line: l.line_no(),
            },
        );
        total += l.gross;
        vat_total += l.vat;
        // The price of the sale against the price of the transfers the goods came by.
        if payer {
            let mut layers = open_layers(ctx, doc, agent.contract, l.item)?;
            let taken = take(&mut layers, l.qty);
            // The base of the sale is not lower than the purchase price (п. 188.1, 189.4 ПКУ): a
            // sale below it increases the excess over what the transfer booked.
            let parts: Vec<Part> = taken
                .iter()
                .map(|t| Part {
                    transfer: t.transfer,
                    qty: t.qty,
                    sold_net: t.qty.share_of(l.qty, l.net()),
                })
                .collect();
            crate::documents::min_base::sold_below(
                ctx,
                &vat_rates,
                l.item,
                l.rate,
                &parts,
                &mut min_base,
            )?;
            for t in taken {
                let sold = t.qty.share_of(l.qty, l.gross);
                let diff = sold - t.gross;
                if diff.is_zero() {
                    continue;
                }
                let vat = Prices::vat_in(&vat_rates, diff.abs(), l.rate);
                let target = if diff.is_positive() {
                    &mut increase
                } else {
                    &mut decrease
                };
                if diff.is_positive() {
                    line_increase +=
                        vat - paid_ahead.take(diff, vat, |g| Prices::vat_in(&vat_rates, g, l.rate));
                }
                target.push((t.transfer, l.rate, diff.abs(), vat));
            }
        }
        // The VAT on the proceeds: the part that the transfer charged (its first event, Дт 643 Кт
        // 641) moves from 643 into the proceeds (п. 189.4 ПКУ: the report is no first event). The
        // increase of the price over the transfer is a separate liability on 641 (п. 192.1 ПКУ,
        // `engine::vat::liability`).
        if payer && !l.vat.is_zero() {
            for e in engine::vat::liability::supply(
                GlEntry::between(
                    engine::typed::Account::parse(&acc.revenue, &ctx.chart()?)?,
                    acc::TAX_LIABILITIES.account(),
                    l.vat,
                )
                .dr_by_kind(&chart, [(Item::CODE, l.item.id())])
                .cr_subs(&consignment)
                .content(format!(
                    "Податкові зобов'язання з ПДВ у виручці, {}",
                    doc.number
                ))
                .line(l.line_no()),
                l.vat - line_increase,
                tax.as_deref(),
            ) {
                set.entry(e);
            }
        }
    }
    // The VAT of the agent's money that the increase took becomes «товари в комісіонера», which the
    // entries of the proceeds close.
    if let Some(e) = engine::vat::balance_kind::transition(
        ctx,
        [Some(parties[0].to_string()), Some(parties[1].to_string())],
        engine::vat::Kind643::Advance,
        engine::vat::Kind643::Consignment,
        paid_ahead.taken,
        format!(
            "ПДВ авансу комісіонера — на збільшення ціни проданих товарів, {}",
            doc.number
        ),
    )? {
        set.entry(e);
    }
    // The advance of the agent covers the proceeds first (Інструкція № 291, субрах. 681).
    let balance =
        engine::settlements::balance(ctx, agent.counterparty, agent.contract, Side::Customer)?;
    let offset = advance_offset_in(balance, kernel::CurAmount::uah(total))?;
    if let Some(e) = offset_advance_valued(
        Side::Customer,
        &accounts,
        &deal,
        offset,
        format!("Залік авансу комісіонера, {}", doc.number),
    ) {
        set.entry(e);
    }
    if !total.is_zero() {
        set.movement(
            SettlementMove::of(&deal, Side::Customer)
                .sign(1)
                .valued(kernel::Valued::in_uah(total))
                .vat(vat_total)
                .movement(),
        );
    }
    // The agent's fee is a selling expense with the VAT of the agent's supply of services (ЦКУ
    // ст. 1013; Інструкція № 291 рах. 93; п. 198.1, 198.6 ПКУ).
    let fee = h.fee_amount;
    if fee.is_positive() {
        let (expense_item, expense_account) = fee_expense(ctx, h.expense_item)?;
        let fee_rate = Some(fee_rate(ctx, &vat_rates, h.fee_service)?);
        let fee_vat = if payer && agent.vat_payer_on_date {
            Prices::vat_in(&vat_rates, fee, fee_rate)
        } else {
            Amount::ZERO
        };
        let mut e = GlEntry::between(
            engine::typed::Account::parse(&expense_account, &ctx.chart()?)?,
            engine::typed::Account::parse(&payable, &ctx.chart()?)?,
            fee - fee_vat,
        )
        .cr_subs(parties)
        .content(format!("Винагорода комісіонера, {}", doc.number));
        if let Some(item) = expense_item {
            e = e.dr_by_kind(&chart, [(ExpenseItem::CODE, item.id())]);
        }
        set.entry(e);
        if !fee_vat.is_zero() {
            set.entry(
                GlEntry::between(
                    acc::TAX_CREDIT.account(),
                    engine::typed::Account::parse(&payable, &ctx.chart()?)?,
                    fee_vat,
                )
                .dr_subs(parties)
                .cr_subs(parties)
                .content(format!("ПДВ у винагороді комісіонера, {}", doc.number)),
            );
            let mut events = VatEvents::default();
            events.add(fee_rate, fee, fee_vat);
            events.emit(
                &vat_rates,
                &mut set,
                &agent,
                VatDirection::In,
                SHIPMENT,
                ConsignmentReport::CODE,
                EventExtra::None,
            );
        }
        set.movement(
            SettlementMove::of(&deal, Side::Supplier)
                .sign(1)
                .valued(kernel::Valued::in_uah(fee))
                .vat(fee_vat)
                .movement(),
        );
        // The agent withholds its fee from the proceeds (ЦКУ ст. 1020), not more than it owes under
        // the contract after the proceeds and the offset of its advance.
        if h.withhold_fee {
            let debt = (balance.amount + total).max_of(Amount::ZERO);
            let withheld = fee.min_of(debt);
            if withheld.is_positive() {
                // The withholding settles a part of the proceeds and of the fee with the VAT inside
                // each: the debt of the agent after the proceeds, the fee.
                let receivable = engine::settlements::Balance::uah(balance.amount + total)
                    .with_vat(balance.vat + vat_total);
                let fee_debt = engine::settlements::Balance::uah(fee).with_vat(fee_vat);
                let (entry, movements) = net(
                    &accounts,
                    &deal,
                    &deal,
                    withheld,
                    [
                        receivable.debt_vat_share(withheld),
                        fee_debt.debt_vat_share(withheld),
                    ],
                    format!(
                        "Утримання винагороди комісіонером з виручки (ЦКУ ст. 1020), {}",
                        doc.number
                    ),
                );
                set.entry(entry);
                for m in movements {
                    set.movement(m);
                }
            }
        }
    }
    // Records the changes in the compensation of the supplies (п. 192.1 ПКУ): an increase of the
    // price of a transfer, a decrease of its base.
    for (transfer, rate, gross, vat) in increase {
        let mut events = VatEvents::default();
        events.add(rate, gross, vat);
        events.emit(
            &vat_rates,
            &mut set,
            &agent,
            VatDirection::Out,
            PRICE_INCREASE_EVENT,
            ConsignmentReport::CODE,
            EventExtra::PriceIncrease(transfer),
        );
    }
    // For рядок 16 of the declaration: the VAT of a sale below the price of the transfer decreases
    // the compensation of the transfer (п. 192.1 ПКУ). It stays on 643 until the adjustment is
    // registered, now as «зменшення, що чекає реєстрації РК».
    let lowered: Amount = decrease.iter().map(|d| d.3).sum();
    if let Some(e) = engine::vat::balance_kind::transition(
        ctx,
        [Some(parties[0].to_string()), Some(parties[1].to_string())],
        engine::vat::Kind643::Consignment,
        engine::vat::Kind643::PendingAdjustment,
        lowered,
        format!(
            "ПДВ продажу комісіонером нижче ціни передачі чекає реєстрації розрахунку коригування (п. 192.1 ПКУ), {}",
            doc.number
        ),
    )? {
        set.entry(e);
    }
    for (transfer, rate, gross, vat) in decrease {
        let mut events = VatEvents::default();
        events.add(rate, gross, vat);
        events.emit(
            &vat_rates,
            &mut set,
            &agent,
            VatDirection::Out,
            RETURN,
            ConsignmentReport::CODE,
            EventExtra::PriceDecrease(transfer),
        );
    }
    // Books the growth in the excess of the purchase price over the sale base: Dt 949 Ct 641 and
    // the event of the report's type 15 tax invoice (п. 188.1 ПКУ).
    if payer && engine::vat::min_base::enabled(ctx, &doc.org, doc.date)? {
        engine::vat::min_base::book(
            ctx,
            &mut set,
            &min_base,
            agent.counterparty,
            agent.contract,
            1,
            doc,
            None,
        )?;
    }
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fee_is_rounded_to_kopecks() {
        let a = |s: &str| s.parse::<Amount>().unwrap();
        assert_eq!(fee_of(a("14400"), Percent::from_int(10)), a("1440"));
        assert_eq!(fee_of(a("100.05"), Percent::from_int(10)), a("10.01"));
    }
}
