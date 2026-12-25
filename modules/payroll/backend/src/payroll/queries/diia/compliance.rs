//! A month's requirements of ст. 5 Закону № 1667-IX: an average monthly pay of the specialists of
//! at least the equivalent of 1 200 € (by the rule of `diia_decisions::AVG_PAY_RULE`) and at least
//! 9 specialists by the daily average; also the manual records of Мінцифри and whether the computed
//! state is outdated.

use std::collections::{BTreeMap, HashMap};

use crate::payroll::model::norms as keys;
use chrono::NaiveDate;
use engine::info::InfoSource;
use engine::prelude::*;
use kernel::{AvgHeadcount, CurAmount, Days, FxRate};

use crate::domain::count::Tally;
use crate::hr::{Employee, EmploymentType};
use crate::payroll::domain::diia_decisions;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::catalogs::accrual_kind::standard::ADDED_KINDS;
use crate::payroll::queries::diia::{EUR, PersonPay, is_specialist, preferential_pay};
use crate::payroll::registers::diia_city_compliance::{COMPLIANCE, def as compliance_def};
use crate::payroll::registers::diia_city_surcharge::SURCHARGES;
use crate::payroll::registers::diia_city_tax_debt::{TAX_DEBT, def as tax_debt_def};
use crate::payroll::registers::info_mark;

/// The code of the closing step «Перевірка вимог Дія Сіті», which writes [`COMPLIANCE`] and
/// [`SURCHARGES`].
pub const DIIA_CITY_CHECK: &str = "payroll.diia_city_check";

/// A person's surcharges in a month: `(PDFO, ESV, ordinary ESV base)` ([`month_surcharges`]).
pub type PersonSurcharge = (Amount, Amount, Option<Amount>);

/// Surcharges of a month that does not comply, by person ([`Employee::person_key`]), written by the
/// step `payroll.diia_city_check` to the register [`SURCHARGES`]:
/// `(PDFO, ESV, ordinary ESV base of the specialist records)`. The ESV is negative for a storno.
/// The base is that of ч. 5 ст. 8 with the top-up to the minimum wage; it is `None` if the person
/// has no ESV surcharge, because the step writes the base of every person who has one. Empty for a
/// month that complies and before the step has run.
pub fn month_surcharges(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
) -> Result<BTreeMap<String, PersonSurcharge>> {
    let mut out = BTreeMap::new();
    let Some(rec) = ctx
        .slice_last(SURCHARGES, Some(org), p.first_day(), &[])?
        .filter(|r| r.period == p.first_day() && r.recorder.is_some())
    else {
        return Ok(out);
    };
    let amount = |v: &Value, k: &str| -> Result<Amount> {
        Ok(match v.get(k) {
            Some(x) if !x.is_null() => serde_json::from_value(x.clone())?,
            _ => Amount::ZERO,
        })
    };
    for p in rec
        .value
        .get("persons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(emp) = p
            .get("employee")
            .cloned()
            .map(serde_json::from_value::<Id>)
            .transpose()?
        else {
            continue;
        };
        let key = Employee::load(ctx, &emp)?.person_key();
        let e = out.entry(key).or_insert((Amount::ZERO, Amount::ZERO, None));
        e.0 += amount(p, "surcharge")?;
        e.1 += amount(p, "esvSurcharge")?;
        if p.get("esvBase").is_some_and(|v| !v.is_null()) {
            // saturate: a missing key or an empty list adds nothing, so the total is zero
            e.2 = Some(e.2.unwrap_or(Amount::ZERO) + amount(p, "esvBase")?);
        }
    }
    Ok(out)
}

/// Whether the result of the step `payroll.diia_city_check` for month `p` (its computed records of
/// [`COMPLIANCE`] and [`SURCHARGES`]) no longer matches the books: a document of the month was
/// posted, changed or unposted after the closing, or a card the step read changed. As with the
/// outdated taxes of a payroll document (`payroll_taxes_outdated`), the result is not used until
/// the month is closed again: the closing marks the month «потребує перезакриття» and recomputes
/// the step. A manual record (data of Мінцифри) is not checked.
///
/// **The record is as current as the closed month**: the closing of the month writes the records,
/// and it tells from the marks «змінено з дати» that no GL entry, register movement or other input
/// of the closing up to the end of the month has changed since
/// (`engine::closing::step_result_current`, a few rows; a release that adds or corrects another
/// step changes nothing here). The closing's fingerprint does not see what else the step reads: the employee cards
/// (the employment type, because a civil-law contract is not a specialist) and the accrual kind
/// cards (which pay is preferential). So the step writes the digest of the month's cards into its
/// record ([`CARDS_DIGEST`], the rule is [`month_cards`]: the employees and gig contracts that
/// concern the month, and the accrual kinds). The current digest is taken by the same rule: a card
/// of the month created, changed or removed after the closing changes it, and an employee hired
/// later does not belong to the month. A closed, current month with the same digest is current.
/// Anything else (a month that needs reclosing or is open again, another digest, a record without
/// one) is outdated and is **never recomputed here**: recomputing the step (2,7 s on
/// `demo_it_diia`) belongs to the closing.
pub fn computed_outdated(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<bool> {
    let of_month = |code: &str| -> Result<Option<Value>> {
        Ok(ctx
            .slice_last(code, Some(org), p.first_day(), &[])?
            .filter(|r| r.period == p.first_day() && r.recorder.is_some())
            .map(|r| r.value))
    };
    let computed = of_month(COMPLIANCE)?;
    let surcharges = of_month(SURCHARGES)?;
    if computed.is_none() && surcharges.is_none() {
        return Ok(false);
    }
    let stored_digest = computed
        .iter()
        .chain(surcharges.iter())
        .find_map(|v| v.get(CARDS_DIGEST).and_then(Value::as_str));
    let Some(stored) = stored_digest else {
        return Ok(true);
    };
    if !engine::closing::step_result_current(ctx, org, p, DIIA_CITY_CHECK)? {
        return Ok(true);
    }
    let employees = ctx.catalog_items(engine::people::EMPLOYEE, Some(org))?;
    Ok(month_cards(ctx, org, p, &employees, &Kinds::items(ctx)?)?.digest != stored)
}

/// In the records of [`COMPLIANCE`] and [`SURCHARGES`]: the key of the digest ([`digest_of`]) of
/// the cards that the step «Перевірка вимог Дія Сіті» read.
pub const CARDS_DIGEST: &str = "cardsDigest";

/// The key of the codes of the cards of the month ([`month_cards`]), beside [`CARDS_DIGEST`].
pub const CARDS_READ: &str = "cardsRead";

/// The cards, besides the documents, that concern month `p`. The step «Перевірка вимог Дія Сіті»,
/// which writes their digest, and [`computed_outdated`], which computes it again, follow this one
/// rule. The cards are:
/// * the employees of `org` whom the dates of their card put in the month (hired by the card, that
///   is without an order (`card_hire_applies`), on or before its last day, and not dismissed by it
///   before its first day) or whom a personnel record (`payroll.hr`) dated up to its end concerns.
///   Their type of employment and the other data the step reads decide the specialists and the
///   preferential pay of the month;
/// * the gig contracts (`payroll.gph_contract`, kind GIG) whose term meets the month, and the cards
///   of the gig specialists they name. These are the gig specialists of the headcount (Закон
///   № 1667-IX, ст. 5 ч. 1 п. 3);
/// * the accrual kinds (they say which pay is preferential), without the kinds the program added
///   later while their cards are as it seeded them ([`ADDED_KINDS`]): the upgrade that seeds them
///   changes nothing in the closed months.
///
/// The card of a person taken on later than the month is not part of it. If a card of the month is
/// created, changed or removed after the closing, the set or the digest changes: the digest has
/// each card's code, version (it grows with every save) and deletion mark. It is a 64-bit FNV-1a
/// over the sorted lines. It only detects a change and protects nothing: a collision would just
/// make [`computed_outdated`] trust a stale record, with a chance of 2⁻⁶⁴ per change of the cards.
fn month_cards(
    ctx: &dyn PostingReads,
    org: &Id,
    p: Period,
    employees: &[CatalogItem],
    kinds: &[CatalogItem],
) -> Result<CardsRead> {
    let (first, last) = (p.first_day(), p.last_day());
    let history = ctx.info_history(crate::hr::HR_REGISTER, Some(org), &[])?;
    let by_order: std::collections::BTreeSet<&str> = history
        .iter()
        .filter(|r| r.period <= last)
        .filter_map(|r| r.dims[0].as_deref())
        .collect();
    let gig = gig_contracts(ctx, org, first, last)?;
    // A gig specialist named in a contract of the month counts by the data of the card (the type of
    // employment, the person), whatever the card's dates are.
    let by_contract: std::collections::BTreeSet<Id> = gig.iter().map(|g| g.employee).collect();
    let contracts: Vec<CatalogItem> = gig.into_iter().map(|g| g.item).collect();
    let mut of_month: Vec<CatalogItem> = Vec::new();
    for item in employees {
        let id = item.id.to_string();
        if by_order.contains(id.as_str()) || by_contract.contains(&item.id) {
            of_month.push(item.clone());
            continue;
        }
        // No record concerns the month, so look at the employment that the card stands for: its
        // hire and dismissal dates, taken through the timeline (`card_hire_applies`).
        let e = Employee::from_item(item)?;
        let records = history
            .iter()
            .filter(|r| r.dims[0].as_deref() == Some(id.as_str()))
            .collect();
        if crate::hr::Timeline::of_records(&e, records, None)?.employed_any(first, last) {
            of_month.push(item.clone());
        }
    }
    let kinds: Vec<CatalogItem> = kinds
        .iter()
        .filter(|k| {
            let as_seeded = k.version == 1 && !k.deletion_mark;
            !(as_seeded && ADDED_KINDS.contains(&k.code.as_str()))
        })
        .cloned()
        .collect();
    let codes = of_month
        .iter()
        .map(|c| format!("e {}", c.code))
        .chain(contracts.iter().map(|c| format!("c {}", c.code)))
        .collect();
    Ok(CardsRead {
        digest: digest_of(&[("e", &of_month), ("c", &contracts), ("k", &kinds)]),
        codes,
    })
}

/// A gig contract (`payroll.gph_contract`, kind GIG) whose term meets a month ([`gig_contracts`]).
struct GigTerm {
    item: CatalogItem,
    /// The gig specialist.
    employee: Id,
    from: NaiveDate,
    to: NaiveDate,
}

/// The gig contracts of `org` that have both dates and whose term meets `first..=last`. They give
/// the gig specialists of the headcount (Закон № 1667-IX, ст. 5 ч. 1 п. 3), and both
/// [`month_headcount`] and [`month_cards`] read them here. A contract without the contractor or a
/// date (a card from an earlier version) does not count.
fn gig_contracts(
    ctx: &dyn PostingReads,
    org: &Id,
    first: NaiveDate,
    last: NaiveDate,
) -> Result<Vec<GigTerm>> {
    use crate::payroll::model::catalogs::gph_contract::{
        GPH_CONTRACT, GphContractData, GphContractKind,
    };
    if ctx.app().catalog_meta(GPH_CONTRACT).is_none() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for item in ctx.catalog_items(GPH_CONTRACT, Some(org))? {
        if item.is_group {
            continue;
        }
        let card = item.data_draft::<GphContractData>().strict()?;
        if card.kind != Some(GphContractKind::Gig) {
            continue;
        }
        if let (Some(employee), Some(from), Some(to)) = (card.employee, card.from, card.to)
            && from <= last
            && to >= first
        {
            out.push(GigTerm {
                item,
                employee: employee.id(),
                from,
                to,
            });
        }
    }
    Ok(out)
}

/// The digest of the cards read: each card's code, version and deletion mark. It uses the code,
/// which belongs to the card's content and is the same in every database made by the same story,
/// and not the id, which differs.
fn digest_of(groups: &[(&str, &[CatalogItem])]) -> String {
    let mut lines: Vec<String> = Vec::new();
    for (tag, items) in groups {
        for c in items.iter() {
            lines.push(format!(
                "{tag} {} {} {}",
                c.code, c.version, c.deletion_mark
            ));
        }
    }
    lines.sort();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in lines.join("\n").bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The error of a report that would take the outdated surcharges of month `p`
/// ([`computed_outdated`]).
pub fn outdated_error(p: Period) -> Error {
    Error::business(format!(
        "Донарахування Дія Сіті за {} застаріли: документи місяця змінено після кроку закриття «Перевірка вимог Дія Сіті», а донарахування мають відповідати нарахуванням місяця (пп. 170.14¹.5 ПКУ, ч. 14¹ ст. 8 Закону № 2464-VI) — закрийте місяць повторно",
        p.label_ua()
    ))
}

/// The tax debt mark of a month (register [`TAX_DEBT`], `payroll.diiaCityTaxDebt.set`). With it the
/// accountant states, and gives the ground, that in the month the resident had a tax debt of over
/// 10 minimum wages for more than 30 days (п. 10 ч. 2 ст. 5 Закону № 1667-IX).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxDebtMark {
    pub tax_debt: bool,
    pub comment: String,
}

/// The mark of the tax debt of month `p`, if the accountant entered one.
pub fn tax_debt_mark(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    p: Period,
) -> Result<Option<TaxDebtMark>> {
    ctx.slice_last(TAX_DEBT, Some(org), p.first_day(), &[])?
        .filter(|r| r.period == p.first_day())
        .map(|r| {
            // `payroll.diiaCityTaxDebt.set` writes a reason with every mark.
            let Some(comment) = r.value.get("comment").and_then(Value::as_str) else {
                return Err(Error::internal(format!(
                    "«Податковий борг» за {}: запис без підстави",
                    p.label_ua()
                )));
            };
            Ok(TaxDebtMark {
                tax_debt: info_mark(&tax_debt_def(), &r.value, "taxDebt")? == Some(true),
                comment: comment.to_string(),
            })
        })
        .transpose()
}

/// Whether month `p` is marked with the tax debt of п. 10 ч. 2 ст. 5 Закону № 1667-IX.
pub fn has_tax_debt(ctx: &dyn engine::BoundedReads, org: &Id, p: Period) -> Result<bool> {
    Ok(tax_debt_mark(ctx, org, p)?.is_some_and(|m| m.tax_debt))
}

/// The two results of a month of a resident: the requirements of the two laws differ, so
/// do the taxes they govern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthResult {
    /// The resident meets the requirements of п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX (the requirement
    /// of 9 specialists, or the transition period, пп. 170.14¹.6), so the PDFO rate of 5 % stays:
    /// пп. 170.14¹.5 ПКУ names only п. 2, 3 ч. 1.
    pub compliant: bool,
    /// In addition to that, there is no tax debt of п. 10 ч. 2 ст. 5, so the minimum contribution
    /// of ч. 14¹ абз. 1 ст. 8 Закону № 2464-VI stays. Otherwise the ordinary ESV of ч. 5 (ч. 13)
    /// ст. 8 is due.
    pub esv_minimum: bool,
}

impl MonthResult {
    /// The results as the requirement flags give them, before the tax debt mark applies.
    pub fn of(compliant: bool) -> Self {
        MonthResult {
            compliant,
            esv_minimum: compliant,
        }
    }

    /// Applies the month's tax debt mark to the results: a debt takes away the minimum
    /// contribution, but the PDFO rate of 5 % stays.
    pub fn with_tax_debt(self, tax_debt: bool) -> Self {
        MonthResult {
            esv_minimum: self.esv_minimum && !tax_debt,
            ..self
        }
    }
}

/// The results of month `p`, taken from its record of [`COMPLIANCE`] and the tax debt mark
/// ([`has_tax_debt`]). The record is either computed by the step `payroll.diia_city_check`
/// (`compliant`) or manual. A manual record has the requirement flags: a flag that is not set
/// counts as met, and the number of specialists does not count in the transition period. `None` if
/// the month has no record (not checked yet, or before the start of accounting). Every consumer
/// reads the results here: the minimum contribution of the average pay and of the vacation reserve,
/// the outdated check and the signals.
pub fn stored_result(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    p: Period,
    transition: bool,
) -> Result<Option<MonthResult>> {
    let Some(r) = ctx
        .slice_last(COMPLIANCE, Some(org), p.first_day(), &[])?
        .filter(|r| r.period == p.first_day())
    else {
        return Ok(None);
    };
    let flag = |k: &str| compliance_mark(&r.value, k);
    let compliant = match flag("compliant")? {
        Some(c) => c,
        // A manual record has the flags of the requirements only.
        None => {
            flag("avgPayOk")? != Some(false) && (transition || flag("headcountOk")? != Some(false))
        }
    };
    Ok(Some(
        MonthResult::of(compliant).with_tax_debt(has_tax_debt(ctx, org, p)?),
    ))
}

/// A manual record of the compliance of a month, if any (`payroll.diiaCityCompliance.set`).
pub fn manual_compliance(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    p: Period,
) -> Result<Option<Value>> {
    let Some(r) = ctx
        .slice_last(COMPLIANCE, Some(org), p.first_day(), &[])?
        .filter(|r| r.period == p.first_day() && r.recorder.is_none())
    else {
        return Ok(None);
    };
    Ok((compliance_mark(&r.value, "manual")? == Some(true)).then_some(r.value))
}

/// Reads a mark of a `payroll.diia_city_compliance` record (`avgPayOk`, `headcountOk`, `compliant`,
/// `manual`…) strictly ([`info_mark`]): `None` if it is blank, and an error that names it if it is
/// damaged.
pub fn compliance_mark(value: &Value, key: &str) -> Result<Option<bool>> {
    info_mark(&compliance_def(), value, key)
}

/// Removes the record that an earlier run of the step wrote for the month, and keeps a manual
/// record. Otherwise a run that now writes nothing (no specialists, no rate) would leave the old
/// record behind. The step clears its module's registers through its context
/// (`StepCtx::clear_info`).
pub(crate) fn clear_computed(cx: &mut StepCtx<'_, '_>, org: &Id, p: Period) -> Result<()> {
    cx.clear_info(COMPLIANCE, org, p.first_day(), InfoSource::Recorded)?;
    cx.clear_info(SURCHARGES, org, p.first_day(), InfoSource::Any)?;
    Ok(())
}

/// Removes the manual record of a month (`payroll.diiaCityCompliance.set {clear: true}`); `true` when
/// there was one.
pub fn clear_manual(tx: &mut WriteCtx<'_>, org: &Id, p: Period) -> Result<bool> {
    let n = tx.delete_info_records(COMPLIANCE, Some(org), p.first_day(), InfoSource::Manual)?;
    Ok(n > 0)
}

/// The НБУ euro rate in force on `date`: the last rate set on or before the date, but no older than
/// the last working day before it. A rate set before days off is in force during them
/// ([`engine::fx::fresh_rate_since`]), but a rate from a year ago does not count.
pub fn eur_rate_on(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Option<FxRate>> {
    let Some(rec) = ctx.slice_last(engine::info::EXCHANGE_RATES, None, date, &[EUR.as_str()])?
    else {
        return Ok(None);
    };
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    if rec.period < engine::fx::fresh_rate_since(&cal, date) {
        return Ok(None);
    }
    Ok(rec
        .value
        .get("rate")
        .cloned()
        .map(serde_json::from_value::<Rate>)
        .transpose()?
        // A zero or negative rate is not a rate (FxRate is positive).
        // saturate: a value the program wrote itself (an id, a date, a code of its own JSON): an
        // unreadable one is treated as absent
        .and_then(|r| FxRate::new(EUR, r, rec.period).ok()))
}

/// Converts hryvnias into euro at the rate. The result is rounded to the cent by the program's
/// money rule, half away from zero ([`FxRate::to_currency`], `Rounding::Kopeck`), because ст. 5
/// ч. 1 п. 2 Закону № 1667-IX names no rounding (scenario
/// `payroll/diia-city-avg-eur-half-cent-away-from-zero`).
fn in_eur(uah: Amount, rate: FxRate) -> CurAmount {
    rate.to_currency(uah)
}

/// The thresholds of the requirements of ст. 5 ч. 1 п. 2, 3 Закону № 1667-IX in force in a month.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// The minimum average monthly pay of the specialists, euro (`payroll.diia_min_avg_pay_eur`).
    pub min_avg_eur: CurAmount,
    pub min_specialists: i64,
}

impl Thresholds {
    pub fn on(ctx: &ReadCtx<'_>, date: NaiveDate) -> Result<Self> {
        // The number of specialists is a whole number of persons: the key reads it that way, and
        // `norms.versions.set` refuses any other value. Before 01.01.2022 there is no Дія Сіті
        // regime, so the norms are not in force.
        let (Some(min_specialists), Some(min_avg_eur)) = (
            keys::DIIA_MIN_SPECIALISTS.on(ctx, date)?,
            keys::DIIA_MIN_AVG_PAY_EUR.on(ctx, date)?,
        ) else {
            return Err(Error::business(keys::DIIA_BEFORE_2022));
        };
        Ok(Thresholds {
            min_avg_eur,
            min_specialists: i64::from(min_specialists),
        })
    }
}

/// The compliance of a month computed from the books.
#[derive(Debug, Clone, PartialEq)]
pub struct MonthCompliance {
    /// The preferential income accrued in the month (by the date of the documents), by person:
    /// the base of the PDFO surcharge (пп. 170.14¹.5) and of the average by the accruals.
    pub persons: BTreeMap<String, PersonPay>,
    /// The preferential pay paid in the month before the taxes are withheld, by person: the base
    /// of the average by the payments (п. 12 ч. 1 ст. 1 Закону № 1667-IX).
    pub paid: BTreeMap<String, PersonPay>,
    pub pay_total: Amount,
    /// The number of specialists paid (the divisor of the average by the payments).
    pub paid_specialists: i64,
    /// The average number of the specialists ([`diia_decisions::HEADCOUNT_DAILY_AVERAGE`]).
    pub specialists: AvgHeadcount,
    /// The average number in whole units compared with the threshold
    /// ([`diia_decisions::HEADCOUNT_WHOLE_UNITS`]) and its parts.
    pub headcount: DiiaHeadcount,
    /// The average by the payments, hryvnias.
    pub avg_pay: Amount,
    /// The НБУ euro rate on the first day of the month, or `None` if it is not set.
    pub rate: Option<FxRate>,
    /// The average by the payments in euro, or `None` if there is no rate or no payment.
    pub avg_pay_eur: Option<CurAmount>,
    /// The preferential accruals of the month and the specialists accrued.
    pub accrued_total: Amount,
    pub accrued_specialists: i64,
    /// The average by the accruals, hryvnias and euro (the letter of Мінцифри of
    /// 20.02.2023).
    pub avg_accrued: Amount,
    pub avg_accrued_eur: Option<CurAmount>,
    pub thresholds: Thresholds,
    /// The threshold in hryvnias (1 200 € × the rate), or `None` if there is no rate.
    pub threshold_uah: Option<Amount>,
    /// Whether each average reaches the threshold. `None` if that is not known (no rate, or nothing
    /// paid or accrued).
    pub reached: AvgReached,
    /// Whether the requirement of 1 200 € is met, by [`diia_decisions::AVG_PAY_RULE`]; `None` if
    /// not known.
    pub avg_pay_ok: Option<bool>,
    pub headcount_ok: bool,
    /// The salary paid in the month to specialists that has no accrual document in the database
    /// (the salary of an opening balance, Кт 661 «Введення залишків»): the net amount paid and the
    /// persons. The amount before taxes is not known, so the average by the payments leaves this
    /// salary out, and the report says so.
    pub unsourced_paid: Amount,
    pub unsourced_persons: i64,
    /// The digest of the employee cards and accrual kinds that the result was computed from, with
    /// the codes of the employees ([`CardsRead`], read once together with them). The step writes
    /// them in its record.
    pub cards: CardsRead,
}

impl MonthCompliance {
    /// Preferential income was accrued, but none paid in the month
    /// ([`diia_decisions::NO_PAYMENTS_NOT_CHECKED`]).
    pub fn no_payments(&self) -> bool {
        self.paid.is_empty() && !self.persons.is_empty()
    }

    /// Whether there is nothing to assess the requirement of 1 200 € on, by
    /// [`diia_decisions::AVG_PAY_RULE`]. By the payments, this is a month with accruals but no
    /// payment ([`diia_decisions::NO_PAYMENTS_NOT_CHECKED`]). By the accruals, it is a month with
    /// payments (for an earlier month) but no preferential accrual, so there is nothing to
    /// surcharge either.
    pub fn avg_unchecked(&self) -> bool {
        match diia_decisions::AVG_PAY_RULE {
            diia_decisions::AvgPayRule::Accruals => {
                self.persons.is_empty() && !self.paid.is_empty()
            }
            diia_decisions::AvgPayRule::Payments | diia_decisions::AvgPayRule::Either => {
                self.no_payments() && diia_decisions::NO_PAYMENTS_NOT_CHECKED
            }
        }
    }

    /// The requirement of 1 200 € is met by the accruals only, the payments of the month are
    /// below the threshold or missing ([`diia_decisions::AvgPayRule::Either`]).
    pub fn met_by_accruals_only(&self) -> bool {
        self.avg_pay_ok == Some(true) && self.reached.paid != Some(true)
    }
}

/// Whether each of the month's two averages reaches 1 200 €. `None` if an average is unknown (no
/// payment, no accrual).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvgReached {
    /// The average by the payments.
    pub paid: Option<bool>,
    /// The average by the accruals.
    pub accrued: Option<bool>,
}

/// The requirement of 1 200 € from the two averages by the rule of the program
/// ([`diia_decisions::AVG_PAY_RULE`]).
pub fn avg_pay_by_rule(averages: AvgReached) -> Option<bool> {
    let AvgReached { paid, accrued } = averages;
    match diia_decisions::AVG_PAY_RULE {
        // There is no payment in the month and the accruals are below the threshold: neither number
        // reaches it, so the requirement is not met.
        diia_decisions::AvgPayRule::Payments => paid.or(accrued.filter(|ok| !ok)),
        diia_decisions::AvgPayRule::Accruals => accrued,
        diia_decisions::AvgPayRule::Either => match (paid, accrued) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), _) => Some(false),
            // no payment: unchecked ([`diia_decisions::NO_PAYMENTS_NOT_CHECKED`])
            (None, _) => None,
        },
    }
}

/// `sum / count` to the kopeck, zero for no one.
fn average(sum: Amount, count: i64) -> Amount {
    if count > 0 {
        Amount::new(sum.decimal() / Decimal::from(count))
    } else {
        Amount::ZERO
    }
}

/// Computes the compliance of month `p`. It takes two averages: the preferential pay of the
/// specialists paid in the month divided by the number of specialists paid, and the preferential
/// accruals of the month divided by the number of specialists accrued. Both are in euro at the
/// official НБУ rate «станом на перше число відповідного календарного місяця» (ст. 5 ч. 1 п. 2
/// Закону № 1667-IX, текст звірено). [`diia_decisions::AVG_PAY_RULE`] decides whether the
/// requirement is met, and [`month_headcount`] gives the average number of specialists.
pub fn month_compliance(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<MonthCompliance> {
    let rate = eur_rate_on(ctx, p.first_day())?;
    let persons = preferential_pay(ctx, org, p.last_day(), None, &[], &mut |m| Ok(m == p))?;
    let (paid, unsourced, cards) = preferential_paid(ctx, org, p)?;
    let pay_total: Amount = paid.values().map(|x| x.amount).sum();
    let paid_specialists = paid.iter().tally();
    let avg_pay = average(pay_total, paid_specialists);
    let accrued_total: Amount = persons.values().map(|x| x.amount).sum();
    let accrued_specialists = persons.iter().tally();
    let avg_accrued = average(accrued_total, accrued_specialists);
    let eur = |avg: Amount, n: i64| rate.filter(|_| n > 0).map(|r| in_eur(avg, r));
    let avg_pay_eur = eur(avg_pay, paid_specialists);
    let avg_accrued_eur = eur(avg_accrued, accrued_specialists);
    let headcount = if diia_decisions::HEADCOUNT_DAILY_AVERAGE {
        month_headcount(ctx, org, p)?
    } else {
        DiiaHeadcount::of_persons(accrued_specialists)
    };
    let specialists = headcount.total;
    let thresholds = Thresholds::on(ctx, p.first_day())?;
    let reaches = |a: CurAmount| -> Result<bool> {
        Ok(a.checked_cmp(thresholds.min_avg_eur)? != std::cmp::Ordering::Less)
    };
    let reached = AvgReached {
        paid: avg_pay_eur.map(reaches).transpose()?,
        accrued: avg_accrued_eur.map(reaches).transpose()?,
    };
    Ok(MonthCompliance {
        avg_pay_ok: avg_pay_by_rule(reached),
        reached,
        threshold_uah: rate
            .map(|r| r.convert(thresholds.min_avg_eur))
            .transpose()?,
        headcount_ok: headcount.compared() >= Decimal::from(thresholds.min_specialists),
        headcount,
        persons,
        paid,
        pay_total,
        paid_specialists,
        specialists,
        avg_pay,
        rate,
        avg_pay_eur,
        accrued_total,
        accrued_specialists,
        avg_accrued,
        avg_accrued_eur,
        thresholds,
        unsourced_paid: unsourced.values().copied().sum(),
        unsourced_persons: unsourced.iter().tally(),
        cards,
    })
}

/// What [`preferential_paid`] gives: the preferential pay paid by person, the salary paid without
/// an accrual document by person, and the cards read ([`CardsRead`]). The preferential pay is that
/// of the specialists paid in month `p`, before the taxes are withheld, by person. It serves the
/// average by the payments ([`diia_decisions::AVG_PAY_RULE`]; Закон № 1667-IX ст. 1 ч. 1 п. 12 —
/// «сума всіх виплат у вигляді винагороди (заробітної плати) (до утримання податків …), здійснених
/// … у відповідному календарному місяці»). Every row of a posted «Виплата зарплати» dated in the
/// month is spread over the accrual documents it pays, exactly as 4ДФ графа 3 does
/// ([`crate::payroll::regforms::paid::spread_payments`]: a payment for the month pays the monthly
/// payroll and the vacation, first-half and dismissal accruals of the month). Of each part paid,
/// the preferential PDFO-taxed kinds count in the share that was paid. A payment without an accrual
/// document (the salary of an opening balance) is not counted, because its amount before taxes is
/// not in the database. It is returned separately (net, by person) for the warning of the report.
type PaidOfMonth = (
    BTreeMap<String, PersonPay>,
    BTreeMap<String, Amount>,
    CardsRead,
);

/// The cards that the step read besides the books: their digest ([`CARDS_DIGEST`]) and the codes of
/// the employees among them ([`CARDS_READ`]). The step writes both in its records, and
/// [`computed_outdated`] checks them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardsRead {
    pub digest: String,
    pub codes: Vec<String>,
}

fn preferential_paid(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<PaidOfMonth> {
    use crate::payroll::regforms::paid::{
        PaidPiece, first_paid_month, month_payments, spread_payments,
    };
    // The cards read once: the kinds, the employees and their digest.
    let kind_items = Kinds::items(ctx)?;
    let employee_items = ctx.catalog_items(engine::people::EMPLOYEE, Some(org))?;
    let cards = month_cards(ctx, org, p, &employee_items, &kind_items)?;
    let kinds = Kinds::of_items(&kind_items)?;
    let employees: HashMap<Id, Employee> = employee_items
        .iter()
        .map(|item| Employee::from_item(item).map(|e| (e.id, e)))
        .collect::<Result<_>>()?;
    let specialist = |id: &Id| employees.get(id).filter(|e| is_specialist(e));
    let preferential = |k: &Id| {
        kinds
            .get(k)
            .is_some_and(|k| k.diia_preferential && k.pdfo && !k.tax_only)
    };
    let first = first_paid_month(ctx, &month_payments(ctx, org, p)?, p)?;
    // Person → (employee, name, unrounded preferential pay).
    let mut paid: BTreeMap<String, (Id, String, Decimal)> = BTreeMap::new();
    let mut unsourced: BTreeMap<String, Amount> = BTreeMap::new();
    spread_payments(ctx, org, &kinds, first, p, &mut |piece| {
        match piece {
            PaidPiece::Part {
                pay,
                employee,
                part,
                share,
                ..
            } if Period::of(pay.date) == p => {
                if let Some(emp) = specialist(&employee) {
                    let gross: Amount = part
                        .rows
                        .iter()
                        .filter(|a| preferential(&a.kind))
                        .map(|a| a.amount)
                        .sum();
                    paid.entry(emp.person_key())
                        .or_insert_with(|| (emp.id, emp.name.clone(), Decimal::ZERO))
                        .2 += gross.decimal() * share;
                }
            }
            PaidPiece::Unsourced {
                pay,
                employee,
                amount,
                ..
            } if Period::of(pay.date) == p => {
                if let Some(emp) = specialist(&employee) {
                    *unsourced.entry(emp.person_key()).or_default() += amount;
                }
            }
            // Another month; the fees and the rest of a payment are not the pay of the month.
            PaidPiece::Part { .. }
            | PaidPiece::Unsourced { .. }
            | PaidPiece::Fee { .. }
            | PaidPiece::BankRest { .. }
            | PaidPiece::Excess { .. } => {}
        }
        Ok(())
    })?;
    let out: BTreeMap<String, PersonPay> = paid
        .into_iter()
        .map(|(key, (employee, name, amount))| {
            (
                key,
                PersonPay {
                    employee,
                    name,
                    amount: Amount::new(amount),
                },
            )
        })
        .filter(|(_, p)| !p.amount.is_zero())
        .collect();
    unsourced.retain(|_, a| !a.is_zero());
    Ok((out, unsourced, cards))
}

/// The average number of specialists in a month and its two parts, each both unrounded and in whole
/// units: the staff (Інструкція № 286 п. 3.2) and the gig specialists (п. 3.3, counted like persons
/// under civil-law contracts; the letter of Мінцифри of 20.02.2023 refers to п. 3.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DiiaHeadcount {
    pub staff: AvgHeadcount,
    pub gig: AvgHeadcount,
    /// `staff + gig`: one average of their person-days together.
    pub total: AvgHeadcount,
}

impl DiiaHeadcount {
    /// The number of the persons with preferential accruals (the alternative to the daily average).
    #[expect(
        clippy::expect_used,
        reason = "the average of a day: one day is not zero, AvgHeadcount::of is defined"
    )]
    fn of_persons(n: i64) -> Self {
        let persons = AvgHeadcount::of(n, Days::new(1)).expect("one day");
        DiiaHeadcount {
            staff: persons,
            gig: AvgHeadcount::ZERO,
            total: persons,
        }
    }

    /// Rounds one part to whole units by Інструкція № 286 п. 1.9 («у цілих одиницях») and the
    /// round-half-to-even rule of its додаток, п. 3 («440 : 176 = 2,5. При округленні — 2»), as
    /// J0500111 рядок 091 does ([`crate::hr::queries::headcount`]).
    pub fn whole(v: AvgHeadcount) -> i64 {
        v.whole()
    }

    /// The average number in whole units: each part is rounded separately, then the parts are added
    /// (п. 3.1 takes the sum of the indicators, each in whole units by п. 1.9; the додаток, п. 4:
    /// «471 + 2 + 7 = 480»). For example, 8 staff and a gig specialist for 19 of 31 days give 8 + 1
    /// = 9; 7,4 and 0,4 give 7 + 0 = 7.
    pub fn whole_total(&self) -> i64 {
        Self::whole(self.staff) + Self::whole(self.gig)
    }

    /// The number compared with the threshold of п. 3 ч. 1 ст. 5 ([`diia_decisions::HEADCOUNT_WHOLE_UNITS`]).
    pub fn compared(&self) -> Decimal {
        if diia_decisions::HEADCOUNT_WHOLE_UNITS {
            Decimal::from(self.whole_total())
        } else {
            self.total.decimal()
        }
    }

    /// The number as the messages show it: «9 (штатні 8 → 8, гіг-спеціалісти 0,61 → 1)».
    pub fn text(&self) -> String {
        if !diia_decisions::HEADCOUNT_WHOLE_UNITS {
            return self.total.format_ua();
        }
        if self.gig.is_zero() {
            return if self.staff.decimal() == Decimal::from(Self::whole(self.staff)) {
                self.whole_total().to_string()
            } else {
                format!(
                    "{} ({} у цілих одиницях)",
                    self.staff.format_ua(),
                    self.whole_total()
                )
            };
        }
        format!(
            "{} (штатні {} → {}, гіг-спеціалісти {} → {}; без округлення {})",
            self.whole_total(),
            self.staff.format_ua(),
            Self::whole(self.staff),
            self.gig.format_ua(),
            Self::whole(self.gig),
            self.total.format_ua()
        )
    }
}

/// The average number of specialists in month `p` ([`diia_decisions::HEADCOUNT_DAILY_AVERAGE`]). It
/// counts the staff on the list on every calendar day of the month (Інструкція № 286, as J0500111
/// рядок 091: [`crate::hr::headcount`]) and the gig specialists on every calendar day that a gig
/// contract is in force, and divides each by the number of calendar days in the month
/// ([`DiiaHeadcount`]). A gig specialist who is also on the resident's staff in the month counts
/// only as staff.
pub fn month_headcount(ctx: &ReadCtx<'_>, org: &Id, p: Period) -> Result<DiiaHeadcount> {
    let staff = crate::hr::headcount(ctx, org, p)?;
    let mut staff_persons = std::collections::BTreeSet::new();
    let mut gig_records: HashMap<Id, String> = HashMap::new();
    for e in Employee::list(ctx, org)? {
        if e.employment == EmploymentType::Gig {
            gig_records.insert(e.id, e.person_key());
        } else if e.is_main()
            && crate::hr::Timeline::load(ctx, org, &e)?.employed_any(p.first_day(), p.last_day())
        {
            staff_persons.insert(e.person_key());
        }
    }
    let mut gig_days: std::collections::BTreeSet<(String, NaiveDate)> = Default::default();
    if !gig_records.is_empty() {
        for g in gig_contracts(ctx, org, p.first_day(), p.last_day())? {
            let Some(key) = gig_records
                .get(&g.employee)
                .filter(|k| !staff_persons.contains(*k))
            else {
                continue;
            };
            let (from, to) = (g.from.max(p.first_day()), g.to.min(p.last_day()));
            for d in from.iter_days().take_while(|d| *d <= to) {
                gig_days.insert((key.clone(), d));
            }
        }
    }
    let days = Days::new(i64::from(p.days()));
    let gig = gig_days.iter().tally();
    // A month has days: the averages are defined
    // saturate: the default choice of the field when it is not set (the default of its
    // declaration).
    let avg = |person_days: i64| AvgHeadcount::of(person_days, days).unwrap_or(AvgHeadcount::ZERO);
    Ok(DiiaHeadcount {
        staff: avg(staff.staff_days),
        gig: avg(gig),
        total: avg(staff.staff_days + gig),
    })
}
