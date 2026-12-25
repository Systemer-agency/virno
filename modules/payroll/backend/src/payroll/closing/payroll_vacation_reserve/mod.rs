//! Vacation reserve (забезпечення виплат відпусток, 471) and vacation balances.
//!
//! * Policy `vacationReserve` with `vacationReservePercent` (НП(С)БО 11 «Зобов'язання», п. 13
//!   абз. 2: every month the accrued wage × the percent of the planned vacation pay with ESV to the
//!   planned wage fund; Інструкція № 291, субрах. 471; the step belongs to payroll, order 31,
//!   before the cost calculation 32–40). Every month the step `payroll.vacation_reserve` charges
//!   the percent of the month's wage fund to the reserve: Dt 23/91/92/93 — Ct 471. The vacation pay
//!   is then charged to the reserve (Dt 471 Ct 661) instead of the expenses: the pay of the
//!   vacations the reserve is made for and the compensation of unused vacation days on dismissal,
//!   with their ESV ([`charged_to_reserve`]).
//! * The reserve is used only within its credit balance (НП(С)БО 11 п. 4: a provision is a
//!   liability, п. 16, 17; Інструкція № 291, рах. 47). The uses of a month above the balance of 471
//!   at its end (with the accrual of the month) are expenses of the month: the step reverses them
//!   from 471 to the expense accounts of the employees ([`charge_excess`]). So 471 has no debit
//!   balance at the end of a month.
//! * The first month of a reserve introduced in the course of the accounting (НП(С)БО 6 п. 4, 11,
//!   12): the need on the start of the year goes Dt 441 Ct 471, and its growth up to the month
//!   before goes to the expenses ([`initial_provision`]).
//! * December: the inventory of the reserve (НП(С)БО 11, п. 17: reviewed on every balance date).
//!   The reserve needed on 31.12 sums, over every employee, the unused days of the vacations the
//!   right to which accumulates ([`INVENTORIED_KINDS`]) × the Order 100 daily average × (1 + ESV
//!   rate). A shortage is charged, an excess is reversed (red storno). The balance of 471 already
//!   holds every use of the year (vacation pay, compensations and their ESV), so the correction is
//!   the need minus both that balance and the accrual of the month.
//! * Vacation balances: 24 calendar days of the annual main vacation for a working year (ст. 6
//!   Закону «Про відпустки»), proportionally for an incomplete one, rounded up in favour of the
//!   employee. Time not counted for the vacation is excluded (ст. 9: leave to care for a child,
//!   suspension, leave without pay above 15 days a year). The used days are the annual vacations
//!   granted.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use engine::costs::Class8Element;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::Kind;
use kernel::{Days, FractionalDays, Rounding};

use crate::hr::round_days;
use crate::hr::{HrPolicy, VacationDaysRounding};

use crate::hr::Employee;
use crate::hr::WageDims;
use crate::hr::{Timeline, VacationRights, vacation_rights};
use crate::model::policy::PayrollPolicy;
use crate::payroll::calc::average::{Average, AverageInputs, AverageResult, Missing, months_span};
use crate::payroll::calc::{ACCRUAL_DOC, AccrualRow, Env, accrual_rows, doc_period};
use crate::payroll::documents::interim;
use crate::payroll::documents::posting::{SubValues, WageAccounts, entry, seeded};
use crate::payroll::model::catalogs::accrual_kind::Method;
use crate::payroll::model::rates::Rates;
use crate::payroll::rules::notices::PayrollClosingNotice as N;
use engine::notice::Notice;

mod inventory;
mod need;
mod parts;

pub use inventory::INVENTORY_TABLE;
use inventory::{InventoryRow, InventoryTable};
use need::{ReserveDaily, days_of, estimate_diagnostics, need_on};
// The part of the provision and its 471 analytic: the closing step, the vacation accrual and the
// opening-balance hook of the setup wizard (`SetupStep::opening_account_rows`) split a 471
// row by this one rule.
use parts::{
    PartWeights, ReserveKey, ReserveSum, by_regulated, held, reserve_entries, split_over,
    split_parts, split_sets,
};
pub(crate) use parts::{ReservePart, reserve_side};

/// Account of the vacation reserve.
pub const RESERVE_ACCOUNT: &str = engine::acc::VACATION_PROVISION.code();
/// Code of the step (the source of its rows on the closing document).
pub const STEP_CODE: &str = "payroll.vacation_reserve";
/// The note of the step in a month when the policy creates no reserve and 471 still has the
/// balance of one created before ([`reserve_in_use`]).
pub const RESERVE_BALANCE_USED: &str = "Забезпечення виплат відпусток не створюється, залишок рахунку 471, створений раніше, використовується за призначенням до повного вичерпання: відпускні й ЄСВ на них списуються за рахунок забезпечення, частина понад залишок — на витрати місяця; залишок не сторнується і не списується через 441 чи 719";

/// Kinds of vacations (`vacation.vacationKind`) whose pay the reserve does not cover. The right to
/// them does not pass to future periods, so they are not «виплати за невідпрацьований час, що
/// підлягають накопиченню» (НП(С)БО 26 п. 3). They are an obligation of the period the absence is
/// paid for (НП(С)БО 26 п. 7 абз. 2), not a use of the provision (НП(С)БО 11 п. 16: «лише тих
/// витрат, для покриття яких воно було створено»). The criterion is whether the right accumulates,
/// not the kind of the vacation: unused days are used later or compensated on dismissal (ст. 24
/// ч. 1 Закону «Про відпустки» names only the annual vacations and the additional one of ст. 19).
/// * The study vacations (ст. 13–15) and the creative one (ст. 16) are kinds apart from the annual
///   ones (ст. 4 п. 2, 3), granted for a session or a work and not compensated.
/// * The additional Chornobyl vacation (Закон № 796-XII ст. 20 ч. 1 п. 22: «14 робочих днів на
///   рік»; ст. 24 Закону «Про відпустки» does not name it) is not compensated on dismissal. The
///   state budget finances its pay through the Pension Fund (ст. 63 Закону № 796-XII; Порядок № 936
///   п. 4 пп. 9, п. 5), so it is not even an obligation that the employer's reserve covers (how the
///   reimbursement is posted is not covered, unverified).
///
/// * The additional leave of ст. 16-2 Закону «Про відпустки» (учасники бойових дій та ін.): «14
///   календарних днів на рік», not an annual vacation. It is not carried over and not compensated
///   (ч. 3 ст. 2, ч. 1 ст. 24), so the right does not accumulate: an expense of the period.
/// * The leave at the birth of a child (ст. 19-1) is granted once and not compensated (п. 5 Порядку
///   № 693), so no right accumulates either.
/// * The leave in connection with the adoption of a child (ст. 18-1) is a one-off social leave
///   (ст. 4 п. 4). It is granted on an event, not earned by the time worked, and not compensated on
///   dismissal (ч. 1 ст. 24 names the annual ones and ст. 19), so no right accumulates.
///
/// The other paid kinds keep their pay on 471: the annual main and additional ones (ст. 6–8) and
/// the additional one for employees with children (ст. 19).
pub const NOT_ACCUMULATING_KINDS: &[&str] = &[
    "STUDY",
    "CREATIVE",
    "CHORNOBYL",
    "VETERAN",
    "BIRTH",
    "ADOPTION",
];

/// The kind of the additional leave of a person affected by the Chornobyl disaster (Закон № 796-XII
/// ст. 20 ч. 1 п. 22, ст. 21 ч. 1 п. 1). The employer pays it at the expense of the State Budget
/// through the body of the Pension Fund (ст. 63; Порядок № 936 п. 4 пп. 9, п. 5, 6).
pub const CHORNOBYL_KIND: &str = "CHORNOBYL";

/// The account of the right to the budget money for the Chornobyl leave: «інші дебітори», with the
/// body of the Pension Fund as the counterparty.
pub const CHORNOBYL_RECEIVABLE_ACCOUNT: &str = engine::acc::OTHER_DEBTORS.code();
/// The income of that compensation (Кт 718).
pub const CHORNOBYL_INCOME_ACCOUNT: &str = engine::acc::DONATED_CURRENT_ASSETS_INCOME.code();

/// The budget money for the Chornobyl leave compensates expenses already borne, so it is a
/// receivable and income in the period of the expense (НП(С)БО 15 п. 19): Дт 377 [орган ПФУ] Кт 718
/// for the vacation pay (the vacation document) and for the ESV charged on it (the monthly payroll
/// of the month of action). The money received is Дт 311 Кт 377 (the bank receipt). Whether the ESV
/// is part of the financing is unverified: the form of the calculation (наказ Мінсоцполітики
/// № 110-Н) is not checked. Returns the entry of an `amount` (the content names what it
/// compensates).
pub fn chornobyl_compensation_entry(
    ctx: &dyn PostingReads,
    chart: &Chart,
    amount: Amount,
    content: String,
) -> Result<Option<GlEntry>> {
    if amount.is_zero() {
        return Ok(None);
    }
    let Some(pfu) = ctx
        .catalog_by_code(
            "counterparty",
            crate::payroll::documents::payroll_accrual::PFU_CODE,
        )?
        .map(|c| c.id)
    else {
        return Err(Error::business(
            "Не знайдено контрагента «Пенсійний фонд України» (код pfu) для рахунку 377: компенсація «чорнобильської» відпустки з бюджету",
        ));
    };
    let dr = SubValues {
        counterparty: Some(pfu),
        ..Default::default()
    };
    Ok(Some(entry(
        chart,
        CHORNOBYL_RECEIVABLE_ACCOUNT,
        &dr,
        CHORNOBYL_INCOME_ACCOUNT,
        &SubValues::default(),
        amount,
        content,
    )?))
}

/// The balance kinds of vacations whose unused days the inventory of 31.12 counts: the vacations
/// the right to which accumulates (НП(С)БО 26 п. 3, 7). These are the annual main and additional
/// ones (Положення № 879 розд. III п. 8.2: «днів невикористаної працівниками підприємства щорічної
/// відпустки»; Закон «Про відпустки» ст. 4 п. 1: ст. 6, 7, 8 and other laws) and the additional one
/// for employees with children (ст. 19: compensated for all unused days on dismissal, ст. 24 ч. 1;
/// the narrower words of п. 8.2 do not cancel the recognition of the liability by the standard).
/// The vacation pay of these kinds is charged to the reserve ([`charged_to_reserve`]). The
/// inventory counts neither the Chornobyl days nor those of ст. 16-2 ([`NOT_ACCUMULATING_KINDS`]).
pub const INVENTORIED_KINDS: &[&str] = &["ANNUAL", "ADDITIONAL", "CHILDREN"];

/// Whether an accrual of method `method` is charged to the vacation reserve (Dt 471) when the
/// policy keeps one. `vacation_kind` is the kind of the vacation document of the row, or `None` if
/// the row is not from a vacation document (the monthly payroll, the dismissal).
///
/// * The vacation pay is charged unless the vacation is of [`NOT_ACCUMULATING_KINDS`].
/// * The compensation of unused vacation days (on dismissal, ст. 24 Закону «Про відпустки», or
///   entered in the payroll) pays the days the reserve was made for (Положення № 879 розд. III
///   п. 8.2; НП(С)БО 26 п. 3: not a «виплата при звільненні», the right was earned before;
///   Інструкція № 5 п. 2.2.12 puts it with the vacation pay; НП(С)БО 11 п. 16).
///
/// The ESV on these amounts follows them (Інструкція № 291, субрах. 471: «забезпечення обов'язкових
/// відрахувань … на загальнообов'язкове державне соціальне страхування»). The documents charge them
/// to 471 in full. If the uses of a month exceed the balance of 471 at its end, the closing step
/// moves the excess to the expenses of the month ([`charge_excess`]), the same for the vacation pay
/// and the compensation.
pub fn charged_to_reserve(method: Method, vacation_kind: Option<&str>) -> bool {
    match method {
        Method::Compensation => true,
        Method::Vacation => !vacation_kind.is_some_and(|k| NOT_ACCUMULATING_KINDS.contains(&k)),
        Method::Salary
        | Method::SickEmployer
        | Method::SickPfu
        | Method::Topup
        | Method::Retro
        | Method::Benefit
        | Method::AdvanceOffset
        | Method::Indexation
        | Method::Maternity
        | Method::Gph
        | Method::Overtime
        | Method::Night
        | Method::Evening
        | Method::Weekend
        | Method::Allowance
        | Method::AverageOther
        | Method::Severance
        | Method::Idle
        | Method::Manual
        | Method::DelayCompensation
        | Method::ForcedAbsence
        | Method::LowerPaidDifference => false,
    }
}

/// Whether the vacation pay and the compensations ([`charged_to_reserve`]) of a document dated
/// `date` are charged to 471. They are charged if the policy keeps the reserve (`policy_keeps`), or
/// if it no longer does but 471 still has a credit balance at the end of the month before (in a
/// base that starts later than that, the opening balance). The balance of a reserve created before
/// the enterprise became a micro-enterprise (НП(С)БО 25 розд. I п. 7 grants the right «не
/// створювати забезпечення») is not reversed and not written off through 441 or 719: it is used for
/// its purpose until it is spent. After the transition, only the creation of a new reserve stops
/// (НП(С)БО 11 п. 16: «Забезпечення використовується для відшкодування лише тих витрат, для
/// покриття яких воно було створено»). The uses of the month above the balance go to the expenses
/// at the closing ([`charge_excess`]), so the balance is used to the kopeck and 471 never turns
/// debit.
pub fn reserve_in_use(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    date: NaiveDate,
    policy_keeps: bool,
) -> Result<bool> {
    if policy_keeps {
        return Ok(true);
    }
    let Some(mut eve) = date.with_day(1).and_then(|d| d.pred_opt()) else {
        return Ok(false);
    };
    // A base that starts later than that month uses its opening balance (the day before the start).
    if let Some(opening) = engine::closing::accounting_start(ctx, org)?.and_then(|d| d.pred_opt())
        && opening > eve
    {
        eve = opening;
    }
    Ok(ctx
        .account_net(
            org,
            &AccountQuery::new(RESERVE_ACCOUNT),
            MomentBound::end_of_day(eve),
        )?
        .is_negative())
}

/// The accounts the step posts to: the expenses (23, 91–93) against the provision (471), the
/// initial provision (Дт 441 Кт 471), the ЄСВ on its card (the group 65) and the uses of the
/// provision (Дт 471 Кт 661 / 663).
const POSTS_TO: &[&str] = &[
    engine::acc::PRODUCTION.code(),
    engine::acc::OVERHEADS.code(),
    engine::acc::ADMINISTRATIVE_EXPENSES.code(),
    engine::acc::SELLING_EXPENSES.code(),
    engine::acc::RETAINED_PROFIT.code(),
    engine::acc::VACATION_PROVISION.code(),
    engine::core_catalogs::INSURANCE_GROUP,
    engine::acc::WAGES.code(),
    engine::acc::OTHER_EMPLOYEE_PAYMENTS.code(),
];

pub struct ReserveOfDocument<'c> {
    /// [`reserve_in_use`] for the rows of one document: it is read at the first row charged to the
    /// reserve and kept, and never read for a document without one, because the balance of 471
    /// decides nothing for the other rows (a payroll, a first-half accrual or its ESV without
    /// vacation pay reads no balance).
    ctx: &'c dyn engine::PostingReads,
    org: Id,
    date: NaiveDate,
    policy_keeps: bool,
    known: Option<bool>,
}

impl<'c> ReserveOfDocument<'c> {
    /// The reserve of a document of `org` dated `date` (see [`reserve_in_use`]), not read yet.
    pub fn new(
        ctx: &'c dyn engine::PostingReads,
        org: Id,
        date: NaiveDate,
        policy_keeps: bool,
    ) -> Self {
        ReserveOfDocument {
            ctx,
            org,
            date,
            policy_keeps,
            known: None,
        }
    }

    /// Whether the rows of the document charged to the reserve go to 471 ([`reserve_in_use`]).
    pub fn in_use(&mut self) -> Result<bool> {
        if let Some(known) = self.known {
            return Ok(known);
        }
        let known = reserve_in_use(self.ctx, &self.org, self.date, self.policy_keeps)?;
        self.known = Some(known);
        Ok(known)
    }
}

/// Unused days of the [`INVENTORIED_KINDS`] of an employee on `on`: the days the inventory of
/// 31.12 provides for.
pub fn reserve_days(env: &Env<'_>, emp: &Employee, tl: &Timeline, on: NaiveDate) -> Result<i64> {
    let r = vacation_rights(env.ctx, &env.org, emp, tl, on, None)?;
    days_of(env.ctx, &env.org, on, &r)
}

/// The rounding of the vacation days of the organization on `on` (`hr.vacationDaysRounding`).
fn days_rounding(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    on: NaiveDate,
) -> Result<VacationDaysRounding> {
    Ok(HrPolicy::for_org(ctx, org, on)?.vacation_days_rounding)
}

/// Whole days for an exact number of days by the policy `hr.vacationDaysRounding` (`ARITHMETIC`
/// rounds half up, `UP` rounds up). They are the days the program would compensate on the same date
/// (НП(С)БО 11, п. 15: the resources needed to settle the obligation; Положення № 879, розд. III
/// п. 8.2; **(unverified)**).
fn whole_days(days: FractionalDays, rounding: VacationDaysRounding) -> Result<i64> {
    round_days(days, rounding)
        .whole_days()
        .map(Days::get)
        .ok_or_else(|| Error::internal(format!("днів відпустки {} забагато", days.decimal())))
}

/// Vacation balance of an employee on a date.
#[derive(Debug, Clone, PartialEq)]
pub struct VacationBalance {
    /// Days of employment counted for the vacation.
    pub counted_days: i64,
    pub entitled: i64,
    pub used: i64,
    pub unused: i64,
}

/// Vacation balance on `on` (the annual main vacation) by working years
/// ([`crate::hr::queries::vacation_rights`]). It takes into account the length of service under
/// ст. 9, the duration under ст. 6 (24, 26, 30, 31 days or by the collective agreement), the
/// opening balances and the days compensated on dismissal. It adds up the exact days of all the
/// working years and rounds only the totals by the policy `hr.vacationDaysRounding`, so «належить −
/// використано = невикористано» holds. The used days are whole (vacations are granted in whole
/// days).
pub fn vacation_balance(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    on: NaiveDate,
) -> Result<VacationBalance> {
    let r = vacation_rights(env.ctx, &env.org, emp, tl, on, None)?;
    let rounding = days_rounding(env.ctx, &env.org, on)?;
    let mut counted_days = 0;
    let (mut entitled, mut used) = (FractionalDays::ZERO, FractionalDays::ZERO);
    for y in r.working_years() {
        counted_days += y.counted;
        if let Some(k) = y.kinds.iter().find(|k| k.kind == "ANNUAL") {
            entitled += k.accrued + k.opening - k.compensated;
            used += k.used;
        }
    }
    let unused = r
        .total("ANNUAL")
        .map(|t| t.balance)
        // saturate: an employee without a right to the annual vacation (no record of it) has no unused days
        .unwrap_or_default()
        .positive_part();
    Ok(VacationBalance {
        counted_days,
        entitled: whole_days(entitled, rounding)?,
        used: whole_days(used, rounding)?,
        unused: whole_days(unused, rounding)?,
    })
}

/// The wage fund of a month by the place of the wages ([`ReserveKey`]: the expense account, the
/// division, the values of R of the address). It takes the accruals of the posted payroll and of
/// separate documents dated in the month (vacation pay, compensations, sick pay, maternity and
/// civil-law fees are not in the base).
fn wage_fund(ctx: &ReadCtx<'_>, env: &Env<'_>, p: Period) -> Result<BTreeMap<ReserveKey, Fund>> {
    let mut docs = Vec::new();
    // Reads the monthly payrolls of the month through the index of accounting months.
    for id in env
        .ctx
        .posted_document_heads_of_period(&env.org, &[ACCRUAL_DOC], p, p)?
        .into_iter()
        .map(|d| d.id)
    {
        let d = env.ctx.document(&id)?;
        if d.doc_type == ACCRUAL_DOC {
            // saturate: a stored monthly payroll that has no month counts in the month `p` it is
            // read for.
            let month = doc_period(&d)?.unwrap_or(p);
            docs.extend(accrual_rows(&d, month)?);
        }
    }
    for d in interim::load_month(env.ctx, &env.org, p)? {
        docs.extend(d.rows);
    }
    let mut out: BTreeMap<ReserveKey, Fund> = BTreeMap::new();
    let mut emps: BTreeMap<Id, Employee> = BTreeMap::new();
    let mut timelines: BTreeMap<Id, Timeline> = BTreeMap::new();
    let mut counted: Vec<AccrualRow> = Vec::new();
    for r in docs {
        let Some(k) = env.kinds.get(&r.kind) else {
            continue;
        };
        if k.credit_account != engine::acc::WAGES.code()
            || !k.esv
            || matches!(k.method, Method::Vacation | Method::Compensation)
        {
            continue;
        }
        if let std::collections::btree_map::Entry::Vacant(v) = emps.entry(r.employee) {
            let e = Employee::load(env.ctx, &r.employee)?;
            timelines.insert(r.employee, Timeline::load(env.ctx, &env.org, &e)?);
            v.insert(e);
        }
        counted.push(r);
    }
    // The fund of a month goes by the expense accounts of the accruals: the wages after a transfer
    // to the sales division are on 93, and so is their reserve. The ESV that the planned pay of an
    // employee carries is counted as the inventory counts it ([`need_on`]): the general rate, the
    // rate of a person with a disability, or none for a specialist of a Дія Сіті resident in a
    // month the minimum contribution covers.
    let rates = Rates::on(env.ctx, p.first_day())?;
    let diia_covered =
        crate::payroll::queries::diia::surcharge::esv_covered_by_minimum(ctx, &env.org, p)?;
    for (id, e) in &emps {
        let rate = if diia_covered && crate::payroll::queries::diia::is_specialist(e) {
            kernel::Percent::ZERO
        } else {
            rates.esv_percent_for(e.disabled)
        };
        let places = timelines[id].wage_places(e);
        let accounts = WageAccounts::new(&places, &env.kinds, &counted)?;
        for r in counted.iter().filter(|r| r.employee == *id) {
            for (place, amount) in accounts.of(r)? {
                let f = out.entry(ReserveKey::of(&place)).or_default();
                f.fund += amount;
                f.pay_base += amount.decimal() / (Decimal::ONE + rate.fraction());
            }
        }
    }
    Ok(out)
}

/// The wage fund of a place of the wages and its part without the ESV the planned pay carries
/// (the pay part of the monthly provision, [`ReservePart`]).
#[derive(Debug, Clone, Copy, Default)]
struct Fund {
    fund: Amount,
    /// Σ fund of an employee / (1 + his ESV rate), unrounded.
    pay_base: Decimal,
}

impl Fund {
    /// The weights of the two parts of this fund's provision within its regulated key: the pay part
    /// of the fund and its ESV (the rest).
    fn weights(self) -> PartWeights {
        PartWeights::new(self.pay_base, self.fund.decimal() - self.pay_base)
    }

    /// The provision of the month at `percent`, rounded once: the pay part to the kopeck, the ESV
    /// as the rest (НП(С)БО 11 п. 13 абз. 2: the percent includes the ESV).
    fn provision(self, percent: kernel::Percent) -> ReserveSum {
        let amount = self.fund.percent(percent, Rounding::Kopeck);
        let pay = Amount::new(self.pay_base * percent.fraction()).min(amount);
        ReserveSum {
            pay,
            esv: amount - pay,
        }
    }
}

/// Closing step `payroll.vacation_reserve` (order 31). The reserve of production workers is a
/// production cost of the month (НП(С)БО 16 п. 11, 13, 14; НП(С)БО 11 п. 13; Інструкція 291,
/// рахунок 47: Дт 23/91/92/93 Кт 471). So the step runs before the production closing (32–39) and
/// the allocation of 91 (40): at order 58 the reserve would stay on 23 / 91 after them. It still
/// runs before `payroll.check` (60).
pub struct VacationReserveStep;

impl ClosingStep for VacationReserveStep {
    // 2: the reserve is charged by the place of the wages with the values of R of the cost address
    // (`ReserveKey`)
    fn version(&self) -> u32 {
        2
    }
    fn code(&self) -> &str {
        STEP_CODE
    }

    fn label(&self) -> &str {
        "Забезпечення виплат відпусток"
    }

    fn order(&self) -> u32 {
        31
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn posts_to(&self) -> &[&str] {
        // The ЄСВ goes to the account of its card, in group 65.
        POSTS_TO
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let ctx = cx.read();
        let policy = PayrollPolicy::for_org(&ctx, org, period.last_day())?;
        let Some(percent) = policy.reserve_percent() else {
            // Without the right to do without the reserve (НП(С)БО 25 розд. I п. 7), the step warns
            // in a month with a wage fund instead of passing silently. The month is still closed,
            // because the choice is the enterprise's.
            let mut out = StepOutcome::skipped();
            if crate::model::policy::reserve_required(&ctx, org, period.last_day())?
                && !wage_fund(&ctx, &Env::load(&ctx, *org)?, period)?.is_empty()
            {
                out.diagnostics.push(
                    Notice::new(
                        N::VacationReserveOff,
                        crate::model::policy::NO_RESERVE_WARNING,
                    )
                    .into(),
                );
            }
            // The balance of a reserve created before is used until it is spent, with no accrual
            // and no inventory that would reverse it. The uses of the month above the balance go to
            // the expenses of the month.
            if reserve_in_use(&ctx, org, period.first_day(), false)? {
                let chart = ctx.chart()?;
                let mut used = StepOutcome {
                    diagnostics: out.diagnostics,
                    ..StepOutcome::default()
                };
                // The amount reversed is in the entries the step returns.
                let _reversed = charge_excess(&ctx, org, period, Amount::ZERO, &chart, &mut used)?;
                used.diagnostics
                    .push(Notice::new(N::VacationReserveBalanceUsed, RESERVE_BALANCE_USED).into());
                return Ok(used);
            }
            return Ok(out);
        };
        let env = Env::load(&ctx, *org)?;
        let chart = ctx.chart()?;
        let mut out = StepOutcome::default();
        let mut accrued = Amount::ZERO;
        // Counts and rounds the provision by the regulated key (the account and the division), then
        // splits each part between the sets of the values of R. So 23 / 91–93 and 471 are the same
        // to the kopeck as in the books without the types of R.
        for (_, sets) in by_regulated(&wage_fund(&ctx, &env, period)?) {
            let mut fund = Fund::default();
            for (_, f) in &sets {
                fund.fund += f.fund;
                fund.pay_base += f.pay_base;
            }
            // The percent includes the ESV of the planned pay (НП(С)БО 11 п. 13 абз. 2), so there
            // are two parts.
            let sum = fund.provision(percent);
            if sum.total().is_zero() {
                continue;
            }
            accrued += sum.total();
            let text = format!(
                "Забезпечення виплат відпусток за {}: {} % від фонду оплати праці {}",
                period.label_ua(),
                percent.value().normalize(),
                kernel::format_amount_ua(fund.fund)
            );
            let weights: Vec<(ReserveKey, PartWeights)> =
                sets.iter().map(|(k, f)| (k.clone(), f.weights())).collect();
            for (key, part) in split_sets(sum, &weights) {
                reserve_entries(
                    &ctx,
                    &chart,
                    &key,
                    part,
                    |p| format!("{text} — {}", p.label()),
                    &mut out,
                )?;
            }
        }
        if accrued.is_positive() {
            out.diagnostics.push(
                Notice::new(
                    N::VacationReserveAccrued,
                    format!(
                        "Нараховано забезпечення виплат відпусток: {} грн",
                        kernel::format_amount_ua(accrued)
                    ),
                )
                .into(),
            );
        }
        // The reserve introduced in the course of the accounting: the need of the past.
        let initial = initial_provision(&ctx, &env, org, &policy, period, &chart, &mut out)?;
        // The uses of the month above the balance become expenses of the month.
        let excess = charge_excess(&ctx, org, period, accrued + initial, &chart, &mut out)?;
        if period.month() == 12 {
            // The inventory of the reserve on 31.12.
            let on = period.last_day();
            // The calculation of the need, row by row: the same numbers that add up to the need
            // (Положення № 879 розд. III п. 8.2, 8.6: the inventory states the provision «разом із
            // відповідними розрахунками»).
            let mut breakdown = InventoryTable::new(on);
            let need = need_on(&ctx, &env, org, &policy, on, Some(&mut breakdown))?;
            estimate_diagnostics(&need, on, &mut out);
            let (needed, total_needed, without_esv) = (&need.by_key, need.total, need.without_esv);
            // What 471 holds after the entries this step made before the inventory.
            let balance = -ctx.account_net(
                org,
                &AccountQuery::new(RESERVE_ACCOUNT),
                MomentBound::end_of_day(on),
            )? + initial
                + excess;
            let diff = total_needed - (balance + accrued);
            // What 471 holds of each part is its balance by the item of the part on the side of
            // 471: the accountant's opening balance and manual entries with their item, every entry
            // of the program with its part, and this step's entries too.
            let items = (
                seeded(&ctx, ExpenseItem::CODE, ReservePart::Pay.item())?.to_string(),
                seeded(&ctx, ExpenseItem::CODE, ReservePart::Esv.item())?.to_string(),
            );
            let items = (items.0.as_str(), items.1.as_str());
            let booked = ctx.gl_entries(&EntryQuery {
                org: Some(*org),
                to: Some(on),
                account: Some(RESERVE_ACCOUNT.to_string()),
                ..Default::default()
            })?;
            let mut h = held(&chart, booked.iter().map(|b| &b.entry), items)?;
            h += held(&chart, out.movements.gl.iter(), items)?;
            let mut corrections: Vec<(String, Amount)> = Vec::new();
            if !diff.is_zero() {
                // The parts of the correction are the exact remainders of each part (НП(С)БО 11
                // п. 17): the ESV of the need less the ESV on 471, and the pay as the rest (the pay
                // of the need less the pay on 471). If the ESV need falls (a specialist of a Дія
                // Сіті resident), the correction reverses the ESV, not the pay.
                let need_esv: Amount = needed.values().map(|s| s.esv).sum();
                let esv = need_esv - h.esv;
                let parts = ReserveSum {
                    pay: diff - esv,
                    esv,
                };
                for (key, sum) in split_parts(parts, needed)? {
                    if sum.total().is_zero() {
                        continue;
                    }
                    match corrections.iter_mut().find(|(a, _)| *a == key.account) {
                        Some((_, s)) => *s += sum.total(),
                        None => corrections.push((key.account.clone(), sum.total())),
                    }
                    let text = format!(
                        "Інвентаризація забезпечення виплат відпусток на {}: {}",
                        kernel::format_date_ua(on),
                        if diff.is_positive() {
                            "донарахування"
                        } else {
                            "сторно надлишку"
                        }
                    );
                    reserve_entries(
                        &ctx,
                        &chart,
                        &key,
                        sum,
                        |part| format!("{text} — {}", part.label()),
                        &mut out,
                    )?;
                }
            }
            let by_account = if corrections.is_empty() {
                String::new()
            } else {
                format!(
                    " ({})",
                    corrections
                        .iter()
                        .map(|(a, x)| format!("Дт {a} Кт 471 {}", kernel::format_amount_ua(*x)))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            out.diagnostics.push(Diagnostic::from(Notice::new(
                N::VacationReserveInventoryResult,
                format!(
                    "Інвентаризація забезпечення виплат відпусток на {}: потрібно {} грн (невикористані дні × середньоденна × (1 + ЄСВ), розрахунок за працівниками — у таблиці), на рахунку 471 {} грн; коригування {} грн{by_account}{}",
                    kernel::format_date_ua(on),
                    kernel::format_amount_ua(total_needed),
                    kernel::format_amount_ua(balance + accrued),
                    kernel::format_amount_ua(diff),
                    if without_esv > 0 {
                        format!(
                            ". Спеціалістів резидента Дія Сіті без ЄСВ: {without_esv} — їхні відпускні покриває мінімальний страховий внесок (ч. 14¹ ст. 8 Закону № 2464-VI; тимчасово)"
                        )
                    } else {
                        String::new()
                    }
                ),
            )).table(breakdown.finish(total_needed, balance + accrued, diff)));
        }
        if out.movements.is_empty() && out.diagnostics.is_empty() {
            out.skipped = true;
        }
        Ok(out)
    }
}

/// A month is the first month of a reserve introduced in the course of the accounting in this base
/// if the month before it is accounted here (on or after the start of accounting), the policy kept
/// no reserve then, and 471 was left at zero. Had the reserve been kept, 471 would hold the need of
/// the unused days then. Either the enterprise had to keep it (an error of past years, НП(С)БО 6
/// п. 4), or it changes its policy (п. 9, 11, 12.1: applied as if always applied, that is
/// retrospectively, with the effect on the past years through the retained earnings at the start of
/// the year). So at the end of the month:
/// * the need on 31.12 of the previous year goes Dt 441 Ct 471 (the movement of equity «Виправлення
///   помилок» when the reserve is required, НП(С)БО 25 розд. I п. 7, otherwise «Коригування: зміна
///   облікової політики»; Ф4 р. 4010 / 4005);
/// * its growth up to the end of the month before goes to the expenses of the current year (НП(С)БО
///   6 п. 11), by the expense accounts of the need on that day (a decrease is red storno).
///
/// The need is that of the inventory ([`need_on`]): the days of the vacations the right to which
/// accumulates. Returns the amount credited to 471. If the month before is not accounted here (the
/// base starts with this month), the opening balance of 471 carries the provision of the previous
/// accounting, and nothing is charged.
fn initial_provision(
    ctx: &ReadCtx<'_>,
    env: &Env<'_>,
    org: &Id,
    policy: &PayrollPolicy,
    period: Period,
    chart: &Chart,
    out: &mut StepOutcome,
) -> Result<Amount> {
    let Some(eve) = period.first_day().pred_opt() else {
        return Ok(Amount::ZERO);
    };
    let Some(start) = engine::closing::accounting_start(ctx, org)? else {
        return Ok(Amount::ZERO);
    };
    if eve < start
        || PayrollPolicy::for_org(ctx, org, eve)?.vacation_reserve
        || !ctx
            .account_net(
                org,
                &AccountQuery::new(RESERVE_ACCOUNT),
                MomentBound::end_of_day(eve),
            )?
            .is_zero()
    {
        return Ok(Amount::ZERO);
    }
    let year_eve = NaiveDate::from_ymd_opt(period.year(), 1, 1)
        .and_then(|d| d.pred_opt())
        // saturate: the eve of 1 January of a year of the program (`kernel::MIN_YEAR…MAX_YEAR`) always exists; the fallback is never taken
        .unwrap_or(eve);
    let at_eve = need_on(ctx, env, org, policy, eve, None)?;
    // The need on 31.12 of the previous year by its parts, the pay and the ESV, each exactly (two
    // entries Дт 441 Кт 471, with the part on 471).
    let parts_of = |n: &need::Need| {
        let mut s = ReserveSum::default();
        for v in n.by_key.values() {
            s += *v;
        }
        s
    };
    let year_parts = if year_eve == eve {
        parts_of(&at_eve)
    } else {
        parts_of(&need_on(ctx, env, org, policy, year_eve, None)?)
    };
    let at_year = year_parts.total();
    if at_eve.total.is_zero() && at_year.is_zero() {
        return Ok(Amount::ZERO);
    }
    let required = crate::model::policy::reserve_required(ctx, org, eve)?;
    let movement = ctx
        .catalog_by_code(
            "equity_movement",
            if required {
                "error_correction"
            } else {
                "policy_change"
            },
        )?
        .map(|c| c.id.to_string())
        // saturate: the id of the card for the reason of the correction: if the catalog has no such
        // reason, the link stays empty.
        .unwrap_or_default();
    let what = if required {
        "виправлення помилки минулих років (НП(С)БО 6 п. 4)"
    } else {
        "зміна облікової політики (НП(С)БО 6 п. 12.1)"
    };
    for part in ReservePart::ALL {
        let amount = year_parts.part(part);
        if amount.is_zero() {
            continue;
        }
        out.movements.entry(
            GlEntry::between(
                engine::acc::RETAINED_PROFIT.account(),
                engine::acc::VACATION_PROVISION.account(),
                amount,
            )
            .dr_subs(vec![movement.clone()])
            .cr_analytics(chart, &reserve_side(ctx, part)?.analytics()?)
            .content(format!(
                "Початкове забезпечення виплат відпусток: потреба на {} — {what} — {}",
                kernel::format_date_ua(year_eve),
                part.label()
            )),
        );
    }
    estimate_diagnostics(&at_eve, eve, out);
    let growth = at_eve.total - at_year;
    if !growth.is_zero() {
        let text = format!(
            "Початкове забезпечення виплат відпусток: приріст потреби з {} до {}",
            kernel::format_date_ua(year_eve),
            kernel::format_date_ua(eve)
        );
        for (key, sum) in split_over(growth, &at_eve.by_key)? {
            reserve_entries(
                ctx,
                chart,
                &key,
                sum,
                |part| format!("{text} — {}", part.label()),
                out,
            )?;
        }
    }
    out.diagnostics.push(Diagnostic::from(Notice::new(
        N::VacationReserveInitial,
        format!(
            "Забезпечення виплат відпусток запроваджено з {}: початкове забезпечення {} грн — потреба на {} {} грн (Дт 441 Кт 471, {what}) і приріст потреби до {} {} грн (на витрати поточного року, НП(С)БО 6 п. 11)",
            kernel::format_date_ua(period.first_day()),
            kernel::format_amount_ua(at_eve.total),
            kernel::format_date_ua(year_eve),
            kernel::format_amount_ua(at_year),
            kernel::format_date_ua(eve),
            kernel::format_amount_ua(growth)
        ),
    )));
    Ok(at_eve.total)
}

/// The accepted method: the provision is used only within its actual credit balance, the excess
/// goes at once to the expenses of the current period, and 471 is left at zero, never debit. A
/// provision is a liability (НП(С)БО 11 п. 4) and covers only what it was made for (п. 16), so 471
/// is not debit at the end of a month (a balance date of the interim statements, п. 17).
///
/// The documents of the month charge the vacation pay and the compensations (Dt 471 Ct 661) and the
/// ESV on them (Dt 471 Ct 651) to 471 in full. When the balance of 471 at the end of the month,
/// with the credits of this step (`credited`: the accrual of the month and the initial provision),
/// is debit, the excess (not more than the uses of the month) moves to the expenses of the month.
/// The balance covers the uses in proportion of the pay and the ESV (with the ESV of 22 % the pay
/// covered is the balance / 1,22). The rest is reversed from 471 (red storno Dt 471 Ct 661 / 651)
/// and charged to the expense account of the employee on the last day of the month (Dt 23 / 91 / 92
/// / 93 Ct 661 / 651), across the employees in proportion of their pay charged to 471 (the order of
/// the uses within a month is not set, unverified). Returns the amount reversed from 471.
fn charge_excess(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    credited: Amount,
    chart: &Chart,
    out: &mut StepOutcome,
) -> Result<Amount> {
    let (from, to) = (period.first_day(), period.last_day());
    let balance = -ctx.account_net(
        org,
        &AccountQuery::new(RESERVE_ACCOUNT),
        MomentBound::end_of_day(to),
    )? + credited;
    if !balance.is_negative() {
        return Ok(Amount::ZERO);
    }
    let q = engine::gl::CorrQuery::new(RESERVE_ACCOUNT, from, to)
        .by_corr_subconto(1)
        .exclude_source(STEP_CODE);
    // The pay by (settlement account, employee), the ESV by (account, tax).
    let mut pay: BTreeMap<(String, Id), Amount> = BTreeMap::new();
    let mut esv: BTreeMap<(String, Option<Id>), Amount> = BTreeMap::new();
    for r in ctx.corr_turnovers_by_subconto(org, &q)? {
        if r.dr.is_zero() {
            continue;
        }
        // The first subconto of 66 (the employee) and of 65 (the tax). Both are references, read
        // only for these accounts, because another account may keep a code there.
        let sub = || engine::stored_id(r.corr_sub[0].as_deref(), "аналітика рахунку проводки");
        if r.corr.starts_with(engine::acc::EMPLOYEE_PAYMENTS.code())
            && let Some(emp) = sub()?
        {
            *pay.entry((r.corr.clone(), emp)).or_insert(Amount::ZERO) += r.dr;
        } else if r
            .corr
            .starts_with(engine::acc::INSURANCE_SETTLEMENTS.code())
        {
            *esv.entry((r.corr.clone(), sub()?)).or_insert(Amount::ZERO) += r.dr;
        }
    }
    pay.retain(|_, a| a.is_positive());
    esv.retain(|_, a| a.is_positive());
    let pay_total: Amount = pay.values().copied().sum();
    let esv_total: Amount = esv.values().copied().sum();
    let uses = pay_total + esv_total;
    if !pay_total.is_positive() {
        return Ok(Amount::ZERO);
    }
    let excess = (-balance).min_of(uses);
    let covered = uses - excess;
    // The part of the balance that covers the pay is in proportion to the pay in the uses.
    let pay_covered = Amount::new(covered.decimal() * pay_total.decimal() / uses.decimal());
    let pay_excess = pay_total - pay_covered;
    let esv_excess = excess - pay_excess;
    // The storno takes each use from its part on 471: the pay or the ESV.
    let reserve_pay = reserve_side(ctx, ReservePart::Pay)?;
    let reserve_esv = reserve_side(ctx, ReservePart::Esv)?;
    let salary_item = seeded(ctx, ExpenseItem::CODE, ReservePart::Pay.item())?;
    let esv_item = seeded(ctx, ExpenseItem::CODE, ReservePart::Esv.item())?;
    // The employees of the uses, each with the place of their wages at the end of the month. Each
    // entry, keyed by the id, holds the place of the wages (the terms on the date) and the
    // employee.
    let mut accounts = BTreeMap::new();
    for (_, id) in pay.keys() {
        if accounts.contains_key(id) {
            continue;
        }
        let emp = Employee::load(ctx, id)?;
        let tl = Timeline::load(ctx, org, &emp)?;
        let place = tl.dims_on(&emp, to).into_value().wage();
        accounts.insert(*id, (place, emp));
    }
    let label = period.label_ua();
    let mut by_account: Vec<(String, String, Amount)> = Vec::new();
    let mut note = |dr: &str, cr: &str, amount: Amount| match by_account
        .iter_mut()
        .find(|(d, c, _)| d == dr && c == cr)
    {
        Some((_, _, s)) => *s += amount,
        None => by_account.push((dr.to_string(), cr.to_string(), amount)),
    };
    let pay_keys: Vec<(String, Id)> = pay.keys().cloned().collect();
    let pay_weights: Vec<Amount> = pay.values().copied().collect();
    let pay_parts = crate::payroll::domain::rules::split_by_weights(pay_excess, &pay_weights);
    for ((corr, id), part) in pay_keys.iter().zip(pay_parts) {
        if part.is_zero() {
            continue;
        }
        let (place, emp) = &accounts[id];
        let account = &place.expense_account;
        let person = SubValues {
            employee: Some(*id),
            ..Default::default()
        };
        out.movements.entry(entry(
            chart,
            RESERVE_ACCOUNT,
            &reserve_pay,
            corr,
            &person,
            -part,
            format!(
                "Відпускні, компенсація відпустки понад залишок забезпечення за {label}: {} — сторно з 471",
                emp.name
            ),
        )?);
        out.movements.entry(entry(
            chart,
            account,
            &SubValues::wage(place, salary_item),
            corr,
            &person,
            part,
            format!(
                "Відпускні, компенсація відпустки понад залишок забезпечення за {label}: {} — на витрати місяця",
                emp.name
            ),
        )?);
        note(account, corr, part);
    }
    let esv_keys: Vec<(String, Option<Id>)> = esv.keys().cloned().collect();
    let esv_weights: Vec<Amount> = esv.values().copied().collect();
    let esv_parts = if esv_keys.is_empty() {
        Vec::new()
    } else {
        crate::payroll::domain::rules::split_by_weights(esv_excess, &esv_weights)
    };
    for ((corr, tax), part) in esv_keys.iter().zip(esv_parts) {
        if part.is_zero() {
            continue;
        }
        let tax = SubValues {
            tax: *tax,
            ..Default::default()
        };
        out.movements.entry(entry(
            chart,
            RESERVE_ACCOUNT,
            &reserve_esv,
            corr,
            &tax,
            -part,
            format!("ЄСВ на відпускні понад залишок забезпечення за {label} — сторно з 471"),
        )?);
        // The ESV follows the pay of the employees.
        let parts = crate::payroll::domain::rules::split_by_weights(part, &pay_weights);
        for ((_, id), share) in pay_keys.iter().zip(parts) {
            if share.is_zero() {
                continue;
            }
            let (place, emp) = &accounts[id];
            let account = &place.expense_account;
            out.movements.entry(entry(
                chart,
                account,
                &SubValues::charge(place, esv_item),
                corr,
                &tax,
                share,
                format!(
                    "ЄСВ на відпускні понад залишок забезпечення за {label}: {} — на витрати місяця",
                    emp.name
                ),
            )?);
            note(account, corr, share);
        }
    }
    out.diagnostics.push(Diagnostic::from(Notice::new(
        N::VacationReserveExcess,
        format!(
            "Відпускні й компенсації відпустки за {label} з ЄСВ ({} грн) перевищили залишок забезпечення на рахунку 471 ({} грн): з 471 — {} грн ({} грн оплати і {} грн ЄСВ), {} грн — на витрати місяця ({}); дебетового сальдо 471 немає (НП(С)БО 11 п. 4, 16, 17)",
            kernel::format_amount_ua(uses),
            kernel::format_amount_ua(covered),
            kernel::format_amount_ua(covered),
            kernel::format_amount_ua(pay_covered),
            kernel::format_amount_ua(covered - pay_covered),
            kernel::format_amount_ua(excess),
            by_account
                .iter()
                .map(|(d, c, a)| format!("Дт {d} Кт {c} {}", kernel::format_amount_ua(*a)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    )));
    Ok(excess)
}
