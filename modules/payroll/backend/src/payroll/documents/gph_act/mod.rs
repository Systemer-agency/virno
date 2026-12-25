//! Document `payroll.gph_act` «Акт виконаних робіт за договором ЦПХ» of a contract
//! [`crate::payroll::model::catalogs::gph_contract`].
//!
//! * The contractor is an employee record of the kind «Цивільно-правовий договір» (the same person
//!   may also work in the organization: the maximum ESV base is shared, 4ДФ gets two rows — 101 and
//!   102). A natural person entrepreneur (ФОП) is not a ЦПХ contractor: his income is income code
//!   157 without withholdings.
//! * The act accrues the fee: Dt 23/91/92/93 (item «Винагорода за договорами ЦПХ») — Ct 663 (or 685
//!   by the policy `gphSettlementAccount`), and ESV 22 % on the fee (п. 1 ч. 1 ст. 7 Закону
//!   № 2464-VI): Dt expense (item «ЄСВ») — Ct 651, by months of the act period (the fee of a period
//!   longer than a month is split into equal parts by months, ч. 2 ст. 7 Закону № 2464-VI —
//!   [`month_parts`]; one maximum base with the person's other income; no minimum base of its own
//!   fee).
//! * PDFO 18 % (ПКУ п. 167.1) and military levy 5 % from the whole fee in the month of accrual,
//!   without the social tax benefit (абз. 2 пп. 169.2.3: not «до доходів платника податку, інших
//!   ніж заробітна плата»). **Withheld by the act on its date** — Dt 663 (685) — Ct 641 / 642. The
//!   agent that accrues the income withholds the tax (пп. 168.1.1), the tax of an income accrued
//!   and not paid is due by the monthly term (пп. 168.1.5) — the liability exists from the accrual;
//!   пп. 168.1.2 is only the term of the transfer on payment. Інструкція № 291 рах. 64 — the credit
//!   is the accrued payments to the budget; НП(С)БО 11 п. 5, 11 — the debt to the performer is the
//!   net. The payment of the act posts only the net Dt 663 — Ct 311/301. An advance paid before the
//!   act (a row of a payment on 663 / 685 without an act, with the taxes withheld by it —
//!   пп. 168.1.2: paid before accrued) is not withheld twice and not paid twice: the act takes it
//!   ([`advance`]), the calculator [`crate::payroll::calculators::gph_advance::AdvanceOffset`]
//!   books its taxes back on behalf of the act, and the payments of the act pay the rest of «До
//!   виплати».
//! * The pay for the annual break of a gig specialist the contract sets apart from the fee
//!   ([`breaks`]) is a separate accrual of the act: ПДФО 18 %, no ESV.
//! * 4ДФ income code 102; section I of J0500111 row 1.2; Д1 category 26 (unverified).

pub mod advance;
pub mod breaks;

pub mod print {
    pub mod gph_act;
}

use kernel::Exact;
use std::collections::BTreeSet;

use chrono::NaiveDate;
use engine::document::Phase;
use engine::explain::{Explain, Subject};
use engine::prelude::*;
use engine::typed::Kind as _;
use kernel::trace::{Calc, Source, Trace, Unit, Val};

use crate::hr::Employee;
use crate::hr::PersonInfo;
use crate::hr::Timeline;
use crate::hr::{calendar_days, split_by_month};
use crate::model::policy::PayrollPolicy;
use crate::payroll::calc::esv::{
    EsvFixed, EsvLine, EsvPart, diia_esv_person_month, esv_person_month, esv_prev,
};
use crate::payroll::calc::{AccrualRow, Env, T_ACCRUALS, T_ESV, T_TAXES};
use crate::payroll::documents::interim::InterimTaxLine;
use crate::payroll::documents::posting::{SubValues, entry, seeded, tax_movements};
use crate::payroll::domain::rules;
use crate::payroll::explain::taxes as rule;
use crate::payroll::model::catalogs::accrual_kind::{Kinds, kind_codes};
use crate::payroll::model::catalogs::gph_contract::{
    GPH_CONTRACT, GphContract, GphContractData, GphContractDataDraft, GphContractKind,
};
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::ACCRUALS;
use crate::payroll::registers::payroll_accruals::{AccrualMove, history_bound};
use crate::payroll::registers::payroll_settlements::SETTLEMENTS;
use crate::payroll::registers::payroll_taxes::{PayrollTax, TAXES, tax};
use engine::acc;
use engine::kinds;
use engine::typed::{AnyDocRef, Ref};
use engine::typed::{DocDraft, DocFields, DocInvariants, DocTables, DocTotals, TableId, TypedRow};

use kernel::Percent;

engine::document_kind!(
    /// «Акт виконаних робіт» за договором ЦПХ чи гіг-контрактом.
    pub GphAct = "payroll.gph_act"
);

/// **Provisional** decisions on the ESV of a civil-law fee (unverified). They apply to **every**
/// employer, not only to a Дія Сіті resident.
pub mod decisions {
    /// The minimum ESV base is one per insured person and month (п. 5 ч. 1 ст. 1 Закону № 2464-VI:
    /// «на місяць, за який нараховується заробітна плата (дохід)»), and for a person at the main
    /// place of work the base is the wages and the civil-law fee together (п. 1 ч. 1 ст. 7; ч. 5
    /// ст. 8 абз. 2; лист ДФС від 03.03.2017 № 4496/6/99-95-42-02-15, за передруком, unverified).
    /// So:
    ///
    /// * a person whose labour record here qualifies for the minimum in the month
    ///   ([`crate::payroll::calc::taxes::esv_minimum_applies`]: main place, full month, no
    ///   disability…): the addition up to the minimum is computed on wages + fee, whichever
    ///   document is posted first; the act itself never adds its own minimum (wages 3 000 + fee
    ///   2 000 → 1 902,34 for the month in total, not 1 902,34 + 440,00);
    /// * a person who works here under a labour contract that does not qualify (a combined job:
    ///   абз. 3 ч. 5 ст. 8, «не за основним місцем роботи … незалежно від її розміру»; a month not
    ///   worked in full: hired or dismissed in it, child-care leave…): no minimum on the fee
    ///   either. The main place of the person is the labour record (п. 12 ч. 1 ст. 1: a civil-law
    ///   contract never makes one), and its rules say «no minimum this month» (unverified for the
    ///   month of hiring: hired 28.10 + fee 5 000 → 1 100,00, not 1 902,34);
    /// * a person with civil-law contracts only: no minimum (a civil-law contract is never the main
    ///   place of work, п. 12 ч. 1 ст. 1, абз. 3 ч. 5 ст. 8 Закону № 2464-VI; the former option
    ///   `esvMinForGph` is rejected, [`crate::model::policy`]).
    ///
    /// Bringing the wages up to the minimum on their own and also adding a minimum to an act posted
    /// before the payroll would depend on the posting order and give 2 342,34 or more instead of
    /// 1 902,34 in the first example. `false` is option Б: the wages get the minimum on their own,
    /// and the fee of a person with a labour record never does (2 342,34).
    pub const GPH_IN_PERSON_MINIMUM: bool = true;
}

pub const GPH_ACT: &str = "payroll.gph_act";
/// Expense item of the civil-law fees (seeded by the module).
pub const GPH_EXPENSE_ITEM: &str = "gph_fee";

/// The fee split into parts by the months of the act period: equal parts, with the remainder in the
/// last month. Закон № 2464-VI, ч. 2 ст. 7: the contribution on the pay «виплаченої за результатами
/// роботи» is charged «на суму, що визначається шляхом ділення заробітної плати (доходу) … на
/// кількість місяців, за які вона нарахована»: 12 000,00 for 01.09–31.10 gives 6 000,00 + 6 000,00,
/// not parts in proportion to the days. The number of months is the calendar months the period
/// touches, incomplete ones included (15.09–14.11 is three months; unverified ЗІР 301.04.07).
pub fn month_parts(
    total: Amount,
    from: NaiveDate,
    to: NaiveDate,
) -> Vec<(Period, NaiveDate, NaiveDate, Amount)> {
    month_parts_t(total, from, to, Explain::OFF)
        .into_iter()
        .map(|(p, f, t, a, _)| (p, f, t, a))
        .collect()
}

/// [`month_parts`] with, while `ex` is recording, the trace of each part (rule `payroll.gph_fee`,
/// the field `amount` of its row): `round2(fee / months)`, and the last part is the fee minus the
/// others ([`rules::split_proportionally_t`]).
pub fn month_parts_t(
    total: Amount,
    from: NaiveDate,
    to: NaiveDate,
    ex: Explain<'_>,
) -> Vec<(Period, NaiveDate, NaiveDate, Amount, Option<Trace>)> {
    let months = split_by_month(from, to);
    let parts = |c: &mut Calc| -> Vec<Val> {
        let fee = c.amount("fee", total, || Source::field("amount"));
        let weights: Vec<Val> = months
            .iter()
            .map(|_| c.constant("monthShare", Decimal::ONE, Unit::Count))
            .collect();
        let n = kernel::count::len_i64(months.len());
        let all = c.count("months", n, || Source::calendar(from, to));
        rules::split_proportionally_t(c, &fee, &weights, &all)
    };
    let mut out: Vec<(Period, NaiveDate, NaiveDate, Amount, Option<Trace>)> = Vec::new();
    if ex.is_on() {
        for (k, (p, f, t)) in months.iter().enumerate() {
            let mut c = ex.calc();
            let v = parts(&mut c).swap_remove(k);
            out.push((*p, *f, *t, v.amount(), c.finish(rule::GPH_FEE, &v)));
        }
    } else {
        let mut c = Calc::off();
        for ((p, f, t), v) in months.iter().zip(parts(&mut c)) {
            out.push((*p, *f, *t, v.amount(), None));
        }
    }
    out
}

/// The card of a stored contract. A card saved by an earlier version may lack a field, which then
/// reads as blank; a malformed field is reported as that field's error.
fn contract_data(c: &CatalogItem) -> Result<GphContractDataDraft> {
    c.data_draft::<GphContractData>().strict()
}

/// The kind of a contract; `None` if blank, which means a civil-law contract.
fn contract_kind(c: &CatalogItem) -> Result<Option<GphContractKind>> {
    Ok(contract_data(c)?.kind)
}

pub(crate) fn contract_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<CatalogItem>> {
    contract_card(ctx, doc.header.read(GphActHeader::F.contract)?)
}

/// The card of the contract `r`; `None` if there is no contract or the item is not a contract.
fn contract_card(
    ctx: &dyn engine::BoundedReads,
    r: Option<Ref<GphContract>>,
) -> Result<Option<CatalogItem>> {
    let Some(r) = r else {
        return Ok(None);
    };
    Ok(ctx
        .catalog_item_opt(&r.id())?
        .filter(|c| c.catalog_type == GPH_CONTRACT))
}

/// The ESV of a civil-law fee of a person whose labour record here qualifies for the minimum base
/// in the month ([`decisions::GPH_IN_PERSON_MINIMUM`]): the effective base of the person's month is
/// `max(wages + fees, МЗП)` within the maximum (ч. 5 ст. 8 абз. 2, п. 1 ч. 1 ст. 7 Закону
/// № 2464-VI); the act takes the part of it that the other records do not carry yet, never more
/// than its own accruals. The addition up to the minimum stays with the labour record (the payroll
/// computes it with the fee, [`crate::payroll::calc::esv::esv_person_month`]). `fixed` holds the
/// other records of the person, `fixed_eff` their effective base (of all pools).
fn fee_in_person_minimum(
    part: &EsvPart<'_>,
    action: Period,
    rates: &Rates,
    fixed: &EsvFixed<'_>,
    fixed_eff: Amount,
    ex: Explain<'_>,
) -> EsvLine {
    let mut c = ex.calc();
    let accrued_v = c.amount("base", part.base, || {
        // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form shows it
        Source::field(format!("{T_ACCRUALS}/{}/amount", part.row.unwrap_or(0)))
    });
    let accrued_v = if part.prev.base.is_zero() {
        accrued_v
    } else {
        let emp = part.emp.id;
        let prev = c.amount("prevBase", part.prev.base, || {
            Source::register(crate::payroll::registers::payroll_accruals::ACCRUALS)
                .filter("employee", emp)
                .filter("esvPeriod", action)
        });
        c.add(&accrued_v, &prev)
    };
    let accrued = accrued_v.amount();
    let person = part.emp.person_key();
    let register = || {
        Source::register(TAXES)
            .filter("person", person.clone())
            .filter("tax", "esv")
            .filter("actionPeriod", action)
    };
    let all = if fixed.sums.base.is_zero() {
        accrued_v.clone()
    } else {
        let other = c.amount("otherRecordsAccrued", fixed.sums.base, register);
        c.add(&accrued_v, &other)
    };
    let min_wage = rates.min_wage_t(&mut c, "minWage");
    let max_base = rates.max_base_t(&mut c);
    let all = rules::esv_base_t(&mut c, &all, true, &min_wage, &max_base);
    let carried = c.amount("otherRecordsBase", fixed_eff, register);
    let eff = c.sub_nonzero(&all, &carried);
    let eff = c.min(&eff, &accrued_v);
    let cap = c.sub_nonzero(&max_base, &carried);
    let eff = c.min(&eff, &cap);
    let eff = crate::payroll::domain::rules::taxes::non_negative_t(&mut c, &eff);
    let eff = c.because(
        eff,
        crate::payroll::domain::rules::taxes::reasons::ESV_IN_PERSON_MINIMUM,
    );
    let rate_v = rates.esv_rate_t(&mut c, "rate", part.disabled);
    let contribution = c.mul(&eff, &rate_v);
    let contribution = c.money(&contribution);
    let emp = part.emp.id;
    let prev = c.amount("prevEsv", part.prev.esv, || {
        Source::register(TAXES)
            .filter("employee", emp)
            .filter("tax", "esv")
            .filter("actionPeriod", action)
    });
    let esv = c.sub_nonzero(&contribution, &prev);
    let eff_a = eff.amount();
    EsvLine {
        employee: part.emp.id,
        action,
        base: part.base,
        total_base: eff_a,
        base_delta: eff_a - part.prev.eff,
        rate: rates.esv_percent_for(part.disabled),
        esv: esv.amount(),
        min_applied: false,
        max_applied: eff_a < accrued && accrued + fixed.sums.base > rates.max_base,
        accrued,
        min_add: Amount::ZERO,
        diia: false,
        trace: c.finish(rule::GPH_FEE, &esv),
    }
}

/// Fills the row of works from the contract: the subject, 1 × the price of the contract. It does so
/// only while the act has no works with an amount, a price or a name, so what the accountant typed
/// stays. A contract without a price gives nothing (the fee is by the tariff of each act).
fn works_from_contract(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let w = WorkLine::F;
    // An act of a break alone has no works.
    let typed = !doc.rows(breaks::BREAKS.name()).is_empty()
        || doc
            .rows(WORKS.name())
            .iter()
            .any(|r| !r.blank_at(w.name) || !r.blank_at(w.amount) || !r.blank_at(w.price));
    if typed {
        return Ok(());
    }
    let Some(contract) = contract_of(ctx, doc)? else {
        return Ok(());
    };
    let card = contract_data(&contract)?;
    let Some(price) = card.price.filter(|p| p.is_positive()) else {
        return Ok(());
    };
    let name = match card.subject.as_deref().map(str::trim) {
        Some(subject) if !subject.is_empty() => subject.to_string(),
        _ => format!("Роботи (послуги) за договором «{}»", contract.name),
    };
    let mut row = Row::new();
    row.write(w.name, name);
    row.write(w.qty, Exact::new(Decimal::ONE));
    row.write(w.price, Exact::new(price.decimal()));
    row.write(w.amount, price);
    doc.tables.insert(WORKS.name().into(), vec![row]);
    Ok(())
}

fn compute(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let f = GphActHeader::F;
    let h = &mut doc.header;
    h.unset(f.amount);
    h.unset(f.break_pay);
    h.unset(f.pdfo);
    h.unset(f.pdfo_rate_percent);
    h.unset(f.diia_preferential);
    h.unset(f.military_levy);
    h.unset(f.pdfo_advance);
    h.unset(f.military_levy_advance);
    h.unset(f.net_advance);
    h.unset(f.esv);
    h.unset(f.to_pay);
    doc.tables.insert(T_ACCRUALS.into(), Vec::new());
    doc.tables.insert(T_ESV.into(), Vec::new());
    doc.tables.insert(T_TAXES.into(), Vec::new());
    let w = WorkLine::F;
    // A row's amount is derived from the quantity and the price ([`derive_work_amount`]); a blank
    // amount in a row of the works is zero.
    let mut total = Amount::ZERO;
    for r in doc.rows(WORKS.name()) {
        total += r.read_or_default(w.amount)?;
    }
    // The pay for the breaks is not a part of the fee: its own rate, no ESV.
    let break_pay = breaks::total(doc)?;
    doc.totals.write(GphActTotals::F.total, total + break_pay);
    doc.header.write(f.amount, total);
    if !break_pay.is_zero() {
        doc.header.write(f.break_pay, break_pay);
    }
    let contract = contract_of(ctx, doc)?;
    let gig = match &contract {
        Some(c) => contract_kind(c)? == Some(GphContractKind::Gig),
        None => false,
    };
    let employee = match &contract {
        Some(c) => contract_data(c)?.employee.map(|e| e.id()),
        None => None,
    };
    let (Some(employee), Some(from), Some(to)) = (
        employee,
        doc.header.read(f.period_from)?,
        doc.header.read(f.period_to)?,
    ) else {
        return Ok(());
    };
    doc.header.write(f.employee, Ref::new(employee));
    if to < from || total.is_negative() || !(total + break_pay).is_positive() {
        return Ok(());
    }
    let kinds = Kinds::load(ctx)?;
    // A gig contract uses the same act with its own accrual kind.
    let kind = kinds.by_code(if gig {
        kind_codes::GIG_FEE
    } else {
        kind_codes::GPH_FEE
    })?;
    let note = if gig {
        format!("Винагорода за гіг-контрактом, акт {}", doc.number)
    } else {
        format!(
            "Винагорода за цивільно-правовим договором, акт {}",
            doc.number
        )
    };
    let ex = ctx.explain();
    let parts = if total.is_positive() {
        month_parts_t(total, from, to, ex)
    } else {
        Vec::new()
    };
    let part_traces: Vec<Option<Trace>> = parts.iter().map(|x| x.4.clone()).collect();
    let rows: Vec<AccrualRow> = parts
        .into_iter()
        .map(|(p, f, t, a, _)| {
            let mut r = AccrualRow::new(Ref::new(employee), kind.reference(), p, a);
            r.from = Some(f);
            r.to = Some(t);
            r.days = i64::from(calendar_days(f, t));
            r.source = Some(doc.id);
            r.note = note.clone();
            r
        })
        .collect();
    let month = Period::of(doc.date);
    let rates = Rates::of_month(ctx, &doc.org, month)?;
    let emp = Employee::load(ctx, &employee)?;
    // Дія Сіті: a specialist's gig fee is taxed at 5 % from the month after acquiring the status
    // (ПКУ пп. 170.14¹.1–170.14¹.2); a civil-law fee at 18 % (п. 167.1).
    let preferential = kind.diia_preferential && crate::payroll::queries::diia::is_specialist(&emp);
    // PDFO and military levy from the whole fee, no PSP (абз. 2 пп. 169.2.3 ПКУ)
    let w = withholdings(total, break_pay, &rates, preferential, ex);
    let (pdfo_rate, pdfo, ml) = (w.rate, w.pdfo, w.military_levy);
    // ESV by months of the act period, one maximum base with the person's other income
    let env = Env::load(ctx, doc.org)?;
    let info = PersonInfo::of(ctx, &emp)?;
    let bound = history_bound(doc);
    let none = BTreeSet::new();
    let mut esv_rows = Vec::new();
    let mut esv_total = Amount::ZERO;
    let pool = crate::payroll::queries::diia::esv_pool(&emp);
    let mut esv_traces: Vec<Option<Trace>> = Vec::new();
    // The ESV of every row of «ЄСВ за місяцями дії», for the trace of the header field; the pay for
    // a break is not a base of the contribution (ЗІР 201.04.01 № 43717).
    let mut esv_months: Vec<Amount> = Vec::new();
    for (k, r) in rows.iter().enumerate() {
        let mr = Rates::of_month(ctx, &doc.org, r.action)?;
        let prev = esv_prev(
            &env,
            emp.reference(),
            r.action,
            bound,
            Some(AnyDocRef(doc.id)),
            &none,
        )?;
        // the person's records of the same pool of the Дія Сіті minimum contribution (the wages
        // or the gig fee, `diia_decisions::SEPARATE_GIG_MINIMUM`) and the base of the other one
        let mut fixed_state = EsvFixed::default();
        let mut cross_eff = Amount::ZERO;
        // Whether a labour record of the person qualifies for the minimum in the month (the minimum
        // on wages + fee, `decisions`).
        let mut labour_min = false;
        for other in env.same_person(&emp) {
            let mut p = esv_prev(
                &env,
                other.reference(),
                r.action,
                bound,
                Some(AnyDocRef(doc.id)),
                &none,
            )?;
            if !crate::payroll::queries::diia::is_specialist(other) {
                p.pref_base = Amount::ZERO;
            }
            if crate::payroll::queries::diia::esv_pool(other) == pool {
                fixed_state.add(other, &p);
            } else {
                cross_eff += p.eff;
            }
            if other.employment.is_contractor() {
                continue;
            }
            let tl = Timeline::load(ctx, &doc.org, other)?;
            if tl.employed_any(r.action.first_day(), r.action.last_day()) {
                let person = PersonInfo::of(ctx, other)?;
                if crate::payroll::calc::taxes::esv_minimum_applies(
                    &env, other, &person, &tl, r.action,
                )? {
                    labour_min = true;
                }
            }
        }
        let fixed = fixed_state.sums.eff + cross_eff;
        let part = EsvPart {
            emp: &emp,
            base: r.amount,
            base_own: r.amount,
            own_rows: 1,
            base_interim: Amount::ZERO,
            row: Some(k),
            prev,
            // a civil-law fee never has a minimum base of its own (not the main place of
            // work — п. 12 ч. 1 ст. 1, абз. 3 ч. 5 ст. 8 Закону № 2464-VI); the minimum of a person
            // with a labour record here is that of the record (`decisions::GPH_IN_PERSON_MINIMUM`)
            min_applies: false,
            min_refusal: Some(
                crate::payroll::domain::rules::taxes::reasons::ESV_MIN_NOT_MAIN_PLACE,
            ),
            disabled: info.disabled_on(&emp, r.action.last_day()),
            pref_base: if preferential { r.amount } else { Amount::ZERO },
        };
        // Дія Сіті: the minimum contribution of a specialist (ч. 14¹ ст. 8 Закону № 2464-VI)
        let parts = [part];
        let lines = match mr
            .diia_pdfo_rate
            .and_then(|_| diia_esv_person_month(&parts, r.action, &mr, &fixed_state, cross_eff, ex))
        {
            Some(lines) => lines,
            None if labour_min && decisions::GPH_IN_PERSON_MINIMUM => {
                vec![fee_in_person_minimum(
                    &parts[0],
                    r.action,
                    &mr,
                    &fixed_state,
                    fixed,
                    ex,
                )]
            }
            None => esv_person_month(
                &parts,
                r.action,
                &mr,
                fixed,
                fixed_state.sums.base,
                ex,
                rule::GPH_FEE,
            ),
        };
        for mut line in lines {
            esv_traces.push(line.trace.take());
            esv_months.push(line.esv);
            esv_total += line.esv;
            // Writes every amount into a fresh row.
            let f = GphEsvLine::F;
            let mut e = Row::new();
            e.write(f.employee, Ref::new(line.employee));
            e.write(f.action_period, line.action);
            e.write(f.base, line.base);
            e.write(f.accrued, line.accrued);
            e.write(f.total_base, line.total_base);
            e.write(f.base_delta, line.base_delta);
            if !line.min_add.is_zero() {
                e.write(f.min_add, line.min_add);
            }
            e.write(f.rate_percent, Percent::new(line.rate.value().normalize()));
            e.write(f.esv, line.esv);
            if line.diia {
                e.write(f.note, crate::payroll::queries::diia::ESV_NOTE.to_string());
            }
            esv_rows.push(e);
        }
    }
    let tf = InterimTaxLine::F;
    let mut t = Row::new();
    t.write(tf.employee, Ref::new(employee));
    let income = total + break_pay;
    t.write(tf.accrued, income);
    t.write(tf.pdfo_base, income);
    t.write(tf.pdfo, pdfo);
    t.write(tf.military_levy_base, income);
    t.write(tf.military_levy, ml);
    t.write(tf.to_pay, income - pdfo - ml);
    // ESV on the fee belongs to the contractor's row, like the wage ESV of a payroll: a fee under a
    // civil-law contract is an ESV base (Закон № 2464-VI, п. 1 ч. 1 ст. 7) at 22 % (ст. 8), so the
    // payroll sheet and the payslips show the same ESV as Дт 92 Кт 651.
    t.insert(GphEsvLine::F.esv.name().to_string(), json!(esv_total));
    let mut accrued = rows;
    let break_rows = breaks::accruals(doc, &kinds, Ref::new(employee))?;
    breaks::explain(ex, &break_rows, accrued.len());
    accrued.extend(break_rows.into_iter().map(|(_, r)| r));
    doc.tables.insert(
        T_ACCRUALS.into(),
        accrued.iter().map(AccrualRow::to_row).collect(),
    );
    doc.tables.insert(T_ESV.into(), esv_rows);
    doc.tables.insert(T_TAXES.into(), vec![t]);
    let h = &mut doc.header;
    h.write(f.pdfo, pdfo);
    // Дія Сіті: whether the act is taxed at the preferential rate (for the print form). It is
    // written even when false, because a typed `write` leaves a blank `false` blank, while the
    // generic print shows «Ні».
    h.insert(
        f.diia_preferential.name().to_string(),
        Value::Bool(preferential && rates.diia_pdfo_rate.is_some()),
    );
    // The digits of the percent without trailing zeros, as the act always wrote them.
    h.write(
        f.pdfo_rate_percent,
        Percent::new(pdfo_rate.value().normalize()),
    );
    h.write(f.military_levy, ml);
    h.write(f.esv, esv_total);
    h.write(f.to_pay, income - pdfo - ml);
    // Records what the act takes of the advances paid to the performer before it.
    let taken = advance::allocate(ctx, &doc.org, Ref::new(employee), Some(doc))?.of(&doc.id);
    for (k, field) in ADVANCE_FIELDS.into_iter().enumerate() {
        let v = taken.parts[k];
        if !v.is_zero() {
            doc.header.put(field, v);
            ex.put(|| Subject::field(field), advance_trace(ex, &taken, k));
        }
    }
    for (k, trace) in part_traces.into_iter().enumerate() {
        ex.put(|| Subject::cell(T_ACCRUALS, k, "amount"), trace);
    }
    if !esv_total.is_zero() {
        ex.put(
            || Subject::field(f.esv.name()),
            esv_header_trace(ex, &esv_traces, &esv_months),
        );
    }
    for (k, trace) in esv_traces.into_iter().enumerate() {
        ex.put(|| Subject::cell(T_ESV, k, "esv"), trace);
    }
    w.put(ex);
    Ok(())
}

/// The trace of the header field «ЄСВ», which is the sum of the rows of «ЄСВ за місяцями дії». With
/// one month it is the trace of that row itself (the minimum contribution of a Дія Сіті specialist:
/// 8 647,00 × 22 % = 1 902,34, ч. 14¹ ст. 8 Закону № 2464-VI); with several it is their sum under
/// the rule of the fee (`payroll.gph_fee`), each month being a cell of the table.
fn esv_header_trace(ex: Explain<'_>, rows: &[Option<Trace>], months: &[Amount]) -> Option<Trace> {
    if !ex.is_on() {
        return None;
    }
    if let [only] = rows {
        return only.clone();
    }
    let mut c = ex.calc();
    let items: Vec<Val> = months
        .iter()
        .enumerate()
        .map(|(k, &esv)| {
            c.amount("esvMonth", esv, || {
                Source::field(format!("{T_ESV}/{k}/esv"))
            })
        })
        .collect();
    let total = match items.len() {
        0 => rules::zero_t(&mut c),
        _ => c.sum(&items),
    };
    c.finish(rule::GPH_FEE, &total)
}

/// The header field of the PDFO an advance of the fee withheld before the act ([`advance`]).
pub const ADVANCE_PDFO: &str = GphActHeader::F.pdfo_advance.name();
/// The header field of the military levy an advance of the fee withheld before the act.
pub const ADVANCE_MILITARY_LEVY: &str = GphActHeader::F.military_levy_advance.name();

/// The header field of the net an advance before the act paid ([`advance`]).
pub const ADVANCE_NET: &str = GphActHeader::F.net_advance.name();

/// The fields for what the act takes of the advances, in [`advance::Parts`] order.
pub const ADVANCE_FIELDS: [&str; 3] = [ADVANCE_NET, ADVANCE_PDFO, ADVANCE_MILITARY_LEVY];

/// The trace of the part `k` of what the act takes from the advances (rule
/// `payroll.gph_withholding`): the sum of the parts of the advance rows, one operand per row.
fn advance_trace(ex: Explain<'_>, taken: &advance::Taken, k: usize) -> Option<Trace> {
    if !ex.is_on() {
        return None;
    }
    let mut c = ex.calc();
    let doc_ref = |d: &Document| {
        kernel::trace::DocRef::new(d.id, d.doc_type.clone(), d.number.clone(), d.date)
            .version(d.version)
    };
    let items: Vec<Val> = taken
        .from
        .iter()
        .filter(|(_, _, parts)| !parts[k].is_zero())
        .map(|(p, row, parts)| {
            c.amount("advanceWithheld", parts[k], || {
                let field = ["amount", "pdfo", "militaryLevy"][k];
                Source::document_field(doc_ref(p), format!("payments/{row}/{field}"))
            })
        })
        .collect();
    let v = match items.len() {
        0 => rules::zero_t(&mut c),
        1 => items[0].clone(),
        _ => c.sum(&items),
    };
    let v = c.because(v, crate::payroll::explain::payments::reasons::GPH_ADVANCE);
    c.finish(crate::payroll::explain::payments::GPH_WITHHOLDING, &v)
}

/// PDFO and the military levy of a fee and the net to pay (rule `payroll.gph_withholding`,
/// [`withholdings`]), withheld by the act on its date (ПКУ пп. 168.1.1, 168.1.5).
struct Withholdings {
    /// The PDFO rate: 18 % (п. 167.1), 5 % for the gig fee of a Дія Сіті specialist.
    rate: Percent,
    pdfo: Amount,
    military_levy: Amount,
    /// The traces of `pdfo`, `militaryLevy` and `toPay` (while the recording is on).
    traces: [Option<Trace>; 3],
}

/// The withholdings of the whole fee `total`: `round2(fee × rate)` without the social tax
/// benefit (абз. 2 пп. 169.2.3 ПКУ: not «заробітна плата»), the military levy
/// `round2(fee × rate)` (пп. 1.3 п. 16¹ підрозд. 10 розд. XX), the net `fee − pdfo − levy`. The pay
/// for the annual break `break_pay` ([`breaks`]) is added at the general rate of п. 167.1 also when
/// the fee has the rate of a Дія Сіті resident, and to the base of the levy.
fn withholdings(
    total: Amount,
    break_pay: Amount,
    rates: &Rates,
    preferential: bool,
    ex: Explain<'_>,
) -> Withholdings {
    use crate::payroll::explain::payments::{GPH_WITHHOLDING, reasons};
    let fee = |c: &mut Calc| c.amount("fee", total, || Source::field("amount"));
    let break_v = |c: &mut Calc| c.amount("breakPay", break_pay, || Source::field("breakPay"));
    let mut c = ex.calc();
    let income = fee(&mut c);
    let rate = match preferential
        .then(|| rates.diia_pdfo_rate_t(&mut c, "diiaRate"))
        .flatten()
    {
        Some(r) => c.because(r, reasons::GPH_DIIA_RATE),
        None => rates.pdfo_rate_t(&mut c, "rate"),
    };
    c.note(reasons::GPH_NO_PSP);
    let psp = rules::zero_t(&mut c);
    let pdfo = rules::pdfo_t(&mut c, &income, &psp, &rate);
    let pdfo = if break_pay.is_zero() {
        pdfo
    } else {
        let base = break_v(&mut c);
        let general = rates.pdfo_rate_t(&mut c, "breakRate");
        let general = c.because(general, reasons::GIG_BREAK_RATE);
        let of_break = rules::pdfo_t(&mut c, &base, &psp, &general);
        c.add(&pdfo, &of_break)
    };
    let pdfo_trace = c.finish(GPH_WITHHOLDING, &pdfo);
    let mut c = ex.calc();
    let income = fee(&mut c);
    let income = if break_pay.is_zero() {
        income
    } else {
        let b = break_v(&mut c);
        c.add(&income, &b)
    };
    let levy_rate = rates.military_levy_rate_t(&mut c, "rate");
    let ml = rules::military_levy_t(&mut c, &income, &levy_rate);
    let ml_trace = c.finish(GPH_WITHHOLDING, &ml);
    let mut c = ex.calc();
    let net = fee(&mut c);
    let net = if break_pay.is_zero() {
        net
    } else {
        let b = break_v(&mut c);
        c.add(&net, &b)
    };
    let p = c.amount("pdfo", pdfo.amount(), || Source::field("pdfo"));
    let net = c.sub_nonzero(&net, &p);
    let m = c.amount("militaryLevy", ml.amount(), || {
        Source::field("militaryLevy")
    });
    let net = c.sub_nonzero(&net, &m);
    Withholdings {
        rate: Percent::from_fraction(rate.decimal()),
        pdfo: pdfo.amount(),
        military_levy: ml.amount(),
        traces: [pdfo_trace, ml_trace, c.finish(GPH_WITHHOLDING, &net)],
    }
}

impl Withholdings {
    /// Puts the traces at the header fields and at the row of `taxes`.
    fn put(self, ex: Explain<'_>) {
        for (field, trace) in ["pdfo", "militaryLevy", "toPay"]
            .into_iter()
            .zip(self.traces)
        {
            ex.put(|| Subject::cell(T_TAXES, 0, field), trace.clone());
            ex.put(|| Subject::field(field), trace);
        }
    }
}

/// The advances of the performer changed after the act was saved (an advance entered
/// back-dated, an act of the performer posted or unposted): the books follow at once (the
/// calculator [`crate::payroll::calculators::gph_advance::AdvanceOffset`]), the fields of the act show what it took when saved.
fn advance_changed_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<Option<engine::notice::Notice>> {
    if doc.status != DocStatus::Posted {
        return Ok(None);
    }
    let Some(employee) = doc.header.read(GphActHeader::F.employee)? else {
        return Ok(None);
    };
    let now = advance::allocate_in_books(ctx, &doc.org, employee, None)?.of(&doc.id);
    let stored: advance::Parts = [
        doc.header.get_amount(ADVANCE_NET)?,
        doc.header.get_amount(ADVANCE_PDFO)?,
        doc.header.get_amount(ADVANCE_MILITARY_LEVY)?,
    ];
    if now.parts == stored {
        return Ok(None);
    }
    Ok(Some(engine::notice::Notice::on(
        crate::payroll::rules::notices::PayrollDocNotice::GphActAdvanceChanged,
        FieldError::new(
            ADVANCE_NET,
            format!(
                "Аванси виконавцю змінилися після запису акта: тепер акт зараховує аванс {} грн, ПДФО {} грн і військовий збір {} грн (в акті записано {} / {} / {}). Проводки зарахування вже перераховано; запишіть акт, щоб оновити його поля",
                kernel::format_amount_ua(now.net()),
                kernel::format_amount_ua(now.pdfo()),
                kernel::format_amount_ua(now.military_levy()),
                kernel::format_amount_ua(stored[0]),
                kernel::format_amount_ua(stored[1]),
                kernel::format_amount_ua(stored[2]),
            ),
        ),
    )))
}

engine::typed_document!(GphAct => header = GphActHeader, tables = GphActTables, totals = GphActTotals);

/// The header of the act.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct GphActHeader {
    #[field(
        label = "Договір ЦПД / гіг-контракт",
        choice(
            ChoiceParam::context("@contractActiveOn", ChoiceContextKey::Date)
                .soft()
                .message("Договір ЦПХ «{value}» не діє на дату акта")
        )
    )]
    pub contract: Ref<GphContract>,
    /// The performer: the employee record of the contract.
    #[field(key, party(role = crate::payroll::model::catalogs::gph_contract::CONTRACTOR),
        label = "Виконавець",
        read_only,
        computed,
        hint = "Заповнюється з договору ЦПХ",
        fill_from(Self::F.contract, "employee")
    )]
    pub employee: Option<Ref<kinds::Employee>>,
    #[field(label = "Роботи виконано з", derived(crate::documents::follow::MONTH_START_RULE, &["date"]))]
    pub period_from: NaiveDate,
    #[field(label = "Роботи виконано по", derived(crate::documents::follow::DOCUMENT_DATE_RULE, &["date"]))]
    pub period_to: NaiveDate,
    #[field(
        label = "Сума винагороди",
        read_only,
        hint = "Рахується: сума рядків таблиці «Роботи (послуги)»"
    )]
    pub amount: Option<Amount>,
    /// The pay for the annual break of a gig specialist ([`breaks`]).
    #[field(
        label = "Оплата перерви",
        read_only,
        hint = "Рахується: сума рядків таблиці «Оплата щорічної перерви гіг-спеціаліста»; ПДФО 18 %, без ЄСВ"
    )]
    pub break_pay: Option<Amount>,
    #[field(
        label = "ПДФО",
        read_only,
        hint = "Сума винагороди × ставка; утримується в даті акта (пп. 168.1.1, 168.1.5 ПКУ)"
    )]
    pub pdfo: Option<Amount>,
    /// The rate (18 %, 5 %); the field is a number.
    #[field(
        label = "Ставка ПДФО, %",
        ctor = decimal,
        read_only,
        hint = "Визначається за видом договору і датою: 18 % (п. 167.1 ПКУ); гіг-контракт резидента Дія Сіті — 5 % з місяця, наступного за набуттям статусу (пп. 170.14¹.2 ПКУ)"
    )]
    pub pdfo_rate_percent: Option<Percent>,
    #[field(
        label = "Пільгова ставка ПДФО (Дія Сіті)",
        read_only,
        computed,
        hint = "Визначається за видом договору і статусом резидента Дія Сіті організації"
    )]
    pub diia_preferential: bool,
    #[field(
        label = "Військовий збір",
        read_only,
        hint = "Сума винагороди × ставка збору; утримується в даті акта"
    )]
    pub military_levy: Option<Amount>,
    #[field(
        label = "Виплачено авансом",
        read_only,
        hint = "Аванс виконавцю до акта: виплати за актом платять решту «До виплати»"
    )]
    pub net_advance: Option<Amount>,
    #[field(
        label = "ПДФО, утриманий з авансу",
        read_only,
        hint = "Утримано виплатою авансу до акта (пп. 168.1.2 ПКУ); вдруге не утримується"
    )]
    pub pdfo_advance: Option<Amount>,
    #[field(
        label = "Військовий збір, утриманий з авансу",
        read_only,
        hint = "Утримано виплатою авансу до акта; вдруге не утримується"
    )]
    pub military_levy_advance: Option<Amount>,
    #[field(
        label = "ЄСВ",
        read_only,
        hint = "Рахується за місяцями дії: таблиця «ЄСВ за місяцями дії»"
    )]
    pub esv: Option<Amount>,
    #[field(
        label = "До виплати",
        read_only,
        hint = "Рахується: сума винагороди й оплати перерви мінус ПДФО і військовий збір"
    )]
    pub to_pay: Option<Amount>,
}

/// The rule code of the derived «Сума» of a works row ([`derive_work_amount`]).
pub(crate) const WORK_AMOUNT_RULE: &str = "payroll.gphWorkAmount";

/// The derived «Сума» of a row of the works: the quantity × the price, until the
/// accountant enters the amount of the act himself (a lump sum of the contract).
pub(crate) fn derive_work_amount(
    _ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    let w = WorkLine::F;
    let Some(row) = scope.row else {
        return Ok(None);
    };
    // saturate: a malformed quantity or price in a draft derives nothing; the row check reports it
    let (Ok(Some(q)), Ok(Some(price))) = (row.read(w.qty), row.read(w.price)) else {
        return Ok(None);
    };
    Ok(Some(engine::typed::FieldValue::write_value(&Amount::new(
        (q * price).decimal(),
    ))))
}

/// A row of «Роботи (послуги)».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WorkLine {
    #[field(label = "Найменування робіт (послуг)")]
    pub name: String,
    #[field(label = "Од. вим.")]
    pub unit: Option<String>,
    /// A number as the act has it (not a quantity of stock).
    #[field(label = "Кількість")]
    pub qty: Option<Exact>,
    #[field(label = "Ціна")]
    pub price: Option<Exact>,
    #[field(label = "Сума", derived("payroll.gphWorkAmount", &["qty", "price"]))]
    pub amount: Amount,
}

/// A row of «ЄСВ за місяцями дії» of the act.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct GphEsvLine {
    #[field(party(role = crate::payroll::model::catalogs::gph_contract::CONTRACTOR), label = "Працівник", read_only)]
    pub employee: Option<Ref<kinds::Employee>>,
    #[field(label = "Період дії", read_only)]
    pub action_period: Option<Period>,
    #[field(label = "Нараховано за місяць дії", read_only, default)]
    pub base: Amount,
    #[field(label = "База ЄСВ за місяць", read_only, default)]
    pub total_base: Amount,
    #[field(label = "Ставка, %", ctor = decimal, read_only)]
    pub rate_percent: Option<Percent>,
    #[field(label = "ЄСВ", read_only, default)]
    pub esv: Amount,
    #[field(label = "Примітка", read_only)]
    pub note: Option<String>,
    /// The total accrued for the month of action, the increment of the base by the act and the
    /// difference up to the minimum wage: kept for the payroll, not shown as columns of the form.
    #[field(no_meta, default)]
    pub accrued: Amount,
    #[field(no_meta, default)]
    pub base_delta: Amount,
    #[field(no_meta, default)]
    pub min_add: Amount,
}

/// The table parts of the act. The accruals and the withholdings are those of the separate accrual
/// documents ([`crate::payroll::documents::interim`]).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct GphActTables {
    #[table(label = "Роботи (послуги)")]
    pub works: Vec<WorkLine>,
    /// The annual break of a gig specialist paid apart from the fee ([`breaks`]).
    #[table(label = "Оплата щорічної перерви гіг-спеціаліста")]
    pub breaks: Vec<breaks::BreakLine>,
    #[table(label = "Нарахування")]
    pub accruals: Vec<crate::payroll::documents::interim::InterimAccrualLine>,
    #[table(label = "Утримання при виплаті")]
    pub taxes: Vec<crate::payroll::documents::interim::InterimTaxLine>,
    #[table(label = "ЄСВ за місяцями дії")]
    pub esv: Vec<GphEsvLine>,
}

/// The totals of the act.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct GphActTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

/// The works of the act.
pub const WORKS: TableId<WorkLine, GphActTables> = GphActTables::F.works;
/// The act's ESV by months of action.
pub const ESV_ROWS: TableId<GphEsvLine, GphActTables> = GphActTables::F.esv;

/// «Акт приймання-передачі виконаних робіт (наданих послуг)».
pub struct GphActType;

impl DocumentType for GphActType {
    fn meta(&self) -> DocumentTypeMeta {
        let f = GphActHeader::F;
        DocumentTypeMeta::of(
            GPH_ACT,
            // The same document accepts works under a civil-law contract and under a gig contract
            // (Закон № 1667-IX ст. 1 ч. 1 п. 1).
            "Акт виконаних робіт (ЦПД, гіг-контракт)",
            "Акти виконаних робіт (ЦПД, гіг-контракт)",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&[ACCRUALS, TAXES, SETTLEMENTS])
        .number_prefix("АЦ-")
        .printable()
        .header_of::<GphActHeader>()
        // groups; the contract and the contractor are the act itself
        .facet("Строки", &[f.period_from.name(), f.period_to.name()])
        .facet(
            "Сума",
            &[f.amount.name(), f.break_pay.name(), f.to_pay.name()],
        )
        .facet(
            "Податки",
            &[
                f.pdfo.name(),
                f.pdfo_rate_percent.name(),
                f.diia_preferential.name(),
                f.military_levy.name(),
                ADVANCE_NET,
                ADVANCE_PDFO,
                ADVANCE_MILITARY_LEVY,
                f.esv.name(),
            ],
        )
        .table(TableMeta::of(WORKS, WORKS.label()))
        .table(TableMeta::of(breaks::BREAKS, breaks::BREAKS.label()))
        .table(crate::payroll::documents::interim::accruals_table())
        .table(crate::payroll::documents::interim::taxes_table(
            f.employee.name(),
        ))
        .table(TableMeta::of(ESV_ROWS, ESV_ROWS.label()))
    }

    fn new_draft(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _b: Option<&Document>,
    ) -> Result<()> {
        let f = GphActHeader::F;
        let p = Period::of(doc.date);
        doc.header.write(f.period_from, p.first_day());
        doc.header.write(f.period_to, doc.date);
        Ok(())
    }

    /// The period of the works follows the date of the act until the accountant sets it
    /// (`crate::documents::follow`). Choosing a contract in an act without works adds a row with
    /// the contract's subject at its price.
    fn fields_changed(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        changed: &[String],
    ) -> Result<()> {
        if changed.iter().any(|c| c == GphActHeader::F.contract.name()) {
            works_from_contract(ctx, doc)?;
        }
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        compute(ctx, doc)
    }

    /// Дія Сіті: the annual limit of 240 000 € (ПКУ пп. 170.14¹.3) only raises a warning. The limit
    /// of the year and the advances read other documents, so these are warnings of the posting, not
    /// of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        let kinds = Kinds::load(ctx)?;
        let rows: Vec<(Id, Amount)> =
            crate::payroll::calc::accrual_rows(doc, Period::of(doc.date))?
                .iter()
                .filter(|r| kinds.get(&r.kind).is_some_and(|k| k.diia_preferential))
                .map(|r| (r.employee, r.amount))
                .collect();
        out.notices(crate::payroll::queries::diia::limit::limit_warnings(
            ctx,
            doc,
            Period::of(doc.date),
            &rows,
            "amount",
        )?);
        out.notices(advance_changed_warning(ctx, doc)?);
        out.notices(breaks::notices(ctx, doc)?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let contract = contract_of(ctx, doc)?.ok_or_else(|| {
            Error::field(GphActHeader::F.contract.name(), "Не заповнено договір ЦПХ")
        })?;
        let gig = contract_kind(&contract)? == Some(GphContractKind::Gig);
        let cd = contract_data(&contract)?;
        let kinds = Kinds::load(ctx)?;
        let chart = ctx.chart()?;
        let month = Period::of(doc.date);
        let policy = PayrollPolicy::for_org(ctx, &doc.org, doc.date)?;
        let rows = crate::payroll::calc::accrual_rows(doc, month)?;
        let mut set = MovementSet::new();
        let employee = doc.header.read_req(GphActHeader::F.employee)?.id();
        let emp = Employee::load(ctx, &employee)?;
        // The fee's division is the person's division on the date of the act (a person not on the
        // staff has the card as the only version).
        let division = Timeline::load(ctx, &doc.org, &emp)?
            .dims_on(&emp, doc.date)
            .into_value()
            .division;
        // The cost address of the contract: the account, the item, the types of R.
        let address = cd.expense.as_ref();
        let account = address.map_or_else(
            || acc::ADMINISTRATIVE_EXPENSES.code().to_string(),
            |a| a.account.code().to_string(),
        );
        let item = match address.and_then(|a| a.analytics.get(engine::kinds::ExpenseItem::CODE)) {
            Some(i) => i,
            None => seeded(ctx, engine::kinds::ExpenseItem::CODE, GPH_EXPENSE_ITEM)?,
        };
        let dims = address.map_or_else(engine::analytics::Analytics::new, |a| {
            crate::hr::wage_dims_of(&a.analytics)
        });
        let credit = policy.gph_settlement_account.code().to_string();
        // registers: payroll_accruals by months of the act
        for r in &rows {
            let k = kinds.require(&r.kind)?;
            let record = AccrualMove {
                employee: Ref::new(employee),
                kind: Ref::new(k.id),
                action_period: r.action,
                amount: r.amount.abs(),
                days: r.days.abs(),
                bonus_from: None,
                bonus_to: None,
                esv_period: None,
            };
            set.movement(record.signed(r.amount.is_negative()));
        }
        // saturate: a field of the document or of its row: a blank or malformed value reads as not entered; the typed check of the document reports a malformed one
        let fee_total = doc.header.read(GphActHeader::F.amount)?.unwrap_or_default();
        let break_pay = breaks::total(doc)?;
        let total = fee_total + break_pay;
        let cr = SubValues {
            employee: Some(employee),
            counterparty: cd.counterparty.map(|c| c.id()),
            ..Default::default()
        };
        if credit == engine::acc::OTHER_CREDITORS.code() && cr.counterparty.is_none() {
            return Err(Error::field(
                GphActHeader::F.contract.name(),
                "Облікова політика відносить винагороду за ЦПХ на рахунок 685: заповніть контрагента в договорі",
            ));
        }
        // Кт 663 raises the debt to the performer in `payroll.settlements`. Кт 685 is the
        // settlement with the counterparty of the contract, which the register does not keep.
        let fee_entry = entry(
            &chart,
            &account,
            &SubValues {
                expense_item: Some(item),
                employee: Some(employee),
                division,
                dims: dims.clone(),
                ..Default::default()
            },
            &credit,
            &cr,
            fee_total,
            format!(
                "{} № {}, акт {}: {}",
                if gig {
                    "Винагорода за гіг-контрактом"
                } else {
                    "Винагорода за цивільно-правовим договором"
                },
                // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form shows it
                cd.number.clone().unwrap_or_default(),
                doc.number,
                emp.name
            ),
        )?;
        // The scheme «Класи 8 і 9»: the account of the costs of a civil-law contract is the choice
        // of the policy, whatever the settlement account 663 / 685 is (811 — Інструкція № 5
        // п. 2.1.8; НП(С)БО 16 п. 23, 26 name no element). The fee of a gig contract keeps the
        // account by the settlement account: 663 — 811, 685 — 84 (unverified).
        let fee_entry = if gig {
            fee_entry
        } else {
            fee_entry.element(policy.gph_cost_account.element())
        };
        if fee_total.is_positive() {
            crate::payroll::registers::payroll_settlements::push(&mut set, &chart, fee_entry);
        }
        if break_pay.is_positive() {
            crate::payroll::registers::payroll_settlements::push(
                &mut set,
                &chart,
                entry(
                    &chart,
                    &account,
                    &SubValues {
                        expense_item: Some(item),
                        employee: Some(employee),
                        division,
                        dims: dims.clone(),
                        ..Default::default()
                    },
                    &credit,
                    &cr,
                    break_pay,
                    format!(
                        "Оплата щорічної перерви за гіг-контрактом № {}, акт {}: {}",
                        // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form shows it
                        cd.number.clone().unwrap_or_default(),
                        doc.number,
                        emp.name
                    ),
                )?,
            );
        }
        let esv_item = seeded(ctx, engine::kinds::ExpenseItem::CODE, "esv")?;
        // The ЄСВ and the account of its settlements from the card of the tax.
        let esv_tax = engine::core_catalogs::require_tax_settlement(ctx, tax::ESV_ITEM)?;
        let tax_esv = esv_tax.id();
        let ef = GphEsvLine::F;
        for (j, e) in doc.table_draft(ESV_ROWS).strict()?.into_iter().enumerate() {
            // saturate: an open end (no «по» date) is treated as the date it is compared with
            let action = e.action_period.unwrap_or(month);
            // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form shows it
            let esv = e.esv.unwrap_or_default();
            // The entry is the ESV of the month of action (`esv/<j>/esv`, `explains`).
            let esv_cell =
                crate::payroll::documents::posting::cell_of(doc, T_ESV, j, ef.esv.name(), esv)?;
            set.entry(crate::payroll::documents::posting::explained(
                entry(
                    &chart,
                    &account,
                    &SubValues {
                        expense_item: Some(esv_item),
                        division,
                        dims: dims.clone(),
                        ..Default::default()
                    },
                    esv_tax.account(),
                    &SubValues {
                        tax: Some(tax_esv),
                        ..Default::default()
                    },
                    esv,
                    if e.note.is_none() {
                        format!(
                            "ЄСВ {}% з винагороди за ЦПХ за {}: {}",
                            e.rate_percent
                                .map(|r| r.value().normalize().to_string())
                                // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form shows it
                                .unwrap_or_default(),
                            action.label_ua(),
                            emp.name
                        )
                    } else {
                        format!(
                            "ЄСВ — мінімальний страховий внесок спеціаліста Дія Сіті за {}: {}",
                            action.label_ua(),
                            emp.name
                        )
                    },
                )?,
                esv_cell.as_ref(),
            ));
            for m in tax_movements(
                employee,
                PayrollTax::Esv,
                action,
                // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form shows it
                e.base_delta.unwrap_or_default(),
                esv,
            ) {
                set.movement(m);
            }
        }
        // PDFO and military levy of the month of accrual: the register — the tax of the act (4ДФ
        // графи 4а / 5а); the entries — the withholding on the date of the act (ПКУ пп.
        // 168.1.1, 168.1.5; ВЗ — пп. 1.4 п. 16¹ підрозд. 10 розд. XX; Інструкція № 291 рах. 64),
        // — of the whole fee; what an advance before the act already withheld the calculator
        // [`crate::payroll::calculators::gph_advance::AdvanceOffset`] books back on behalf of the act
        let (pdfo, ml) = (
            // saturate: a field of the document or of its row: a blank or malformed value reads as not entered; the typed check of the document reports a malformed one
            doc.header.read(GphActHeader::F.pdfo)?.unwrap_or_default(),
            doc.header
                .read(GphActHeader::F.military_levy)?
                // saturate: a field of the document or of its row: a blank or malformed value reads as not entered; the typed check of the document reports a malformed one
                .unwrap_or_default(),
        );
        // Uses ознака 102: дохід за цивільно-правовим договором і винагорода за гіг-контрактом (the
        // register keeps the parts by income feature).
        for (code, amount) in [(PayrollTax::Pdfo, pdfo), (PayrollTax::MilitaryLevy, ml)] {
            for m in crate::payroll::documents::posting::feature_tax_movements(
                employee,
                code,
                month,
                Some(crate::payroll::model::income_feature::IncomeFeature::CIVIL_FEE),
                total,
                amount,
            ) {
                set.movement(m);
            }
        }
        let fee = if gig {
            "винагороди за гіг-контрактом"
        } else {
            "винагороди за договором ЦПХ"
        };
        for (field, tax_code, label) in [
            ("pdfo", tax::PDFO_ITEM, "ПДФО"),
            ("militaryLevy", tax::MILITARY_LEVY_ITEM, "Військовий збір"),
        ] {
            let withheld = doc.header.get_amount(field)?;
            if !withheld.is_positive() {
                continue;
            }
            // The settlement account comes from the card of the tax.
            let settlement = engine::core_catalogs::require_tax_settlement(ctx, tax_code)?;
            // The entry is the tax of the act (`taxes/0/<field>`, `explains`).
            let cell =
                crate::payroll::documents::posting::cell_of(doc, T_TAXES, 0, field, withheld)?;
            crate::payroll::registers::payroll_settlements::push(
                &mut set,
                &chart,
                crate::payroll::documents::posting::explained(
                    entry(
                        &chart,
                        &credit,
                        &cr,
                        settlement.account(),
                        &SubValues {
                            tax: Some(settlement.id()),
                            ..Default::default()
                        },
                        withheld,
                        format!(
                            "{label} з {fee} № {}, акт {}: {}",
                            // saturate: an optional value not entered: none (0 / empty) is its meaning, as the form shows it
                            cd.number.clone().unwrap_or_default(),
                            doc.number,
                            emp.name
                        ),
                    )?,
                    cell.as_ref(),
                ),
            );
        }
        Ok(set)
    }
}

/// Invariants of the act (`engine::typed::DocInvariants`): the period of the works is within the
/// contract and ends no later than the date of the act, the contract belongs to the organization,
/// and the works have positive amounts; then the stored taxes and ESV must match the current state.
/// The act is read as a draft: a malformed period, contract or amount of a work is reported as that
/// field's error and stops the document's own checks.
impl DocInvariants for GphAct {
    type Reading = DocDraft<GphAct>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, amount) = (GphActHeader::F, WorkLine::F.amount);
        doc.strict_fields(
            &[
                h.period_from.erased(),
                h.period_to.erased(),
                h.contract.erased(),
            ],
            &[WORKS.column(amount)],
        )?;
        let (from, to) = (doc.header.period_from, doc.header.period_to);
        if let (Some(f), Some(t)) = (from, to)
            && t < f
        {
            errors.push(
                h.period_to
                    .error("Період робіт закінчується раніше, ніж починається"),
            );
        }
        if let Some(t) = to
            && t > doc.doc.date
        {
            errors.push(h.period_to.error(
                "Акт складається після виконання робіт: дата документа не може бути ранішою за кінець періоду робіт",
            ));
        }
        let mut contract_draft = None;
        match contract_card(ctx, doc.header.contract)? {
            None => {
                if doc.header.contract.is_some() {
                    errors.push(h.contract.error("Договір ЦПХ не знайдено"));
                }
            }
            Some(c) => {
                if c.org != Some(doc.doc.org) {
                    errors.push(h.contract.error("Договір належить іншій організації"));
                }
                let cd = contract_data(&c)?;
                if let (Some(f), Some(t), Some(cf), Some(ct)) = (from, to, cd.from, cd.to)
                    && (f < cf || t > ct)
                {
                    errors.push(h.period_from.error(format!(
                        "Період робіт має бути в межах строку договору ({}–{})",
                        kernel::format_date_ua(cf),
                        kernel::format_date_ua(ct)
                    )));
                }
                contract_draft = Some(cd);
            }
        }
        if doc.tables.works.is_empty() && doc.tables.breaks.is_empty() {
            errors.push(FieldError::new(
                WORKS.name(),
                "Додайте виконані роботи (послуги)",
            ));
        }
        breaks::check(&doc.tables.breaks, contract_draft.as_ref(), errors);
        for (i, r) in doc.tables.works.iter().enumerate() {
            if !r.amount.is_some_and(|a| a.is_positive()) {
                errors.push(WORKS.row_error(i, amount, "сума має бути більшою за нуль"));
            }
        }
        Error::check(std::mem::take(errors))?;
        let mut fresh = doc.doc.clone();
        compute(ctx, &mut fresh)?;
        if fresh.tables.get(T_ESV) != doc.doc.tables.get(T_ESV)
            || fresh.tables.get(T_TAXES) != doc.doc.tables.get(T_TAXES)
        {
            return Err(Error::business(
                "Податки в акті не відповідають сумі або іншим документам. Перерахуйте документ і запишіть його.",
            ));
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    // Derives the amount of a row of the works.
    m.derive_rule(
        WORK_AMOUNT_RULE,
        engine::meta::derived::or_gone(derive_work_amount),
    );
    m.derive_rule(
        breaks::BREAK_DAYS_RULE,
        engine::meta::derived::or_gone(breaks::derive_break_days),
    );
    m.document(GphActType)
        .place("payroll", 25)
        .print(print::gph_act::GphActForm)
        .typed::<GphAct>()
        .invariants();
    m.calculator(crate::payroll::calculators::gph_advance::AdvanceOffset);
}
