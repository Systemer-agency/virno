//! Debt aging by the term of non-payment, one implementation for the settlements report of trade
//! (by the due dates of the documents) and the reserve for doubtful debts of closing (by the dates
//! of the receivable entries): П(С)БО 10 «Дебіторська заборгованість», п. 8 (класифікація
//! дебіторської заборгованості за строками непогашення). Both follow one rule: a balance is covered
//! by its most recent increases first, because payments settle the oldest debts first (FIFO); see
//! [`cover_latest`] and [`cover_latest_in_currency`].
//!
//! The debit balance of a receivable (account × counterparty × contract) is matched to its most
//! recent debit entries (FIFO: payments settle the oldest debts first), so the part of the balance
//! that comes from an older shipment is older. The age of a part is the number of days from its
//! entry to the balance date.
//!
//! A receivable in foreign currency (362 and other currency accounts) is a monetary item. The
//! month-end revaluation (`fx_revaluation`, Дт 362 Кт 714 / Дт 945 Кт 362) and the exchange
//! difference of a payment (`fx_settlement`) change only its hryvnia valuation (their currency
//! amount is 0) and are not new debts (П(С)БО 21 п. 7). Its term of non-payment runs from the date
//! each debt arose (П(С)БО 10 п. 8), so such a balance is aged by its currency amount over the
//! currency amounts of the debits, and the hryvnia balance is split between the parts in proportion
//! to their currency, as the settlements report does.

use std::collections::BTreeMap;

use kernel::{Amount, CurAmount, Currency, Date, Decimal, Id, MomentBound};

use crate::accounting::kinds::{Counterparty, Employee};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::gl::{AccBalanceRow, AccountQuery, EntryQuery};
use crate::typed::{Kind, Ref};

/// Covers a debt `balance` with the latest positive increases first. `items` are
/// `(order, amount, label)` (the moment and the due date of a document, the day of an entry), and
/// the parts `(label, amount)` come newest first. A remainder not covered by any increase (data
/// entered without them) gets the label of the oldest item, added to its part if it has one, or
/// `fallback` if there are no items. A non-positive balance has no parts.
pub fn cover_latest<K: Ord, L: Copy + PartialEq>(
    balance: Amount,
    mut items: Vec<(K, Amount, L)>,
    fallback: L,
) -> Vec<(L, Amount)> {
    let mut parts: Vec<(L, Amount)> = Vec::new();
    if !balance.is_positive() {
        return parts;
    }
    // Sorts the items newest first; items of the same order keep their original order.
    items.sort_by(|a, b| b.0.cmp(&a.0));
    // saturate: a contract without debts is as old as the report date
    let oldest = items.last().map(|i| i.2).unwrap_or(fallback);
    let mut left = balance;
    for (_, amount, label) in &items {
        if !left.is_positive() {
            break;
        }
        if !amount.is_positive() {
            continue;
        }
        let take = (*amount).min_of(left);
        parts.push((*label, take));
        left -= take;
    }
    if left.is_positive() {
        match parts.iter_mut().find(|p| p.0 == oldest) {
            Some(p) => p.1 += left,
            None => parts.push((oldest, left)),
        }
    }
    parts
}

/// [`cover_latest`] for a debt in a foreign currency: the currency balance `cur_balance` is covered
/// by the currency amounts of the increases, and the hryvnia `balance` is split between the parts
/// in proportion to their currency (П(С)БО 21 п. 7, П(С)БО 10 п. 8). `items` carry their numbers in
/// the currency of `cur_balance`; revaluations and exchange differences change only the hryvnias,
/// so they are neither debts nor items.
pub fn cover_latest_in_currency<K: Ord, L: Copy + PartialEq>(
    balance: Amount,
    cur_balance: CurAmount,
    items: Vec<(K, Amount, L)>,
    fallback: L,
) -> Result<Vec<(L, Amount)>> {
    let by_cur = cover_latest(cur_balance.amount(), items, fallback);
    let weights: Vec<Decimal> = by_cur.iter().map(|p| p.1.decimal()).collect();
    let shares = Amount::allocate(balance, &weights)?;
    Ok(by_cur
        .into_iter()
        .zip(shares)
        .map(|((label, _), amount)| (label, amount))
        .collect())
}

/// A debit entry of a receivable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Debit {
    pub date: Date,
    pub amount: Amount,
    /// Amount in foreign currency of an entry on a currency account (`Some(0 USD)` for a
    /// revaluation or an exchange difference); `None` for a hryvnia entry.
    pub cur: Option<CurAmount>,
}

/// A part of a balance with its age in days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgedPart {
    pub since: Date,
    pub days: i64,
    pub amount: Amount,
}

/// Splits a debit `balance` at `at` into parts by age: the balance is covered by the most
/// recent debits first. Debits of the same day are summed (a red storno reduces its day); a
/// remainder not covered by any debit (data entered without entries) gets the date of the
/// oldest debit, or `at` when there is none.
pub fn age_balance(balance: Amount, debits: &[Debit], at: Date) -> Vec<AgedPart> {
    let mut by_day: BTreeMap<Date, Amount> = BTreeMap::new();
    for d in debits.iter().filter(|d| d.date <= at) {
        *by_day.entry(d.date).or_default() += d.amount;
    }
    let items = by_day.into_iter().map(|(d, a)| (d, a, d)).collect();
    cover_latest(balance, items, at)
        .into_iter()
        .map(|(since, amount)| AgedPart {
            since,
            days: (at - since).num_days(),
            amount,
        })
        .collect()
}

/// Splits a debit balance in foreign currency into parts by age: the currency balance `cur_balance`
/// is covered by the amounts in **its** currency of the most recent debits, and the hryvnia
/// `balance` is split between the parts in proportion to their currency. Entries without a currency
/// amount (revaluations, exchange differences) are not debts, and a debit in another currency is
/// another debt. Without a positive currency balance, the hryvnia balance is aged as a hryvnia debt
/// ([`age_balance`]).
pub fn age_currency_balance(
    balance: Amount,
    cur_balance: CurAmount,
    debits: &[Debit],
    at: Date,
) -> Result<Vec<AgedPart>> {
    if !balance.is_positive() {
        return Ok(Vec::new());
    }
    if !cur_balance.is_positive() {
        return Ok(age_balance(balance, debits, at));
    }
    let currency = cur_balance.currency();
    let mut by_day: BTreeMap<Date, CurAmount> = BTreeMap::new();
    for d in debits.iter().filter(|d| d.date <= at) {
        if let Some(cur) = d.cur.filter(|c| c.currency() == currency) {
            let day = by_day.entry(d.date).or_insert(CurAmount::zero(currency));
            *day = day.checked_add(cur)?;
        }
    }
    let items = by_day
        .into_iter()
        .map(|(d, a)| (d, a.amount(), d))
        .collect();
    Ok(cover_latest_in_currency(balance, cur_balance, items, at)?
        .into_iter()
        .map(|(since, amount)| AgedPart {
            since,
            days: (at - since).num_days(),
            amount,
        })
        .collect())
}

/// The debtor of a receivable: the first subconto of its account, typed by the kind of analytics
/// the chart keeps at that position (a counterparty on 36x and most of 37x, an employee on 372). A
/// consumer that keeps the debtor in analytics of one particular kind (the reserve on 38 by
/// counterparty) takes [`Debtor::counterparty`], so an employee never lands in the subconto
/// «Контрагенти».
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Debtor {
    Counterparty(Ref<Counterparty>),
    Employee(Ref<Employee>),
    /// Another kind of analytics (a kind a module adds to an account): its code and the id.
    Other {
        kind: String,
        id: Id,
    },
    /// Blank: the analytics of the entry was left empty (it is optional on 34,
    /// `Option<Counterparty>`).
    None,
}

impl Debtor {
    /// Returns the debtor for the stored subconto `value` of a receivable on the leaf `account`,
    /// whose first analytics is `kind` (its code and its label; `None` if the account keeps none).
    ///
    /// Every kind of the chart is one the application registers (a chart naming another is not
    /// written, `setup::draft`), and each of them holds an object, an item of its catalog or a
    /// document (`engine.subconto_matches_kind`); no kind of the registry keeps a code. A stored
    /// value that is not an id therefore means a damaged database: it is an error naming the
    /// analytics and the account ([`crate::stored_id`]), not a receivable without a debtor, which
    /// its consumers (the reserve for doubtful debts) would leave out without a word. A value on an
    /// account without analytics is damaged in the same way.
    pub fn of(account: &str, kind: Option<(&str, &str)>, value: Option<&str>) -> Result<Debtor> {
        let Some((kind, label)) = kind else {
            return match value.map(str::trim).filter(|v| !v.is_empty()) {
                None => Ok(Debtor::None),
                Some(v) => Err(Error::internal(format!(
                    "у збережених облікових даних проводка рахунку {account} має аналітику «{v}», якої рахунок не веде. Перевірте базу або відновіть її з резервної копії"
                ))),
            };
        };
        let what = format!("аналітика «{label}» рахунку {account}");
        let Some(id) = crate::stored_id(value, &what)? else {
            return Ok(Debtor::None);
        };
        Ok(if kind == <Counterparty as Kind>::CODE {
            Debtor::Counterparty(Ref::new(id))
        } else if kind == <Employee as Kind>::CODE {
            Debtor::Employee(Ref::new(id))
        } else {
            Debtor::Other {
                kind: kind.to_string(),
                id,
            }
        })
    }

    /// The counterparty, when the debtor is one.
    pub fn counterparty(&self) -> Option<Ref<Counterparty>> {
        match self {
            Debtor::Counterparty(c) => Some(*c),
            Debtor::Employee(_) | Debtor::Other { .. } | Debtor::None => None,
        }
    }

    /// The debtor's id (`None` if blank).
    pub fn id(&self) -> Option<Id> {
        match self {
            Debtor::Counterparty(c) => Some(c.id()),
            Debtor::Employee(e) => Some(e.id()),
            Debtor::Other { id, .. } => Some(*id),
            Debtor::None => None,
        }
    }
}

/// A receivable with its aged parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Receivable {
    pub account: String,
    /// The debtor, typed by the analytics of the account ([`Debtor`]).
    pub debtor: Debtor,
    pub contract: Option<String>,
    pub balance: Amount,
    pub parts: Vec<AgedPart>,
}

impl Receivable {
    /// Age of the oldest part.
    pub fn oldest_days(&self) -> i64 {
        // saturate: a debt without parts is not overdue: 0 days
        self.parts.iter().map(|p| p.days).max().unwrap_or(0)
    }
}

/// A receivable key: (account, counterparty, contract).
type Key = (String, Option<String>, Option<String>);

/// Returns the aged debit balances of one key from its rows by currency: (balance, parts).
///
/// * One foreign currency (or none): one balance, the whole net of the key. Its hryvnia rows (an
///   entry without a currency amount) are the valuation of the same debt.
/// * Several foreign currencies (П(С)БО 21 п. 5, 7: each currency is a separate monetary item): a
///   balance per currency, aged over the debits of that currency, and the hryvnia remainder of the
///   key aged over its hryvnia debits (the amounts of different currencies are never one number).
fn aged_key(
    rows: &[AccBalanceRow],
    list: &[Debit],
    at: Date,
) -> Result<Vec<(Amount, Vec<AgedPart>)>> {
    let foreign: Vec<(CurAmount, Amount)> = rows
        .iter()
        .filter_map(|r| {
            r.cur()
                .filter(|c| c.currency().is_foreign())
                .map(|c| (c, r.net()))
        })
        .collect();
    let net: Amount = rows.iter().map(AccBalanceRow::net).sum();
    let mut out = Vec::new();
    if foreign.len() <= 1 {
        if !net.is_positive() {
            return Ok(out);
        }
        let parts = match list.iter().find_map(|d| d.cur) {
            // A debt in a currency takes its currency balance; if there is none, only the hryvnia
            // remainder of it is left.
            Some(debit) => {
                let cur = foreign
                    .first()
                    // saturate: if no currency row is found, the balance is zero in the currency of
                    // the debt
                    .map_or(CurAmount::zero(debit.currency()), |(c, _)| *c);
                age_currency_balance(net, cur, list, at)?
            }
            None => age_balance(net, list, at),
        };
        out.push((net, parts));
        return Ok(out);
    }
    let of = |currency: Option<Currency>| -> Vec<Debit> {
        list.iter()
            .filter(|d| d.cur.map(CurAmount::currency) == currency)
            .copied()
            .collect()
    };
    for (cur, balance) in &foreign {
        if balance.is_positive() {
            let parts = age_currency_balance(*balance, *cur, &of(Some(cur.currency())), at)?;
            out.push((*balance, parts));
        }
    }
    let rest = net - foreign.iter().map(|(_, b)| *b).sum::<Amount>();
    if rest.is_positive() {
        out.push((rest, age_balance(rest, &of(None), at)));
    }
    Ok(out)
}

/// Debit balances of the receivable accounts at the end of `at` with their aging.
pub fn aged_receivables(
    ctx: &ReadCtx<'_>,
    org: &Id,
    accounts: &[String],
    at: Date,
) -> Result<Vec<Receivable>> {
    let bound = MomentBound::end_of_day(at);
    let chart = ctx.chart()?;
    let app = ctx.app();
    let mut out = Vec::new();
    for account in accounts {
        if ctx.account(account)?.is_none() {
            continue;
        }
        // By currency: the amounts of different currencies of one key are different debts.
        let rows = ctx.account_balance(
            org,
            &AccountQuery::new(account).by_subconto(2).by_currency(),
            bound,
        )?;
        let mut keys: BTreeMap<Key, Vec<AccBalanceRow>> = BTreeMap::new();
        for r in rows {
            let key = (r.account.clone(), r.sub[0].clone(), r.sub[1].clone());
            keys.entry(key).or_default().push(r);
        }
        if keys.values().all(|rows| {
            !rows
                .iter()
                .map(AccBalanceRow::net)
                .sum::<Amount>()
                .is_positive()
        }) {
            continue;
        }
        let mut debits: BTreeMap<Key, Vec<Debit>> = BTreeMap::new();
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(at),
            dr: Some(account.clone()),
            ..Default::default()
        })? {
            debits
                .entry((
                    e.entry.dr.to_string(),
                    e.entry.dr_sub[0].clone(),
                    e.entry.dr_sub[1].clone(),
                ))
                .or_default()
                .push(Debit {
                    date: e.moment.date,
                    amount: e.entry.amount,
                    // The amount in a foreign currency of the debit, when it has one.
                    cur: e.entry.dr_cur.filter(|c| c.currency().is_foreign()),
                });
        }
        for (key, rows) in keys {
            // saturate: a key without debits has none to cover
            let list = debits.get(&key).map(Vec::as_slice).unwrap_or_default();
            // Takes the kind of the first subconto from the leaf account of the key (a group in the
            // policy, such as «37», holds 372 by employee next to 377 by counterparty).
            let leaf = chart.get(&key.0).ok_or_else(|| {
                Error::internal(format!(
                    "у збережених облікових даних є залишок рахунку {}, якого немає в плані рахунків. Перевірте базу або відновіть її з резервної копії",
                    key.0
                ))
            })?;
            let kind = leaf.subconto.first().map(|k| {
                let label = app
                    .subconto_kind(k)
                    // saturate: a kind no module of this build registers is named by its code
                    .map_or(k.as_str(), |d| d.label.as_str());
                (k.as_str(), label)
            });
            let debtor = Debtor::of(&key.0, kind, key.1.as_deref())?;
            for (balance, parts) in aged_key(&rows, list, at)? {
                out.push(Receivable {
                    account: key.0.clone(),
                    debtor: debtor.clone(),
                    contract: key.2.clone(),
                    balance,
                    parts,
                });
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::testing::amount;

    fn usd(s: &str) -> CurAmount {
        CurAmount::new(amount(s), Currency::USD)
    }

    fn d(s: &str) -> Date {
        kernel::parse_date(s).unwrap()
    }

    #[test]
    fn balance_is_covered_by_the_latest_debits() {
        let debits = [
            Debit {
                date: d("2026-01-10"),
                amount: amount("1000"),
                cur: None,
            },
            Debit {
                date: d("2026-06-15"),
                amount: amount("2000"),
                cur: None,
            },
            Debit {
                date: d("2026-11-20"),
                amount: amount("500"),
                cur: None,
            },
        ];
        // Paid 1 500 → balance 2 000 = 500 (Nov) + 1 500 (of June).
        let parts = age_balance(amount("2000"), &debits, d("2026-12-31"));
        assert_eq!(
            parts,
            vec![
                AgedPart {
                    since: d("2026-11-20"),
                    days: 41,
                    amount: amount("500")
                },
                AgedPart {
                    since: d("2026-06-15"),
                    days: 199,
                    amount: amount("1500")
                },
            ]
        );
    }

    #[test]
    fn storno_reduces_its_day_and_remainder_goes_to_the_oldest() {
        let debits = [
            Debit {
                date: d("2026-03-01"),
                amount: amount("300"),
                cur: None,
            },
            Debit {
                date: d("2026-09-01"),
                amount: amount("800"),
                cur: None,
            },
            Debit {
                date: d("2026-09-01"),
                amount: amount("-800"),
                cur: None,
            },
        ];
        let parts = age_balance(amount("500"), &debits, d("2026-12-31"));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].since, d("2026-03-01"));
        assert_eq!(parts[0].amount, amount("500"));
        assert!(age_balance(Amount::ZERO, &debits, d("2026-12-31")).is_empty());
        let none = age_balance(amount("10"), &[], d("2026-12-31"));
        assert_eq!(none[0].days, 0);
    }

    #[test]
    fn currency_debt_is_aged_by_the_currency_of_its_documents() {
        let debit = |date: &str, uah: &str, cur: &str| Debit {
            date: d(date),
            amount: amount(uah),
            cur: Some(CurAmount::new(amount(cur), Currency::USD)),
        };
        // Follows an accounting scenario: 2 000 USD on 10.03, revaluations on 31.03, 30.11 and
        // 31.12 and the exchange difference of 15.12 (0 USD), and 1 000 USD on 20.11; 500 USD is
        // paid → 2 500 USD = 106 250,00.
        let debits = [
            debit("2026-03-10", "80000", "2000"),
            debit("2026-03-31", "2000", "0"),
            debit("2026-11-20", "42000", "1000"),
            debit("2026-11-30", "2000", "0"),
            debit("2026-12-15", "100", "0"),
            debit("2026-12-31", "1250", "0"),
        ];
        let parts =
            age_currency_balance(amount("106250"), usd("2500"), &debits, d("2026-12-31")).unwrap();
        assert_eq!(
            parts,
            vec![
                AgedPart {
                    since: d("2026-11-20"),
                    days: 41,
                    amount: amount("42500")
                },
                AgedPart {
                    since: d("2026-03-10"),
                    days: 296,
                    amount: amount("63750")
                },
            ]
        );
        // A hryvnia remainder without a currency balance is aged as a hryvnia debt.
        let uah = age_currency_balance(amount("100"), usd("0"), &debits, d("2026-12-31")).unwrap();
        assert_eq!(uah[0].since, d("2026-12-31"));
    }
}
