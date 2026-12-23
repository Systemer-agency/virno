//! Tax differences for the profit tax from the write-down (уцінка), the revaluation within it and
//! the impairment of non-current assets (ПКУ п. 138.1 абз. 3, п. 138.2 абз. 4, 5). Write-down and
//! impairment losses in the expenses (Дт 975, Дт 972) increase the financial result; a revaluation
//! within an earlier write-down (Кт 746) and a reversal of an impairment (Кт 742) decrease it. This
//! applies **only to fixed assets of ПКУ пп. 14.1.138 and intangible assets**. The tax group of the
//! card, not the account of the entry, decides which assets these are
//! ([`crate::model::groups::TaxGroup::outside_tax_differences`], the same rule as for the
//! differences of depreciation): a low-value asset on 104 (tax group 11) or land on 101 makes no
//! difference, a building on 103 does.
//!
//! If an entry on the asset account has no card in the subconto, its account decides the kind of
//! the asset ([`crate::model::groups::revaluation_kind_of_account`]). Where the account may hold
//! either kind (100, 102–109, 113–117, 131, 132), the program takes the entry for a fixed asset and
//! reports it in [`RevaluationDifferences::assumed_without_card`] for a warning.

use engine::acc;
use engine::ports::{RevaluationDifferences, ReversalExcess};
use engine::prelude::*;

use std::collections::BTreeMap;

use super::load_card;
use crate::model::groups::{GroupKind, revaluation_kind_of_account};

/// How the asset side of an entry of a write-down, a revaluation or an impairment counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// Not an asset account of the module (a write-down of financial investments, 746 against
    /// anything else): not a difference of ст. 138.
    NotAsset,
    /// A fixed or intangible asset: a difference.
    Difference,
    /// A fixed asset assumed by the account, the entry names no card: a difference and a warning.
    AssumedDifference,
    /// Land, library funds, low-value assets, assets not above 20 000 грн: no difference.
    Outside,
}

/// [`Side`] of `account` / `sub` (the first subconto): the tax group of the card, or the account
/// kind when the entry names no card.
fn side(ctx: &dyn PostingReads, account: &str, sub: Option<&str>) -> Result<Side> {
    let Some(kind) = revaluation_kind_of_account(account) else {
        return Ok(Side::NotAsset);
    };
    // The subconto of 10–13 is typed «Основні засоби» (`FixedAsset`): a value that is not an id is
    // a broken entry, not an entry without a card.
    if let Some(id) = sub.map(Id::parse).transpose()? {
        return Ok(
            if load_card(ctx, &id)?.tax_group.outside_tax_differences() {
                Side::Outside
            } else {
                Side::Difference
            },
        );
    }
    Ok(match kind {
        GroupKind::OneOff | GroupKind::Land => Side::Outside,
        GroupKind::Intangible => Side::Difference,
        GroupKind::Tangible => Side::AssumedDifference,
    })
}

/// The losses from before the opening balances, for every asset on the balance sheet through `to`:
/// the fields «Уцінки у витратах, не покриті дооцінками» and «Втрати від зменшення корисності, не
/// відновлені» of its latest «Введення залишків необоротних активів». They start the limits of
/// п. 138.2 абз. 4, 5 ПКУ for the asset, at the moment of that document.
fn opening_limits(ctx: &dyn PostingReads, org: &Id, to: Date) -> Result<Vec<Event>> {
    use crate::documents::AssetOpening;
    use crate::registers::{TaxOp, TaxRecord};
    let mut latest: BTreeMap<Id, (Moment, i64, Id)> = Default::default();
    for m in ctx.movements(
        &MovementQuery::new(TaxRecord::CODE, *org)
            .filter(TaxRecord::filter(None, Some(TaxOp::Opening)))
            .through(MomentBound::end_of_day(to)),
    )? {
        let r = TaxRecord::of(&m)?;
        if m.sign > 0 {
            let at = (m.moment, m.id, m.recorder_id);
            let e = latest.entry(r.asset.id()).or_insert(at);
            if (at.0, at.1) > (e.0, e.1) {
                *e = at;
            }
        }
    }
    let mut out = Vec::new();
    for (asset, (moment, id, recorder)) in latest {
        let doc = engine::typed::doc_of::<AssetOpening>(ctx.document(&recorder)?)?;
        let Some(row) = doc.tables.assets.iter().find(|l| l.asset.id() == asset) else {
            continue;
        };
        let card = load_card(ctx, &asset)?;
        if card.tax_group.outside_tax_differences() {
            continue;
        }
        for (pair, amount) in [
            (Pair::Markdown, row.prior_writedowns),
            (Pair::Impairment, row.prior_impairment),
        ] {
            if amount.is_zero() {
                continue;
            }
            out.push(Event {
                at: (moment, id),
                object: asset.to_string(),
                pair,
                loss: true,
                amount,
                side: Side::Difference,
                account: card.account.code().to_string(),
                historical: true,
            });
        }
    }
    Ok(out)
}

/// The figures behind the accounting limits of one object (НП(С)БО 7 п. 20, НП(С)БО 28 п. 4, 18):
/// the write-downs and impairment losses in the expenses, and the revaluations and reversals in the
/// income. Accounting has one limit for both pairs, unlike the tax limits of п. 138.2 абз. 4, 5
/// ПКУ.
#[derive(Default)]
struct Books {
    writedowns: Amount,
    losses: Amount,
    revaluations: Amount,
    reversals: Amount,
}

impl Books {
    fn loss(&mut self, pair: Pair, amount: Amount) {
        match pair {
            Pair::Markdown => self.writedowns += amount,
            Pair::Impairment => self.losses += amount,
        }
    }

    fn reverse(&mut self, pair: Pair, amount: Amount) {
        match pair {
            Pair::Markdown => self.revaluations += amount,
            Pair::Impairment => self.reversals += amount,
        }
    }

    /// How much income the next reversal of `pair` can be. A revaluation: up to the write-downs and
    /// losses that the revaluations and reversals have not covered (НП(С)БО 7 п. 20). A reversal of
    /// an impairment: the same, and also not above the losses not reversed (НП(С)БО 28 п. 4, 18).
    fn limit(&self, pair: Pair) -> Amount {
        let common = (self.writedowns + self.losses - self.revaluations - self.reversals)
            .max_of(Amount::ZERO);
        match pair {
            Pair::Markdown => common,
            Pair::Impairment => common.min_of((self.losses - self.reversals).max_of(Amount::ZERO)),
        }
    }
}

/// The reversals of one object and one pair in the period.
#[derive(Default)]
struct Reversals {
    account: String,
    reversal: Amount,
    /// The accounting limit before the first of them.
    limit: Amount,
    /// Above the limit of the accounting: a mistake of the accounting.
    excess: Amount,
    /// Within the limit of the accounting, above the tax limit of the pair.
    cross: Amount,
}

/// A loss and its reversal, with a limit set by п. 138.2 абз. 4, 5 ПКУ: the write-down (Дт 975) and
/// the revaluation within it (Кт 746), or the impairment loss (Дт 972) and the reversal within it
/// (Кт 742).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Pair {
    Markdown,
    Impairment,
}

/// One entry of a write-down, a revaluation, an impairment or its reversal on an asset.
struct Event {
    /// The order of the ledger: the moment, then the entry.
    at: (Moment, i64),
    /// The object the limit is kept for: the card, or the account of an entry without a card.
    object: String,
    pair: Pair,
    /// A loss (Дт 975 / 972) or a reversal (Кт 746 / 742); the reverse entries are negative.
    loss: bool,
    amount: Amount,
    side: Side,
    account: String,
    /// A loss before the balances («Введення залишків необоротних активів»): it only opens the
    /// limit, it is not an expense of any period of the program.
    historical: bool,
}

/// The tax limit of п. 138.2 абз. 4 or 5 ПКУ for one object and one [`Pair`]: it keeps the losses
/// of the pair not yet reversed and the reversals above them, so that a storno of a reversal takes
/// back the excess first.
#[derive(Default)]
struct Limit {
    available: Amount,
    excess: Amount,
}

impl Limit {
    /// Applies a reversal of `amount` (a negative amount is a storno) and returns
    /// `(within the limit, above it)`.
    fn reverse(&mut self, amount: Amount) -> (Amount, Amount) {
        if amount.is_negative() {
            let back = -amount;
            let from_excess = back.min_of(self.excess);
            self.excess -= from_excess;
            let within = back - from_excess;
            self.available += within;
            return (-within, -from_excess);
        }
        let within = amount.min_of(self.available.max_of(Amount::ZERO));
        self.available -= within;
        self.excess += amount - within;
        (within, amount - within)
    }
}

/// The differences from the write-down, the revaluation and the impairment of `org` for `from..=to`
/// (the port `engine::ports::AssetTaxes`). A revaluation (Кт 746) and a reversal of an impairment
/// (Кт 742) decrease the result only within the write-downs (impairment losses) of the same object
/// included in the expenses before (п. 138.2 абз. 4, 5 ПКУ). The limit runs over the whole history
/// through `to`, object by object (НП(С)БО 7 п. 20), and counts any loss in the expenses, even one
/// from a year when the differences were not applied. The part above the limit is
/// [`RevaluationDifferences::excesses`]. Storno entries keep their sign; an entry on the opposite
/// side of the same accounts (Дт 10x Кт 975) reduces the figure.
pub fn revaluation_differences(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<RevaluationDifferences> {
    let entries = |dr: Option<&str>, cr: Option<&str>| {
        ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(to),
            dr: dr.map(str::to_string),
            cr: cr.map(str::to_string),
            ..Default::default()
        })
    };
    let mut events: Vec<Event> = Vec::new();
    for (pl, pair, loss) in [
        (acc::NONCURRENT_ASSET_MARKDOWN.code(), Pair::Markdown, true),
        (acc::IMPAIRMENT_LOSSES.code(), Pair::Impairment, true),
        (acc::OTHER_INCOME_ITEMS.code(), Pair::Markdown, false),
        (
            acc::IMPAIRMENT_REVERSAL_INCOME.code(),
            Pair::Impairment,
            false,
        ),
    ] {
        // A loss is on the debit of the P&L account, a reversal on its credit; the opposite side is
        // the reverse entry.
        for (dr, cr, sign) in [(Some(pl), None, 1), (None, Some(pl), -1)] {
            let sign = if loss { sign } else { -sign };
            for e in entries(dr, cr)? {
                let x = &e.entry;
                let (account, sub) = if dr.is_some() {
                    (&x.cr, x.cr_sub[0].as_deref())
                } else {
                    (&x.dr, x.dr_sub[0].as_deref())
                };
                let side = side(ctx, account, sub)?;
                if side == Side::NotAsset {
                    continue;
                }
                events.push(Event {
                    at: (e.moment, e.id),
                    object: sub.map_or_else(|| account.to_string(), str::to_string),
                    pair,
                    loss,
                    amount: if sign > 0 { x.amount } else { -x.amount },
                    side,
                    account: account.to_string(),
                    historical: false,
                });
            }
        }
    }
    events.extend(opening_limits(ctx, org, to)?);
    events.sort_by_key(|e| e.at);
    let mut out = RevaluationDifferences::default();
    let mut limits: BTreeMap<(String, Pair), Limit> = Default::default();
    let mut books: BTreeMap<String, Books> = Default::default();
    let mut period: BTreeMap<(String, Pair), Reversals> = Default::default();
    for e in events {
        let in_period = e.at.0.date >= from;
        if e.side == Side::Outside {
            if in_period {
                if e.loss {
                    out.outside_impairment += e.amount;
                } else {
                    out.outside_gain += e.amount;
                }
            }
            continue;
        }
        let book = books.entry(e.object.clone()).or_default();
        let limit = limits.entry((e.object.clone(), e.pair)).or_default();
        let (figure, books_limit, books_excess, cross) = if e.loss {
            book.loss(e.pair, e.amount);
            limit.available += e.amount;
            (e.amount, Amount::ZERO, Amount::ZERO, Amount::ZERO)
        } else {
            let books_limit = book.limit(e.pair);
            let books_excess = if e.amount.is_positive() {
                (e.amount - books_limit).max_of(Amount::ZERO)
            } else {
                Amount::ZERO
            };
            book.reverse(e.pair, e.amount);
            let (within, tax_excess) = limit.reverse(e.amount);
            let cross = if e.amount.is_positive() {
                (tax_excess - books_excess).max_of(Amount::ZERO)
            } else {
                Amount::ZERO
            };
            (within, books_limit, books_excess, cross)
        };
        if !in_period || e.historical {
            continue;
        }
        if e.account == acc::INVESTMENT_PROPERTY.code() && e.pair == Pair::Markdown {
            out.investment_property_revaluation += e.amount.abs();
        }
        if !e.loss {
            let p = period
                .entry((e.object.clone(), e.pair))
                .or_insert_with(|| Reversals {
                    account: e.account.clone(),
                    limit: books_limit,
                    ..Default::default()
                });
            p.reversal += e.amount;
            p.excess += books_excess;
            p.cross += cross;
        }
        match (e.loss, e.pair) {
            (true, _) => out.impairment += figure,
            (false, Pair::Markdown) => out.revaluation_gain += figure,
            (false, Pair::Impairment) => out.impairment_reversal += figure,
        }
        if e.side == Side::AssumedDifference {
            out.assumed_without_card += e.amount.abs();
            if !out.assumed_accounts.contains(&e.account) {
                out.assumed_accounts.push(e.account.clone());
            }
        }
    }
    out.assumed_accounts.sort();
    let names = ctx.names();
    for ((object, pair), r) in period {
        if r.excess.is_zero() && r.cross.is_zero() {
            continue;
        }
        out.excesses.push(ReversalExcess {
            card: (object != r.account).then(|| names.get(&object)),
            account: r.account,
            impairment: pair == Pair::Impairment,
            reversal: r.reversal,
            limit: r.limit,
            excess: r.excess,
            cross: r.cross,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(v: i64) -> Amount {
        Amount::from_int(v)
    }

    /// п. 138.2 абз. 4 ПКУ: the revaluation decreases the result only within the write-downs of
    /// the object not yet reversed; a storno of a revaluation takes the excess back first.
    #[test]
    fn reversals_stay_within_the_losses() {
        let mut l = Limit::default();
        l.available += a(5000);
        assert_eq!(l.reverse(a(3000)), (a(3000), a(0)));
        assert_eq!(l.reverse(a(4000)), (a(2000), a(2000)));
        assert_eq!(l.reverse(a(1000)), (a(0), a(1000)));
        // The storno of 3 500 takes 3 000 from the excess, then puts 500 back into the limit.
        assert_eq!(l.reverse(a(-3500)), (a(-500), a(-3000)));
        assert_eq!((l.available, l.excess), (a(500), a(0)));
        // No loss before: all of it is above the limit.
        let mut none = Limit::default();
        assert_eq!(none.reverse(a(800)), (a(0), a(800)));
    }
}
