//! Invoices to customers that have no payment on a date: the read model of the report «Рахунки
//! покупцям без оплати» (`trade.unpaid_invoices`) and of the signal of the same name, so the rule
//! lives in one place.
//!
//! «Рахунок покупцю» is not a primary document: it records no operation and makes no entries, and
//! the books keep the settlements by the contract (361 / 681; Закон № 996-XIV ст. 1, ст. 9 ч. 1).
//! So an «unpaid invoice» is a figure for managing the area, not a figure of the books, and its
//! definition is a chekchek convention:
//!
//! * **paid**: what the posted money receipts referring to the invoice (through their field
//!   «Рахунок на оплату» or «на підставі» it, from its payer, in its currency) have paid on it.
//!   This comes from the port `engine::ports::InvoicePayments` of the money module, with the same
//!   convention as bank statement matching. A payment by the contract without a reference, an
//!   offset and a refund of a payment pay no invoice;
//! * **shipped**: the posted «Реалізації товарів і послуг» entered on the basis of the invoice. The
//!   shipped part is already a debt in the settlements (the signal «Прострочена заборгованість
//!   покупців»), not an invoice to pay;
//! * **the rest**: the invoice total less the greater of the two (paid; shipped), when it is above
//!   zero;
//! * **the term**: «Оплатити до» of the invoice, otherwise its date plus «Строк оплати, днів» of
//!   its contract (the date that the form hints under the blank field and that the print form
//!   «Рахунок на оплату» takes, [`crate::documents::common::contract_due_date`]), otherwise its
//!   date plus the setting `trade.invoice_payment_days` (7 by default, by analogy with ЦК ст. 530
//!   ч. 2). The contract comes first: under ЦК ст. 693 ч. 1 the prepayment is due «в строк,
//!   встановлений договором», and ст. 530 applies only if the contract sets none. An invoice is
//!   listed once the term has passed (from the day after it) and no more than the last interval of
//!   `trade.aging_intervals_days` (90 by default) ago: an older offer has lost its point, and
//!   without a limit the list of a database with a history would never end. An invoice the buyer
//!   will not pay is removed with the deletion mark.
//!
//! **The advance hint.** When the contract of an invoice holds an advance of the buyer (a credit
//! balance of the settlements) that no payment referring to an invoice of the contract explains,
//! the line shows it: the money arrived without a reference, and filling in «Рахунок на оплату» in
//! the payment takes the invoice off the list. The hint never lowers the count or the amount.

use std::collections::{HashMap, HashSet};

use engine::prelude::*;
use engine::settlements::{SettlementRecord, Side};
use engine::typed::{Ref, RegisterRecord, TypedRow};

use crate::documents::codes::{CUSTOMER_INVOICE, SALES_INVOICE};
use crate::documents::customer_invoice::CustomerInvoiceHeader;
use crate::model::settings::{AGING_INTERVALS_DAYS, INVOICE_PAYMENT_DAYS};

/// A customer invoice that still has an amount to pay and whose term has passed.
#[derive(Debug, Clone, PartialEq)]
pub struct UnpaidInvoice {
    pub id: Id,
    pub number: String,
    pub date: Date,
    pub counterparty: Option<Id>,
    pub contract: Option<Id>,
    /// The invoice currency, that of its contract (UAH without one); all amounts are in it.
    pub currency: String,
    pub total: Amount,
    pub paid: Amount,
    pub shipped: Amount,
    /// `total` less the greater of `paid` and `shipped`.
    pub rest: Amount,
    /// The term of the payment: «Оплатити до», otherwise the date plus the payment days of the
    /// contract, otherwise the date plus the setting.
    pub due: Date,
    /// The term is «Оплатити до» of the invoice (not the contract or the setting).
    pub due_entered: bool,
    /// The days since the term.
    pub days_overdue: i64,
    /// The buyer's advance under the contract that no payment referring to an invoice explains (the
    /// hint); zero if there is none.
    pub unreferenced_advance: Amount,
}

/// The limits of the list: the days to pay an invoice that has neither «Оплатити до» nor a term in
/// its contract, and the maximum number of days after the term for which an invoice is still
/// listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Terms {
    pub payment_days: i64,
    pub limit_days: i64,
}

impl Terms {
    /// The settings of the program: `trade.invoice_payment_days` and the last interval of
    /// `trade.aging_intervals_days`.
    pub fn of(ctx: &ReadCtx<'_>) -> Result<Terms> {
        let intervals = AGING_INTERVALS_DAYS.get(ctx)?;
        Ok(Terms {
            payment_days: INVOICE_PAYMENT_DAYS.get(ctx)?.get(),
            // saturate: the setting always has at least one interval (its bounds); with none the
            // limit would be zero and nothing would be listed
            limit_days: intervals.last().map_or(0, |d| d.get()),
        })
    }
}

/// The invoices to customers of `org` without payment at the end of `on`, oldest term first.
pub fn unpaid_invoices(ctx: &ReadCtx<'_>, org: &Id, on: Date) -> Result<Vec<UnpaidInvoice>> {
    let terms = Terms::of(ctx)?;
    let invoices = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![CUSTOMER_INVOICE.into()]),
        to: Some(on),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    if invoices.is_empty() {
        return Ok(Vec::new());
    }
    let ids: HashSet<Id> = invoices.iter().map(|d| d.id).collect();
    // Paid by the receipts that refer to an invoice: the port of the money module.
    let paid = match ctx.port::<dyn engine::ports::InvoicePayments>() {
        Some(port) => port.paid(ctx, org, on)?,
        None => HashMap::new(),
    };
    // Shipped by the posted sales on the basis of an invoice.
    let mut shipped: HashMap<Id, Amount> = HashMap::new();
    for s in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![SALES_INVOICE.into()]),
        to: Some(on),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })? {
        if let Some(base) = s.based_on.filter(|b| ids.contains(b)) {
            *shipped.entry(base).or_insert(Amount::ZERO) += total_of(&s)?;
        }
    }
    let f = CustomerInvoiceHeader::F;
    let mut currencies: HashMap<Id, String> = HashMap::new();
    // Contract → the advance payments referring to its invoices explain: Σ (paid − shipped)⁺
    let mut referenced: HashMap<Option<Id>, Amount> = HashMap::new();
    let mut out = Vec::new();
    for d in &invoices {
        let contract = d.header.read(f.contract)?.map(|c| c.id());
        let total = total_of(d)?;
        // saturate: no payment referring to the invoice
        let paid = paid.get(&d.id).copied().unwrap_or(Amount::ZERO);
        // saturate: no sales invoice on the basis of the invoice
        let shipped = shipped.get(&d.id).copied().unwrap_or(Amount::ZERO);
        *referenced.entry(contract).or_insert(Amount::ZERO) +=
            (paid - shipped).max_of(Amount::ZERO);
        let rest = total - paid.max_of(shipped);
        if !rest.is_positive() {
            continue;
        }
        let entered = d.header.read(f.due_date)?;
        let due = match entered {
            Some(date) => date,
            None => match crate::documents::common::contract_due_date(ctx, d)? {
                Some((date, _)) => date,
                None => kernel::dates::add_days(d.date, terms.payment_days),
            },
        };
        let days = (on - due).num_days();
        // The term has passed (the day after it) and not more than the bound ago.
        if days < 1 || days > terms.limit_days {
            continue;
        }
        let currency = match contract {
            None => engine::info::UAH.to_string(),
            Some(c) => match currencies.get(&c) {
                Some(code) => code.clone(),
                None => {
                    let code = engine::fx::contract_currency(ctx, &c)?;
                    currencies.insert(c, code.clone());
                    code
                }
            },
        };
        out.push(UnpaidInvoice {
            id: d.id,
            number: d.number.clone(),
            date: d.date,
            counterparty: d.header.read(f.counterparty)?.map(|c| c.id()),
            contract,
            currency,
            total,
            paid,
            shipped,
            rest,
            due,
            due_entered: entered.is_some(),
            days_overdue: days,
            unreferenced_advance: Amount::ZERO,
        });
    }
    if out.is_empty() {
        return Ok(out);
    }
    // Collects the buyers' advances by contract (a credit balance of the settlements), in the
    // contract currency.
    let rf = SettlementRecord::F;
    let currencies_ref = ctx.currencies();
    let mut advances: HashMap<Option<Id>, Amount> = HashMap::new();
    for r in ctx.balance(
        SettlementRecord::CODE,
        org,
        MomentBound::end_of_day(on),
        &DimFilter::new().dim(rf.side, &Side::Customer),
        &[rf.side.name(), rf.counterparty.name(), rf.contract.name()],
    )? {
        let r = SettlementRecord::from_reg_row_in(&r, &currencies_ref)?;
        let contract = r.contract.as_ref().map(Ref::id);
        let foreign = match contract.and_then(|c| currencies.get(&c)) {
            Some(code) => engine::fx::is_foreign(code),
            None => false,
        };
        let balance = if foreign {
            r.cur_amount.amount()
        } else {
            r.amount
        };
        if balance.is_negative() {
            *advances.entry(contract).or_insert(Amount::ZERO) += -balance;
        }
    }
    for u in &mut out {
        // saturate: no advance of the buyer under the contract
        let advance = advances.get(&u.contract).copied().unwrap_or(Amount::ZERO);
        // saturate: no payment referring to an invoice of the contract
        let explained = referenced.get(&u.contract).copied().unwrap_or(Amount::ZERO);
        u.unreferenced_advance = (advance - explained).max_of(Amount::ZERO);
    }
    out.sort_by_key(|u| (u.due, u.date, u.number.clone()));
    Ok(out)
}

/// The total of a trade document in the currency of its contract (`totals.total`; zero without
/// rows).
fn total_of(d: &Document) -> Result<Amount> {
    let total = crate::documents::model::TradeTotals::F.total.name();
    // A document without rows has no total (blank counts as zero); a damaged total is an error.
    d.totals.get_amount(total)
}
