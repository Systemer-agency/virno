//! Register `payroll.accruals` (turnovers) holds every accrual: employee, accrual kind, period of
//! action; resources: amount, days. The registration period is the month of the movement date. The
//! file also has the typed reads of its movements (the accrual history for the averages and the
//! retroactive recalculation).
//!
//! Earnings from before the program («Початкові дані для середнього заробітку», `payroll.history`)
//! are not an accrual of any month in the program. That document moves no register, so a month's
//! turnovers are that month's accruals only (= Кт 661 / 663, Закон № 996-XIV ст. 9 ч. 3), and the
//! averages read the initial data from the documents themselves ([`accrual_facts`] = the
//! movements + [`crate::payroll::documents::payroll_history::initial_facts`]).

use crate::payroll::documents::gph_act::{GPH_ACT, GphActHeader};
use crate::payroll::documents::payroll_history::InitialData;
use crate::payroll::model::catalogs::accrual_kind::{AccrualKindItem, Kinds};
use crate::payroll::registers::ledger_rules::{
    ACCRUING, GPH_OTHER, SETTLEMENT, base_meta, employee_of, mismatch, signed_value, under_any,
};
use chrono::NaiveDate;
use engine::kinds;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, RegisterRecord, TypedRow};
use engine::{CheckCtx, Finding, Invariant, InvariantKind, RecorderData, RuleMeta};
use kernel::Days;
use serde_json::json;
use std::collections::BTreeMap;

/// A movement of `payroll.accruals` (turnovers): an accrual of an employee by kind and month of
/// action; the registration period is the month of the movement date.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "payroll.accruals", label = "Нарахування зарплати", turnover)]
pub struct AccrualMove {
    #[dim(label = "Працівник")]
    pub employee: Ref<kinds::Employee>,
    #[dim(label = "Вид нарахування")]
    pub kind: Ref<AccrualKindItem>,
    #[dim(label = "Період дії")]
    pub action_period: Period,
    #[resource(label = "Сума")]
    pub amount: Amount,
    /// The row's days: worked (working) days for a salary row, calendar days for a vacation or sick
    /// leave. The kind's method says which, so this is a number, not a unit.
    #[resource(label = "Дні")]
    pub days: i64,
    /// Period a bonus was accrued for, both ends or none
    /// ([`AccrualMove::with_bonus`]).
    #[attr(label = "Премія за період з")]
    pub bonus_from: Option<NaiveDate>,
    #[attr(label = "Премія за період по")]
    pub bonus_to: Option<NaiveDate>,
    /// Month of the ESV base of a back-dated wage ([`crate::payroll::calc::assign_esv_months`]).
    #[attr(label = "Місяць бази ЄСВ")]
    pub esv_period: Option<Period>,
}

impl AccrualMove {
    /// The movement of a record with a signed amount: a negative amount makes an expense (resources
    /// are stored positive, and the movement carries the sign).
    pub fn signed(&self, negative: bool) -> RegMovement {
        if negative {
            self.expense()
        } else {
            self.receipt()
        }
    }

    /// Sets a bonus's period, kept only if it has both ends, as the averages spread the bonus over
    /// it.
    pub fn with_bonus(mut self, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Self {
        (self.bonus_from, self.bonus_to) = match (from, to) {
            (Some(f), Some(t)) => (Some(f), Some(t)),
            _ => (None, None),
        };
        self
    }
}

pub const ACCRUALS: &str = AccrualMove::CODE;

/// The definition of the register (generated from [`AccrualMove`]).
pub fn def() -> RegisterDef {
    AccrualMove::register_def()
}

/// Bound of the history visible to a document: everything before it. A document that was not
/// saved yet (`seq == 0`) will be placed after every document of its date.
pub fn history_bound(doc: &Document) -> MomentBound {
    if doc.seq == 0 {
        MomentBound::end_of_day(doc.date)
    } else {
        MomentBound::Before(doc.moment())
    }
}

/// One accrual movement (signed).
#[derive(Debug, Clone, PartialEq)]
pub struct AccrualFact {
    pub recorder: Id,
    pub moment: Moment,
    pub employee: Id,
    pub kind: Id,
    pub action: Period,
    /// Month of the ESV base when it is not the month of action (a back-dated wage,
    /// [`crate::payroll::calc::assign_esv_months`]); the movement attribute `esvPeriod`.
    pub esv_month: Option<Period>,
    pub amount: Amount,
    pub days: i64,
    /// Calendar days of sickness from the initial data (excluded only from the Order 1266 base).
    pub excluded_days: Days,
    /// Calendar days without kept earnings from the initial data (excluded from every average).
    pub unpaid_days: Days,
    /// The earnings of the initial data (`payroll.history`), not a movement: taken into averages
    /// only.
    pub initial: bool,
    /// Period a bonus was accrued for (`bonusFrom`, `bonusTo`), used to spread quarterly and annual
    /// bonuses in the averages.
    pub bonus_from: Option<chrono::NaiveDate>,
    pub bonus_to: Option<chrono::NaiveDate>,
}

impl AccrualFact {
    /// Month of the ESV base of the accrual.
    pub fn esv_period(&self) -> Period {
        // saturate: a document that names no period of its own applies to the month of the form or
        // of the document (the register's rule)
        self.esv_month.unwrap_or(self.action)
    }
}

pub(crate) fn signed(sign: i8, a: Amount) -> Amount {
    if sign < 0 { -a } else { a }
}

/// `employee`'s accrual movements of the kinds `kinds` for the month of action `action`, visible at
/// `bound`, excluding the movements of `exclude`. Each kind reads one key of the movement index
/// (employee, kind, month of action): the employee's facts for one month, not the history.
pub fn employee_action_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    action: Period,
    kinds: &[Id],
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    if kinds.is_empty() {
        return Ok(Vec::new());
    }
    let filter = DimFilter::new()
        .dim(AccrualMove::F.employee, &employee)
        .is_in(AccrualMove::F.kind.name(), kinds)
        .dim(AccrualMove::F.action_period, &action);
    employee_key_facts(ctx, org, &filter, None, bound, exclude)
}

/// The key of [`month_facts`] in the memo of a call.
#[derive(Hash, PartialEq, Eq)]
struct MonthFactsKey(Id, Period, MomentBound, Option<AnyDocRef>);

/// `org`'s accrual movements **dated** in `month`, visible at `bound`, excluding the movements of
/// `exclude`. They are read by the date index, once per pass of the call's memo for all employees.
/// These are the facts a month registers (the month's income for the social tax benefit, the
/// accruals whose ESV month is the month of their document).
pub fn month_facts(
    ctx: &dyn PostingReads,
    org: &Id,
    month: Period,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<std::rc::Rc<Vec<AccrualFact>>> {
    engine::posting::memo::remember(ctx, MonthFactsKey(*org, month, bound, exclude), || {
        month_facts_of(ctx, org, month, bound, exclude).map(std::rc::Rc::new)
    })
}

/// [`month_facts`] without the call memo: read every time by bounded reads over the date window of
/// `month`. This is what a calculation keeps once for every employee itself
/// ([`crate::payroll::calc::Env::month_facts`]).
pub fn month_facts_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    month: Period,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    let last = bound.moment().date.min(month.last_day());
    if last < month.first_day() {
        return Ok(Vec::new());
    }
    let list =
        ctx.movements_of_period(ACCRUALS, org, month.first_day(), last, &DimFilter::new())?;
    Ok(facts_of(
        list.into_iter()
            .filter(|m| bound.includes(m.moment) && exclude.is_none_or(|x| m.recorder_id != x.id()))
            .collect(),
    ))
}

/// `employee`'s accrual movements dated from `from` on, visible at `bound`, excluding the movements
/// of `exclude`. It reads one index key (the employee) from a date: the employee's facts for a
/// year, not the history.
pub fn employee_facts_from(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    from: NaiveDate,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    if bound.moment().date < from {
        return Ok(Vec::new());
    }
    let filter = DimFilter::new().dim(AccrualMove::F.employee, &employee);
    employee_key_facts(
        ctx,
        org,
        &filter,
        Some(MomentBound::start_of_day(from)),
        bound,
        exclude,
    )
}

/// `employee`'s accrual movements for the months of action from the first of `months` through the
/// last (of the kinds `kinds`: every kind for the full key), visible at `bound`, excluding the
/// movements of `exclude`. One query reads a range of the index (employee, kind, month of action)
/// per kind and returns the rows in the order of [`accrual_facts`] (filling a payroll reads the
/// months it needs, not the history). The result is a superset of `months`, so readers filter by
/// their own months.
pub fn employee_months_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    months: &[Period],
    kinds: &[Id],
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    let (Some(first), Some(last)) = (months.iter().min(), months.iter().max()) else {
        return Ok(Vec::new());
    };
    if kinds.is_empty() {
        return Ok(Vec::new());
    }
    let filter = DimFilter::new()
        .dim(AccrualMove::F.employee, &employee)
        .is_in(AccrualMove::F.kind.name(), kinds)
        .between(AccrualMove::F.action_period, first, last);
    employee_key_facts(ctx, org, &filter, None, bound, exclude)
}

/// The accrual facts of the document `recorder` (its movements by its key).
pub fn recorder_facts(ctx: &dyn engine::BoundedReads, recorder: &Id) -> Result<Vec<AccrualFact>> {
    let list = ctx
        .recorder_movements(recorder)?
        .into_iter()
        .filter(|m| m.register == ACCRUALS)
        .collect();
    Ok(facts_of(list))
}

/// The accrual movements matching `filter`, which fixes the employee (the register's lead
/// dimension), dated after `after`, visible at `bound`, excluding the movements of `exclude`: a
/// read by the register key. A filter without the employee is an internal error.
fn employee_key_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    filter: &DimFilter,
    after: Option<MomentBound>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    let key = RegKey::from_filter(ctx.app().register_def(ACCRUALS)?, filter).ok_or_else(|| {
        Error::internal(format!(
            "рухи регістру «{ACCRUALS}» працівника читаються лише за ключем (перший вимір)"
        ))
    })?;
    let list = ctx.key_movements(ACCRUALS, org, &key, after, Some(bound))?;
    Ok(facts_of(
        list.into_iter()
            .filter(|m| exclude.is_none_or(|x| m.recorder_id != x.id()))
            .collect(),
    ))
}

/// The accrual history for the averages, visible at `bound`, without the document `exclude`: the
/// register's movements ([`accrual_moves`]) and the initial data earnings (`payroll.history`)
/// posted before `bound`, that is, the earnings of months before the program that the averages use.
pub fn accrual_facts(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    employee: Option<&Ref<kinds::Employee>>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    let initial = InitialData::load(ctx, org)?;
    accrual_facts_in(ctx, org, employee, bound, exclude, &initial)
}

/// [`accrual_facts`] with the initial data of the organization already read: a calculation over
/// many employees reads them once ([`crate::payroll::calc::Env::initial`]).
pub fn accrual_facts_in(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Option<&Ref<kinds::Employee>>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
    initial: &InitialData,
) -> Result<Vec<AccrualFact>> {
    let mut facts = accrual_moves(ctx, org, employee, bound, exclude)?;
    facts.extend(initial.facts(employee, bound, exclude)?);
    Ok(facts)
}

/// The register's accruals visible at `bound`, excluding the movements of `exclude`: only the
/// accruals of months in the program. The initial data are not movements, so the taxes, the ESV
/// base and the checks of the books, which never use them, do not read them. For one employee this
/// reads by the register key through [`employee_accrual_facts`]; for every employee of the
/// organization (`None`) it scans the register, for the checks and reports.
pub fn accrual_moves(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Option<&Ref<kinds::Employee>>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    if let Some(e) = employee {
        return employee_accrual_facts(ctx, org, *e, bound, exclude);
    }
    let mut query = MovementQuery::new(ACCRUALS, *org).through(bound);
    if let Some(x) = exclude {
        query = query.exclude_recorder(x.id());
    }
    let list = ctx.movements(&query)?;
    Ok(facts_of(list))
}

/// One employee's accrual movements visible at `bound`, excluding the movements of `exclude`: a
/// read by the register key, whose lead dimension is the employee. The form of a document paid by
/// the average reads them.
pub fn employee_accrual_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    let list = ctx.key_movements(ACCRUALS, org, &RegKey::of(employee), None, Some(bound))?;
    Ok(facts_of(
        list.into_iter()
            .filter(|m| exclude.is_none_or(|x| m.recorder_id != x.id()))
            .collect(),
    ))
}

/// One employee's accrual history for the averages, visible at `bound`, without the document
/// `exclude`: [`accrual_facts`] for one employee by bounded reads (the form of a document paid by
/// the average reads it). It takes the employee's movements by the register key
/// ([`employee_accrual_facts`]) and initial data (`payroll.history`, not a movement) by the index
/// of the parties ([`InitialData::load_of`]).
pub fn employee_average_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<kinds::Employee>,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AccrualFact>> {
    let mut facts = employee_accrual_facts(ctx, org, employee, bound, exclude)?;
    let initial = InitialData::load_of(ctx, org, employee)?;
    facts.extend(initial.facts(Some(&employee), bound, exclude)?);
    Ok(facts)
}

/// The facts of accrual movements, that is, the accruals of months in the program (the initial data
/// are not movements: [`InitialData`]).
fn facts_of(list: Vec<StoredMovement>) -> Vec<AccrualFact> {
    list.into_iter()
        .filter_map(|m| {
            let a = AccrualMove::from_movement(&m).ok()?;
            let sign = if m.sign < 0 { -1 } else { 1 };
            Some(AccrualFact {
                recorder: m.recorder_id,
                moment: m.moment,
                employee: a.employee.id(),
                kind: a.kind.id(),
                action: a.action_period,
                esv_month: a.esv_period,
                amount: signed(m.sign, a.amount),
                days: sign * a.days,
                excluded_days: Days::ZERO,
                unpaid_days: Days::ZERO,
                initial: false,
                bonus_from: a.bonus_from,
                bonus_to: a.bonus_to,
            })
        })
        .collect()
}

/// `payroll.accruals_match_ledger`.
pub struct AccrualsMatchLedger;

pub const ACCRUALS_MATCH_LEDGER: &str = "payroll.accruals_match_ledger";

impl Invariant for AccrualsMatchLedger {
    fn code(&self) -> &str {
        ACCRUALS_MATCH_LEDGER
    }

    fn label(&self) -> &str {
        "Нарахування зарплати відповідають кредиту рахунків 661, 663"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 66 (аналітичний облік — за кожним працівником і видами виплат)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        base_meta(RuleMeta::of(self))
            .registers(&[ACCRUALS])
            .accounts(&[SETTLEMENT, &[GPH_OTHER]].concat())
            .legal_paths(ACCRUING)
            .violation_test(
                "modules/payroll/backend/tests/it/payroll/settlements.rs::an_accrual_without_its_entry_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !ACCRUING.contains(&doc.doc_type.as_str()) {
            return Ok(());
        }
        let accruals: Vec<&StoredMovement> = doc
            .movements
            .iter()
            .filter(|m| m.register == ACCRUALS)
            .collect();
        let credits = doc.entries.iter().any(|e| {
            under_any(&ctx.chart, &e.entry.cr, SETTLEMENT)
                || (doc.doc_type == GPH_ACT && ctx.chart.is_under(&e.entry.cr, GPH_OTHER))
        });
        if accruals.is_empty() && !credits {
            return Ok(());
        }
        let kinds = Kinds::load(&ctx.read)?;
        // The performer of an act comes from the document, because the 685 side carries the
        // counterparty, not the employee.
        let performer = match ctx.read.document_opt(&doc.id)? {
            Some(d) if doc.doc_type == GPH_ACT => d
                .header
                .read(GphActHeader::F.employee)?
                .map(|e| e.id().to_string()),
            Some(_) | None => None,
        };
        let mut sums: BTreeMap<Option<String>, (Decimal, Decimal)> = BTreeMap::new();
        for m in accruals {
            let f = AccrualMove::F;
            let kind = m.row.ref_id(f.kind)?;
            // A kind that is only taxed (the per diem above the norm): received already, no entry.
            if kind.and_then(|k| kinds.get(&k)).is_some_and(|k| k.tax_only) {
                continue;
            }
            let employee = m.row.dim(f.employee.name()).map(str::to_string);
            sums.entry(employee).or_default().0 += signed_value(m, f.amount.name())?;
        }
        // The advance an act takes (calculator `payroll.gph_advance`, Дт 641 / 642 Кт 663) is a tax
        // posted back, not an accrual.
        for e in doc
            .entries
            .iter()
            .filter(|e| e.source != crate::payroll::calculators::gph_advance::CODE)
        {
            let cr = &e.entry.cr;
            let employee = if under_any(&ctx.chart, cr, SETTLEMENT) {
                employee_of(&ctx.chart, cr, &e.entry.cr_sub)
            } else if doc.doc_type == GPH_ACT && ctx.chart.is_under(cr, GPH_OTHER) {
                performer.clone()
            } else {
                continue;
            };
            sums.entry(employee).or_default().1 += e.entry.amount.decimal();
        }
        for (employee, (register, ledger)) in sums {
            if register == ledger {
                continue;
            }
            // saturate: a text for the user: no employee shows a dash
            let shown = employee.as_deref().map_or("—".to_string(), |e| ctx.name(e));
            out.push(mismatch(
                ctx,
                doc,
                "Нарахування зарплати",
                "кредит 661 / 663",
                json!({"employee": employee}),
                format!("Працівник: {shown}"),
                register,
                ledger,
            ));
        }
        Ok(())
    }
}
