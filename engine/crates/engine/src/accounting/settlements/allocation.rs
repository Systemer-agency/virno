//! Which document settled which debt within a contract. The group «За розрахунками» of the tree of
//! related documents shows the payments and offsets that have no reference to a document but closed
//! its debt, by the order of settlement within the contract (a payment of 12 000,00 from a bank
//! statement under the sale РН-000040 of 12 000,00).
//!
//! **The order of settlement** is the same as for debts by the term of non-payment
//! ([`super::aging`]): payments settle the oldest debts first (FIFO, П(С)БО 10 п. 8 — the
//! classification of the receivables by the terms of non-payment assumes it). The movements of the
//! register `settlements` of one key (counterparty, contract, side) are taken in the order of their
//! moments, with each document's movements of the key summed. An increase of the debt (a sale, a
//! purchase) first takes the open advances, oldest first, and the rest stays open; a decrease (a
//! payment, an offset, a return) closes the open debts, oldest first, and the rest is an advance. A
//! pair «debt — the document that closed it» with the amount closed is a [`Settlement`]. The open
//! parts left are the debt by its documents, the same parts that [`super::aging::cover_latest`]
//! gives the balance (the test `allocation_leaves_what_aging_covers`).
//!
//! The settlement is computed, not a link stored in a field: it changes when a payment is reposted
//! under another contract or a document is posted back-dated, so the tree marks it. It reads the
//! movements of the document's contracts; no aggregate of the allocation is stored.

use std::collections::{HashMap, VecDeque};

use kernel::{Amount, Id};

use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;
use crate::platform::ledger::registers::{DimFilter, MovementQuery, RegKey};

/// A debt and the document that closed it, with the amount closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settlement {
    /// The document whose movement increased the debt (a sale, a purchase).
    pub debt: Id,
    /// The document whose movement closed it (a payment, an offset, a return, an advance).
    pub by: Id,
    pub amount: Amount,
}

/// Allocates the signed movements of one key, in the order of their moments. Each is
/// `(document, change of the debt)`: positive for an increase, negative for a decrease.
pub fn allocate(movements: &[(Id, Amount)]) -> Vec<Settlement> {
    let mut debts: VecDeque<(Id, Amount)> = VecDeque::new();
    let mut advances: VecDeque<(Id, Amount)> = VecDeque::new();
    let mut out: Vec<Settlement> = Vec::new();
    // Remembers where each pair is in `out`, which keeps one pass over the movements, O(M).
    let mut at: HashMap<(Id, Id), usize> = HashMap::new();
    let mut push =
        |debt: Id, by: Id, amount: Amount, out: &mut Vec<Settlement>| match at.get(&(debt, by)) {
            Some(&i) => out[i].amount += amount,
            None => {
                at.insert((debt, by), out.len());
                out.push(Settlement { debt, by, amount });
            }
        };
    for (doc, change) in movements {
        if change.is_positive() {
            let mut left = *change;
            while left.is_positive() {
                let Some((adv, open)) = advances.front_mut() else {
                    break;
                };
                let take = (*open).min_of(left);
                push(*doc, *adv, take, &mut out);
                *open -= take;
                left -= take;
                if !open.is_positive() {
                    advances.pop_front();
                }
            }
            if left.is_positive() {
                debts.push_back((*doc, left));
            }
        } else if change.is_negative() {
            let mut left = -*change;
            while left.is_positive() {
                let Some((debt, open)) = debts.front_mut() else {
                    break;
                };
                let take = (*open).min_of(left);
                push(*debt, *doc, take, &mut out);
                *open -= take;
                left -= take;
                if !open.is_positive() {
                    debts.pop_front();
                }
            }
            if left.is_positive() {
                advances.push_back((*doc, left));
            }
        }
    }
    out
}

/// A key of the register `settlements` (counterparty, contract, side): its dimensions.
pub type Key = Vec<(String, Option<String>)>;

/// The keys of the register `settlements` the movements of `doc` move (a draft has none).
pub fn keys_of(ctx: &dyn crate::posting::BoundedReads, doc: &Document) -> Result<Vec<Key>> {
    let mut keys: Vec<Key> = Vec::new();
    for m in ctx.recorder_movements(&doc.id)? {
        if m.register == super::REGISTER && !keys.contains(&m.row.dims) {
            keys.push(m.row.dims.clone());
        }
    }
    Ok(keys)
}

/// Returns the allocation of one key of `org`: every pair «debt — the document that closed it» of
/// the key, from the movements of its whole history (read once per key: the caller keeps it for the
/// other documents of the key).
pub fn of_key(ctx: &ReadCtx<'_>, org: &Id, dims: &Key) -> Result<Vec<Settlement>> {
    let register = super::REGISTER;
    {
        let mut filter = DimFilter::new();
        for (name, value) in dims {
            filter = match value {
                Some(v) => filter.eq(name, v),
                None => filter.is_null(name),
            };
        }
        let movements = ctx.movements(&MovementQuery {
            register: register.to_string(),
            org: *org,
            filter,
            after: None,
            through: None,
            source: None,
            recorder: None,
            exclude_recorder: None,
            exclude_sources: Vec::new(),
        })?;
        // Sums each document's change of the key's debt, in the order of the documents' first
        // moments.
        let mut changes: Vec<(Id, kernel::Moment, Amount)> = Vec::new();
        let mut at: HashMap<Id, usize> = HashMap::new();
        for m in movements {
            // In the contract currency: a revaluation changes the hryvnias only and is no debt
            // (П(С)БО 21 п. 7).
            let cur = m.row.amount(super::SettlementRecord::F.cur_amount.name())?;
            let change = if m.sign < 0 { -cur } else { cur };
            match at.get(&m.recorder_id) {
                Some(&i) => changes[i].2 += change,
                None => {
                    at.insert(m.recorder_id, changes.len());
                    changes.push((m.recorder_id, m.moment, change));
                }
            }
        }
        changes.sort_by_key(|a| (a.1, a.0));
        let list: Vec<(Id, Amount)> = changes.into_iter().map(|(d, _, a)| (d, a)).collect();
        Ok(allocate(&list))
    }
}

/// Returns the signed change that one document's movements make to the debt of the key `dims`
/// (positive for an increase), in the currency of the contract.
fn change_of(ctx: &dyn crate::posting::BoundedReads, doc: &Id, dims: &Key) -> Result<Amount> {
    let mut out = Amount::ZERO;
    for m in ctx.recorder_movements(doc)? {
        if m.register == super::REGISTER && m.row.dims == *dims {
            let cur = m.row.amount(super::SettlementRecord::F.cur_amount.name())?;
            out += if m.sign < 0 { -cur } else { cur };
        }
    }
    Ok(out)
}

/// Returns the debt of the key `dims` of `org` through `at` (positive if owed), in the currency of
/// the contract: the balance of that one key. It is a bounded read, because the counterparty is the
/// first dimension of the register.
fn debt_of_key(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    dims: &Key,
    at: kernel::MomentBound,
) -> Result<Amount> {
    let row = ctx.key_balance_total(super::REGISTER, org, at, &reg_key(dims)?)?;
    row.amount(super::SettlementRecord::F.cur_amount.name())
}

/// The [`RegKey`] of a key of the register `settlements` (its dimensions in the order of the
/// register: the counterparty first).
fn reg_key(dims: &Key) -> Result<RegKey> {
    let mut it = dims.iter();
    let Some((_, Some(lead))) = it.next() else {
        return Err(crate::error::Error::internal(
            "a key of the register settlements without the counterparty",
        ));
    };
    let mut key = RegKey::of(lead);
    for (name, value) in it {
        key = match value {
            Some(v) => key.eq(name, v),
            None => key.is_null(name),
        };
    }
    Ok(key)
}

/// Returns the debt of the document `base` (a sale, a purchase) left to settle, that is, what a
/// payment «на підставі» it has left to pay (the convention for a document of the debt). It is the
/// change of the debt made by `base` together with the changes of the documents that refer to it
/// (`took`: the payments, the returns and the adjustments entered on its basis or naming it, of any
/// date), in the currency of the contract. It is not below zero and not above the debt of its
/// contract through `at`: an advance, a payment without a reference or an offset has closed it
/// already, and the debt of one document is never more than the debt of the contract.
pub fn debt_left(
    ctx: &dyn crate::posting::BoundedReads,
    base: &Document,
    took: &[Document],
    at: kernel::MomentBound,
) -> Result<Amount> {
    let mut out = Amount::ZERO;
    for dims in keys_of(ctx, base)? {
        let mut by_refs = change_of(ctx, &base.id, &dims)?;
        for d in took {
            by_refs += change_of(ctx, &d.id, &dims)?;
        }
        let contract = debt_of_key(ctx, &base.org, &dims, at)?;
        out += by_refs
            .max_of(Amount::ZERO)
            .min_of(contract.max_of(Amount::ZERO));
    }
    Ok(out)
}

/// Returns the settlements `doc` takes part in, as the debt or as the document that closed one, by
/// the movements of the register `settlements` of its keys.
pub fn of_document(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Vec<Settlement>> {
    let mut out = Vec::new();
    for dims in keys_of(ctx, doc)? {
        out.extend(
            of_key(ctx, &doc.org, &dims)?
                .into_iter()
                .filter(|s| s.debt == doc.id || s.by == doc.id),
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: &str) -> Amount {
        v.parse().unwrap()
    }

    #[test]
    fn a_payment_closes_the_oldest_debt_first() {
        let (s1, s2, p) = (Id::new(), Id::new(), Id::new());
        // Sales 1 000,00 and 500,00, then a payment of 1 200,00: 1 000,00 of the first, 200,00 of
        // the second.
        let out = allocate(&[(s1, a("1000")), (s2, a("500")), (p, a("-1200"))]);
        assert_eq!(
            out,
            vec![
                Settlement {
                    debt: s1,
                    by: p,
                    amount: a("1000")
                },
                Settlement {
                    debt: s2,
                    by: p,
                    amount: a("200")
                },
            ]
        );
    }

    #[test]
    fn a_sale_takes_the_advance_paid_before_it() {
        let (p, s) = (Id::new(), Id::new());
        // The advance 12 000,00, then the sale 12 000,00: the sale is settled by the advance.
        let out = allocate(&[(p, a("-12000")), (s, a("12000"))]);
        assert_eq!(
            out,
            vec![Settlement {
                debt: s,
                by: p,
                amount: a("12000")
            }]
        );
    }

    /// The open parts left by the allocation are the same parts of the balance that aging gives
    /// (the same order of settlement: the balance is covered by the latest increases).
    #[test]
    fn allocation_leaves_what_aging_covers() {
        let (s1, s2, s3, p1, p2) = (Id::new(), Id::new(), Id::new(), Id::new(), Id::new());
        let moves = [
            (s1, a("300")),
            (p1, a("-100")),
            (s2, a("400")),
            (s3, a("250")),
            (p2, a("-450")),
        ];
        let settled = allocate(&moves);
        let open = |d: Id| -> Amount {
            let raised: Amount = moves
                .iter()
                .filter(|(x, c)| *x == d && c.is_positive())
                .map(|(_, c)| *c)
                .sum();
            let closed: Amount = settled
                .iter()
                .filter(|s| s.debt == d)
                .map(|s| s.amount)
                .sum();
            raised - closed
        };
        let balance: Amount = moves.iter().map(|(_, c)| *c).sum();
        let items: Vec<(usize, Amount, Id)> = moves
            .iter()
            .enumerate()
            .filter(|(_, (_, c))| c.is_positive())
            .map(|(i, (d, c))| (i, *c, *d))
            .collect();
        let aged = super::super::aging::cover_latest(balance, items, s1);
        for (d, part) in aged {
            assert_eq!(open(d), part, "the open part of the debt of a document");
        }
        assert_eq!(open(s1), Amount::ZERO);
    }
}
