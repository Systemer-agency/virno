//! VAT coverage rules built on the Т6 template `CoverageByDeadline`. The step «Контроль ПДВ» asks
//! the registry for them (`check_rules`, «one check, one rule»: the diagnostic has the rule's
//! code):
//!
//! * `vat.invoices_cover_first_event` — the tax invoices of a contract cover the first event of the
//!   month (ПКУ п. 187.1, 201.1), a warning. The figures carry the п. 201.10 registration deadline
//!   of the earliest event left without an invoice (for a shipment in a month of continuous supply,
//!   that of the consolidated tax invoice of the last day, п. 201.4, [`first_uncovered`]). Rises of
//!   the first event entered by the opening balances are not judged (their tax invoices were issued
//!   before the books of the program);
//! * `vat.adjustments_cover_decreases` — decreases of the first event (returns, refunds) have their
//!   decreasing adjustments (п. 192.1 ПКУ), a warning. It is cumulative: a decrease not covered by
//!   any adjustment drawn up through the end of a month is a finding in every month until its
//!   adjustment is drawn up, because the liabilities stay in the return until the adjustment is
//!   registered (пп. 192.1.1 ПКУ, останній абзац). It stops being a finding once the adjustment can
//!   no longer be registered (1095 days from the tax invoice, п. 192.1 абз. 2 ПКУ; the balance of
//!   643 is written off then, `vat.pending_liabilities_match_643`). This is the only reminder of a
//!   missing adjustment, since the balance of 643 counts such a decrease as explained. Adjustments
//!   above the decreases are a finding of the month they are drawn up in;
//! * `vat.registration_in_term` — an issued tax invoice or adjustment not registered in ЄРПН by its
//!   deadline (п. 201.10 ПКУ; the regime is the dated norm `vat.reg_deadline_regime`, and the
//!   deadline does not move off a day off), a warning with the penalty forecast;
//! * `vat.reverse_charge_nonresident` — services of a nonresident supplied in Ukraine have the
//!   recipient's tax invoice of type 14 (п. 208.2 ПКУ), a warning;
//! * `vat.retail_daily_invoice` — a Z-report is included in the tax invoice of type 11 of its day
//!   (п. 201.4 ПКУ), a warning;
//! * the coverage part of `vat.min_base_respected` and `vat.compensating_liabilities` — the special
//!   events have their tax invoices of types 15, 13, 08, 09, 05, with no less VAT than was charged
//!   ([`special`]).
//!
//! The catalogue's target for the first two, a closing error after the deadline
//! (`Cl·Warn → Cl·Bus`, `Diagnostic::until`), is not introduced yet: it would stop the closings of
//! 33 accounting scenarios (sales without tax invoices, documents never sent to ЄРПН in the test
//! data). Until then every rule here only warns ([`warn_only`]), and the deadline stays in the
//! figures of the finding. The coverage deadline of a document is the day of the event itself (the
//! tax invoice is drawn up on the date of the event, п. 201.1 ПКУ).

use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::model::codes::FirstEvent;
use chrono::NaiveDate;
use engine::core_catalogs::{ItemData, ItemKind};
use engine::invariants::{CoverageByDeadline, Deadline, Event, Uncovered};
use engine::norms::{NormOn, NormSource};
use engine::prelude::*;
use engine::report::std_params;
use engine::typed::{AnyDocRef, FieldSet, TypedRow};
use engine::{Area, Basis, CheckCtx, Finding, Gate, Level, Outcome, RuleMeta};

use super::months;
use crate::control::queries::ratios::{compute, key_label};
use crate::domain::rules::DeadlineRules;
use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::generator::{Rhythm, rhythm_of};
use crate::invoices::queries::first_event::{self, ContractKey, Direction, EventKind};
use crate::invoices::registers::erpn::ErpnStatus;
use crate::invoices::registers::erpn::penalty::penalty_forecast;
use crate::invoices::registers::erpn::simulator::{
    final_registration_day, issued_documents, status_line,
};
use crate::model::rates::{money, ua_date};
use crate::model::sources::{PURCHASE, posted_with};

pub(super) const PKU: &str = "Податковий кодекс України";

pub const INVOICES_COVER_FIRST_EVENT: &str = "vat.invoices_cover_first_event";
pub const ADJUSTMENTS_COVER_DECREASES: &str = "vat.adjustments_cover_decreases";
pub const REGISTRATION_IN_TERM: &str = "vat.registration_in_term";
pub const REVERSE_CHARGE_NONRESIDENT: &str = "vat.reverse_charge_nonresident";
pub const RETAIL_DAILY_INVOICE: &str = "vat.retail_daily_invoice";

/// The message of an event is composed together with the event (its wording needs the database).
fn message(u: &Uncovered<'_>) -> String {
    u.event.label.clone()
}

/// A warning-only coverage: nothing escalates after the deadline (the deadline stays in the
/// figures).
fn warn_only(mut f: Finding, _u: &Uncovered<'_>) -> Finding {
    f.deadline = None;
    f
}

/// Nothing but its own figures covers the event, so the residual is the event itself.
fn uncovered(_: &CheckCtx<'_>, _: &Id, _: &Event, _: NaiveDate) -> Result<Decimal> {
    Ok(Decimal::ZERO)
}

fn control_link(org: &Id, u: &Uncovered<'_>) -> Link {
    let period = Period::of(u.event.date);
    Link::Report {
        code: "vat.control".into(),
        params: std_params(org, period.first_day(), period.last_day(), json!({})),
    }
}

/// The key of a document's event: the document and what distinguishes its events (whether
/// registration is still possible, a damaged stored value, the kind of a special event).
#[derive(serde::Serialize)]
struct DocKey<'a> {
    document: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    registrable: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    damaged: bool,
    /// The tax invoice is there, its VAT is less than the liabilities.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    short: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<&'a str>,
    /// The first day of the month: the liabilities of one document may fall in several.
    #[serde(skip_serializing_if = "Option::is_none")]
    month: Option<NaiveDate>,
}

impl DocKey<'_> {
    fn of(document: Id) -> Self {
        DocKey {
            document,
            registrable: None,
            damaged: false,
            short: false,
            kind: None,
            month: None,
        }
    }

    fn value(&self) -> Value {
        // saturate: an id, a flag and a code, so the key always serializes
        serde_json::to_value(self).unwrap_or_default()
    }
}

/// What has to be covered for a document as a whole ([`Event::amount`]: 1 stands for the event as a
/// whole).
fn whole() -> kernel::Exact {
    kernel::Exact::new(Decimal::ONE)
}

fn key_json(key: ContractKey, month: NaiveDate, side: &str) -> Value {
    json!({"counterparty": key.counterparty, "contract": key.contract, "month": month, "side": side})
}

/// Finds the first event of the month of `key` left without a tax invoice when `issued` (gross)
/// covers the rises of the month in their order. Returns the earliest registration deadline of such
/// events and the VAT of the uncovered part (for a rise covered in part, its share).
///
/// The deadline of a rise is that of a tax invoice dated the day of the rise (п. 201.1 ПКУ).
/// However, a shipment under a contract whose supplies of the month are continuous (rhythmic) goes
/// into the consolidated tax invoice of the last day of the month (п. 201.4 ПКУ абз. 2–3; the
/// generator's test, [`rhythm_of`]), so its deadline is that of the last day (with the martial-law
/// terms of п. 89 підрозд. 2 розд. XX ПКУ, the 18th of the next month). A payment above the
/// shipments is an advance under the general procedure (п. 19 Порядку № 1307), and its deadline is
/// that of its day.
///
/// The deadline rules are read from `norms`: through the check, a date without them becomes the
/// finding «Норму … не задано», and the gap is the result.
pub(crate) fn first_uncovered<S: NormSource + ?Sized>(
    ctx: &ReadCtx<'_>,
    norms: &S,
    org: &Id,
    key: ContractKey,
    period: Period,
    issued: Amount,
) -> Result<NormOn<(NaiveDate, Amount)>> {
    let deadline_of = |day: NaiveDate| -> Result<NormOn<NaiveDate>> {
        Ok(DeadlineRules::read(norms, day)?.map(|r| r.deadline(day)))
    };
    let events = first_event::load(
        ctx,
        org,
        Direction::Out,
        MomentBound::end_of_day(period.last_day()),
        Some(key),
    )?
    .remove(&key)
    // saturate: a contract with no events: none
    .unwrap_or_default();
    let steps = first_event::walk(events);
    let continuous = matches!(rhythm_of(ctx, key, &steps, period)?, Rhythm::Continuous(_));
    let last = period.last_day();
    let mut rises = Amount::ZERO;
    // The earliest deadline so far, as read with the rules in force on its day.
    let mut deadline: Option<kernel::OnDate<NaiveDate>> = None;
    let mut vat = Amount::ZERO;
    for step in &steps {
        let date = step.group.moment.date;
        let delta = step.delta();
        if !period.contains(date) || !delta.is_positive() {
            continue;
        }
        let before = rises;
        rises += delta;
        if rises > issued {
            let drawn_up = if continuous && step.basis() == EventKind::Shipment {
                last
            } else {
                date
            };
            let d = match deadline_of(drawn_up)?.split() {
                Ok(d) => d,
                Err(gap) => return Ok(gap),
            };
            // saturate: this is not a fallback but the earliest deadline of the rises so far; the
            // first one is taken as is
            deadline = Some(match deadline {
                Some(x) if x.value() <= d.value() => x,
                Some(_) | None => d,
            });
            // The part of this rise above the tax invoices: all of it, or what is above `issued`.
            let open = rises - before.max_of(issued);
            vat += Amount::new(open.decimal() * step.delta_vat().decimal() / delta.decimal());
        }
    }
    let d = match deadline {
        Some(d) => NormOn::InForce(d),
        None => deadline_of(last)?,
    };
    Ok(d.map(|d| (d, vat)))
}

/// The contracts whose first event in `period` differs from the tax invoices of the month, with the
/// difference (gross: positive means not covered, negative means invoices above the first event);
/// rises from the opening balances are left out. This is the only source for
/// `vat.invoices_cover_first_event` and the signal «ПН не складено» (`crate::review::signals`).
pub(crate) fn month_differences(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Vec<(crate::control::queries::ratios::ContractControl, Amount)>> {
    let mut out = Vec::new();
    for c in compute(ctx, org, period)? {
        let mut diff = c.issue_difference();
        if diff.is_positive() {
            // Rises from the opening balances need no tax invoice from the program.
            diff = (diff - opening_rises(ctx, org, c.key, period)?).max_of(Amount::ZERO);
        }
        if !diff.is_zero() {
            out.push((c, diff));
        }
    }
    Ok(out)
}

// --- vat.invoices_cover_first_event, vat.adjustments_cover_decreases -----------------------------

fn first_event_events(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let mut out = Vec::new();
    for period in months(ctx, org, area)? {
        let label = period.label_ua();
        for (c, diff) in month_differences(&ctx.read, org, period)? {
            let name = key_label(&ctx.read, c.key)?;
            let missing = diff.is_positive();
            let text = format!(
                "ПДВ, {label}: за {name} перша подія {}, податкові накладні складено на {}: {}",
                money(c.issued + diff),
                money(c.issued),
                if missing {
                    format!("не складено податкові накладні на {}", money(diff))
                } else {
                    format!(
                        "податкові накладні перевищують першу подію на {}",
                        money(-diff)
                    )
                }
            );
            let deadline = if missing {
                // If a date has no deadline rules, the check reports the gap and does not judge
                // this contract for the month.
                match first_uncovered(&ctx.read, ctx, org, c.key, period, c.issued)?
                    .in_force_value()
                {
                    Some((d, _)) => d,
                    None => continue,
                }
            } else {
                period.last_day()
            };
            out.push(Event {
                key: key_json(
                    c.key,
                    period.last_day(),
                    if missing { "MISSING" } else { "EXCESS" },
                ),
                date: period.last_day(),
                document: None,
                amount: kernel::Exact::new(diff.abs().decimal()),
                label: text,
                deadline: Some(deadline),
            });
        }
    }
    Ok(out)
}

/// The cause and the fix by the side of the difference; a warning (see the module
/// documentation).
fn first_event_finish(mut f: Finding, u: &Uncovered<'_>) -> Finding {
    f.deadline = None;
    if u.event.key["side"] == "EXCESS" {
        return f
            .cause("Податкові накладні складено на суму, більшу за першу подію")
            .fix("Складіть розрахунок коригування до зайвої податкової накладної або перевірте документи першої події");
    }
    f.cause(format!(
        "Не складено податкові накладні на першу подію: їх реєструють у ЄРПН до граничного строку п. 201.10 ПКУ ({})",
        ua_date(u.deadline)
    ))
    .fix("Сформуйте податкові накладні за першою подією (ПДВ → «Сформувати ПН») або виправте накладні вручну")
}

/// The rises of the cover of `key` in the month that the opening balances entered
/// ([`first_event::opening_rises`]).
fn opening_rises(ctx: &ReadCtx<'_>, org: &Id, key: ContractKey, period: Period) -> Result<Amount> {
    let events = first_event::load(
        ctx,
        org,
        Direction::Out,
        MomentBound::end_of_day(period.last_day()),
        Some(key),
    )?
    .remove(&key)
    // saturate: a contract with no events: none
    .unwrap_or_default();
    first_event::opening_rises(ctx, &first_event::walk(events), Some(period))
}

fn first_event_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(PKU, "п. 187.1", 2026, 11, 1))
        .also(Basis::verified(PKU, "п. 201.1", 2026, 11, 1))
        .also(Basis::new(PKU, "п. 201.10 (граничні строки реєстрації)"))
        .area("vat")
        .reads_norms(&DeadlineRules::NORMS)
        .level(Level::L3)
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since("0.8.0")
        .cost(engine::Cost::PerOrgPeriod)
        .registers(&[
            first_event::EVENTS,
            crate::registers::vat_invoices::REGISTER,
        ])
        .legal_paths(&[TAX_INVOICE])
}

/// `vat.invoices_cover_first_event`.
pub const INVOICES_COVER_FIRST_EVENT_RULE: CoverageByDeadline = CoverageByDeadline::new(
    INVOICES_COVER_FIRST_EVENT,
    "Податкові накладні покривають першу подію за договором",
    "ПКУ п. 187.1 (перша подія), п. 201.1 (ПН на дату виникнення ПЗ), п. 201.10 (граничні строки реєстрації), п. 89 підрозд. 2 розд. XX (воєнний стан: 1–15 — до 5-го, 16–останнього — до 18-го числа наступного місяця)",
    first_event_events,
    uncovered,
    Deadline::Own,
)
.message(message)
.link(control_link)
.finish(first_event_finish)
.meta(first_event_meta);

fn decrease_events(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let mut out = Vec::new();
    for period in months(ctx, org, area)? {
        let label = period.label_ua();
        for c in compute(&ctx.read, org, period)? {
            let open = c.open_decrease();
            let month_excess = (-c.decrease_difference()).min_of(c.excess_decreased);
            if !open.is_positive() && !month_excess.is_positive() {
                continue;
            }
            let name = key_label(&ctx.read, c.key)?;
            let (side, amount, text) = if open.is_positive() {
                let pending: Vec<_> = c.open_decreases.iter().filter(|d| !d.expired).collect();
                let decreased: Amount = pending.iter().map(|d| d.gross).sum();
                let vat: Amount = pending.iter().map(|d| d.open_vat).sum();
                let mut what: Vec<String> = pending
                    .iter()
                    .take(3)
                    .map(|d| format!("{} {}", d.what, ua_date(d.date)))
                    .collect();
                if pending.len() > 3 {
                    what.push(format!("ще {}", pending.len() - 3));
                }
                // The liabilities are not decreased until the adjustment is registered (пп. 192.1.1
                // ПКУ, останній абзац), and it cannot be registered later than 1095 days from the
                // tax invoice (п. 192.1 абз. 2 ПКУ).
                let tail = if vat.is_zero() {
                    String::new()
                } else {
                    format!(
                        ": податкові зобов'язання {} лишаються в декларації, доки РК не зареєстровано в ЄРПН (пп. 192.1.1 ПКУ, останній абзац); РК не реєструється пізніше 1095 днів з дати ПН (п. 192.1 абз. 2 ПКУ)",
                        money(vat)
                    )
                };
                (
                    "DECREASE",
                    open,
                    format!(
                        "ПДВ, {label}: за {name} перша подія зменшилася на {} ({}), розрахунки коригування на зменшення — {}{tail}",
                        money(decreased),
                        what.join(", "),
                        money(decreased - open)
                    ),
                )
            } else {
                (
                    "EXCESS",
                    month_excess,
                    format!(
                        "ПДВ, {label}: за {name} перша подія зменшилася на {}, розрахунки коригування на зменшення — {}: розрахунки коригування перевищують зменшення першої події на {}",
                        money(c.required_decrease),
                        money(c.decreased),
                        money(month_excess)
                    ),
                )
            };
            out.push(Event {
                key: key_json(c.key, period.last_day(), side),
                date: period.last_day(),
                document: None,
                amount: kernel::Exact::new(amount.decimal()),
                label: text,
                deadline: Some(period.last_day()),
            });
        }
    }
    Ok(out)
}

/// The cause and the fix of an adjustment above the decreases (a warning, see the module
/// documentation).
fn decrease_finish(mut f: Finding, u: &Uncovered<'_>) -> Finding {
    f.deadline = None;
    if u.event.key["side"] == "EXCESS" {
        return f
            .cause("Розрахунки коригування на зменшення складено на суму, більшу за зменшення першої події")
            .fix("Перевірте розрахунки коригування на зменшення і документи повернення: зайвий РК позначте на вилучення або виправте");
    }
    f
}

fn decrease_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(PKU, "п. 192.1", 2026, 11, 1))
        .also(Basis::verified(
            PKU,
            "пп. 192.1.1, останній абзац",
            2026,
            11,
            1,
        ))
        .area("vat")
        .level(Level::L3)
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since("0.8.0")
        .cost(engine::Cost::PerOrgPeriod)
        .registers(&[
            first_event::EVENTS,
            crate::registers::vat_invoices::REGISTER,
        ])
        .legal_paths(&[crate::invoices::documents::TAX_ADJUSTMENT])
}

/// `vat.adjustments_cover_decreases`.
pub const ADJUSTMENTS_COVER_DECREASES_RULE: CoverageByDeadline = CoverageByDeadline::new(
    ADJUSTMENTS_COVER_DECREASES,
    "Зменшення першої події має розрахунки коригування",
    "ПКУ п. 192.1 (розрахунок коригування при зміні суми компенсації — повернення товарів, авансу; не пізніше 1095 днів з дати ПН), пп. 192.1.1, останній абзац (постачальник зменшує ПЗ лише після реєстрації РК)",
    decrease_events,
    uncovered,
    Deadline::Own,
)
.message(message)
.cause("Повернення товарів або повернення авансу не відображено розрахунком коригування")
.fix("Сформуйте розрахунки коригування (ПДВ → «Сформувати ПН») або складіть РК на підставі податкової накладної")
.link(control_link)
.finish(decrease_finish)
.meta(decrease_meta);

// --- vat.registration_in_term --------------------------------------------------------------------

fn registration_events(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let today = ctx.read.today();
    let (from, to) = super::state::bounds_of(area);
    let mut out = Vec::new();
    for d in issued_documents(&ctx.read, org, from, to)? {
        if !d.is_posted() {
            continue;
        }
        // A damaged document gets its own finding, and the deadline of every other document is
        // still checked.
        match engine::document::damage::split(registration_event(ctx, &d, today))? {
            Ok(Some(e)) => out.push(e),
            Ok(None) => {}
            Err(damage) => out.push(damaged_event(&d, &damage)),
        }
    }
    Ok(out)
}

/// The event of `d` once it is past its registration deadline; `None` if it is registered or still
/// in time.
fn registration_event(ctx: &CheckCtx<'_>, d: &Document, today: NaiveDate) -> Result<Option<Event>> {
    let line = status_line(&ctx.read, d, today)?;
    let open = !matches!(
        line.status,
        ErpnStatus::Registered
            | ErpnStatus::AwaitingBuyer
            | ErpnStatus::Suspended
            | ErpnStatus::Rejected
    );
    if !open || line.days_late <= 0 {
        return Ok(None);
    }
    let (last, _) = final_registration_day(&ctx.read, d)?;
    let (what, registered) = what_of(d);
    Ok(Some(Event {
        key: DocKey {
            registrable: Some(today <= last),
            ..DocKey::of(d.id)
        }
        .value(),
        date: d.date,
        document: Some(d.id),
        amount: whole(),
        label: format!(
            "{what} {} від {} не {registered}: строк минув {} (прострочення {} дн.), {}",
            d.number,
            ua_date(d.date),
            ua_date(line.deadline),
            line.days_late,
            penalty_forecast(&line)
        ),
        deadline: Some(line.deadline),
    }))
}

/// The name of the kind of `d` and the word «registered» in its grammatical gender.
fn what_of(d: &Document) -> (&'static str, &'static str) {
    if d.doc_type == TAX_INVOICE {
        ("Податкова накладна", "зареєстрована")
    } else {
        ("Розрахунок коригування", "зареєстрований")
    }
}

/// The finding for a document whose deadline is unknown because one of its stored values is
/// damaged.
fn damaged_event(d: &Document, damage: &[FieldError]) -> Event {
    let (what, _) = what_of(d);
    let texts: Vec<&str> = damage.iter().map(|m| m.message.as_str()).collect();
    Event {
        key: DocKey {
            damaged: true,
            ..DocKey::of(d.id)
        }
        .value(),
        date: d.date,
        document: Some(d.id),
        amount: whole(),
        label: format!(
            "{what} {} від {}: строк реєстрації в ЄРПН не перевірено — збережене значення пошкоджено. {}",
            d.number,
            ua_date(d.date),
            texts.join("; ")
        ),
        deadline: Some(d.date),
    }
}

/// A warning (see the module documentation). A document past the last day for registration can no
/// longer be registered.
fn registration_finish(mut f: Finding, u: &Uncovered<'_>) -> Finding {
    f.deadline = None;
    if u.event.key["damaged"] == true {
        return f
            .cause("Збережене значення документа пошкоджено (записано попередньою версією програми або в обхід API): строк реєстрації не обчислити")
            .fix("Відкрийте документ, виправте названі поля, запишіть і перепроведіть його: строк реєстрації перевіриться знову");
    }
    if u.event.key["registrable"] == true {
        f
    } else {
        f.fix("Граничний строк реєстрації (1095 днів з дати складання) минув: документ уже не зареєструвати")
    }
}

fn registration_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new(
        PKU,
        "п. 201.10 (граничні строки реєстрації в ЄРПН)",
    ))
    .also(Basis::verified(PKU, "ст. 120-1", 2026, 11, 1))
    .area("vat")
    .level(Level::L3)
    .gate(Gate::Close)
    .outcome(Outcome::Warn)
    .since("0.8.0")
    .cost(engine::Cost::PerOrgPeriod)
    .legal_paths(&[TAX_INVOICE, crate::invoices::documents::TAX_ADJUSTMENT])
}

/// `vat.registration_in_term`.
pub const REGISTRATION_IN_TERM_RULE: CoverageByDeadline = CoverageByDeadline::new(
    REGISTRATION_IN_TERM,
    "Податкову накладну чи розрахунок коригування зареєстровано в ЄРПН у граничний строк",
    "ПКУ п. 201.10 (граничні строки реєстрації: 1–15 — до кінця місяця, 16–останнього — до 15 числа наступного; зведені ПН за п. 198.5 і 199.1 — 20 календарних днів після кінця місяця), п. 89 підрозд. 2 розд. XX (воєнний стан: до 5-го і 18-го числа наступного місяця), ст. 120-1, п. 90 підрозд. 2 розд. XX (штраф за порушення строку)",
    registration_events,
    uncovered,
    Deadline::Own,
)
.message(message)
.cause("Документ не зареєстровано в ЄРПН у граничний строк п. 201.10 ПКУ")
.fix("Зареєструйте документ в ЄРПН якнайшвидше: штраф зростає зі строком прострочення")
.finish(registration_finish)
.meta(registration_meta);

// --- vat.reverse_charge_nonresident --------------------------------------------------------------

fn reverse_charge_events(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let read = &ctx.read;
    let mut out = Vec::new();
    for period in months(ctx, org, area)? {
        let mut reverse: Vec<Document> = Vec::new();
        for d in read.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![TAX_INVOICE.into()]),
            to: Some(period.last_day()),
            include_deleted: Some(false),
            ..Default::default()
        })? {
            if crate::invoices::documents::is_reverse_charge(&d)? {
                reverse.push(d);
            }
        }
        for receipt in posted_with(read, org, period, PURCHASE)? {
            // The supplier of another module's purchase is its deal party, found by the role of the
            // field, not by the literal field `counterparty`.
            let Some(cp) = engine::document::party::deal_party_id(read.app(), &receipt)? else {
                continue;
            };
            if !engine::settlements::is_nonresident(read, &cp)? {
                continue;
            }
            let mut services = false;
            for r in receipt.tables.values().flatten() {
                let Some(i) = r.get_id("item")? else {
                    continue;
                };
                if let Some(it) = read.catalog_item_opt(&i)?
                    && it.data.read(ItemData::F.kind)? == Some(ItemKind::Service)
                {
                    services = true;
                    break;
                }
            }
            // Services supplied outside Ukraine are not an object of VAT: no type 14 (п. 186.3).
            if !services || crate::invoices::queries::not_object::supplied_abroad(read, &receipt)? {
                continue;
            }
            let contract = receipt.header.get_id("contract")?;
            let covered = reverse.iter().any(|ti| {
                // saturate(body_rule): the rule reads every tax invoice of the period; a damaged
                // one is reported by `engine.body_matches_structure`, which names its field
                let h = TaxInvoiceHeader::read_draft(&ti.header).value;
                h.source_document.map(|s| s.id()) == Some(receipt.id)
                    || (contract.is_some()
                        && h.contract.map(|c| c.id()) == contract
                        && h.first_event == Some(FirstEvent::Payment)
                        && ti.date <= receipt.date)
            });
            if covered {
                continue;
            }
            out.push(Event {
                key: DocKey::of(receipt.id).value(),
                date: receipt.date,
                document: Some(receipt.id),
                amount: whole(),
                label: format!(
                    "Послуги нерезидента за документом «{}» без податкової накладної отримувача (тип 14)",
                    read.repr(&receipt.id.to_string())?
                ),
                deadline: Some(receipt.date),
            });
        }
    }
    Ok(out)
}

fn reverse_charge_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(PKU, "п. 208.2", 2026, 11, 1))
        .also(Basis::verified(PKU, "п. 186.3", 2026, 11, 1))
        .also(Basis::new(PKU, "п. 198.2 (абзац про послуги нерезидента)"))
        .area("vat")
        .level(Level::L3)
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since("0.8.0")
        .cost(engine::Cost::PerOrgPeriod)
        .legal_paths(&[TAX_INVOICE])
}

/// `vat.reverse_charge_nonresident`.
pub const REVERSE_CHARGE_NONRESIDENT_RULE: CoverageByDeadline = CoverageByDeadline::new(
    REVERSE_CHARGE_NONRESIDENT,
    "Послуги нерезидента з місцем постачання в Україні мають ПН отримувача типу 14",
    "ПКУ п. 208.2 (ПЗ і ПК отримувача послуг нерезидента), п. 186.3 (місце постачання), п. 198.2 (абзац ще звіряємо)",
    reverse_charge_events,
    uncovered,
    Deadline::Own,
)
.message(message)
.cause("Отримувач послуг нерезидента, місцем постачання яких є Україна, нараховує ПДВ за першою подією (п. 186.3, п. 208.2 ПКУ)")
.fix("Складіть податкову накладну «на підставі» акта або оплати нерезиденту і зареєструйте її в ЄРПН")
.finish(warn_only)
.meta(reverse_charge_meta);

// --- vat.retail_daily_invoice --------------------------------------------------------------------

fn retail_events(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Event>> {
    let read = &ctx.read;
    let mut out = Vec::new();
    // The Z-reports already in tax invoices are read once; this gives the same as `existing_for`
    // for each Z-report.
    let mut covered: Option<std::collections::HashSet<Id>> = None;
    for period in months(ctx, org, area)? {
        for z in posted_with(read, org, period, Cap::RetailDailyReport)? {
            if z.rows("goods").is_empty() {
                continue;
            }
            let covered = match &mut covered {
                Some(c) => c,
                None => covered.insert(crate::invoices::documents::generator::tax_invoice_sources(
                    read, org,
                )?),
            };
            if covered.contains(&z.id) {
                continue;
            }
            out.push(Event {
                key: DocKey::of(z.id).value(),
                date: z.date,
                document: Some(z.id),
                amount: whole(),
                label: format!(
                    "Z-звіт {} від {} не включено до податкової накладної за щоденними підсумками операцій (тип 11)",
                    z.number,
                    ua_date(z.date)
                ),
                deadline: Some(z.date),
            });
        }
    }
    Ok(out)
}

fn retail_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new(
        PKU,
        "п. 201.4 (зведена ПН за операціями через РРО / ПРРО)",
    ))
    .also(Basis::new(
        "Порядок заповнення податкової накладної (наказ Мінфіну № 1307)",
        "тип 11",
    ))
    .area("vat")
    .level(Level::L3)
    .gate(Gate::Close)
    .outcome(Outcome::Warn)
    .since("0.8.0")
    .cost(engine::Cost::PerOrgPeriod)
    .legal_paths(&[TAX_INVOICE])
}

/// `vat.retail_daily_invoice`.
pub const RETAIL_DAILY_INVOICE_RULE: CoverageByDeadline = CoverageByDeadline::new(
    RETAIL_DAILY_INVOICE,
    "Z-звіт включено до податкової накладної дня (тип 11)",
    "ПКУ п. 201.4 абз. 7–8 (ПН за щоденними підсумками операцій через РРО / ПРРО); Порядок № 1307 п. 8, п. 14 (тип 11)",
    retail_events,
    uncovered,
    Deadline::Own,
)
.message(message)
.cause("Податкову накладну дня не складено (п. 201.4 ПКУ)")
.fix("Сформуйте податкові накладні (ПДВ → «Сформувати ПН»): ПН дня складається на всі Z-звіти дня")
.finish(warn_only)
.meta(retail_meta);

/// The special events of a kind without their tax invoices, and the tax invoices with less VAT than
/// the liabilities of their events (`vat.min_base_respected`, `vat.compensating_liabilities`).
pub(super) mod special {
    use std::collections::BTreeMap;

    use super::*;
    use crate::invoices::documents::adjustments_of;
    use crate::invoices::documents::generator::{partial, special_invoices_of_month};
    use crate::invoices::documents::rows::InvoiceTotals;
    use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
    use crate::invoices::queries::first_event::{SpecialEvent, SpecialKind};
    use crate::model::codes::AdjustmentKind;
    use crate::vat_return::share_recalc;

    /// The tax invoice of an event of the kind, as the findings name it.
    fn what(kind: SpecialKind) -> &'static str {
        match kind {
            SpecialKind::MinBase => {
                "на суму перевищення ціни придбання над ціною постачання (тип 15)"
            }
            SpecialKind::Conditional => "зведену за п. 198.5 ПКУ (тип 13)",
            SpecialKind::AssetLiquidation => {
                "на ліквідацію основних засобів за рішенням платника (п. 189.9 ПКУ, тип 05)"
            }
            SpecialKind::NotObjectUse => "зведену за пп. «а» п. 198.5 ПКУ (тип 08, код 1)",
            SpecialKind::PartialUse => "зведену за ст. 199 ПКУ (тип 08 чи 09, код 2)",
            SpecialKind::ExemptUse => "зведену за пп. «б» п. 198.5 ПКУ (тип 09, код 1)",
        }
    }

    /// The liabilities of the month that have their tax invoices, and those tax invoices: of one
    /// document for the types 15 and 05, of all the documents of the month for the consolidated
    /// ones.
    #[derive(Default)]
    struct Drawn {
        vat: Amount,
        /// How many events the VAT was rounded for.
        events: u32,
        invoices: BTreeMap<Id, Document>,
    }

    impl Drawn {
        fn key(e: &SpecialEvent) -> (SpecialKind, Option<Id>) {
            let own = matches!(e.kind, SpecialKind::MinBase | SpecialKind::AssetLiquidation);
            (e.kind, own.then_some(e.recorder))
        }

        /// The VAT the tax invoices and their increasing adjustments state. The adjustments of the
        /// annual recalculation of the share (п. 199.4 ПКУ) change the liabilities as well, so they
        /// are not counted; neither are the decreasing ones (a document of its own, not a sum
        /// changed in the tax invoice).
        fn stated(&self, read: &dyn PostingReads) -> Result<Amount> {
            let vat_of = |d: &Document| -> Result<Amount> {
                // saturate: a blank document total is zero, as the form shows it
                Ok(d.totals.read(InvoiceTotals::F.vat)?.unwrap_or(Amount::ZERO))
            };
            let h = TaxAdjustmentHeader::F;
            let mut out = Amount::ZERO;
            for invoice in self.invoices.values() {
                out += vat_of(invoice)?;
                for a in adjustments_of(read, &invoice.id, None)? {
                    if a.header.read(h.kind)? != Some(AdjustmentKind::Increase) {
                        continue;
                    }
                    let recalculated = match a.header.read(h.source_document)? {
                        Some(s) => read
                            .document_opt(&s.id())?
                            .is_some_and(|d| d.doc_type == share_recalc::SHARE_RECALC),
                        None => false,
                    };
                    if !recalculated {
                        out += vat_of(&a)?;
                    }
                }
            }
            Ok(out)
        }

        /// The finding when the tax invoices state less VAT than was charged (п. 198.5, 199.1 ПКУ:
        /// the consolidated tax invoice is drawn up on the charged liabilities, and the return
        /// takes line 4.1 from it). A kopeck of rounding for every event is not one.
        fn shortage(
            &self,
            read: &dyn PostingReads,
            kind: SpecialKind,
            period: Period,
        ) -> Result<Option<Event>> {
            let Some(first) = self.invoices.values().next() else {
                return Ok(None);
            };
            let stated = self.stated(read)?;
            let short = self.vat - stated;
            if short <= Amount::from_scaled(i64::from(self.events)) {
                return Ok(None);
            }
            let numbers: Vec<String> = self
                .invoices
                .values()
                .map(|d| format!("{} від {}", d.number, ua_date(d.date)))
                .collect();
            Ok(Some(Event {
                key: DocKey {
                    kind: Some(kind.code()),
                    short: true,
                    ..DocKey::of(first.id)
                }
                .value(),
                date: first.date,
                document: Some(first.id),
                amount: kernel::Exact::new(short.decimal()),
                label: format!(
                    "Податкову накладну {} складено на меншу суму, ніж нараховано зобов'язань ({}): ПДВ {} замість {}, бракує {}",
                    what(kind),
                    numbers.join(", "),
                    money(stated),
                    money(self.vat),
                    money(short)
                ),
                deadline: Some(period.last_day()),
            }))
        }
    }

    /// The findings of the special events are warnings; one of a sum changed in the tax invoice has
    /// its own cause and way out: «Сформувати ПН» does not redraw a tax invoice that is there.
    pub(in crate::control::rules) fn finish(f: Finding, u: &Uncovered<'_>) -> Finding {
        let mut f = warn_only(f, u);
        if u.event.key.get("short").is_some() {
            f = f
                .cause("Декларація бере ці зобов'язання з податкової накладної, тож у ній їх менше, ніж нараховано на рахунку 641")
                .fix("Виправте суму в податковій накладній або вилучіть накладну і сформуйте її заново (ПДВ → «Реєстр ПН» → «Сформувати ПН за період», Ins). Якщо накладну вже зареєстровано в ЄРПН, складіть до неї розрахунок коригування на збільшення");
        }
        f
    }

    pub(in crate::control::rules) fn events(
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        kinds: &[SpecialKind],
    ) -> Result<Vec<Event>> {
        let read = &ctx.read;
        let mut out = Vec::new();
        for period in months(ctx, org, area)? {
            let mut drawn_of: BTreeMap<(SpecialKind, Option<Id>), Drawn> = BTreeMap::new();
            let events =
                first_event::load_special(read, org, period.first_day(), period.last_day())?;
            // The tax invoice of a document is drawn up on its events of the month less the
            // reversed ones (the generator sums them the same way), so a month whose liabilities
            // were reversed in full needs none.
            let mut by_doc: BTreeMap<(SpecialKind, Id), Vec<SpecialEvent>> = BTreeMap::new();
            for e in events.into_iter().filter(|e| kinds.contains(&e.kind)) {
                by_doc.entry((e.kind, e.recorder)).or_default().push(e);
            }
            for ((kind, recorder), list) in &by_doc {
                let (kind, recorder) = (*kind, *recorder);
                let Some(first) = list.iter().find(|e| e.gross.is_positive()) else {
                    continue;
                };
                let gross: Amount = list.iter().map(|e| e.gross).sum();
                let vat: Amount = list.iter().map(|e| e.vat).sum();
                let source = AnyDocRef(recorder);
                let drawn = special_invoices_of_month(read, org, kind, &source, period)?;
                let missing = if !gross.is_positive() {
                    Amount::ZERO
                } else if kind == SpecialKind::PartialUse {
                    // Two tax invoices — of the exempt supplies and of those that are not an
                    // object.
                    let (missing, _) = partial::missing_parts(read, org, source, period, list)?;
                    missing.iter().flat_map(|(_, l)| l).map(|e| e.vat).sum()
                } else if drawn.is_empty() {
                    vat
                } else {
                    Amount::ZERO
                };
                if !drawn.is_empty() {
                    let group = drawn_of.entry(Drawn::key(first)).or_default();
                    group.vat += vat - missing;
                    let positive = list.iter().filter(|e| e.gross.is_positive());
                    group.events += positive.map(|_| 1).sum::<u32>();
                    group.invoices.extend(drawn.into_iter().map(|d| (d.id, d)));
                }
                if missing.is_zero() {
                    continue;
                }
                out.push(Event {
                    key: DocKey {
                        kind: Some(kind.code()),
                        month: Some(period.first_day()),
                        ..DocKey::of(recorder)
                    }
                    .value(),
                    date: first.moment.date,
                    document: Some(recorder),
                    amount: kernel::Exact::new(missing.decimal()),
                    label: format!(
                        "За документом «{}» не складено податкову накладну {} за {}: ПДВ {}",
                        read.repr(&recorder.to_string())?,
                        what(kind),
                        period.label_ua(),
                        money(missing)
                    ),
                    deadline: Some(period.last_day()),
                });
            }
            for ((kind, _), group) in &drawn_of {
                out.extend(group.shortage(read, *kind, period)?);
            }
        }
        Ok(out)
    }
}
