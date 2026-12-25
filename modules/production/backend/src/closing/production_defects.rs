//! Step `production.defects` (33) writes off the month-end balance of 24 «Брак у виробництві» of
//! every (division, product): the losses within the norms (technological) to the cost of the
//! product (Дт 23 [defects, division, product]), the losses above the norms to the cost of sales
//! (Дт 901, or 903 for a division of services; НП(С)БО 16 п. 11). The defect acts of the month
//! decide the kind. Every act brings its own loss: its cost of the defect less whatever reduces the
//! losses of that same defect (the recovery from the culprit, the claim to the supplier, the waste
//! taken to stock), all of which the act credits to 24 (Інструкція № 291, рахунок 24: «суми
//! зменшення втрат від браку продукції … вартість утримання з винуватців браку»). Only what no act
//! accounts for (the opening balance, a manual entry) is divided between the kinds in proportion to
//! the cost of the acts.
//!
//! A (division, product) with a final defect valued at the actual cost (the act was posted without
//! a planned cost) is left to its level step: the actual cost of a unit is known only there, so the
//! level step values the defect and then writes 24 off by the same rules ([`split_by_norm`],
//! [`write_off`]). The same applies to a (division, product) with a final defect found in the
//! warehouse: the act took the cost from the stock, and the level step that corrects the batches of
//! the product writes 24 off after the costing has revalued the act.

use crate::rules::notices::ProductionNotice;
use engine::kinds::{Division, ExpenseItem, Item};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Kind;
use kernel::{Exact, Rounding};

use super::{Articles, level_codes_from, link_card, money, step};
use crate::domain::calc::{Sub, allocate};
use crate::model::divisions::{DivisionSettings, OutputKind};
use crate::queries::month_data::{DefectActRec, MonthData};
use engine::acc;

pub struct DefectsStep;

impl ClosingStep for DefectsStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        step::DEFECTS
    }

    fn label(&self) -> &str {
        "Виробництво: списання втрат від браку"
    }

    fn order(&self) -> u32 {
        33
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn posts_to(&self) -> &[&str] {
        const {
            &[
                acc::PRODUCTION.code(),
                acc::PRODUCTION_DEFECTS.code(),
                acc::COST_OF_FINISHED_GOODS_SOLD.code(),
                acc::COST_OF_SERVICES.code(),
            ]
        }
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        if !engine::closing::applicability::module_runs(&read, crate::model::MODULE, org, period)? {
            return Ok(StepOutcome::skipped());
        }
        let mut exclude = level_codes_from(1);
        exclude.push(step::DEFECTS);
        let data = MonthData::load(&read, org, period, &exclude)?;
        let mut out = StepOutcome::default();
        let pending: Vec<((Sub, Sub), Amount)> = data
            .ledger
            .bal24
            .iter()
            .filter(|(_, a)| !a.is_zero())
            .map(|(k, a)| (k.clone(), *a))
            .collect();
        if pending.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let articles = Articles::load(&read)?;
        let chart = read.chart()?;
        let names = read.names();
        for ((d, p), s) in pending {
            // A defect waiting for the actual cost is valued and closed by the level step; so is a
            // defect taken from the warehouse: the level step corrects the batches it came from.
            let key = (d.clone(), p.clone());
            if data.defects_closed_by_level(&key) || data.defects_from_warehouse(&key) {
                continue;
            }
            let settings = data.settings(&d)?;
            // saturate: a key without a product shows blank
            let pname = p.as_deref().map(|x| names.get(x)).unwrap_or_default();
            if s.is_negative() {
                out.diagnostics
                    .push(negative_balance(org, period, &settings.name, &pname, s));
                continue;
            }
            let acts = data
                .defect_acts
                .get(&(d.clone(), p.clone()))
                .cloned()
                // saturate: a key without movements has a zero balance
                .unwrap_or_default();
            let (norm, excess) = if acts.is_empty() {
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(ProductionNotice::DefectWithoutAct, format!(
                            "{}: витрати на брак «{pname}» {} без акта про брак у місяці віднесено на собівартість реалізації як наднормативні",
                            settings.name,
                            money(s)
                        ))),
                );
                (Amount::ZERO, s)
            } else {
                let shares = act_shares(&data, &key, &acts, |a| booked_cost(&data, &key, a));
                let (norm, excess) = split_by_norm(s, &shares)?;
                if norm.is_negative() || excess.is_negative() {
                    out.diagnostics
                        .push(act_exceeds(org, period, &settings.name, &pname));
                    continue;
                }
                (norm, excess)
            };
            write_off(
                &chart,
                &articles,
                &data,
                DefectTarget {
                    division: &d,
                    product: &p,
                    name: &pname,
                },
                (norm, excess),
                &mut out.movements,
            )?;
        }
        if out.movements.gl.is_empty() && out.diagnostics.is_empty() {
            out.skipped = true;
        }
        Ok(out)
    }
}

/// The diagnostic of a credit balance of 24: the recoveries, claims and waste exceed the cost
/// of the defect.
pub(super) fn negative_balance(
    org: &Id,
    period: Period,
    division: &str,
    product: &str,
    balance: Amount,
) -> Diagnostic {
    Diagnostic::from(Notice::new(ProductionNotice::DefectNegative, format!(
            "{division}: на рахунку 24 за «{product}» кредитове сальдо {} — утримання, претензії й відходи більші за вартість браку",
            money(-balance)
        )).link(link_card(org, period, acc::PRODUCTION_DEFECTS.code(), None)))
}

/// The diagnostic for an act whose recovery, claim or waste exceeds its own cost of the defect: the
/// excess is not part of another act's loss and cannot reduce it.
pub(super) fn act_exceeds(org: &Id, period: Period, division: &str, product: &str) -> Diagnostic {
    Diagnostic::from(Notice::new(ProductionNotice::DefectNegative, format!(
            "{division}: за «{product}» утримання, претензії й відходи за актом про брак більші за вартість браку цього акта — різниця не зменшує втрат за іншими актами"
        )).link(link_card(org, period, acc::PRODUCTION_DEFECTS.code(), None)))
}

/// One defect act of a (division, product) as the write-off of 24 sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ActShare {
    /// «У межах норм».
    pub within: bool,
    /// The act's cost of the defect (its debits to 24, or the valuation at the closing).
    pub cost: Exact,
    /// What the act credits to 24: the recovery from the culprit, the claim, the waste.
    pub reduced: Exact,
}

/// The cost of the defect an act booked to 24 itself (its debits of 24 in the month).
pub(super) fn booked_cost(data: &MonthData, key: &(Sub, Sub), act: &DefectActRec) -> Exact {
    data.ledger
        .debit24
        .get(key)
        .and_then(|m| m.get(&act.id))
        .copied()
        // saturate: an act without a debit of 24 has none
        .unwrap_or(Amount::ZERO)
        .exact()
}

/// The acts of a (division, product) with their cost (`cost`) and their own credits to 24.
pub(super) fn act_shares(
    data: &MonthData,
    key: &(Sub, Sub),
    acts: &[DefectActRec],
    cost: impl Fn(&DefectActRec) -> Exact,
) -> Vec<ActShare> {
    let credits = data.ledger.credit24.get(key);
    acts.iter()
        .map(|a| ActShare {
            within: a.within,
            cost: cost(a),
            reduced: credits
                .and_then(|m| m.get(&a.id))
                .copied()
                // saturate: an act without credits has none
                .unwrap_or(Amount::ZERO)
                .exact(),
        })
        .collect()
}

/// Splits a debit balance of 24 into the parts within and above the norms (Інструкція № 291,
/// рахунок 24). Every act adds its own loss (its cost less its own reductions) to the part of its
/// kind. The rest of the balance (the opening balance, entries that belong to no act) is divided in
/// proportion to the cost of the acts; if the costs are zero, the kind of the last act decides. A
/// part is negative when an act reduces by more than its cost, and the caller reports it.
pub(super) fn split_by_norm(balance: Amount, acts: &[ActShare]) -> Result<(Amount, Amount)> {
    let sum = |within: bool, f: fn(&ActShare) -> Exact| -> Exact {
        acts.iter().filter(|a| a.within == within).map(f).sum()
    };
    let own = |within: bool| sum(within, |a| a.cost - a.reduced).round(Rounding::Kopeck);
    let (own_norm, own_excess) = (own(true), own(false));
    let rest = balance - own_norm - own_excess;
    let (wn, we) = (sum(true, |a| a.cost), sum(false, |a| a.cost));
    let (rest_norm, rest_excess) = if rest.is_zero() {
        (Amount::ZERO, Amount::ZERO)
    } else if wn.is_zero() && we.is_zero() {
        if acts.last().is_none_or(|a| a.within) {
            (rest, Amount::ZERO)
        } else {
            (Amount::ZERO, rest)
        }
    } else {
        match allocate(rest, &[wn, we])?.as_slice() {
            [norm, excess] => (*norm, *excess),
            _ => {
                return Err(Error::internal(
                    "розподіл залишку рахунку 24 на дві частини",
                ));
            }
        }
    };
    Ok((own_norm + rest_norm, own_excess + rest_excess))
}

/// The (division, product) whose balance of 24 is written off, with the product name for the
/// content of the entries.
#[derive(Debug, Clone, Copy)]
pub(super) struct DefectTarget<'a> {
    pub division: &'a Sub,
    pub product: &'a Sub,
    pub name: &'a str,
}

/// The account of the costs above the norms of a division: the cost of sales, 901, or 903 for a
/// division of services (НП(С)БО 16 п. 11).
pub(super) fn excess_account(
    data: &MonthData,
    settings: &DivisionSettings,
) -> engine::typed::Account {
    match settings.output_kind {
        OutputKind::Services => acc::COST_OF_SERVICES.account(),
        OutputKind::Products => data.policy.defect_excess_account.account(),
    }
}

/// Writes off the balance of 24 of a (division, product), split into the parts within and above the
/// norms: within the norms to the cost of the product (Дт 23
/// [Втрати від браку, division, product]), above them to the cost of sales (Дт 901 / 903; НП(С)БО
/// 16 п. 11).
pub(super) fn write_off(
    chart: &Chart,
    articles: &Articles,
    data: &MonthData,
    target: DefectTarget<'_>,
    (norm, excess): (Amount, Amount),
    movements: &mut MovementSet,
) -> Result<()> {
    let DefectTarget {
        division: d,
        product: p,
        name: pname,
    } = target;
    let settings = data.settings(d)?;
    let product_subs = |article: Option<&Id>| -> Vec<(&'static str, String)> {
        let mut v = Vec::new();
        if let Some(a) = article {
            v.push((ExpenseItem::CODE, a.to_string()));
        }
        if let Some(x) = d {
            v.push((Division::CODE, x.clone()));
        }
        if let Some(x) = p {
            v.push((Item::CODE, x.clone()));
        }
        v
    };
    if !norm.is_zero() {
        movements.entry(
            GlEntry::between(
                acc::PRODUCTION.account(),
                acc::PRODUCTION_DEFECTS.account(),
                norm,
            )
            .dr_by_kind(
                chart,
                crate::domain::calc::sub_ids(&product_subs(Some(&articles.defects)))?,
            )
            .cr_by_kind(chart, crate::domain::calc::sub_ids(&product_subs(None))?)
            .content(format!(
                "Втрати від браку в межах норм — до собівартості «{pname}»"
            )),
        );
    }
    if !excess.is_zero() {
        let mut e = GlEntry::between(
            excess_account(data, &settings),
            acc::PRODUCTION_DEFECTS.account(),
            excess,
        )
        .cr_by_kind(chart, crate::domain::calc::sub_ids(&product_subs(None))?)
        .content(format!(
            "Наднормативні втрати від браку «{pname}» — до собівартості реалізації"
        ));
        if let Some(x) = p {
            e = e.dr_subs([x.clone()]);
        }
        movements.entry(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amt(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn act(within: bool, cost: &str, reduced: &str) -> ActShare {
        ActShare {
            within,
            cost: amt(cost).exact(),
            reduced: amt(reduced).exact(),
        }
    }

    #[test]
    fn a_recovery_reduces_the_loss_of_its_own_act() {
        // 30,00 within the norms; 10,00 above them less 8,00 from the culprit
        let acts = [act(true, "30", "0"), act(false, "10", "8")];
        assert_eq!(
            split_by_norm(amt("32"), &acts).unwrap(),
            (amt("30"), amt("2"))
        );
    }

    #[test]
    fn the_rest_of_the_balance_follows_the_costs_of_the_acts() {
        // 20,00 of the opening balance, no reductions: 30 : 10
        let acts = [act(true, "30", "0"), act(false, "10", "0")];
        assert_eq!(
            split_by_norm(amt("60"), &acts).unwrap(),
            (amt("45"), amt("15"))
        );
    }

    #[test]
    fn zero_costs_follow_the_last_act() {
        assert_eq!(
            split_by_norm(amt("12.5"), &[act(true, "0", "0"), act(false, "0", "0")]).unwrap(),
            (Amount::ZERO, amt("12.5"))
        );
        assert_eq!(
            split_by_norm(amt("12.5"), &[]).unwrap(),
            (amt("12.5"), Amount::ZERO)
        );
    }

    #[test]
    fn a_recovery_above_the_cost_of_its_act_is_negative() {
        let acts = [act(true, "30", "0"), act(false, "10", "15")];
        let (n, e) = split_by_norm(amt("25"), &acts).unwrap();
        assert_eq!((n, e), (amt("30"), amt("-5")));
    }
}
