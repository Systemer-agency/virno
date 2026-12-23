//! The surcharges of a month that does not comply with the requirements: the PDFO difference (18 %
//! − 5 %), paid by the resident (пп. 170.14¹.5 ПКУ: Дт 949 Кт 641) and charged after the social tax
//! benefit, and the ESV up to 22 % of the base.

use std::collections::{BTreeMap, HashMap};

use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::{Percent, Rounding};

use crate::hr::{Employee, EmploymentType};
use crate::payroll::domain::diia_decisions;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::catalogs::gph_contract::GphContractData;
use crate::payroll::model::rates::Rates;
use crate::payroll::queries::diia::compliance::{has_tax_debt, stored_result};
use crate::payroll::queries::diia::{PersonPay, is_specialist, month_regime};
use crate::payroll::registers::payroll_accruals::{accrual_moves, employee_accrual_facts};

/// The PDFO surcharge of a month that does not comply, by person. By пп. 170.14¹.5 it is the tax at
/// the rate of п. 167.1 on the income taxed at 5 % «за вирахуванням податку, що був сплачений». For
/// each record of a specialist, take the preferential income accrued in the month (by the date of
/// the documents), subtract the part of the social tax benefit it used (the proportional share,
/// [`crate::payroll::domain::rules::psp_on_general`]) and multiply by (18 % − 5 %):
/// [`diia_decisions::SURCHARGE_AFTER_PSP`]. For example, with wages of 3 000 and sick pay of 1 000,
/// a ПСП of 1 664 puts 1 248 on the wages: 13 % × 1 752 = 227,76. The other variant would be 18 %
/// of the whole income minus the 5 % withheld.
pub(crate) fn pdfo_surcharges(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
    rates: &Rates,
) -> Result<BTreeMap<String, (PersonPay, Amount, Amount)>> {
    let kinds = Kinds::load(ctx)?;
    let employees: HashMap<Id, Employee> = Employee::list(ctx, org)?
        .into_iter()
        .filter(is_specialist)
        .map(|e| (e.id, e))
        .collect();
    let none = None;
    let bound = MomentBound::end_of_day(p.last_day());
    // Record → (preferential, general PDFO-taxed income, PSP).
    let mut by_record: BTreeMap<Id, (Amount, Amount, Amount)> = BTreeMap::new();
    for f in accrual_moves(ctx, org, None, bound, none)? {
        if Period::of(f.moment.date) != p || !employees.contains_key(&f.employee) {
            continue;
        }
        let Some(k) = kinds.get(&f.kind).filter(|k| k.pdfo) else {
            continue;
        };
        let e = by_record.entry(f.employee).or_default();
        if k.diia_preferential {
            e.0 += f.amount;
        } else {
            e.1 += f.amount;
        }
    }
    for t in crate::payroll::registers::payroll_taxes::tax_facts(ctx, org, None, bound, none)? {
        if t.tax == crate::payroll::registers::payroll_taxes::tax::PSP
            && t.action == p
            && let Some(e) = by_record.get_mut(&t.employee)
        {
            e.2 += t.amount;
        }
    }
    // saturate: a rate not set for the regime: the general rate of PDFO
    let diia_rate = rates.diia_pdfo_rate.unwrap_or(rates.pdfo_rate);
    // Person → (pay, base, surcharge).
    let mut out: BTreeMap<String, (PersonPay, Amount, Amount)> = BTreeMap::new();
    for (id, (pref, general, psp)) in by_record {
        if !pref.is_positive() {
            continue;
        }
        let base = pref
            - (psp - crate::payroll::domain::rules::psp_on_general(general, pref, psp))
                .min_of(pref);
        let withheld = base.percent(diia_rate, Rounding::Kopeck);
        let s = if diia_decisions::SURCHARGE_AFTER_PSP {
            base.percent(rates.pdfo_rate, Rounding::Kopeck) - withheld
        } else {
            pref.percent(rates.pdfo_rate, Rounding::Kopeck) - withheld
        };
        let emp = &employees[&id];
        let e = out.entry(emp.person_key()).or_insert_with(|| {
            (
                PersonPay {
                    employee: emp.id,
                    name: emp.name.clone(),
                    amount: Amount::ZERO,
                },
                Amount::ZERO,
                Amount::ZERO,
            )
        });
        e.0.amount += pref;
        e.1 += base;
        e.2 += s;
    }
    Ok(out)
}

/// Whether the minimum contribution covers the ESV on the vacation pay of a specialist of the
/// resident in month `p` ([`diia_decisions::RESERVE_WITHOUT_ESV`]). It does when the month is
/// preferential and does not fail the requirements: the record of `payroll.diia_city_compliance` is
/// not «не виконано». The record is computed by the step `payroll.diia_city_check`, which runs
/// before the vacation reserve, or is manual.
pub fn esv_covered_by_minimum(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<bool> {
    if !diia_decisions::RESERVE_WITHOUT_ESV {
        return Ok(false);
    }
    minimum_contribution_month(ctx, org, p)
}

/// Whether the resident's specialists were charged the minimum contribution (ч. 14¹ ст. 8 Закону
/// № 2464-VI) in month `p`. They were if the month is preferential ([`month_regime`]), meets the
/// requirements of п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX by its record of
/// `payroll.diia_city_compliance` (computed by the step `payroll.diia_city_check` or manual) and
/// has no mark of the tax debt of п. 10 ч. 2 ст. 5 ([`stored_result`]). A month without a record,
/// e.g. before the start of accounting, counts as meeting п. 2, 3. In a month without the minimum,
/// the closing brings the ESV up to the ordinary one ([`esv_surcharge`]).
pub fn minimum_contribution_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    p: Period,
) -> Result<bool> {
    let Some(regime) = month_regime(ctx, org, p)?.filter(|m| m.preferential) else {
        return Ok(false);
    };
    Ok(
        match stored_result(ctx, org, p, regime.transition.within())? {
            Some(r) => r.esv_minimum,
            None => !has_tax_debt(ctx, org, p)?,
        },
    )
}

/// ESV of a month that does not comply with the requirements. ч. 14¹ ст. 8 Закону № 2464-VI applies
/// only to a resident «який у календарному місяці відповідав вимогам» п. 2, 3 ч. 1 ст. 5 Закону
/// № 1667-IX. Otherwise exactly the ordinary ESV of ч. 5 (ч. 13 for a person with a disability) is
/// due, so its difference from the ESV charged for the month is an addition or a storno (e.g. a
/// combined job of 5 000,00 owes 22 % × 5 000 = 1 100,00, not the minimum contribution of 1 902,34
/// that the payroll charged).
///
/// A person's ordinary ESV is that of the payroll outside the regime
/// ([`crate::payroll::calc::esv::esv_person_month`]): one maximum base for the person; the minimum
/// base of абз. 2 ч. 5 ст. 8 when a record qualifies
/// ([`crate::payroll::calc::taxes::esv_minimum_applies`]: the main place of work, a full month, no
/// disability; by абз. 3, not for a job that is not at the main place); the civil-law fee of the
/// same person in the person's base; the effective base spread over the records by their accruals.
/// Each record has its own rate ([`surcharge_rate`]: the wages of a person with a disability — 8,41
/// %, the gig fee — 22 %, код 82). The result is the difference from the ESV that the documents
/// charged for the month, as the place of the wages ([`EsvPlace`]) → the amount (negative for a
/// storno), and the lines per person for the register:
/// `(difference, ordinary effective base of the specialist records)`. This is the base of Д1 (графа
/// 17 and the addition up to the minimum wage, графа 18).
///
/// `storno` says whether a negative difference is posted. It is posted for a month that does not
/// comply (абз. 1 ч. 14¹: the ordinary ESV is the whole obligation of the month). The end of the
/// transition period only «донараховує … за вирахуванням єдиного внеску, що був сплачений у розмірі
/// мінімального страхового внеску» (абз. 5 ч. 14¹), so there the difference is never negative.
pub(crate) fn esv_surcharge(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
    storno: bool,
) -> Result<(EsvEntries, BTreeMap<String, EsvLine>)> {
    use crate::payroll::calc::esv::{EsvPart, EsvPrev, esv_person_month};
    let env = crate::payroll::calc::Env::load(ctx, *org)?;
    let rates = Rates::on(ctx, p.first_day())?;
    let employees: HashMap<Id, Employee> = Employee::list(ctx, org)?
        .into_iter()
        .map(|e| (e.id, e))
        .collect();
    let bound = MomentBound::end_of_day(p.last_day());
    let none = None;
    // Record → (base, charged ESV, effective base charged).
    let mut by_record: BTreeMap<Id, (Amount, Amount, Amount)> = BTreeMap::new();
    for f in accrual_moves(ctx, org, None, bound, none)? {
        // This is the month of the accrual's ESV base, as the payroll and Д1 take it. For a
        // back-dated accrual it is the month in which it is accrued, so a bonus for October accrued
        // in a November that does not comply is taxed by the regime of November.
        if f.esv_period() != p || !env.kinds.get(&f.kind).is_some_and(|k| k.esv) {
            continue;
        }
        if employees.contains_key(&f.employee) {
            by_record.entry(f.employee).or_default().0 += f.amount;
        }
    }
    for t in crate::payroll::registers::payroll_taxes::tax_facts(ctx, org, None, bound, none)? {
        if t.tax != crate::payroll::registers::payroll_taxes::tax::ESV || t.action != p {
            continue;
        }
        if employees.contains_key(&t.employee) {
            let e = by_record.entry(t.employee).or_default();
            e.1 += t.amount;
            e.2 += t.base;
        }
    }
    // Person → (specialist records, the civil-law records' base and effective base).
    type Person = (Vec<(Id, Amount, Amount)>, Amount, Amount);
    let mut persons: BTreeMap<String, Person> = BTreeMap::new();
    for (id, (base, charged, eff)) in &by_record {
        let emp = &employees[id];
        let e = persons.entry(emp.person_key()).or_default();
        if is_specialist(emp) {
            e.0.push((*id, *base, *charged));
        } else {
            e.1 += *base;
            e.2 += *eff;
        }
    }
    let mut entries: EsvEntries = BTreeMap::new();
    let mut lines: BTreeMap<String, EsvLine> = BTreeMap::new();
    for (key, (records, fixed_base, fixed_eff)) in persons {
        let total: Amount = records.iter().map(|r| r.1.max_of(Amount::ZERO)).sum();
        if records.is_empty() || !total.is_positive() {
            continue;
        }
        let mut parts = Vec::with_capacity(records.len());
        let mut disabled = Vec::with_capacity(records.len());
        for (id, base, _) in &records {
            let emp = &employees[id];
            let person = crate::hr::PersonInfo::of(ctx, emp)?;
            let tl = crate::hr::Timeline::load(ctx, org, emp)?;
            let d = person.disabled_on(emp, p.last_day());
            disabled.push(d);
            let min_refusal =
                crate::payroll::calc::taxes::esv_minimum_refusal(&env, emp, &person, &tl, p)?;
            parts.push(EsvPart {
                emp,
                base: *base,
                base_own: *base,
                own_rows: 0,
                base_interim: Amount::ZERO,
                row: None,
                prev: EsvPrev::default(),
                min_applies: min_refusal.is_none(),
                min_refusal,
                disabled: d,
                pref_base: Amount::ZERO,
            });
        }
        // The ordinary ESV of ч. 5 / ч. 13 ст. 8 for every record.
        let ordinary = esv_person_month(
            &parts,
            p,
            &rates,
            fixed_eff,
            fixed_base,
            engine::explain::Explain::OFF,
            crate::payroll::explain::taxes::ESV,
        );
        let mut adds = Vec::with_capacity(records.len());
        for (i, (id, _, charged)) in records.iter().enumerate() {
            let emp = &employees[id];
            // saturate: a missing key or an empty list adds nothing, so the total is zero
            let eff = ordinary.get(i).map_or(Amount::ZERO, |l| l.total_base);
            let due = eff.percent(surcharge_rate(&rates, emp, disabled[i]), Rounding::Kopeck);
            adds.push((emp, due - *charged));
        }
        let mut add: Amount = adds.iter().map(|(_, a)| *a).sum();
        if !storno {
            add = add.max_of(Amount::ZERO);
        }
        if add.is_zero() {
            continue;
        }
        let one_sign = adds.iter().all(|(_, a)| !a.is_negative())
            || adds.iter().all(|(_, a)| !a.is_positive());
        if one_sign && (storno || add.is_positive()) {
            for (emp, a) in &adds {
                if !a.is_zero() {
                    for (key, part) in month_accounts(ctx, org, emp, p, *a)? {
                        *entries.entry(key).or_insert(Amount::ZERO) += part;
                    }
                }
            }
        } else {
            // The differences of the records have different signs (on one record the minimum is
            // above the ordinary ESV, another needs an addition), so the net difference goes to the
            // record with the largest base.
            let main = (0..records.len())
                .max_by_key(|i| (records[*i].1, std::cmp::Reverse(*i)))
                // saturate: an optional value that was not entered means none (0 / empty), as the
                // form shows it
                .unwrap_or(0);
            let emp = adds[main].0;
            for (key, part) in month_accounts(ctx, org, emp, p, add)? {
                *entries.entry(key).or_insert(Amount::ZERO) += part;
            }
        }
        let eff: Amount = ordinary.iter().map(|l| l.total_base).sum();
        lines.insert(key, (add, eff));
    }
    entries.retain(|_, a| !a.is_zero());
    Ok((entries, lines))
}

/// Where the ESV surcharge of a record is charged, on the same accounts and cost objects as the
/// original accrual: the expense account, the division and the values of the types of R in the cost
/// address of that accrual (the wages of an employee, or the gig contract of an act).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct EsvPlace {
    pub(crate) account: String,
    pub(crate) division: Option<Id>,
    pub(crate) dims: engine::analytics::Analytics,
}

/// Puts the ESV surcharge of a record for a month on the expense accounts of its original accrual:
/// the debit is the expense account that the wages of the employee or the fee of the gig specialist
/// were charged to, with the same accounts and cost objects. For an employee these are the expense
/// accounts of the wages on the days of the month (a provisional decision): one account unless a
/// transfer changes it. For a gig specialist they are the accounts of the gig contracts of the
/// month's acts (the act posts the fee and its minimum contribution there, [`gig_fee_accounts`]),
/// in the shares of their fees; the card is used only when there are no such acts. The division
/// comes from the terms on those days, and for a gig specialist from the last day of the month (the
/// card is the only version of a person who is not on the staff).
fn month_accounts(
    ctx: &ReadCtx<'_>,
    org: &Id,
    emp: &Employee,
    p: Period,
    amount: Amount,
) -> Result<Vec<(EsvPlace, Amount)>> {
    let tl = crate::hr::Timeline::load(ctx, org, emp)?;
    if emp.employment == EmploymentType::Gig {
        let fees = gig_fee_accounts(ctx, org, emp, p)?;
        if !fees.is_empty() {
            let division = tl.dims_on(emp, p.last_day()).into_value().division;
            // The regulated place of a gig fee is its account (there is one division for the
            // record).
            let rows = fees.into_iter().map(|((account, dims), fee)| {
                let regulated = account.clone();
                (
                    EsvPlace {
                        account,
                        division,
                        dims,
                    },
                    regulated,
                    fee,
                )
            });
            return split_regulated(amount, rows);
        }
    }
    // The regulated place of the wages is the place without the values of R: the one place those
    // days would have without the types of R (`Timeline::wage_days` sums the days of equal places).
    let rows = tl
        .wage_days(emp, p.first_day(), p.last_day())
        .into_iter()
        .map(|(place, days)| {
            let regulated = (
                place.expense_account.clone(),
                place.division,
                place.expense_item,
            );
            (
                EsvPlace {
                    account: place.expense_account,
                    division: place.division,
                    dims: place.dims,
                },
                regulated,
                Amount::from_int(i64::from(days)),
            )
        });
    split_regulated(amount, rows)
}

/// The regulated split: splits `amount` over `rows` of `(place, regulated place, weight)` in two
/// levels. First it splits over the regulated places by the sums of their weights, in the order of
/// their first row, then each share between the rows of that place by the largest remainder
/// ([`crate::payroll::domain::rules::split_by_weights`]). This is the one split of the core
/// (`engine::gl::split_regulated`). Without the types of R the rows of one regulated place are one
/// row (the places of the days and of the gig fees are summed by equal places), so the accounts and
/// the divisions get, to the kopeck, what they get without them. A split over all the rows at once
/// could move a kopeck between accounts. The parts come in the order of `rows`.
fn split_regulated<K, R: PartialEq + Clone>(
    amount: Amount,
    rows: impl IntoIterator<Item = (K, R, Amount)>,
) -> Result<Vec<(K, Amount)>> {
    engine::gl::split_regulated(amount, rows.into_iter().collect(), |a, w| {
        Ok(crate::payroll::domain::rules::split_by_weights(a, w))
    })
}

/// The expense accounts of the gig fee of a record whose ESV base falls in month `p`. For each
/// posted act they give the account and the values of R of the cost address of its gig contract,
/// with the fee the act accrued. The address is the contract's `expense`, or «92» without values if
/// that is empty, which is how the act posts it (`crate::payroll::documents::gph_act`). The places
/// are in the order of their first act, and the fees of one place are summed. Only positive totals
/// are returned.
fn gig_fee_accounts(
    ctx: &ReadCtx<'_>,
    org: &Id,
    emp: &Employee,
    p: Period,
) -> Result<Vec<((String, engine::analytics::Analytics), Amount)>> {
    let kinds = Kinds::load(ctx)?;
    let bound = MomentBound::end_of_day(p.last_day());
    let none = None;
    let mut by_recorder: Vec<(Id, Amount)> = Vec::new();
    for f in employee_accrual_facts(ctx, org, emp.reference(), bound, none)? {
        if f.esv_period() != p || !kinds.get(&f.kind).is_some_and(|k| k.esv) {
            continue;
        }
        match by_recorder.iter_mut().find(|(r, _)| *r == f.recorder) {
            Some((_, a)) => *a += f.amount,
            None => by_recorder.push((f.recorder, f.amount)),
        }
    }
    let mut out: Vec<((String, engine::analytics::Analytics), Amount)> = Vec::new();
    for (recorder, fee) in by_recorder {
        let Some(doc) = ctx.document_opt(&recorder)? else {
            continue;
        };
        if doc.doc_type != crate::payroll::documents::gph_act::GPH_ACT {
            continue;
        }
        let Some(contract) = doc
            .header
            .get_id("contract")?
            // saturate: a deleted or missing card reads as none, and the row shows it blank
            .and_then(|id| ctx.catalog_item_opt(&id).ok().flatten())
        else {
            continue;
        };
        let place = contract
            .data
            .read(GphContractData::F.expense)?
            .map(|a| {
                (
                    a.account.code().to_string(),
                    crate::hr::wage_dims_of(&a.analytics),
                )
            })
            // saturate: an optional value that was not entered means none (0 / empty), as the
            // form shows it
            .unwrap_or_else(|| {
                (
                    engine::acc::ADMINISTRATIVE_EXPENSES.code().into(),
                    engine::analytics::Analytics::new(),
                )
            });
        match out.iter_mut().find(|(a, _)| *a == place) {
            Some((_, a)) => *a += fee,
            None => out.push((place, fee)),
        }
    }
    out.retain(|(_, a)| a.is_positive());
    Ok(out)
}

/// The ESV rate of a record in a month that does not comply. A gig specialist has `esv_rate` (22
/// %), even with a disability (Порядок № 4, дод. 1 у ред. № 243, код 82: база — «сума винагороди …
/// у разі невідповідності», розмір 22). An employee with a disability has
/// `payroll.esv_rate_disabled` (8,41 %, ч. 13 ст. 8 Закону № 2464-VI). Everybody else has 22 %.
pub fn surcharge_rate(rates: &Rates, emp: &Employee, disabled: bool) -> Percent {
    if emp.employment == EmploymentType::Gig {
        rates.esv_rate
    } else {
        rates.esv_percent_for(disabled)
    }
}

/// The ESV line of a person: `(difference, ordinary effective base)` ([`esv_surcharge`]).
type EsvLine = (Amount, Amount);

/// ESV surcharge entries by their place ([`EsvPlace`]).
type EsvEntries = BTreeMap<EsvPlace, Amount>;

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn kop(k: i64) -> Amount {
        Amount::from_scaled(k)
    }

    /// The sums of `parts` by the regulated place (the first letter of the key).
    fn by_regulated(parts: &[(String, Amount)]) -> BTreeMap<char, Amount> {
        let mut out = BTreeMap::new();
        for (k, a) in parts {
            *out.entry(k.chars().next().unwrap()).or_insert(Amount::ZERO) += *a;
        }
        out
    }

    /// Scenario `analytics/diia-city-esv-surcharge-kopeck-by-regulated-account`: 4 697,66 over
    /// three gig fees of 10 000, two projects on 93 and one fee on 92. Split by the regulated
    /// places it gives 3 131,77 / 1 565,89, as without the projects; split over the three rows at
    /// once, 93 got 3 131,78.
    #[test]
    fn the_sets_do_not_move_a_kopeck_between_the_accounts() {
        let fee = kop(1_000_000);
        let rows = [("3x", '3', fee), ("3y", '3', fee), ("2", '2', fee)]
            .map(|(k, r, w)| (k.to_string(), r, w));
        let parts = split_regulated(kop(469_766), rows).unwrap();
        assert_eq!(
            parts,
            vec![
                ("3x".to_string(), kop(156_589)),
                ("3y".to_string(), kop(156_588)),
                ("2".to_string(), kop(156_589)),
            ]
        );
    }

    proptest! {
        /// Whatever the rows of R, each regulated place gets the amount it would get as a single
        /// row.
        #[test]
        fn the_regulated_places_get_what_they_get_without_sets(
            rows in prop::collection::vec((0usize..3, 0usize..3, 1i64..5_000_000), 1..8),
            amount in -1_000_000i64..1_000_000,
        ) {
            let places = ['a', 'b', 'c'];
            let with_sets: Vec<(String, char, Amount)> = rows
                .iter()
                .map(|&(r, set, w)| (format!("{}{set}", places[r]), places[r], kop(w)))
                .collect();
            let mut without: Vec<(String, char, Amount)> = Vec::new();
            for (_, r, w) in &with_sets {
                match without.iter_mut().find(|(_, x, _)| x == r) {
                    Some((_, _, t)) => *t += *w,
                    None => without.push((r.to_string(), *r, *w)),
                }
            }
            let parts = split_regulated(kop(amount), with_sets).unwrap();
            prop_assert_eq!(by_regulated(&parts), by_regulated(&split_regulated(kop(amount), without).unwrap()));
            prop_assert_eq!(parts.iter().map(|(_, a)| *a).sum::<Amount>(), kop(amount));
        }
    }
}
