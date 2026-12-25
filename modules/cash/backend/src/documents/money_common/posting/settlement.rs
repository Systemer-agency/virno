//! Payments and refunds of customers and suppliers (`CUSTOMER_PAYMENT`, `SUPPLIER_PAYMENT`,
//! `CUSTOMER_REFUND`, `SUPPLIER_REFUND`).
//!
//! The posting reads the `settlements` balance of the contract just before the document and splits
//! the amount: the part up to the debt closes the debt (Дт 311 Кт 361, Дт 631 Кт 311), and the rest
//! becomes an advance (Кт 681, Дт 371). Refunds work the other way round: they first return the
//! open advance (Дт 681 / Кт 371), and only the rest changes the debt. VAT first events
//! (`vat_events`, event `payment`) are written for customer payments (out) and payments to
//! VAT-paying suppliers (in) of a VAT-paying organization. Their refunds write the same events as
//! an expense (`sign = −1`), and mod-vat issues the decreasing adjustment from the lowered
//! first-event cover (п. 192.1 ПКУ).
//!
//! * one rule of the core, `engine::vat::payment::payment_direction`, decides whether a payment is
//!   a first event and in which direction: an advance from a non-resident or under an export
//!   contract is not the first event (the tax liability of export arises on the date of the customs
//!   declaration, п. 187.1 ПКУ, ставка 0 % пп. 195.1.1 ПКУ), nor is a payment to a supplier who is
//!   not a VAT payer on its date;
//! * «Інше надходження» / «Інше списання» on the account of the settlements of a contract
//!   ([`Chosen`], tr-c-01) is the same payment for the contract: only its account is the one the
//!   accountant chose;
//! * a payment that settles a currency debt declares it on its `settlements` movement
//!   (`engine::fx::debt::DebtValue::Rate`): the calculator's `fx_settlement` books the exchange
//!   difference of the settled part on its date (П(С)БО 21 п. 7–8), by the final chronology of the
//!   contract; the form shows it before posting through the same functions
//!   (`engine::settlements::fx`).

use engine::acc;
use engine::core_catalogs::{CashFlowActivity, ContractData};
use engine::fx::debt::DebtValue;
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::settlements::fx::{self as fx_settlement, FxDifference};
use engine::settlements::{self, ContractSide, SettlementAccounts, SettlementRecord, Side};
use engine::typed::{AnyDocRef, Ref, TypedRow};
use engine::vat::VatEvent;
use kernel::{CurAmount, Valued};

use super::{Input, Plan, SettlementBalance, cash_flow};
use crate::documents::money_common::paid_vat::PaidGoods;
use crate::documents::money_common::shared::{MoneyShared, PaymentRate};
use crate::documents::money_common::vat_fields;
use crate::model::ops::{Direction, Op, contract_cash_flow};

/// The activity of the contract of a document, from the field «Вид діяльності» of its card; a blank
/// one is operating, the default of the field (НП(С)БО 4). A value outside the list is an error
/// that names the card, and so is a contract that the document names but the database does not
/// have.
pub(super) fn contract_activity(
    ctx: &dyn BoundedReads,
    contract: Ref<Contract>,
) -> Result<CashFlowActivity> {
    let card = ctx.catalog_item_opt(&contract.id())?.ok_or_else(|| {
        Error::internal(format!("договору {} документа немає в базі", contract.id()))
    })?;
    Ok(card
        .data
        .read(ContractData::F.activity)
        .map_err(|e| crate::documents::common::in_card("договору", &card.name, e))?
        // saturate: a blank «Вид діяльності» of a contract is operating, the default of the field (НП(С)БО 4)
        .unwrap_or(CashFlowActivity::Operating))
}

/// The VAT of the advance part `part` of a payment `total` with the VAT `vat` (for a refund, the
/// part above the advance). Money paid for the lines of [`PaidGoods`] (the goods of an invoice for
/// payment, a sale or a receipt of the counterparty, «на підставі» or named by the payment; the
/// advance a refund gives back) takes their VAT, by their rates (п. 193.1 ПКУ; the tax invoice on
/// the advance takes the same rows, Порядок № 1307 п. 16). Otherwise the rate of the payment
/// applies.
fn advance_vat(
    rates: &engine::vat::VatRates,
    doc: &Document,
    goods: Option<&PaidGoods>,
    vat: Amount,
    part: Amount,
    total: Amount,
) -> Result<Amount> {
    Ok(match goods {
        Some(_) if part >= total => vat,
        Some(g) if part.is_positive() => g.advance_vat(total, part).min_of(vat),
        Some(_) => Amount::ZERO,
        None => engine::vat::liability::advance_part_vat(
            rates,
            vat,
            part,
            total,
            PaymentRate::doc_code(doc)?,
        ),
    })
}

/// The account of a buyer's debts outside the `settlements` register that a customer payment closes
/// (the sale of a non-current asset, `asset_disposal`).
const OTHER_DEBTORS: &str = acc::OTHER_DEBTORS.code();

/// The debit balance of 377 under the contract just before the document, capped at `rest` (the part
/// of the payment above the debt in the register). Only for a contract with a buyer («З покупцем»,
/// «Інший»): 377 of a loan issued belongs to the register of mod-finance.
fn other_debtors_debt(
    ctx: &dyn BoundedReads,
    doc: &Document,
    cp: Ref<Counterparty>,
    contract: Ref<Contract>,
    rest: Amount,
) -> Result<Amount> {
    if !rest.is_positive() {
        return Ok(Amount::ZERO);
    }
    let kind = match ctx.catalog_item_opt(&contract.id())? {
        Some(c) => c.data.read(ContractData::F.kind)?,
        // A contract that is not found is no sale contract.
        None => None,
    };
    // saturate: a contract without its kind is no sale contract
    let kind = kind.unwrap_or_default();
    if !settlements::SALE_CONTRACTS.contains(&kind.as_str()) {
        return Ok(Amount::ZERO);
    }
    // The key of 377: the counterparty, narrowed by the contract.
    let key = SubcontoKey::new(OTHER_DEBTORS, cp).sub2(contract);
    let debt = ctx.account_net_of(&doc.org, &key, MomentBound::Before(doc.moment()))?;
    Ok(if debt.is_positive() {
        debt.min_of(rest)
    } else {
        Amount::ZERO
    })
}

/// The VAT a payment or a refund moves in the settlements of its contract. The part that settles
/// the open balance takes out the VAT inside that balance in proportion to the part settled
/// (`engine::settlements::Balance::vat_share`). Only the rest, a new advance (or a new debt of a
/// refund), bears the VAT at the rate of the document (ПКУ п. 193.1; for a customer the same VAT as
/// its liability on 643). So a settled contract keeps no VAT: the VAT inside a debt does not
/// outlive the debt (an exempt supply, a supplier that was not a VAT payer, another rate, a
/// `debtVat` entered by hand). The first event of the payment in `vat_events` stays the whole
/// payment at the rate of the document, because that is the fact of the payment for п. 187.1, 198.2
/// ПКУ. `covered` and `rest` are the hryvnias of the parts of the split (for a refund of a currency
/// advance, the covered part is at its historical value), and `total` is that of the whole money,
/// for the first event.
#[expect(
    clippy::too_many_arguments,
    reason = "the rates of VAT of the date joined the separate inputs of one step; grouping them is a separate refactor"
)]
fn settled_vat(
    rates: &engine::vat::VatRates,
    doc: &Document,
    goods: Option<&PaidGoods>,
    op: Op,
    (amount, balance_vat): (Amount, Amount),
    (covered, rest): (Amount, Amount),
    vat: Amount,
    total: Amount,
) -> Result<Amount> {
    // A payment settles the debt (a positive balance), a refund the advance (a negative one).
    let open = settlements::Balance::uah(amount).with_vat(balance_vat);
    let covered = if op.is_refund() {
        open.advance_vat_share(covered)
    } else {
        open.debt_vat_share(covered)
    };
    let rest = advance_vat(rates, doc, goods, vat, rest, total)?;
    Ok(covered + rest)
}

/// «Інше надходження» / «Інше списання» whose corresponding account holds the settlements of a
/// contract of supply (`engine::settlements::contract_side`, tr-c-01). The money goes as a whole to
/// the account the accountant chose, with its subconto and cash-flow item. Everything the payment
/// means for the contract is that of the settlement operation it equals ([`Chosen::op`]): the debt
/// and the advance by the settlements and 377, the VAT of an advance received on 643, the VAT
/// inside the settlements and the first event in `vat_events` (п. 187.1 «а», 198.2 ПКУ). Otherwise
/// the postings of the next payment would see this money (the debt closed) but the first-event
/// cover would not (no `PAYMENT` event): the next payment would be an advance with its VAT on 641,
/// and its tax invoice «not needed».
pub(super) struct Chosen {
    /// The settlement operation the money equals: a customer's payment or its refund, a payment
    /// to a supplier or its refund (`engine::settlements::payments::is_payment`).
    pub(super) op: Op,
    pub(super) party: ContractSide,
    pub(super) account: String,
    pub(super) subs: Vec<String>,
    pub(super) cash_flow: Option<Id>,
    pub(super) text: String,
    /// The movement of `settlements` that the side makes (for an account of the register); `None`
    /// for an account outside it (377 of a sale).
    pub(super) register: Option<RegMovement>,
}

/// An amount resource of a register movement (zero if absent).
fn movement_amount(m: &RegMovement, name: &str) -> Amount {
    m.values
        .iter()
        .find_map(|(n, v)| match v {
            engine::registers::ResValue::Amount(a) if n == name => Some(*a),
            engine::registers::ResValue::Amount(_)
            | engine::registers::ResValue::Qty(_)
            | engine::registers::ResValue::Int(_) => None,
        })
        // saturate: a movement without the resource moves none of it
        .unwrap_or(Amount::ZERO)
}

/// The settlement operation money `direction` on `side` of a contract equals.
pub(in crate::documents::money_common) fn settlement_op(side: Side, direction: Direction) -> Op {
    let paid = engine::settlements::payments::is_payment(side, direction == Direction::In);
    match (side, paid) {
        (Side::Customer, true) => Op::CustomerPayment,
        (Side::Customer, false) => Op::CustomerRefund,
        (Side::Supplier, true) => Op::SupplierPayment,
        (Side::Supplier, false) => Op::SupplierRefund,
    }
}

/// Builds the legs, the `settlements` and `vat_events` movements, the split and the exchange
/// difference of a payment or a refund. With `chosen`, it does so for «Інша операція» on the
/// settlements of a contract (its one leg on the chosen account, no exchange difference).
pub(super) fn payment(
    i: &Input<'_>,
    settlements: SettlementBalance<'_>,
    fx_at: Option<MomentBound>,
    plan: &mut Plan,
    chosen: Option<&Chosen>,
) -> Result<()> {
    let (ctx, doc, total, foreign) = (i.ctx, i.doc, i.total, i.foreign);
    // saturate: no chosen settlement: the operation of the document
    let op = chosen.map_or(i.op, |c| c.op);
    let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let mut vat = Amount::ZERO;
    let mut fx: Option<FxDifference> = None;
    let Some(side) = op.side() else {
        return Err(Error::internal(format!(
            "операція «{}» — не розрахунки з контрагентом за договором",
            op.label()
        )));
    };
    let (cp, contract) = match chosen {
        Some(c) => (c.party.counterparty, c.party.contract),
        None => (
            doc.header.read_req(MoneyShared::F.counterparty)?.id(),
            doc.header.read_req(MoneyShared::F.contract)?.id(),
        ),
    };
    let (cp_ref, contract_ref) = (Ref::<Counterparty>::new(cp), Ref::<Contract>::new(contract));
    // The split and the demanded overpayment read the ledger balance at the bound of the exchange
    // difference, or just before the document when the difference is not computed.
    // saturate: if no moment of the rate is given, the rate before the payment applies.
    let balance_at = fx_at.unwrap_or(MomentBound::Before(doc.moment()));
    // An overpayment that the parties agreed to return in money lies on 685 («Вимога про повернення
    // переплати» of trade): the refund settles it there with the exchange difference of a monetary
    // item (НП(С)БО 21 п. 8), not the advance.
    if chosen.is_none() && op == Op::CustomerRefund && foreign {
        let currency = kernel::Currency::parse(&i.holder.currency).map_err(|e| {
            Error::internal(format!(
                "валюта рахунку (каси) «{}»: {e}",
                i.holder.currency
            ))
        })?;
        if let Some(owed) = fx_settlement::demanded_overpayment(
            ctx,
            &doc.org,
            cp_ref,
            contract_ref,
            currency,
            balance_at,
        )? {
            return demanded_refund(i, settlements, fx_at, plan, (cp, contract), owed);
        }
    }
    let balance = settlements(&settlements::filter(cp, contract, side))?;
    // A buyer's money that refers to an invoice for payment settles the balance of that invoice
    // (the debt of its supplies, the rest its advance), not the other deals of the contract
    // (`engine::settlements::invoice`).
    let invoice = match side {
        Side::Customer => settlements::invoice_key(ctx, doc, cp_ref)?,
        Side::Supplier => settlements::DealKey::Contract,
    };
    let keyed = match invoice {
        settlements::DealKey::Contract => None,
        settlements::DealKey::Unassigned | settlements::DealKey::Invoice(_) => {
            Some(settlements::KeyedBalances::read(
                ctx,
                &doc.org,
                (cp_ref, contract_ref, side),
                balance_at,
                Some(AnyDocRef(doc.id)),
            )?)
        }
    };
    let view = keyed.as_ref().and_then(|k| k.view(invoice));
    // The balance whose VAT the money settles: for a payment, the debt of its invoice; for a
    // refund, the advance it returns (the invoice's and the money paid without one).
    let (balance_uah, balance_vat) = match &keyed {
        Some(k) if op.is_refund() => {
            let (uah, vat) = k.reached_advance(invoice);
            (-uah, -vat)
        }
        Some(k) => {
            let own = k.part(invoice.own());
            (own.uah, own.vat)
        }
        None => (
            balance.amount(SettlementRecord::F.amount.name())?,
            balance.amount(SettlementRecord::F.vat_amount.name())?,
        ),
    };
    // The split follows where the balance lies in the ledger: an overpayment entered on credit 361
    // (debit 631) is settled on that account, not on the advance account, so its refund is Дт 361
    // Кт 311 (Дт 311 Кт 631).
    let parts = match view {
        Some(v) => v,
        None => settlements::with_ledger(
            ctx,
            &doc.org,
            doc.date,
            side,
            cp_ref,
            contract_ref,
            settlements::Balance::of_register(
                balance.amount(SettlementRecord::F.amount.name())?,
                CurAmount::new(
                    balance.amount(SettlementRecord::F.cur_amount.name())?,
                    engine::fx::contract_currency_strict(ctx, contract_ref)?,
                ),
            ),
            balance_at,
        )?,
    };
    // In the currency of the contract or in hryvnias (one currency with the money: `foreign`).
    let (debt_now, advance_now) = if foreign {
        let (debt, advance) = parts.ledger_split_cur();
        (debt.amount(), advance.amount())
    } else {
        parts.ledger_split_uah()
    };
    // A payment covers the debt on the debt account; a refund covers the advance on the
    // advance account.
    let open = if op.is_refund() {
        advance_now
    } else {
        debt_now
    };
    let mut split =
        settlements::split_valued(total, CurAmount::new(open, total.currency()), &i.fx)?;
    // A buyer's debt kept on 377 «Розрахунки з іншими дебіторами» under the contract (the sale of a
    // non-current asset) is closed after the debt of the register and before an advance: Дт 311 Кт
    // 377, not an advance on 681 with the VAT of an advance (Інструкція № 291, субрах. 377, 681).
    let other = if op == Op::CustomerPayment && !foreign {
        other_debtors_debt(ctx, doc, Ref::new(cp), Ref::new(contract), split.rest.uah())?
    } else {
        Amount::ZERO
    };
    // A hryvnia amount: only a hryvnia payment closes 377 (zero of a currency one).
    let other = Valued::at(CurAmount::new(other, total.currency()), &i.fx)?;
    split.rest = split.rest.checked_sub(other)?;
    let subs = vec![cp.to_string(), contract.to_string()];
    let accounts = SettlementAccounts::for_org(ctx, &doc.org, doc.date)?;
    // The debt account of the party: 362 / 632 for a nonresident, also under a hryvnia contract;
    // the currency of the contract (`foreign`) still decides the currency.
    let party = settlements::foreign_accounts(ctx, &cp)?;
    let (debt_acc, adv_acc) = (accounts.debt(side, party), accounts.advance(side));
    // The side and the refund name the operation: a payment or a refund of a customer or of a
    // supplier (`Op::side`).
    let (covered_acc, rest_acc, covered_text, rest_text) = match (side, op.is_refund()) {
        (Side::Customer, false) => (debt_acc, adv_acc, "Оплата від покупця", "Аванс від покупця"),
        (Side::Supplier, false) => (
            debt_acc,
            adv_acc,
            "Оплата постачальнику",
            "Аванс постачальнику",
        ),
        (Side::Customer, true) => (
            adv_acc,
            debt_acc,
            "Повернення авансу покупцю",
            "Повернення коштів покупцю",
        ),
        (Side::Supplier, true) => (
            adv_acc,
            debt_acc,
            "Повернення авансу постачальником",
            "Повернення коштів постачальником",
        ),
    };
    // The debt part and the advance part have their own cash-flow items; for a contract of
    // investing or financing activity, that activity classifies both parts.
    let (covered_code, rest_code) =
        match contract_cash_flow(op, contract_activity(ctx, Ref::new(contract))?) {
            Some(code) => (code, code),
            None if op.is_refund() => (op.cash_flow(), op.cash_flow()),
            None => (op.cash_flow(), op.advance_cash_flow()),
        };
    let covered_cfi = cash_flow(ctx, doc, covered_code)?;
    let rest_cfi = cash_flow(ctx, doc, rest_code)?;
    if let Some(c) = chosen {
        plan.leg(&c.account, c.subs.clone(), total, c.cash_flow, &c.text);
    } else {
        if !split.covered.is_zero() {
            plan.leg(
                covered_acc,
                subs.clone(),
                split.covered,
                covered_cfi,
                covered_text,
            );
        }
        if !other.is_zero() {
            plan.leg(
                OTHER_DEBTORS,
                subs.clone(),
                other,
                covered_cfi,
                "Оплата від покупця (розрахунки з іншими дебіторами)",
            );
        }
        if !split.rest.is_zero() {
            plan.leg(rest_acc, subs, split.rest, rest_cfi, rest_text);
        }
    }
    // temporary: what the money is worth for the first event of the contract; for a refund of a
    // currency advance to a buyer it is the historical hryvnias of the advance, not the currency at
    // the rate of the refund
    let (vat_base, covered_base) = if op == Op::CustomerRefund && foreign {
        refund_value(i, parts, &split, chosen, (&cp, &contract), balance_at)?
    } else {
        (total.uah(), split.covered.uah())
    };
    let rate_info = vat_fields(&vat_rates, doc)?;
    // What the money pays for, while its rate is a rate with VAT: for a payment the goods of its
    // base, for a refund the rates of the refunded advance. These rates give the VAT of the
    // payment, of its advance and of its first event.
    let goods = if PaymentRate::taxed_in(doc)? {
        PaidGoods::of(ctx, doc, op, Ref::new(cp), Some(Ref::new(contract)))?
    } else {
        None
    };
    if let Some(g) = &goods {
        vat = g.vat(vat_base);
    } else if let Some((rate, _)) = rate_info {
        vat = kernel::GrossAmount::from_amount(vat_base)
            .split_vat(rate, kernel::Rounding::Kopeck)
            .vat();
    }
    // The first event of the payment: one rule of the core for every document (tr-c-01).
    let direction = engine::vat::payment::payment_direction(
        ctx,
        &doc.org,
        doc.date,
        side,
        engine::typed::Ref::new(cp),
        engine::typed::Ref::new(contract),
    )?;
    // The advance received is the first event (п. 187.1 ПКУ): its VAT is the liability of the
    // payment, Дт 643 Кт 641, which the shipment that offsets the advance closes later
    // (`engine::vat::liability`). The part that closes a debt bears none (the shipment booked it).
    // Goods at a commission agent have booked theirs too, though no debt shows them before the
    // report: only the money above them is a new first event.
    let rest = split.rest.uah();
    let first_event =
        if op == Op::CustomerPayment && rest.is_positive() && !vat.is_zero() && direction.is_some()
        {
            engine::vat::liability::first_event_of_payment(
                ctx,
                &doc.org,
                (&cp, &contract, invoice),
                MomentBound::Before(doc.moment()),
                vat_base,
            )?
            // saturate: no supply ahead of its revenue: the whole advance is a first event
            .map_or(rest, |new| new.min_of(rest))
        } else {
            Amount::ZERO
        };
    if first_event.is_positive()
        && let Some(e) = engine::vat::liability::advance(
            // «ПДВ авансу»
            engine::vat::balance_kind::subs(
                cp,
                contract,
                &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::Advance)?,
            ),
            advance_vat(
                &vat_rates,
                doc,
                goods.as_ref(),
                vat,
                first_event,
                total.uah(),
            )?,
            engine::vat::liability::vat_tax_id(ctx)?.as_deref(),
            format!(
                "Податкові зобов'язання з ПДВ з одержаного авансу, {}",
                doc.number
            ),
        )
    {
        plan.extra.push(e);
    }
    // A refund of an advance received moves the VAT of the refunded advance from «ПДВ авансу» to
    // «зменшення, що чекає реєстрації РК» on the date of the refund, because the liabilities
    // decrease only when the adjustment is registered (пп. 192.1.1 ПКУ, останній абзац). The VAT of
    // the refunded part is computed like that of the advance (at the rate of the refunded advance,
    // so the adjustment on it agrees to the kopeck); when the whole advance goes back, it is the
    // whole balance of the kind. It is never more than the kind holds (if the payer status or the
    // contract gave the advance no VAT, nothing moves). Only the part that the first event loses
    // moves (`liability::refund_decrease`): money for returned goods that is the seller's debt goes
    // back first and is no advance, since its VAT became «зменшення» with the return (Дт 643 Кт
    // 704).
    if op == Op::CustomerRefund && direction.is_some() && total.uah().is_positive() {
        use engine::vat::{Kind643, balance_kind};
        let held = balance_kind::kind_balance(
            ctx,
            &doc.org,
            &cp.to_string(),
            &contract.to_string(),
            Kind643::Advance,
            MomentBound::Before(doc.moment()),
        )?;
        let (decrease, whole) = if held.is_positive() {
            engine::vat::liability::refund_decrease(
                ctx,
                &doc.org,
                (&cp, &contract, invoice),
                MomentBound::Before(doc.moment()),
                vat_base,
            )?
        } else {
            (Amount::ZERO, false)
        };
        if decrease.is_positive() {
            let part = if whole {
                held
            } else {
                let by_rate =
                    advance_vat(&vat_rates, doc, goods.as_ref(), vat, decrease, vat_base)?;
                if by_rate.is_positive() {
                    by_rate
                } else {
                    engine::vat::liability::share(held, decrease, vat_base)
                }
            };
            if let Some(e) = balance_kind::transition(
                ctx,
                [Some(cp.to_string()), Some(contract.to_string())],
                Kind643::Advance,
                Kind643::PendingAdjustment,
                part.min_of(held),
                format!(
                    "ПДВ повернутого авансу чекає реєстрації розрахунку коригування (пп. 192.1.1 ПКУ), {}",
                    doc.number
                ),
            )? {
                plan.extra.push(e);
            }
        }
    }
    let sign = if op.is_refund() { 1 } else { -1 };
    let settled_vat = settled_vat(
        &vat_rates,
        doc,
        goods.as_ref(),
        op,
        (balance_uah, balance_vat),
        (covered_base, split.rest.uah()),
        vat,
        vat_base,
    )?;
    // The VAT of the first event that the payment reports: the whole payment at the rate (its
    // `vat_events` movement below). The part closed on 377 is outside the register, so a payment
    // that closes only 377 moves nothing there (its first event is still the whole payment in
    // `vat_events`).
    match chosen {
        // The chosen account moves the register by its own movement (the amounts and the currency
        // of the side), with the VAT of the settlement.
        Some(c) => {
            if let Some(m) = &c.register {
                // The movement of the side is in the currency of the contract, read strictly like
                // the balance of the settlement above, so the payment reads the currency of the
                // contract in one way.
                let currency = engine::fx::contract_currency_strict(ctx, contract_ref)?;
                let moved = Valued::new(
                    CurAmount::new(movement_amount(m, "curAmount"), currency),
                    movement_amount(m, "amount"),
                )
                .ok_or_else(|| {
                    Error::internal("рух розрахунків за гривневим договором: дві різні суми")
                })?;
                plan.regs.push(settlements::settling_movement_valued(
                    side,
                    cp_ref,
                    contract_ref,
                    m.sign,
                    moved,
                    settled_vat,
                    vat,
                ));
            }
        }
        None => {
            let registered = total.checked_sub(other)?;
            if !registered.is_zero() {
                let m = settlements::settling_movement_valued(
                    side,
                    cp_ref,
                    contract_ref,
                    sign,
                    registered,
                    settled_vat,
                    vat,
                );
                // The money settles the currency debt (or refunds the advance) at the rate of its
                // date: the difference is the calculator's `fx_settlement`.
                plan.regs
                    .push(if foreign { DebtValue::Rate.stamp(m) } else { m });
            }
        }
    }
    if op.is_refund() {
        plan.advance = split.covered;
        plan.debt = split.rest;
    } else {
        plan.debt = split.covered.checked_add(other)?;
        plan.advance = split.rest;
    }
    if chosen.is_some() || !i.preview {
        // «Інша операція»: the accountant chose the account, so no exchange difference is booked. A
        // posting books none either: the calculator `fx_settlement` does (the form only shows the
        // difference before posting)
    } else if foreign && op.is_refund() {
        // The advance at its historical value, taken from the advance account, not from the
        // contract balance of the register (see `advance_book_value`).
        let advance_uah = match fx_at {
            Some(at) => fx_settlement::advance_book_value(
                ctx,
                &doc.org,
                doc.date,
                side,
                cp_ref,
                contract_ref,
                at,
            )?,
            None => -balance_uah,
        };
        fx = fx_settlement::advance_refund_difference(
            side,
            adv_acc,
            advance_uah,
            CurAmount::new(open, total.currency()),
            split.covered,
        )?;
    } else if foreign && let Some(at) = fx_at {
        // П(С)БО 21 п. 8: calculates the exchange difference of the settled part on the date of the
        // operation.
        fx = fx_settlement::difference(
            ctx,
            &doc.org,
            doc.date,
            at,
            side,
            cp_ref,
            contract_ref,
            split.covered.uah(),
            split.covered.cur(),
        )?;
    }
    // A customer payment at the rate «Звільнено від ПДВ» is the first event of the exempt supply:
    // it writes the event of the rate without VAT (so the tax invoice «Без ПДВ» and lines 5, 5.1 of
    // the return follow the advance).
    if rate_info.is_none() && super::super::exempt_advance::first_event(ctx, doc, op)? {
        let sign = if op.is_refund() { -1 } else { 1 };
        let exempt = engine::vat::PaymentVatRate::Exempt.code();
        plan.regs.push(
            VatEvent::new(engine::vat::OUT, "PAYMENT")
                .party(cp, contract)
                .sign(sign)
                .amounts(vat_base, Amount::ZERO)
                .rate_bp(0)
                .attrs(rate_attrs(exempt)?)
                .movement(),
        );
    }
    if let (Some((_, code)), Some(direction)) = (rate_info, direction) {
        // п. 187.1 ПКУ: a customer payment is the first event for the liabilities, and a payment to
        // a VAT-paying supplier is the first event for the tax credit (п. 198.2 ПКУ). The refund of
        // such a payment lowers the payments of the contract: it is the same event as an expense
        // (`sign = −1`). mod-vat recomputes the first-event cover and issues the decreasing
        // adjustment for the part that shipments do not cover (п. 192.1 ПКУ), or waits for the
        // supplier's one in «Контроль ПДВ». The direction comes from
        // `engine::vat::payment::payment_direction` (the supplier's status on the date of the
        // payment). A payment the accountant marks «Не є об'єктом», or a payment to a supplier
        // marked «Звільнено», writes no event; the exempt advance of a customer is handled above.
        // The rule `engine.contract_payments_have_vat_events` reads the same rate of the document.
        let sign = if op.is_refund() { -1 } else { 1 };
        let event = VatEvent::new(direction, "PAYMENT").party(cp, contract);
        match &goods {
            // One event per rate of the goods paid for (as a shipment writes one per rate): the
            // first event of the payment is the payment of these goods (п. 187.1 «а», 193.1 ПКУ).
            Some(g) => {
                for p in g
                    .first_event_parts(vat_base)
                    .into_iter()
                    .filter(|p| !p.gross.is_zero())
                {
                    let mut e = event
                        .clone()
                        .sign(sign)
                        .amounts(p.gross, p.vat)
                        .rate(&vat_rates, &p.rate);
                    if !engine::vat::is_taxed(&p.rate) {
                        e = e.attrs(rate_attrs(&p.rate)?);
                    }
                    plan.regs.push(e.movement());
                }
            }
            None => {
                // The code of a zero rate goes with the event (`VatEvent::rate`).
                let event = event
                    .sign(sign)
                    .amounts(vat_base, vat)
                    .rate(&vat_rates, code);
                plan.regs.push(event.movement());
            }
        }
    }
    plan.vat = vat;
    plan.fx = fx;
    Ok(())
}

/// A refund of the overpayment that the buyer demanded back. The money settles the credit of 685
/// under the contract (the account the demand moved the overpayment to), as «Інше списання» on that
/// account would. The calculator `fx_settlement` books the exchange difference of the settled part
/// on the date of the refund (НП(С)БО 21 п. 8), since the `cash` movement declares that the money
/// settles the item at the rate of its date. A refund above the demanded overpayment is rejected:
/// the rest is an advance, refunded by a separate document.
fn demanded_refund(
    i: &Input<'_>,
    settlements: SettlementBalance<'_>,
    fx_at: Option<MomentBound>,
    plan: &mut Plan,
    (cp, contract): (Id, Id),
    owed: kernel::Valued,
) -> Result<()> {
    let (ctx, doc, total) = (i.ctx, i.doc, i.total);
    let owed_cur = owed.cur();
    if total.cur().amount() > owed_cur.amount() {
        return Err(Error::validation(format!(
            "Сума повернення {} {cur} більша за переплату, яку за договором вимагають повернути грошима ({} {cur}): решту поверніть окремим документом",
            engine::format::amount(total.cur().amount()),
            engine::format::amount(owed_cur.amount()),
            cur = owed_cur.currency().as_str(),
        )));
    }
    let account = engine::acc::OTHER_CREDITORS.code();
    let chosen = Chosen {
        op: Op::CustomerRefund,
        party: ContractSide {
            side: Side::Customer,
            counterparty: cp,
            contract,
            in_register: false,
        },
        account: account.to_string(),
        subs: vec![cp.to_string(), contract.to_string()],
        cash_flow: cash_flow(ctx, doc, Op::CustomerRefund.cash_flow())?,
        text: "Повернення переплати покупцю".to_string(),
        register: None,
    };
    payment(i, settlements, fx_at, plan, Some(&chosen))?;
    plan.settles = Some(DebtValue::Rate);
    // The money returns the overpayment, no new debt of the buyer.
    plan.advance = total;
    plan.debt = Valued::zero(total.currency());
    Ok(())
}

/// The attributes of a payment event of a rate without VAT: the rate code (`attrs.vatRate`, because
/// the rate in basis points says nothing about it).
fn rate_attrs(code: &str) -> Result<engine::vat::attrs::VatEventAttrs> {
    Ok(engine::vat::attrs::VatEventAttrs {
        vat_rate: engine::vat::attrs::VatEventAttrs::rate_of(code)?,
        ..Default::default()
    })
}

/// What a refund of a currency advance to a buyer is worth for the first event of the contract
/// (temporary): the refunded advance at its historical hryvnias, not the currency at the rate of
/// the refund. That means the advance on 681 at the rate of its receipt (`advance_offset_in`,
/// П(С)БО 21 п. 6) and the overpayment demanded back on 685 at the value it came there with
/// (`demanded_overpayment_historical`). The advance received is the first event, so its liabilities
/// are fixed in hryvnias on the date of the money (п. 187.1 «а», 188.1 ПКУ). The refund decreases
/// that very part of them (п. 192.1 ПКУ), so a full refund brings the tax invoice to zero (Порядок
/// № 1307 п. 23; ЗІР 101.15 № 43216). The part above the advance (money for returned goods, a debt
/// of the seller) is taken at the rate of the refund. Returns the whole value and the value of the
/// covered (advance) part.
fn refund_value(
    i: &Input<'_>,
    parts: settlements::Balance,
    split: &settlements::SplitValued,
    chosen: Option<&Chosen>,
    (cp, contract): (&Id, &Id),
    at: MomentBound,
) -> Result<(Amount, Amount)> {
    let currency = kernel::Currency::parse(&i.holder.currency).map_err(|e| {
        Error::internal(format!(
            "валюта рахунку (каси) «{}»: {e}",
            i.holder.currency
        ))
    })?;
    if let Some(c) = chosen
        && !c.party.in_register
    {
        // The overpayment demanded back on 685; another account outside the register keeps no
        // advance, so the money is at its rate.
        return Ok(
            match fx_settlement::demanded_overpayment_historical(
                i.ctx,
                &i.doc.org,
                Ref::new(*cp),
                Ref::new(*contract),
                currency,
                at,
                i.total.cur(),
            )? {
                Some(value) => (value, Amount::ZERO),
                None => (i.total.uah(), Amount::ZERO),
            },
        );
    }
    let covered = settlements::advance_offset_in(parts, split.covered.cur())?.uah();
    Ok((covered + split.rest.uah(), covered))
}
