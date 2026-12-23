//! Debts and advances of the settlements by contract on a date, with each debt split into portions
//! by the documents that created it and their due dates. This is the read model of the report «Стан
//! розрахунків з контрагентами» (`trade.settlements`) and of the signals «Прострочена
//! заборгованість покупців» and «Прострочена заборгованість постачальникам», so the report and the
//! signals share the rule in one place.
//!
//! **The due date** of a portion is «Оплатити до» of the document, otherwise its date plus «Строк
//! оплати, днів» of the contract, otherwise the date of the document itself: goods are paid «після
//! його прийняття» (ЦК ст. 692 ч. 1), and work «після остаточної здачі роботи» (ст. 854 ч. 1). For
//! services without a term the law counts seven days from the demand (ст. 903 ч. 1 → ст. 530 ч. 2).
//! chekchek does not know about the demand and counts from the date of the act here too, which is
//! earlier than the law; the help names this limitation. **Covering**: a return or a price decrease
//! lowers the delivery it was made from; a payment and an offset cover the oldest debt first (FIFO;
//! [`crate::domain::aging`]).

use std::collections::HashMap;

use chrono::Duration;
use engine::core_catalogs::ContractData;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::settlements::SettlementRecord;
use engine::typed::{Ref, RegisterRecord, TypedRow};

use crate::documents::common::{Side, contract_currency};
use crate::documents::sales_invoice::SalesInvoiceHeader;
use crate::domain::aging::{
    DebtPortion, Increase, age_contract_debt, decrease_base, net_of_linked_decreases,
};

/// The settlements of one contract (or of a counterparty without a contract) on a date.
#[derive(Debug, Clone, PartialEq)]
pub struct ContractDebt {
    pub side: Side,
    pub counterparty: Option<Id>,
    pub contract: Option<Id>,
    /// The debt in hryvnias (a positive balance), zero for an advance.
    pub debt: Amount,
    /// The advance in hryvnias (a negative balance, as a positive number), zero for a debt.
    pub advance: Amount,
    /// The portions of the debt by the documents that created it, newest first.
    pub portions: Vec<DebtPortion>,
}

/// The settlements of `org` at the end of `on` by side, counterparty and contract, in that order;
/// `side` and `counterparty` filter them.
pub fn contract_debts(
    ctx: &ReadCtx<'_>,
    org: &Id,
    on: Date,
    side: Option<Side>,
    counterparty: Option<Ref<Counterparty>>,
) -> Result<Vec<ContractDebt>> {
    let rf = SettlementRecord::F;
    let mut filter = DimFilter::new();
    if let Some(cp) = counterparty {
        filter = filter.dim(rf.counterparty, &cp);
    }
    if let Some(s) = side {
        filter = filter.dim(rf.side, &s);
    }
    let at = MomentBound::end_of_day(on);
    let currencies = ctx.currencies();
    let rows = ctx
        .balance(
            SettlementRecord::CODE,
            org,
            at,
            &filter,
            &[rf.side.name(), rf.counterparty.name(), rf.contract.name()],
        )?
        .iter()
        .map(|r| SettlementRecord::from_reg_row_in(r, &currencies))
        .collect::<Result<Vec<_>>>()?;
    // Reads the movements of every contract with a debt in one statement (not one per contract), in
    // register order, and groups them by contract.
    let debtors: Vec<&SettlementRecord> = rows.iter().filter(|r| !r.amount.is_negative()).collect();
    let movements = if debtors.is_empty() {
        Vec::new()
    } else {
        ctx.movements_of::<SettlementRecord>(
            MovementQuery::new(SettlementRecord::CODE, *org)
                .filter(filter)
                .through(at),
        )?
    };
    let mut by_key: HashMap<DebtKey, Vec<usize>> = HashMap::new();
    for (i, (_, mr)) in movements.iter().enumerate() {
        by_key.entry(key_of(mr)).or_default().push(i);
    }
    // Reads the headers of those movements' documents all at once (`due_date`, the base document of
    // a decrease): recorder → (explicit due date, base document of a decrease).
    let recorders: std::collections::HashSet<Id> = debtors
        .iter()
        .flat_map(|r| of_contract(&movements, &by_key, r))
        .filter(|(m, _)| m.sign != 0)
        .map(|(m, _)| m.recorder_id)
        .collect();
    let mut doc_cache: HashMap<Id, (Option<Date>, Option<Id>)> = HashMap::new();
    if !recorders.is_empty() {
        // The recorders of the organization's movements are its documents. Reading them with this
        // filter keeps a remembered read of a signal (Memo) scoped to the organization.
        for d in ctx.all_document_heads(&DocFilter {
            ids: Some(recorders),
            org: Some(*org),
            ..Default::default()
        })? {
            doc_cache.insert(
                d.id,
                (
                    // The due date of a trade document (`dueDate`) (a document of another module
                    // has no such field, or one that does not read as a date: due by the contract).
                    d.header.read(SalesInvoiceHeader::F.due_date)?,
                    decrease_base(&d)?,
                ),
            );
        }
    }
    // Contract → (payment days, foreign currency).
    let mut contract_cache: HashMap<Id, (i64, Option<kernel::Currency>)> = HashMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let contract = r.contract.as_ref().map(|c| c.id());
        let amount = r.amount;
        let mut d = ContractDebt {
            side: r.side,
            counterparty: r.counterparty.as_ref().map(|c| c.id()),
            contract,
            debt: Amount::ZERO,
            advance: Amount::ZERO,
            portions: Vec::new(),
        };
        if amount.is_negative() {
            d.advance = -amount;
            out.push(d);
            continue;
        }
        d.debt = amount;
        let (payment_days, foreign) = match contract {
            Some(c) => match contract_cache.get(&c) {
                Some(info) => *info,
                None => {
                    let info = match ctx.catalog_item_opt(&c)? {
                        Some(i) => (
                            // saturate: without «Строк оплати, днів» in the contract the debt is
                            // due on the document date (ЦК ст. 692 ч. 1)
                            i.data.read(ContractData::F.payment_days)?.unwrap_or(0),
                            foreign_currency(&contract_currency(ctx, &i)?)?,
                        ),
                        // The contract gives the payment term and the currency of the aging (ЦКУ
                        // ст. 692 ч. 1: without a term, the day of delivery). So a dimension that
                        // points to no contract means a damaged database, not a contract in
                        // hryvnias without a term.
                        None => {
                            return Err(Error::internal(format!(
                                "у збережених облікових даних аналітика «{}» розрахунків з контрагентами посилається на «{c}», якого в базі немає. Перевірте базу або відновіть її з резервної копії",
                                rf.contract.label()
                            )));
                        }
                    };
                    contract_cache.insert(c, info);
                    info
                }
            },
            None => (0, None),
        };
        let mut increases: Vec<Increase> = Vec::new();
        let mut linked: HashMap<Id, (Amount, Amount)> = HashMap::new();
        for (m, mr) in of_contract(&movements, &by_key, &r) {
            if m.sign == 0 {
                continue;
            }
            let (explicit, base) = match doc_cache.get(&m.recorder_id) {
                Some(head) => *head,
                // A recorder that is not a document is due by the contract and lowers nothing.
                None => (None, None),
            };
            if m.sign < 0 {
                // A return or a price decrease lowers the delivery it was made from.
                if let Some(base) = base {
                    let e = linked.entry(base).or_insert((Amount::ZERO, Amount::ZERO));
                    e.0 += mr.amount;
                    e.1 += mr.cur_amount.amount();
                }
                continue;
            }
            let due = explicit.unwrap_or_else(|| m.moment.date + Duration::days(payment_days));
            increases.push((
                m.recorder_id,
                m.moment,
                mr.amount,
                mr.cur_amount.amount(),
                due,
            ));
        }
        let increases = net_of_linked_decreases(increases, &linked);
        d.portions = age_contract_debt(amount, foreign.map(|_| r.cur_amount), increases)?;
        out.push(d);
    }
    Ok(out)
}

/// The settlement key of a movement: side, counterparty, contract.
type DebtKey = (&'static str, Option<Id>, Option<Id>);

fn key_of(r: &SettlementRecord) -> DebtKey {
    (
        r.side.code(),
        r.counterparty.as_ref().map(|c| c.id()),
        r.contract.as_ref().map(|c| c.id()),
    )
}

/// The settlement movements of the balance row `r`, in register order: those of its side,
/// counterparty and contract. It applies the dimension filter of one statement, so a row without a
/// counterparty takes every counterparty, and a row without a contract takes the movements without
/// one.
fn of_contract<'m>(
    movements: &'m [(StoredMovement, SettlementRecord)],
    by_key: &HashMap<DebtKey, Vec<usize>>,
    r: &SettlementRecord,
) -> Vec<&'m (StoredMovement, SettlementRecord)> {
    let (side, counterparty, contract) = key_of(r);
    if counterparty.is_some() {
        return by_key
            .get(&(side, counterparty, contract))
            .into_iter()
            .flatten()
            .map(|i| &movements[*i])
            .collect();
    }
    movements
        .iter()
        .filter(|(_, mr)| {
            let (s, _, c) = key_of(mr);
            s == side && c == contract
        })
        .collect()
}

/// How many days a portion due on `due` is overdue on `on` (zero or less: not yet overdue).
pub fn overdue_days(on: Date, due: Date) -> i64 {
    (on - due).num_days()
}

/// The portions of `d` that are overdue on `on` by more than `days` (the first aging interval): the
/// debts counted by the «Прострочена заборгованість …» signals and by the report's filter «Лише
/// прострочені понад перший інтервал».
pub fn overdue_over(d: &ContractDebt, on: Date, days: i64) -> impl Iterator<Item = &DebtPortion> {
    d.portions
        .iter()
        .filter(move |p| overdue_days(on, p.due) > days)
}

/// The currency of a foreign currency contract, or `None` for a hryvnia one.
fn foreign_currency(code: &str) -> Result<Option<kernel::Currency>> {
    if code == engine::info::UAH {
        return Ok(None);
    }
    kernel::Currency::parse(code)
        .map(Some)
        .map_err(|e| Error::validation(e.to_string()))
}
