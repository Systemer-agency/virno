//! Register `payroll.settlements` «Розрахунки з працівниками» (balance): the employer's debt to
//! each employee on 661 «Розрахунки за заробітною платою» and 663 «Розрахунки за іншими виплатами»,
//! accrued − withheld − paid. Інструкція № 291 рах. 66: «аналітичний облік розрахунків з
//! працівниками ведеться за кожним працівником, видами виплат та утримань».
//!
//! Every module entry on 661 / 663 moves it in the same posting ([`of_entry`]): the accrual (Кт),
//! the withholding of PDFO and the military levy and the deductions (Дт), the payment (Дт). The
//! declaration of its ledger mirror ([`mirror`]) provides the rule
//! `payroll.settlements_match_ledger` (what a document moved in the register equals Кт − Дт of its
//! entries on 661 / 663 per employee), the core's month-end rule and the register side of «Введення
//! залишків», «Ручна операція» and «Інша операція» on 661 / 663: the opening debt to an employee, a
//! manual accrual or payment move the register by the employee of the entry. The register does not
//! keep 662 «Розрахунки з депонентами»: the module does not deposit wages.

use std::collections::BTreeMap;

use engine::invariants::mirror::From;
use engine::prelude::*;
use engine::{
    Area, Basis, CheckCtx, Cost, EntryPolicy, Finding, Gate, Invariant, InvariantKind, Level,
    Measure, Mirror, Outcome, RuleDecl, RuleMeta, SideRules,
};
use serde_json::json;

use crate::domain::text::fmt_amount;
use crate::hr::EMPLOYEE;
use engine::acc;
use engine::kinds;
use engine::registers::DimDef;
use engine::typed::{DimValue, Kind, Ref, RegisterRecord};

/// A settlement account of the register (Інструкція № 291, субрах. 661 «Розрахунки за заробітною
/// платою», 663 «Розрахунки за іншими виплатами»); each is its own debt group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SettlementAccount {
    /// 661.
    Wages,
    /// 663.
    OtherPayments,
}

impl SettlementAccount {
    /// Both, in the order of the chart.
    pub const ALL: [SettlementAccount; 2] =
        [SettlementAccount::Wages, SettlementAccount::OtherPayments];

    /// The account number.
    pub const fn code(self) -> &'static str {
        match self {
            SettlementAccount::Wages => acc::WAGES.code(),
            SettlementAccount::OtherPayments => acc::OTHER_EMPLOYEE_PAYMENTS.code(),
        }
    }

    /// The account of a number (661, 663).
    pub fn parse(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.code() == code)
    }

    /// The settlement account a posted account (a subaccount of an organization too) belongs to.
    pub fn of(chart: &Chart, account: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|a| chart.is_under(account, a.code()))
    }
}

/// The dimension `account`: the number of the account ([`DimFormat::Account`]).
impl DimValue for SettlementAccount {
    fn dim_def(name: &str, label: &str) -> DimDef {
        DimDef::code(name, label, DimFormat::Account)
    }
    fn dim_text(&self) -> String {
        self.code().to_string()
    }
    fn from_dim(key: &str, text: Option<&str>) -> Result<Option<Self>> {
        match text.filter(|t| !t.is_empty()) {
            None => Ok(None),
            Some(t) => Self::parse(t).map(Some).ok_or_else(|| {
                Error::field(
                    key,
                    format!("Рахунок розрахунків з працівниками — 661 або 663, а не «{t}»"),
                )
            }),
        }
    }
}

/// A movement of `payroll.settlements` (balance): the debt to an employee on a settlement account.
/// An accrual is a receipt; a withholding or a payment is an expense.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "payroll.settlements",
    label = "Розрахунки з працівниками",
    balance
)]
pub struct EmployeeSettlementMove {
    #[dim(label = "Працівник")]
    pub employee: Ref<kinds::Employee>,
    #[dim(label = "Рахунок розрахунків")]
    pub account: SettlementAccount,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// Code of the register.
pub const SETTLEMENTS: &str = EmployeeSettlementMove::CODE;

/// The accounts the register keeps (Інструкція № 291, субрах. 661, 663), each its own group.
pub const ACCOUNTS: &[&str] = &[
    SettlementAccount::Wages.code(),
    SettlementAccount::OtherPayments.code(),
];

/// The definition of the register: the debt by employee and settlement account (generated from
/// [`EmployeeSettlementMove`]).
pub fn def() -> RegisterDef {
    EmployeeSettlementMove::register_def()
}

/// The movement for one entry side on a settlement account: `net` is the side's Кт − Дт (positive
/// for an accrual, negative for a withholding or a payment, the reverse for a red storno). `None`
/// for zero.
pub fn movement(employee: Id, account: SettlementAccount, net: Amount) -> Option<RegMovement> {
    if net.is_zero() {
        return None;
    }
    let record = EmployeeSettlementMove {
        employee: Ref::new(employee),
        account,
        amount: net.abs(),
    };
    Some(if net.is_negative() {
        record.expense()
    } else {
        record.receipt()
    })
}

/// The settlement account (661 or 663) a posted account belongs to.
pub fn settlement_account(chart: &Chart, account: &str) -> Option<&'static str> {
    SettlementAccount::of(chart, account).map(SettlementAccount::code)
}

/// The `payroll.settlements` movements of a module entry: its debit side on 661 / 663 lowers the
/// debt to the subconto's employee, its credit side raises it. A side without an employee has no
/// register key and moves nothing (`engine.entry_required_subconto` requires the employee).
pub fn of_entry(chart: &Chart, e: &GlEntry) -> Vec<RegMovement> {
    let mut out = Vec::new();
    for (account, subs, sign) in [(&e.dr, &e.dr_sub, -1), (&e.cr, &e.cr_sub, 1)] {
        let Some(group) = SettlementAccount::of(chart, account) else {
            continue;
        };
        let employee = chart
            .get(account)
            .and_then(|a| a.subconto_index(kinds::Employee::CODE))
            .and_then(|i| subs[i].as_deref())
            // saturate(own_value): the entry this posting is building, its subconto written from a
            // typed reference of the document (not a value read from the database)
            .and_then(|v| Id::parse(v).ok());
        let Some(employee) = employee else {
            continue;
        };
        let net = if sign < 0 { -e.amount } else { e.amount };
        out.extend(movement(employee, group, net));
    }
    out
}

/// Adds an entry and the movements of `payroll.settlements` of its sides on 661 / 663.
pub fn push(set: &mut MovementSet, chart: &Chart, e: GlEntry) {
    for m in of_entry(chart, &e) {
        set.movement(m);
    }
    set.entry(e);
}

/// The rule of the amount: `payroll.settlements_match_ledger`.
pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "payroll.settlements_match_ledger",
    label: "Розрахунки з працівниками відповідають рахункам 661, 663",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 66 (аналітичний облік — за кожним працівником, видами виплат та утримань)",
    meta,
};

/// The ledger mirror of `payroll.settlements`: 661 and 663 (Кт − Дт), each its own group, per
/// employee. A side may be typed anywhere (the opening debt to an employee, a manual accrual or
/// payment, an «Інша операція» paying an employee): the register follows the entry's employee, and
/// a side without an employee is not mirrored ([`named_employee`]).
pub fn mirror() -> Mirror {
    let f = EmployeeSettlementMove::F;
    let employee = From::Subconto(kinds::Employee::CODE);
    let (wages, other) = (
        SettlementAccount::Wages.code(),
        SettlementAccount::OtherPayments.code(),
    );
    Mirror::on(SETTLEMENTS, &[wages])
        .when(f.account.name(), wages)
        .sign(-1)
        .dim(f.employee.name(), employee)
        .or_on(&[other])
        .when(f.account.name(), other)
        .sign(-1)
        .dim(f.employee.name(), employee)
        .res(f.amount.name(), Measure::Amount, AMOUNT_RULE)
        .requires(&[EMPLOYEE])
        .filter(f.employee.name(), named_employee)
        .entry_policy(EntryPolicy::ANY)
        .side_rules(&EmployeeSide)
}

/// The keys the mirror keeps: sides with an employee. A 661 / 663 side without one has no register
/// key. The core rule `engine.entry_required_subconto` requires the employee (66: за кожним
/// працівником), so this mirror does not require it a second time: one check, one rule. The setup
/// wizard posts the salary debts before it creates the employee cards and then names them in the
/// rows (`engine/app/lib/features/setup/setup_api.dart`).
fn named_employee(_ctx: &ReadCtx<'_>, value: Option<&str>) -> Result<bool> {
    Ok(value.is_some_and(|v| !v.is_empty()))
}

/// The side rules of `payroll.settlements`: the reason of a required employee.
struct EmployeeSide;

impl SideRules for EmployeeSide {
    fn why(&self, kind: &str) -> &'static str {
        if kind == kinds::Employee::CODE {
            " (Інструкція № 291, рах. 66: розрахунки з працівниками ведуться за кожним працівником; без працівника борг не побачать розрахунковий листок, виплата зарплати й перевірка переплати)"
        } else {
            ""
        }
    }
}

/// The metadata of `payroll.settlements_match_ledger`.
fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    .also(Basis::verified("Інструкція № 291", "рах. 66", 2025, 12, 23))
    .level(Level::L2)
    .gate(Gate::Commit)
    // No accounting scenario and none of the 5 demo templates breaks this rule (checked as Warn: 0
    // findings).
    .outcome(Outcome::Bug)
    .since("0.5.0")
    .cost(Cost::PerRecorder)
    // The documents of the module and of the core; a payment by a money document (operation
    // «Виплата зарплати», «Інша операція») is listed by its capability (`super::register`).
    .legal_paths(&[
        "payroll.accrual",
        "payroll.salary_advance",
        "hr.vacation",
        "hr.dismissal",
        "payroll.gph_act",
        "payroll.salary_payment",
        "opening_balance",
        "manual_operation",
    ])
    .violation_test(
        "modules/payroll/backend/tests/it/payroll/settlements.rs::an_entry_on_661_without_its_settlement_movement_is_rolled_back",
    )
}

/// Code of the rule `payroll.no_overpayment` (template `BalanceSign`).
pub const NO_OVERPAYMENT: &str = "payroll.no_overpayment";

/// `payroll.no_overpayment`: 661 and 663 are passive accounts of the debt to employees, so an
/// employee's debit balance at the end of a month means that more was paid (or withheld) than
/// accrued. This is not forbidden: the advance of the first half of a month is paid before the
/// accrual, and an overpayment at dismissal is withheld later or returned (КЗпП ст. 127 ч. 2 п. 1:
/// утримання зайво виплачених сум через лічильні помилки). So the rule warns at the end of a
/// finished month and at its closing: the step `payroll.check` runs this rule through the registry,
/// in place of a separate check `salary_overpaid` (one check, the same texts).
pub struct NoOverpayment;

/// The last day of the month of `date`.
fn month_end(date: chrono::NaiveDate) -> chrono::NaiveDate {
    Period::of(date).last_day()
}

/// The month ends of the area, from the month of `first` (the first entry on 661 / 663) to the
/// area's end (or the end of `last`'s month). An open area (`integrity.start` of the whole
/// database) is checked only at the ends of finished months, since the balance of an unfinished
/// month is not its balance «на кінець місяця»; the end that the area names (a closing step,
/// `dateTo`) is always checked.
fn month_ends(
    first: chrono::NaiveDate,
    last: chrono::NaiveDate,
    area: &Area,
    today: chrono::NaiveDate,
) -> Vec<chrono::NaiveDate> {
    // saturate: a document that names no period of its own applies to the month of the form or of
    // the document (the register's rule)
    let stop = month_end(area.to.map_or(last, |t| t.max(last)));
    let mut out = Vec::new();
    let mut end = month_end(first);
    while end <= stop {
        let in_area = area.from.is_none_or(|f| end >= f) && area.to.is_none_or(|t| end <= t);
        if in_area && (end <= today || area.to == Some(end)) {
            out.push(end);
        }
        end = month_end(end + chrono::Duration::days(1));
    }
    out
}

/// The sides of an entry on 661 / 663: (account, employee, Дт − Кт).
fn sides(chart: &Chart, e: &GlEntry) -> Vec<(&'static str, Option<String>, Amount)> {
    let mut out = Vec::new();
    for (account, subs, debit) in [(&e.dr, &e.dr_sub, true), (&e.cr, &e.cr_sub, false)] {
        let Some(group) = settlement_account(chart, account) else {
            continue;
        };
        let employee = chart
            .get(account)
            .and_then(|a| a.subconto_index(kinds::Employee::CODE))
            .and_then(|i| subs[i].clone())
            .filter(|v| !v.is_empty());
        out.push((group, employee, if debit { e.amount } else { -e.amount }));
    }
    out
}

impl Invariant for NoOverpayment {
    fn code(&self) -> &str {
        NO_OVERPAYMENT
    }

    fn label(&self) -> &str {
        "Розрахунки з працівниками на кінець місяця без переплати (рахунки 661, 663 не дебетові)"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 рах. 66 (кредит — нараховані суми, дебет — виплачені й утримані); КЗпП ст. 127 ч. 2 п. 1 (утримання зайво виплачених сум)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Інструкція № 291", "рах. 66", 2025, 12, 23))
            .also(Basis::verified("КЗпП", "ст. 127 ч. 2 п. 1", 2026, 10, 23))
            .area("payroll")
            .level(Level::L3)
            .gate(Gate::Close)
            // A warning, because an advance before the accrual and an overpayment at dismissal are
            // legal (checked on every accounting scenario and the 5 demo templates).
            .outcome(Outcome::Warn)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[SETTLEMENTS])
            .accounts(ACCOUNTS)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut entries = ctx.read.gl_entries(&EntryQuery {
            org: Some(*org),
            to: area.to,
            account: Some(engine::acc::EMPLOYEE_PAYMENTS.code().into()),
            ..Default::default()
        })?;
        entries.sort_by_key(|e| e.moment);
        let (Some(first), Some(last)) = (
            entries.first().map(|e| e.moment.date),
            entries.last().map(|e| e.moment.date),
        ) else {
            return Ok(());
        };
        // Дт − Кт per (account, employee), cumulative up to each month end.
        let mut balances: BTreeMap<(&'static str, Option<String>), Amount> = BTreeMap::new();
        let mut next = 0usize;
        for end in month_ends(first, last, area, ctx.read.today()) {
            while next < entries.len() && entries[next].moment.date <= end {
                for (account, employee, net) in sides(&ctx.chart, &entries[next].entry) {
                    *balances.entry((account, employee)).or_default() += net;
                }
                next += 1;
            }
            for ((account, employee), net) in &balances {
                if !net.is_positive() {
                    continue;
                }
                let name = employee
                    .as_deref()
                    // saturate: a text for the user: no employee shows a dash
                    .map_or("Працівник не вказаний".to_string(), |e| ctx.name(e));
                let period = Period::of(end);
                let mut f = Finding::new(format!(
                    "{name}: виплачено більше, ніж нараховано, на {}",
                    fmt_amount(*net)
                ))
                .key(json!({"account": account, "employee": employee, "month": period}))
                .magnitude(net.decimal())
                .at(end)
                .cause(format!(
                    "Дебетове сальдо рахунку {account} на кінець місяця"
                ))
                .fix("Перевірте виплати зарплати або утримайте переплату в наступному місяці")
                .details(json!({
                    "account": account,
                    "employee": employee,
                    "month": period,
                    "balance": net,
                }));
                let what = "аналітика «Працівник» рахунку";
                if let Some(e) = engine::stored_id(employee.as_deref(), what)? {
                    f = f.link(Link::Report {
                        code: "payroll.payslip".into(),
                        params: json!({"org": org, "period": period, "employee": e}),
                    });
                }
                out.push(f);
            }
        }
        Ok(())
    }
}
