//! State rules of the books after the closing, checked by `integrity.start` for every closed month
//! of the area:
//!
//! * `engine.closed_month_income_expense_zero`: after the month closing the accounts of income and
//!   expenses (classes 7 and 9, 91 included; 79 excluded) have no balance at the end of the month,
//!   because `close_income_expense` (70) closes them to 79 (Інструкція № 291, клас 7 абз. 2, клас 9
//!   абз. 2, рах. 91);
//! * `engine.closed_year_result_zero`: after the closing of December (or of every month with
//!   `close79Monthly`) 79 «Фінансові результати» has no balance, because `close_79` (90) carries it
//!   to 44 (Інструкція № 291, рах. 79 абз. 3);
//! * `engine.closed_month_is_current`: a closed month was not changed after its closing. A
//!   document, a rate, the policy or a table of a module (`ClosingInputs`) changed after the
//!   closing turns it into «потребує перезакриття» (its fingerprint differs). `Cl·Bus`: the closing
//!   of a later month (rejected by the orchestrator before its steps) and the approval of the
//!   statements stop while an earlier closed month needs re-closing; `integrity.start` reports it.
//!   The two rules above skip such months, because their figures are checked again after the
//!   re-closing.
//!
//! The step `final_checks` checks the first two rules at the moment of the closing;
//! `integrity.start` also sees a later change of a closed month (a document posted after the lock
//! date was moved back without reopening the month).

use super::gl::{acc, end_of};
use super::orchestrator::{MonthStatus, load_rows};
use crate::accounting::format::{money, period_title};
use serde::Serialize;

use crate::accounting::invariants::links;
use crate::platform::closing::Link;
use crate::prelude::*;
use crate::{Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level};
use crate::{Outcome, RuleMeta};

/// A closed month of an organization within the area: its period, closing document and
/// status (closed or needs re-closing).
fn closed_months(
    ctx: &ReadCtx<'_>,
    org: &Id,
    area: &Area,
) -> Result<Vec<(Period, Option<Id>, MonthStatus)>> {
    let rows: Vec<_> = load_rows(ctx, org)?
        .into_iter()
        .filter(|r| {
            area.from.is_none_or(|f| r.period.last_day() >= f)
                && area.to.is_none_or(|t| r.period.last_day() <= t)
        })
        .collect();
    // Compares the closed months with the ledger in one read of it, by the regulated fingerprint. A
    // month whose analytics alone changed (`ANALYTICS_ONLY`) keeps its regulated figures, so it
    // blocks neither the next month's closing nor the approval of the statements.
    let statuses =
        super::orchestrator::regulated_statuses(ctx, org, &rows.iter().collect::<Vec<_>>())?;
    let mut out = Vec::new();
    for (r, status) in rows.into_iter().zip(statuses) {
        if matches!(status, MonthStatus::Closed | MonthStatus::NeedsReclose) {
            out.push((r.period, r.doc_id, status));
        }
    }
    Ok(out)
}

/// The closed months of the area as [`closed_months`] returns them, computed once per check: their
/// status compares each closed month's fingerprint with the stored one, and every rule for closed
/// months asks for them. The rules of a check only read the database and its dry runs are rolled
/// back, so the statuses stay the same for the whole check.
fn closed_months_of_check(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
) -> Result<Vec<(Period, Option<Id>, MonthStatus)>> {
    type Months = Vec<(Period, Option<Id>, MonthStatus)>;
    type Key = (Id, Option<Id>, Option<Date>, Option<Date>);
    type Memo = std::cell::RefCell<std::collections::HashMap<Key, Months>>;
    let memo = ctx.shared_typed("engine.closed_months", Memo::default);
    let key = (*org, area.org, area.from, area.to);
    if let Some(months) = memo.borrow().get(&key) {
        return Ok(months.clone());
    }
    let months = closed_months(&ctx.read, org, area)?;
    memo.borrow_mut().insert(key, months.clone());
    Ok(months)
}

/// The closed months whose closing is current. A month that «needs reclosing» is a known
/// transitional state, not a broken database: a document, rate or policy changed after the closing,
/// the closing status shows it to the accountant, `closing.impact.start` explains it and
/// `engine.closed_month_is_current` reports it. Its figures are checked again after the reclosing.
pub(crate) fn current_months(
    ctx: &ReadCtx<'_>,
    org: &Id,
    area: &Area,
) -> Result<Vec<(Period, Option<Id>)>> {
    Ok(closed_months(ctx, org, area)?
        .into_iter()
        .filter(|(_, _, s)| *s == MonthStatus::Closed)
        .map(|(p, d, _)| (p, d))
        .collect())
}

/// The months in the area that the post-closing state rules check, with their closing documents:
/// the closed months whose closing is current ([`current_months`]) and the month that the running
/// closing closes (`closing.month.close`, `closing.month.preview`: its step «Контрольні перевірки»
/// calls the registry, `WriteCtx::check_rules`, before the month is stored as closed). So a closed
/// month rule (classes 7 and 9 closed, 443 closed after the year, the sign of 23, 285, 471) is one
/// check for both the closing and `integrity.start`.
pub fn closing_months(
    ctx: &ReadCtx<'_>,
    org: &Id,
    area: &Area,
) -> Result<Vec<(Period, Option<Id>)>> {
    if let Some(months) = running_month_alone(ctx, org, area)? {
        return Ok(months);
    }
    with_running_month(ctx, org, area, current_months(ctx, org, area)?)
}

/// [`current_months`] for a rule of a check: the statuses of the months are computed once per
/// check ([`closed_months_of_check`]).
pub fn current_months_in(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
) -> Result<Vec<(Period, Option<Id>)>> {
    Ok(closed_months_of_check(ctx, org, area)?
        .into_iter()
        .filter(|(_, _, s)| *s == MonthStatus::Closed)
        .map(|(p, d, _)| (p, d))
        .collect())
}

/// [`closing_months`] for a rule of a check: the statuses of the months are computed once per
/// check ([`closed_months_of_check`]).
pub fn closing_months_in(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
) -> Result<Vec<(Period, Option<Id>)>> {
    if let Some(months) = running_month_alone(&ctx.read, org, area)? {
        return Ok(months);
    }
    with_running_month(&ctx.read, org, area, current_months_in(ctx, org, area)?)
}

/// Months with their closing documents.
type MonthsWithDocuments = Vec<(Period, Option<Id>)>;

/// [`closing_months`] for an area that can contain no closed month other than the one the running
/// closing closes (the area of a step of that closing, `WriteCtx::check_rules`: the days of its
/// month). Returns that month if the area holds its last day, whatever its status, so the statuses
/// of the closed months are not needed and their input fingerprints are not read.
/// [`with_running_month`] gives the same result: the month either comes from the current closed
/// months or is added as the running one, with its closing document in both cases (the one in its
/// row, which the run saved again). `None` means another area, where the statuses are needed.
fn running_month_alone(
    ctx: &ReadCtx<'_>,
    org: &Id,
    area: &Area,
) -> Result<Option<MonthsWithDocuments>> {
    let Some(key) = ctx.period_key else {
        return Ok(None);
    };
    if key.operation != crate::PeriodOperation::ClosingRun || key.org != *org {
        return Ok(None);
    }
    let period = Period::of(key.from);
    // The last day of any other closed month is on or before the end of the previous month or on or
    // after the end of the next one.
    let alone = area.from.is_some_and(|f| f > period.prev().last_day())
        && area.to.is_some_and(|t| t < period.next().last_day());
    if !alone {
        return Ok(None);
    }
    let in_area = area.from.is_none_or(|f| period.last_day() >= f)
        && area.to.is_none_or(|t| period.last_day() <= t);
    if !in_area {
        return Ok(Some(Vec::new()));
    }
    let doc = super::orchestrator::closing_document(ctx, org, period)?;
    Ok(Some(vec![(period, doc)]))
}

/// `current` with the month the running closing closes (see [`closing_months`]).
fn with_running_month(
    ctx: &ReadCtx<'_>,
    org: &Id,
    area: &Area,
    current: Vec<(Period, Option<Id>)>,
) -> Result<Vec<(Period, Option<Id>)>> {
    let mut out = current;
    if let Some(key) = ctx.period_key
        && key.operation == crate::PeriodOperation::ClosingRun
        && key.org == *org
    {
        let period = Period::of(key.from);
        let in_area = area.from.is_none_or(|f| period.last_day() >= f)
            && area.to.is_none_or(|t| period.last_day() <= t);
        if in_area && !out.iter().any(|(p, _)| *p == period) {
            let doc = super::orchestrator::closing_document(ctx, org, period)?;
            out.push((period, doc));
            out.sort_by_key(|(p, _)| *p);
        }
    }
    Ok(out)
}

/// The link of a finding about an account of a closed month: its card for the month.
fn account_card(org: &Id, period: Period, account: &str) -> Link {
    links::account_card(
        org,
        Some(period.first_day()),
        Some(period.last_day()),
        account,
    )
}

/// The key of a finding about an account of a closed month.
#[derive(Serialize)]
struct PeriodAccount<'a> {
    period: Period,
    account: &'a str,
}

/// The figures of a finding about the balance of an account of a closed month.
#[derive(Serialize)]
struct PeriodBalance<'a> {
    period: Period,
    account: &'a str,
    balance: Amount,
}

/// The key and the figures of a finding about a closed month.
#[derive(Serialize)]
struct MonthKey {
    period: Period,
}

pub struct ClosedMonthIncomeExpenseZero;

impl Invariant for ClosedMonthIncomeExpenseZero {
    fn code(&self) -> &str {
        "engine.closed_month_income_expense_zero"
    }

    fn label(&self) -> &str {
        "Після закриття місяця рахунки доходів і витрат не мають сальдо"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 1 п. 3.7; Інструкція № 291 до рахунків 70–79, 90–97 (закриття на 79 «Фінансові результати») (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3, `Cl·Bus`: for the month it closes, the step «Контрольні перевірки» calls the registry
    /// instead of running its own check; `integrity.start` judges the closed months.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Інструкція № 291",
                "клас 7 абз. 2, клас 9 абз. 2, рах. 91",
                2025,
                12,
                23,
            ))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
            .violation_test("engine/crates/engine/src/accounting/closing/invariants.rs::an_expense_left_after_the_closing_of_class_9_stops_the_month")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for (period, doc) in closing_months_in(ctx, org, area)? {
            let rows = ctx
                .read
                .account_balance(org, &AccountQuery::new(""), end_of(period))?;
            for row in rows {
                let net = row.net();
                // saturate: an empty code of an account has no class: «0», judged by no rule
                let class = row.account.chars().next().unwrap_or('0');
                if net.is_zero()
                    || !(class == '7' || class == '9')
                    || row.account.starts_with(acc::RESULT)
                {
                    continue;
                }
                let name = ctx
                    .chart
                    .get(&row.account)
                    .map(|a| a.name.clone())
                    // saturate: an account the chart has not is named by its code alone
                    .unwrap_or_default();
                // Uses the texts of the step «Контрольні перевірки» (one check).
                let mut f = Finding::new(format!(
                    "Після закриття рахунок {} «{name}» має сальдо {}",
                    row.account,
                    money(net)
                ))
                .cause(if row.account.starts_with(acc::OVERHEAD) {
                    "Загальновиробничі витрати не розподілено"
                } else {
                    "Рахунки доходів і витрат мають бути закриті на 79 «Фінансові результати»; імовірно, операцію записано після закриття або крок закриття іншого модуля записав рух на ці рахунки"
                })
                .fix("Перегляньте картку рахунку та перезакрийте місяць")
                .link(account_card(org, period, &row.account))
                .key(links::value(&PeriodAccount {
                    period,
                    account: &row.account,
                }))
                .at(period.last_day())
                .details(links::value(&PeriodBalance {
                    period,
                    account: &row.account,
                    balance: net,
                }));
                if let Some(d) = doc {
                    f = f.document(d);
                }
                out.push(f);
            }
        }
        Ok(())
    }
}

pub struct ClosedYearResultZero;

impl Invariant for ClosedYearResultZero {
    fn code(&self) -> &str {
        "engine.closed_year_result_zero"
    }

    fn label(&self) -> &str {
        "Після закриття року рахунок 79 не має сальдо"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 до рахунку 79 (результат року переноситься на 44 «Нерозподілені прибутки (непокриті збитки)») (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3, `Cl·Bus`: the step «Контрольні
    /// перевірки» calls the registry (the error `result_not_closed` before).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Інструкція № 291",
                "рах. 79 абз. 3",
                2025,
                12,
                23,
            ))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
            .violation_test("engine/crates/engine/src/accounting/closing/invariants.rs::a_result_left_after_the_closing_of_79_stops_december")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for (period, doc) in closing_months_in(ctx, org, area)? {
            if !period.is_year_end() && !ctx.read.policy(org, period.last_day())?.close79_monthly {
                continue;
            }
            let net = ctx
                .read
                .account_net(org, &AccountQuery::new(acc::RESULT), end_of(period))?;
            if net.is_zero() {
                continue;
            }
            // Uses the texts of the step «Контрольні перевірки» (one check).
            let mut f = Finding::new(format!(
                "Рахунок 79 «Фінансові результати» не закрито: сальдо {}",
                money(net)
            ))
            .cause("Фінансовий результат має бути перенесений на 44 «Нерозподілені прибутки (непокриті збитки)»")
            .fix("Перевірте крок «Закриття фінансового результату (79 → 44)» і перезакрийте місяць")
            .link(account_card(org, period, acc::RESULT))
            .key(links::value(&PeriodAccount {
                period,
                account: acc::RESULT,
            }))
            .at(period.last_day())
            .details(links::value(&PeriodBalance {
                period,
                account: acc::RESULT,
                balance: net,
            }));
            if let Some(d) = doc {
                f = f.document(d);
            }
            out.push(f);
        }
        Ok(())
    }
}

/// `engine.closed_month_is_current`: the inputs of a closed month are those it was closed with
/// (its fingerprint). The records of a period are corrected in the period in which the error is
/// found (Положення № 88 п. 4.11) and must not be corrected unnoticed (Закон № 996-XIV ст. 9
/// ч. 7): a change of a closed month (with the lock date moved back) is visible as «потребує
/// перезакриття» until the month is re-closed, so its figures and the reports built on them
/// stay those of the closing.
pub struct ClosedMonthIsCurrent;

/// Code of [`ClosedMonthIsCurrent`].
pub const CLOSED_MONTH_IS_CURRENT: &str = "engine.closed_month_is_current";

impl Invariant for ClosedMonthIsCurrent {
    fn code(&self) -> &str {
        CLOSED_MONTH_IS_CURRENT
    }

    fn label(&self) -> &str {
        "Закритий місяць не змінювали після закриття"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 7 (запобігання непомітному виправленню записів); Положення № 88 п. 4.11 (виправлення — у періоді, коли виявлено помилку)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3, `Cl·Bus` + `Ap` (a finding → the block of the closing of a later month → the block of
    /// the approval of the statements). The closing of a month is refused before its steps while
    /// the previous closed month needs re-closing (the orchestrator, `check_previous_actual`: its
    /// fingerprint covers every earlier change of the ledger); `statements.approve` runs the rule
    /// (gate `Approve`): every closed month up to the end of the reporting period must be current.
    /// A `check_rules` of the closing gate during a closing run judges the closed month before the
    /// month being closed.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 7", 2026, 4, 1))
            .also(Basis::new("Положення № 88", "п. 4.11"))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // The months that bear on the area: every closed month up to its end (the figures of a
        // later month and of the statements rest on them). Under a running closing of a month the
        // last closed month before it: the fingerprint of a month covers the ledger from the start
        // up to its last day, so a change of an earlier month changes the fingerprint of every
        // later one too, and one fingerprint per check keeps it linear.
        let running = ctx.read.period_key.and_then(|k| {
            (k.operation == crate::PeriodOperation::ClosingRun && k.org == *org)
                .then(|| Period::of(k.from))
        });
        let upto = Area {
            org: area.org,
            from: running.map(|p| p.prev().first_day()),
            // saturate: a closing not running ends the area where the check ends it
            to: running.map_or(area.to, |p| Some(p.prev().last_day())),
        };
        for (period, doc, status) in closed_months_of_check(ctx, org, &upto)? {
            if status != MonthStatus::NeedsReclose {
                continue;
            }
            let mut f = Finding::new(format!(
                "{} закрито, але після закриття дані місяця змінено: місяць потребує перезакриття",
                period_title(period)
            ))
            .cause("Після закриття місяця змінено його документи, курси, облікову політику, норми законодавства або дані модулів, що впливають на закриття")
            .fix("Перегляньте звіт впливу перезакриття, відкрийте місяць і закрийте його знову")
            .key(links::value(&MonthKey { period }))
            .details(links::value(&MonthKey { period }));
            if let Some(d) = doc {
                f = f.document(d);
            }
            out.push(f);
        }
        Ok(())
    }
}

/// `engine.verdicts_current` — every remembered verdict of a closed month that is valid now (no
/// class of its inputs changed after its stamp, [`super::verdicts`]) equals the full
/// computation of the inputs. Otherwise the status of a closed month shown without reading the
/// ledger could be wrong — «Закритий» for a month changed after its closing — and the change
/// would go unnoticed (Закон № 996-XIV ст. 9 ч. 7), so `integrity.start` computes every such
/// month in full (one reading of the ledger an organization) and reports a difference: a write
/// that missed its mark, a class of the input not read, a hand edit of the derived tables.
pub struct VerdictsCurrent;

impl Invariant for VerdictsCurrent {
    fn code(&self) -> &str {
        "engine.verdicts_current"
    }

    fn label(&self) -> &str {
        "Збережені вердикти закритих місяців і документів збігаються з повним перерахунком"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 7 (запобігання непомітному виправленню записів)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 7", 2026, 4, 1))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.21.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
            .violation_test("engine/crates/engine/src/accounting/closing/verdicts.rs::a_write_past_the_writer_is_reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for period in super::verdicts::check_current(&ctx.read, org)?
            .into_iter()
            .filter(|p| {
                area.from.is_none_or(|f| p.last_day() >= f)
                    && area.to.is_none_or(|t| p.last_day() <= t)
            })
        {
            out.push(
                Finding::new(format!(
                    "{}: збережений вердикт закриття не збігається з даними — дані місяця змінено, а програма вважає їх незмінними",
                    period_title(period)
                ))
                .cause("Облікові дані місяця змінено в обхід позначок змін (не через записувача програми)")
                .fix("Повідомте про проблему; відкрийте місяць і закрийте його знову: закриття перевіряє дані місяця повністю")
                .key(links::value(&MonthKey { period }))
                .at(period.last_day())
                .details(links::value(&MonthKey { period })),
            );
        }
        // The kept verdicts of the documents: the warnings of a form shown without the trial of the
        // document.
        for (id, date) in crate::platform::verdict::document::check_current(&ctx.read, org)?
            .into_iter()
            .filter(|(_, d)| area.from.is_none_or(|f| *d >= f) && area.to.is_none_or(|t| *d <= t))
        {
            out.push(
                Finding::new(
                    "Збережений вердикт документа не збігається з даними — дані, які читає документ, змінено, а програма вважає їх незмінними",
                )
                .cause("Облікові дані змінено в обхід позначок змін (не через записувача програми)")
                .fix("Повідомте про проблему; запишіть документ повторно — запис перевіряє його дані повністю")
                .document(id)
                .at(date),
            );
        }
        // The remembered reads of what reads ready (Memo): the panel, the deadlines, the signals of
        // the sections — of today, whatever the dates of the area.
        for (_, kind, slot) in crate::platform::verdict::memo::current(&ctx.read, Some(org))? {
            out.push(
                Finding::new(format!(
                    "Запам'ятоване читання «{kind}» не збігається з даними — дані, які воно читає, змінено, а програма вважає їх незмінними"
                ))
                .cause("Облікові дані змінено в обхід позначок змін (не через записувача програми)")
                .fix("Повідомте про проблему; ledgerd bases derived clear стирає запам'ятоване, і читання обчислить його заново")
                .key(serde_json::to_value(MemoKey { memo: &kind, slot: &slot })?),
            );
        }
        Ok(())
    }
}

/// The code of `engine.cost_object_balance_not_negative`.
pub const COST_OBJECT_BALANCE_NOT_NEGATIVE: &str = "engine.cost_object_balance_not_negative";

/// The key of a finding about a remembered read: its kind and its slot.
#[derive(Serialize)]
struct MemoKey<'a> {
    memo: &'a str,
    slot: &'a str,
}

/// The key and the figures of a finding about the balance of a key of the closing.
#[derive(Serialize)]
struct KeyBalance<'a> {
    period: Period,
    account: &'a str,
    object: String,
    balance: Amount,
}

/// `engine.cost_object_balance_not_negative`: at the end of a closed month the balance of 23 and 24
/// by every cost object (the key of the closing, [`crate::ports::cost_object_key`]; the keys of an
/// item and the pool are judged by `engine.wip_not_credit` by division and item) is not negative:
/// work in progress is an asset (НП(С)БО 9 п. 6), a credit balance of an object of costs is a
/// write-off above its costs. The step «Собівартість наданих послуг» keeps a write-off within the
/// balance of its key; the rule sees the base as a whole (a manual operation after the closing, a
/// step of another module).
pub struct CostObjectBalanceNotNegative;

impl Invariant for CostObjectBalanceNotNegative {
    fn code(&self) -> &str {
        COST_OBJECT_BALANCE_NOT_NEGATIVE
    }

    fn label(&self) -> &str {
        "Після закриття місяця залишок 23 і 24 за кожним об'єктом витрат не від'ємний"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 9 «Запаси» п. 6 (незавершене виробництво — актив за об'єктами витрат); Інструкція № 291, рах. 23, 24"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("НП(С)БО 9", "п. 6", 2025, 12, 23))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Business)
            .since("0.22.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for (period, doc) in closing_months_in(ctx, org, area)? {
            // Both accounts of the ceiling Р with a cost object; only the keys of a cost object are
            // judged here, and such a key reads no slot — 24 keeps the item in another slot than
            // 23, which does not matter to it.
            for account in [acc::PRODUCTION, crate::acc::PRODUCTION_DEFECTS.code()] {
                if ctx.chart.get(account).is_none() {
                    continue;
                }
                let mut by_key: std::collections::BTreeMap<crate::ports::CostObjectKey, Amount> =
                    std::collections::BTreeMap::new();
                for row in ctx.read.account_balance_by_side(
                    org,
                    &AccountQuery::new(account),
                    end_of(period),
                )? {
                    *by_key
                        .entry(crate::ports::cost_object_key(&row.side.read()))
                        .or_default() += row.net;
                }
                for (key, balance) in by_key.into_iter().filter(|(_, b)| b.is_negative()) {
                    // The keys of an item and the pool are those of `engine.wip_not_credit` (by
                    // division and item): one rule per key, no second finding of one balance.
                    let Some(object) = key.cost_object().map(|id| id.to_string()) else {
                        continue;
                    };
                    let name = format!("«{}»", ctx.read.names().opt(Some(&object)));
                    let mut f = Finding::new(format!(
                        "Після закриття {} рахунок {account} за {name} має кредитове сальдо {}",
                        period_title(period).to_lowercase(),
                        money(-balance)
                    ))
                    .cause("На собівартість чи інший рахунок списано більше, ніж витрат об'єкта на рахунку: незавершене виробництво не може бути від'ємним")
                    .fix("Перегляньте картку рахунку за об'єктом витрат, виправте списання і перезакрийте місяць")
                    .link(account_card(org, period, account))
                    .key(links::value(&KeyBalance {
                        period,
                        account,
                        object: object.clone(),
                        balance: Amount::ZERO,
                    }))
                    .at(period.last_day())
                    .details(links::value(&KeyBalance {
                        period,
                        account,
                        object,
                        balance,
                    }));
                    if let Some(d) = doc {
                        f = f.document(d);
                    }
                    out.push(f);
                }
            }
        }
        Ok(())
    }
}

pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.rule(ClosedMonthIncomeExpenseZero);
    app.rule(ClosedYearResultZero);
    app.rule(ClosedMonthIsCurrent);
    app.rule(VerdictsCurrent);
    app.rule(CostObjectBalanceNotNegative);
    super::sign_rules::register(app);
    super::recompute::register(app);
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;
    use crate::testing::TestApp;

    /// A step of «another module» that posts after the closing steps of the core: an expense
    /// after `close_income_expense` (70) and a transfer to 79 after `close_79` (90).
    struct LateStep {
        order: u32,
        dr: &'static str,
        cr: &'static str,
    }

    impl ClosingStep for LateStep {
        fn version(&self) -> u32 {
            1
        }
        fn code(&self) -> &str {
            "test_late"
        }
        fn label(&self) -> &str {
            "Тестовий крок після закриття результату"
        }
        fn order(&self) -> u32 {
            self.order
        }
        fn scope(&self) -> StepScope {
            StepScope::EveryMonth
        }
        fn run(
            &self,
            _tx: &mut StepCtx<'_, '_>,
            _org: &Id,
            _period: Period,
        ) -> Result<StepOutcome> {
            let mut out = StepOutcome::default();
            out.movements.entry(
                GlEntry::new(self.dr, self.cr, Amount::from_int(500)).content("Тестова проводка"),
            );
            Ok(out)
        }
    }

    fn app(step: LateStep) -> TestApp {
        TestApp::builder()
            .today(kernel::parse_date("2027-01-20").unwrap())
            // The step declares no `posts_to`, so the order rules of the registry
            // (`order_violations`) do not stop it: the test imitates a defect of a module.
            .configure(move |m| {
                let mut app = m.app().core();
                app.closing_step(LateStep { ..step });
            })
            .build()
    }

    fn final_checks(r: &serde_json::Value) -> serde_json::Value {
        r["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["code"] == "final_checks")
            .cloned()
            .unwrap()
    }

    /// The violation case of `engine.closed_month_income_expense_zero`: an expense posted after the
    /// closing of classes 7 and 9 (step 75 → Дт 92 Кт 685 500,00) stays on 92: the step
    /// «Контрольні перевірки» stops the closing with the error of the rule.
    #[test]
    fn an_expense_left_after_the_closing_of_class_9_stops_the_month() {
        let mut t = app(LateStep {
            order: 75,
            dr: "92",
            cr: "685",
        });
        let org = t.org("ТОВ «Пізній крок»");
        let r = t.close_month(json!({"org": org, "period": "2026-01"}));
        assert_eq!(r["closed"], false, "{r:#}");
        let step = final_checks(&r);
        let d = &step["diagnostics"][0];
        assert_eq!(
            d["code"], "engine.closed_month_income_expense_zero",
            "{step:#}"
        );
        assert_eq!(d["severity"], "ERROR");
        assert!(
            d["message"].as_str().unwrap().starts_with(
                "Після закриття рахунок 92 «Адміністративні витрати» має сальдо 500,00 грн"
            ),
            "{d:#}"
        );
    }

    /// The violation case of `engine.closed_year_result_zero`: a transfer to 79 after `close_79` (step
    /// 95 → Дт 441 Кт 791 500,00) in December leaves 79: the closing of December stops.
    #[test]
    fn a_result_left_after_the_closing_of_79_stops_december() {
        let mut t = app(LateStep {
            order: 95,
            dr: "441",
            cr: "791",
        });
        let org = t.org("ТОВ «Пізній результат»");
        // January — November close: 79 is closed to 44 only at the end of the year
        for m in 1..=11 {
            let period = format!("2026-{m:02}");
            let r = t.close_month(json!({"org": org, "period": period}));
            assert_eq!(r["closed"], true, "{r:#}");
        }
        let r = t.close_month(json!({"org": org, "period": "2026-12"}));
        assert_eq!(r["closed"], false, "{r:#}");
        let step = final_checks(&r);
        let codes: Vec<&str> = step["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d["code"].as_str())
            .collect();
        assert!(
            codes.contains(&"engine.closed_year_result_zero"),
            "{step:#}"
        );
    }
}
