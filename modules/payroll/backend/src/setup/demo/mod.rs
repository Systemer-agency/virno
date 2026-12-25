//! The parts of the demo templates that this module writes (`engine::demo`): the personnel orders,
//! every month's payroll, the salary payments with the withheld taxes left due for the cash module,
//! and the opening rows of salaries and payroll history.
//!
//! The employees are cards of the core catalog `employee` that the template creates (`mod-demo`);
//! the template leaves their payroll data in the value `staff`: `[{employee, salary, hired, …}]`.

mod fop3;
mod it_diia;
mod military;
mod production;
mod trade;
mod volume;

use chrono::NaiveDate;
use engine::acc;
use engine::accounting::catalogs::{Predefined, WarehouseData};
use engine::accounting::chart::ChartAccount;
use engine::accounting::docs::AccountLine;
use engine::accounting::people::EmployeeData;
use engine::demo::vol::StaffKind;
use engine::demo::{Demo, DemoPart, TaxDue};
use engine::kinds::{BankAccount, Employee, Tax, Warehouse};
use engine::people::position::Position;
use engine::prelude::*;
use engine::typed::{
    Account, AnyDocRef, Body, DocFields, FieldSet, Kind, Ref, SubcontoValue, TableId, TypedRow,
};
use kernel::{Days, Exact, Percent, Rounding};
use serde::{Deserialize, Serialize};

use crate::hr::documents::common::TermsFields;
use crate::hr::documents::dismissal::DismissalHeader;
use crate::hr::documents::hire::HireHeader;
use crate::hr::documents::hr_transfer::HrTransferHeader;
use crate::hr::documents::staff_schedule::{
    StaffSchedule, StaffScheduleHeader, StaffScheduleTables, StaffUnitRow, StaffUnits,
};
use crate::hr::documents::vacation::{VacationHeader, VacationKind};
use crate::hr::documents::vacation_opening::{
    VacationOpening, VacationOpeningRow, VacationOpeningTables,
};
use crate::hr::model::catalogs::employee::{
    EmployeeJob, EmployeeTerms, EmploymentType, SickPayGround,
};
use crate::hr::model::work_rate::WorkRate as TermsRate;
use crate::payroll::calc::T_TAXES;
use crate::payroll::documents::gph_act::{GphAct, GphActHeader, GphActTables, WorkLine};
use crate::payroll::documents::payroll_accrual::PayrollAccrual;
use crate::payroll::documents::payroll_accrual::model::PayrollAccrualTotals;
use crate::payroll::documents::salary_payment::{
    PaymentAccount, PaymentLine, PaymentMethod, SalaryPayment, SalaryPaymentHeader,
    SalaryPaymentTables,
};
use crate::payroll::model::catalogs::accrual_kind::SickPercent;
use crate::payroll::model::catalogs::gph_contract::{GphContractData, GphContractKind};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    fop3::register(m);
    production::register(m);
    it_diia::register(m);
    trade::register(m);
    volume::register(m);
    military::register(m);
    m.demo_card(engine::demo::DemoCard {
        catalog_type: engine::people::EMPLOYEE,
        fill: employee_card,
    });
    // The key under which the sick leave left its claim to the Pension Fund before the hand-over
    // was typed: a session saved back then still passes it to the cash part.
    m.demo_former_key::<engine::demo::PfuClaim>("payroll.pfu_claim");
    // The last part of the setup: it runs after every template's employees (`mod-demo`, setup
    // 30–50) and every document of the opening balances day, so the order dated that day does not
    // shift any other document in the chronology.
    let staffing = DemoPart::setup("", 200, "Штатний розпис на початок року", staff_schedule);
    for template in STAFFED {
        m.demo(DemoPart {
            template,
            ..staffing
        });
    }
}

/// Sets the employment kind on an employee card that a template saves after naming the person's
/// kind (`Demo::leave` of [`StaffKind`]), because the templates of `mod-demo` do not see this
/// module's codes (xtask `coupling-enum-code`). A card without such a kind keeps the kind the part
/// wrote. The ground of the full sick pay is written for the same reason: a card a template saves
/// with 100 % is of an employee with a tenure of more than eight years.
fn employee_card(demo: &mut Demo<'_, '_>, row: &mut Row) -> Result<()> {
    let terms = EmployeeTerms::F;
    if row.read(terms.sick_pay_percent)?.as_deref() == Some(SickPercent::Full.code()) {
        row.write(terms.sick_pay_ground, SickPayGround::Tenure);
    }
    let Some(kind) = demo.take_handover::<StaffKind>()? else {
        return Ok(());
    };
    let employment = match kind {
        StaffKind::Staff => EmploymentType::Main,
        StaffKind::Gig => EmploymentType::Gig,
        StaffKind::Contractor => EmploymentType::Gph,
    };
    row.insert(
        EmployeeJob::F.employment_type.name().to_string(),
        Value::from(employment.code()),
    );
    Ok(())
}

/// The day of the month on which the demo companies pay the previous month's wages (their policy;
/// the parts «Зарплата попереднього місяця», `.on_day`): the 5th. Wages are paid on the days the
/// collective agreement sets, no later than seven days after the period they are paid for (ст. 115
/// КЗпП, ст. 24 Закону «Про оплату праці»). With the volume on, the part runs on that day of every
/// month, including the open month of a database cut off on a given day, so a database made on the
/// 6th or later owes no wages for the previous month; with the volume off it runs in its usual
/// order. With the volume on, the advance for the first half of a month is paid on the 20th
/// (`volume::hr`, `ADVANCE_PAY_DAY`; ч. 1 ст. 24: «не рідше двох разів на місяць … з інтервалом, що
/// не перевищує шістнадцяти календарних днів»), so the 5th pays the rest of the month; the story
/// alone (the short example) pays once a month. A 5th that is a day off pays on the working day
/// before it (ч. 2 ст. 115 КЗпП, `DemoDay::PayDay`, the rule of `payroll::queries::pay_terms`): the
/// parts date the payment by the same anchor ([`engine::demo::Demo::day_of`]).
pub(crate) const WAGES_DAY: engine::demo::DemoDay = engine::demo::DemoDay::PayDay(5);

/// The day the previous month's ЄСВ is due when a payout has not paid it along with itself (абз. 1
/// ч. 8 ст. 9 Закону № 2464-VI: no later than the 20th of the next month): the «ЄСВ до сплати»
/// parts of the trading year and of the bakery pay it on the 15th (`.on_day`, like [`WAGES_DAY`]).
pub(crate) const ESV_DAY: engine::demo::DemoDay = engine::demo::DemoDay::Of(15);

/// The templates with employees under labour contracts (`demo_fop3` has none on the staff).
const STAFFED: [&str; 4] = [
    "demo_trade",
    "demo_trade_retail",
    "demo_production",
    "demo_it_diia",
];

/// The staffing table in force from the first seeded month, approved by the order of the opening
/// balances day (the day before the first month); otherwise the report «Штатний розпис і
/// розстановка» of a demo database would show every unit vacant and every employee «поза штатним
/// розписом». It has a unit for every employee of the `staff` value under a labour contract, in the
/// division and position of the card, with the salary from `staff` (the salary at the start of the
/// year; an employee hired during the year by an order has a vacant unit until then). Employees of
/// the same division and position share a row. Nothing is posted to the ledger: the document writes
/// only the information register `hr.staff_schedule`.
fn staff_schedule(demo: &mut Demo<'_, '_>) -> Result<()> {
    // The order is dated the day of the opening balances, the day before the calendar (with the
    // volume off, the day before the first month of the story). A database with a start of
    // accounting on its card uses that day, because an order before the start is not a document of
    // the program.
    let (date, effective) = match demo.accounting_start()? {
        Some(start) => (start, start),
        None => {
            let date = demo.today_of_run();
            let effective = date
                .succ_opt()
                .ok_or_else(|| Error::internal("немає дня після вступних залишків"))?;
            (date, effective)
        }
    };
    let one = one_unit();
    let mut rows: Vec<(Id, Id, StaffUnits, Amount)> = Vec::new();
    for s in staff(demo)? {
        let card = demo.ctx.catalog_item_of(Employee::CODE, &s.employee)?;
        let contractor = card
            .data
            .read(EmployeeJob::F.employment_type)?
            .is_some_and(EmploymentType::is_contractor);
        if contractor {
            continue;
        }
        let f = EmployeeData::F;
        let (Some(division), Some(position)) =
            (card.data.read(f.division)?, card.data.read(f.position)?)
        else {
            continue;
        };
        let (division, position) = (division.id(), position.id());
        let salary = s.salary()?;
        match rows
            .iter_mut()
            .find(|(d, p, _, _)| *d == division && *p == position)
        {
            Some(row) => row.2 += one,
            None => rows.push((division, position, one, salary)),
        }
    }
    // The volume people on the staff (none with the volume off).
    for (division, position, units, salary) in volume::schedule_units(demo)? {
        match rows
            .iter_mut()
            .find(|(d, p, _, _)| *d == division && *p == position)
        {
            Some(row) => row.2 += units,
            None => rows.push((division, position, units, salary)),
        }
    }
    let u = StaffUnitRow::F;
    let units = rows.into_iter().map(|(division, position, units, salary)| {
        Body::new()
            .set(u.division, Ref::new(division))
            .set(u.position, Ref::new(position))
            .set(u.units, units)
            .set(u.salary, salary)
    });
    let h = StaffScheduleHeader::F;
    demo.post_new(
        StaffSchedule::CODE,
        date,
        Body::new()
            .set(h.effective_date, effective)
            .set(
                h.basis,
                "Наказ директора про затвердження штатного розпису".to_string(),
            )
            .into(),
        Body::new()
            .table(StaffScheduleTables::F.units, units)
            .into(),
    )?;
    Ok(())
}

/// The header of «Прийняття на роботу» `employee` from `start` on `position` with `salary` at
/// the full rate (the keys as the seeding always wrote them).
pub(crate) fn hire_header(
    employee: Ref<Employee>,
    start: NaiveDate,
    position: Ref<Position>,
    salary: Amount,
) -> Body {
    let (f, t) = (HireHeader::F, TermsFields::F);
    Body::new()
        .set(f.employee, employee)
        .set(f.start_date, start)
        .set(t.position, position)
        .set(t.salary, salary)
        .set(t.work_rate, TermsRate::FULL)
}

/// The header of «Кадрове переведення» of `employee` from `effective`: `position` with `salary`
/// at the full rate.
pub(crate) fn transfer_header(
    employee: Ref<Employee>,
    effective: NaiveDate,
    position: Ref<Position>,
    salary: Amount,
) -> Body {
    let (f, t) = (HrTransferHeader::F, TermsFields::F);
    Body::new()
        .set(f.employee, employee)
        .set(f.effective_date, effective)
        .set(t.position, position)
        .set(t.salary, salary)
        .set(t.work_rate, TermsRate::FULL)
}

/// The header of «Відпустка» of `employee`: the annual vacation of `(start, end)`.
pub(crate) fn vacation_header(employee: Id, (start, end): (NaiveDate, NaiveDate)) -> Body {
    let f = VacationHeader::F;
    Body::new()
        .set(f.employee, Ref::new(employee))
        .set(f.vacation_kind, VacationKind::Annual)
        .set(f.start_date, start)
        .set(f.end_date, end)
}

/// The «Звільнення» header for `employee` on `date` at their own request (ст. 38 КЗпП), with
/// `unused` vacation days compensated.
pub(crate) fn dismissal_header(employee: Id, date: NaiveDate, unused: Days) -> Body {
    let f = DismissalHeader::F;
    Body::new()
        .set(f.employee, Ref::new(employee))
        .set(f.dismissal_date, date)
        .set(
            f.reason,
            "За власним бажанням, ст. 38 КЗпП України".to_string(),
        )
        .set(f.unused_vacation_days, unused)
}

/// The parameters of `payroll.calculate` (with posting).
#[derive(Serialize)]
struct CalculateParams {
    org: Id,
    period: Period,
    post: bool,
}

/// The parameters of `doc.list` of the posted documents of a type in a range of dates.
#[derive(Serialize)]
struct PostedList {
    org: Id,
    types: [&'static str; 1],
    status: DocStatus,
    from: NaiveDate,
    to: NaiveDate,
}

/// The answer of `doc.list`: the documents (only their ids are read).
#[derive(Deserialize)]
struct Listed {
    #[serde(default)]
    items: Vec<ListedDoc>,
}

#[derive(Deserialize)]
struct ListedDoc {
    id: Id,
}

/// The parameters of `doc.get`.
#[derive(Serialize)]
pub(crate) struct DocGet {
    pub id: Id,
}

/// The payroll of the running month (`payroll.calculate` with posting); returns the document.
pub(crate) fn calculate(demo: &mut Demo<'_, '_>) -> Result<Value> {
    let params = CalculateParams {
        org: demo.org,
        period: demo.period(demo.month)?,
        post: true,
    };
    demo.call("payroll.calculate", serde_json::to_value(params)?)
}

/// Whether the story year (the first year of the calendar) is running: the one-off amounts of the
/// opening balances and the story's events belong to it; later years repeat the routine.
pub(crate) fn in_story_year(demo: &Demo<'_, '_>) -> bool {
    demo.year == demo.story_year()
}

/// Tax slack left due by a volume part (`volume::SLACK`).
#[derive(Serialize, Deserialize)]
struct Slack {
    date: NaiveDate,
    #[serde(default)]
    pdfo: Amount,
    #[serde(default)]
    levy: Amount,
}

/// Takes the tax slack that the volume parts' payments up to `date` left due beyond the withheld
/// taxes (`volume::SLACK`): `(ПДФО, ВЗ)`, zero with the volume off. A month's wages deduct it from
/// their taxes.
pub(crate) fn take_slack(demo: &mut Demo<'_, '_>, date: NaiveDate) -> Result<(Amount, Amount)> {
    let (mut pdfo, mut levy) = (Amount::ZERO, Amount::ZERO);
    let Some(list) = demo.take(volume::SLACK) else {
        return Ok((pdfo, levy));
    };
    let mut rest = Vec::new();
    for s in serde_json::from_value::<Vec<Slack>>(list)? {
        if s.date <= date {
            pdfo += s.pdfo;
            levy += s.levy;
        } else {
            rest.push(s);
        }
    }
    if !rest.is_empty() {
        demo.put(volume::SLACK, rest)?;
    }
    Ok((pdfo, levy))
}

/// The annual main vacation of a working year (ст. 6 ч. 1 Закону «Про відпустки»): the demo
/// employees have no other right.
pub(crate) const ANNUAL_DAYS: i64 = 24;

/// The rows of «Введення залишків відпусток» of `employee` hired on `hired`, on the day `on` of
/// the opening balances: every working year that ended by it is used in full but for the last one
/// with `left` days unused, and `used_now` days of the running one are used (ст. 6, 10, 11 Закону
/// «Про відпустки»: the annual vacation is given every year). Without the rows the rights of the
/// program count every working year since the hire as unused.
pub(crate) fn vacation_used_before(
    employee: Ref<Employee>,
    hired: NaiveDate,
    on: NaiveDate,
    left: i64,
    used_now: i64,
) -> Result<Vec<VacationOpeningRow>> {
    let mut rows = Vec::new();
    let mut from = hired;
    while from <= on {
        let next = |d: NaiveDate| {
            kernel::dates::checked_add_years(d, 1)
                .ok_or_else(|| Error::internal("робочий рік поза календарем"))
        };
        let to = next(from)?;
        let (days, note) = if to > on {
            (
                used_now,
                "Використано в поточному робочому році до початку обліку",
            )
        } else if next(to)? > on {
            (
                ANNUAL_DAYS - left,
                "Використано до початку обліку в програмі",
            )
        } else {
            (ANNUAL_DAYS, "Використано до початку обліку в програмі")
        };
        if days > 0 {
            rows.push(VacationOpeningRow {
                employee,
                kind: "ANNUAL".to_string(),
                work_year: from,
                days: kernel::FractionalDays::from(Days::new(-days)),
                note: Some(note.to_string()),
            });
        }
        from = to;
    }
    Ok(rows)
}

/// Posts «Введення залишків відпусток» of `rows` on the day of the opening balances (nothing
/// without rows).
pub(crate) fn post_vacation_opening(
    demo: &mut Demo<'_, '_>,
    on: NaiveDate,
    rows: &[VacationOpeningRow],
) -> Result<()> {
    if rows.is_empty() {
        return Ok(());
    }
    demo.post_commented(
        VacationOpening::CODE,
        on,
        "Залишки відпусток на початок обліку за даними попередньої облікової системи",
        Value::Object(Row::new()),
        table(VacationOpeningTables::F.rows, rows),
    )?;
    Ok(())
}

/// Hands the warehouses `leaving` answers for over to another employee who works on the day after
/// `on`, the day of the dismissal (the full material responsibility is of a person on the staff,
/// ст. 135-1 КЗпП): a storekeeper of the volume layer when there is one, the sales manager of the
/// story, anybody else. The card of a warehouse has one responsible person, the one now.
pub(crate) fn hand_over_warehouses(
    demo: &mut Demo<'_, '_>,
    leaving: Id,
    on: NaiveDate,
) -> Result<()> {
    let next = on
        .succ_opt()
        .ok_or_else(|| Error::internal("день після звільнення"))?;
    let mut warehouses: Vec<(Id, String, Row)> = Vec::new();
    for w in demo.ctx.read().catalog_items(Warehouse::CODE, None)? {
        if w.data
            .read(WarehouseData::F.responsible)?
            .is_some_and(|r| r.id() == leaving)
        {
            warehouses.push((w.id, w.name, w.data));
        }
    }
    if warehouses.is_empty() {
        return Ok(());
    }
    let storekeeper = demo
        .ctx
        .catalog_by_code(engine::people::POSITION, STOREKEEPER)?
        .map(|p| p.id);
    let mut preferred: Vec<Id> = demo
        .vol::<engine::demo::vol::VolStaff>()?
        .into_iter()
        .filter(|s| Some(s.position) == storekeeper && s.employee != leaving)
        .map(|s| s.employee)
        .collect();
    preferred.extend(demo.find_ref("employee.manager"));
    let new = engine::people::working_mvo(&demo.ctx.read(), &demo.org, &preferred, next)?;
    for (id, name, mut data) in warehouses {
        match new {
            Some(mvo) => data.write(WarehouseData::F.responsible, mvo),
            None => data.unset(WarehouseData::F.responsible),
        };
        save_card::<Warehouse>(demo, Some(id), None, &name, &data)?;
    }
    Ok(())
}

/// One unit of the staffing table: a person at the full rate.
pub(crate) fn one_unit() -> StaffUnits {
    StaffUnits::new(Decimal::ONE)
}

/// The code of the position «Комірник» of the templates.
const STOREKEEPER: &str = "storekeeper";

/// The employees of the volume layer (`vol.staff`; none with the volume off).
pub(crate) fn volume_people(demo: &Demo<'_, '_>) -> Result<Vec<Id>> {
    Ok(demo
        .vol::<engine::demo::vol::VolStaff>()?
        .into_iter()
        .map(|s| s.employee)
        .collect())
}

/// The month's payroll as a part (the last step of a month).
pub(crate) fn calculate_part(demo: &mut Demo<'_, '_>) -> Result<()> {
    calculate(demo).map(|_| ())
}

/// The posted monthly payroll of `period`.
pub(crate) fn posted_accrual(demo: &mut Demo<'_, '_>, period: Period) -> Result<Id> {
    let params = PostedList {
        org: demo.org,
        types: [PayrollAccrual::CODE],
        status: DocStatus::Posted,
        from: period.first_day(),
        to: period.last_day(),
    };
    let list: Listed =
        serde_json::from_value(demo.call("doc.list", serde_json::to_value(params)?)?)?;
    list.items
        .first()
        .map(|d| d.id)
        .ok_or_else(|| Error::internal(format!("немає відомості за {}", period.label_ua())))
}

/// A stored document of an answer (`doc.save`, `doc.get`).
pub(crate) fn stored(v: &Value) -> Result<Document> {
    Ok(serde_json::from_value(v.clone())?)
}

/// The stored document `id` (`doc.get`).
pub(crate) fn get_doc(demo: &mut Demo<'_, '_>, id: Id) -> Result<Document> {
    stored(&demo.call("doc.get", serde_json::to_value(DocGet { id })?)?)
}

/// A tax row of a payroll document (the monthly payroll, a vacation or dismissal order, an act: the
/// table `taxes` of [`crate::payroll::calc::T_TAXES`]) as the seeding reads it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub(crate) struct WithheldRow {
    #[field(label = "Працівник")]
    pub employee: Option<Ref<Employee>>,
    #[field(label = "Нараховано", default)]
    pub accrued: Amount,
    #[field(label = "ПДФО", default)]
    pub pdfo: Amount,
    #[field(label = "Військовий збір", default)]
    pub military_levy: Amount,
    #[field(label = "ЄСВ", default)]
    pub esv: Amount,
}

/// The tax rows of a payroll document.
pub(crate) fn tax_rows(doc: &Document) -> Result<Vec<WithheldRow>> {
    doc.rows(T_TAXES).iter().map(WithheldRow::read).collect()
}

/// ПДФО and ВЗ withheld in a payroll document for the employees chosen by `paid`.
pub(crate) fn withheld(accrual: &Document, paid: &impl Fn(Id) -> bool) -> Result<(Amount, Amount)> {
    let (mut pdfo, mut levy) = (Amount::ZERO, Amount::ZERO);
    for t in tax_rows(accrual)? {
        if t.employee.is_some_and(|e| paid(e.id())) {
            pdfo += t.pdfo;
            levy += t.military_levy;
        }
    }
    Ok((pdfo, levy))
}

/// ПДФО and ВЗ withheld in a payroll document (all its rows).
pub(crate) fn withheld_all(accrual: &Document) -> Result<(Amount, Amount)> {
    let (mut pdfo, mut levy) = (Amount::ZERO, Amount::ZERO);
    for t in tax_rows(accrual)? {
        pdfo += t.pdfo;
        levy += t.military_levy;
    }
    Ok((pdfo, levy))
}

/// ЄСВ of the monthly payroll (its totals).
pub(crate) fn esv_of(accrual: &Document) -> Result<Amount> {
    Ok(PayrollAccrualTotals::read(&accrual.totals)?.esv)
}

/// Pays a payroll document's salaries «на підставі» it, through the bank from `bank`.
pub(crate) fn pay_based_on(
    demo: &mut Demo<'_, '_>,
    accrual: AnyDocRef,
    date: NaiveDate,
    bank: Ref<BankAccount>,
) -> Result<()> {
    let mut pay = demo.based_on(SalaryPayment::CODE, accrual.id())?;
    pay["date"] = serde_json::to_value(date)?;
    by_bank(&mut pay, bank);
    demo.post_json(pay)?;
    Ok(())
}

/// Pays the wages of the monthly payroll `accrual` of `period` «на підставі» it, from the bank
/// `bank` ([`pay_based_on`]), with the kopecks that the volume layer's final settlements kept back
/// from the month's salary and the payroll did not take as tax (`volume::pay_kept`; none with the
/// volume off).
pub(crate) fn pay_month(
    demo: &mut Demo<'_, '_>,
    accrual: AnyDocRef,
    period: Period,
    date: NaiveDate,
    bank: Ref<BankAccount>,
) -> Result<()> {
    let mut pay = demo.based_on(SalaryPayment::CODE, accrual.id())?;
    pay["date"] = serde_json::to_value(date)?;
    by_bank(&mut pay, bank);
    volume::pay_kept(demo, period, &mut pay)?;
    demo.post_json(pay)?;
    Ok(())
}

/// The method «Через банк» and the bank account `bank` in the header of a salary payment of an
/// answer (`doc.new`).
pub(crate) fn by_bank(pay: &mut Value, bank: Ref<BankAccount>) {
    if let Some(h) = pay.get_mut("header").and_then(Value::as_object_mut) {
        let f = SalaryPaymentHeader::F;
        h.write(f.method, PaymentMethod::Bank);
        h.write(f.bank_account, bank);
    }
}

/// Posts a salary payment for a month's wages paid before the start of the records (the opening
/// balances): from the bank `bank`, for the month `period` (paid on time, it is in the 4ДФ of that
/// month), the net wages of `rows` from 661.
pub(crate) fn post_opening_wages(
    demo: &mut Demo<'_, '_>,
    date: NaiveDate,
    comment: &str,
    bank: Id,
    period: Period,
    rows: &[(Id, Amount)],
) -> Result<()> {
    let f = SalaryPaymentHeader::F;
    let mut header = Row::new();
    header.write(f.method, PaymentMethod::Bank);
    header.write(f.bank_account, Ref::new(bank));
    header.write(f.period, period);
    let payments: Vec<PaymentLine> = rows
        .iter()
        .map(|(employee, amount)| PaymentLine {
            employee: Ref::new(*employee),
            account: PaymentAccount::Wages,
            amount: *amount,
            pdfo: None,
            military_levy: None,
            contract: None,
            act: None,
        })
        .collect();
    demo.post_commented(
        SalaryPayment::CODE,
        date,
        comment,
        Value::Object(header),
        table(SalaryPaymentTables::F.payments, &payments),
    )?;
    Ok(())
}

/// The table parts `{"<table>": [rows]}` of one table written from its rows.
pub(crate) fn table<T: FieldSet>(id: TableId<T, impl Sized>, rows: &[T]) -> Value {
    let mut tables = Row::new();
    tables.insert(
        id.name().to_string(),
        Value::Array(rows.iter().map(row_of).collect()),
    );
    Value::Object(tables)
}

/// The JSON of a row (a header, a card), serialized from its struct.
pub(crate) fn row_of<T: FieldSet>(value: &T) -> Value {
    let mut row = Row::new();
    value.write(&mut row);
    Value::Object(row)
}

/// The id of a tax in the core catalog `tax`.
pub(crate) fn tax(demo: &Demo<'_, '_>, tax: Predefined<Tax>) -> Result<Ref<Tax>> {
    demo.predefined(tax)
}

/// The opening balance Кт of a tax: on the account of its card, with the tax as the
/// subconto.
pub(crate) fn opening_tax(demo: &Demo<'_, '_>, tax: Predefined<Tax>, cr: Amount) -> Result<Value> {
    let read = demo.ctx.read();
    let s = engine::core_catalogs::require_tax_settlement(&read, tax.code())?;
    Ok(opening_row(
        Account::parse(s.account(), &read.chart()?)?,
        Some(s.id()),
        None,
        Some(cr),
    ))
}

/// Leaves the ПДФО and ВЗ withheld on `date` due from `bank` (paid on the day of the income,
/// пп. 168.1.2 ПКУ).
pub(crate) fn owe_withheld(
    demo: &mut Demo<'_, '_>,
    date: NaiveDate,
    bank: Id,
    pdfo: Amount,
    levy: Amount,
) -> Result<()> {
    let pdfo_tax = tax(demo, Tax::PDFO)?;
    let levy_tax = tax(demo, Tax::MILITARY_LEVY)?;
    demo.owe(TaxDue::new(date, bank, pdfo_tax, pdfo)?);
    demo.owe(TaxDue::new(date, bank, levy_tax, levy)?);
    Ok(())
}

/// Leaves the ЄСВ due with a payout of income on `date` from `bank`: «під час кожної виплати
/// заробітної плати … одночасно з видачею зазначених сум» the employer pays the contribution
/// charged on these payments (абз. 2 ч. 8 ст. 9 Закону № 2464-VI; the integrity rule
/// `payroll.payout_taxes_paid`). The amount due is what 651 holds on `date` and no posted or
/// left-due transfer has paid yet, plus `ahead`: the ЄСВ of an income paid before the payroll of
/// its month charges it (a vacation, a dismissal: [`esv_ahead`]); the month's payroll then charges
/// it, and the next payout pays only the rest. It is less `others`: what another payer transfers
/// itself (the story's bank statement). The ЄСВ left due for a later day (the opening balances on
/// the 15th) is paid with this payout instead. If nothing is due, nothing is left.
pub(crate) fn owe_esv(
    demo: &mut Demo<'_, '_>,
    date: NaiveDate,
    bank: Id,
    ahead: Option<(Period, Amount)>,
    others: Amount,
) -> Result<()> {
    let due = esv_due(demo, date, ahead, others)?;
    let esv = tax(demo, Tax::ESV)?;
    // The transfers left due and not posted yet (the story pays them at the end of the month); a
    // later one is paid today.
    for mut d in demo.take_dues() {
        if d.tax == esv.id() && d.date > date {
            d.date = date;
        }
        demo.owe(d);
    }
    // The ЄСВ paid ahead of the payrolls not posted yet: kept until their payroll charges it.
    let mut kept: Vec<Ahead> = Vec::new();
    let list: Vec<Ahead> = match demo.take(ESV_AHEAD) {
        Some(v) => serde_json::from_value(v)?,
        None => Vec::new(),
    };
    for a in list {
        if !payroll_posted(demo, a.period)? {
            kept.push(a);
        }
    }
    if let Some((period, amount)) = ahead.filter(|(_, a)| a.is_positive()) {
        kept.push(Ahead { period, amount });
    }
    if !kept.is_empty() {
        demo.put(ESV_AHEAD, kept)?;
    }
    if due.is_positive() {
        demo.owe(TaxDue::new(date, bank, esv, due)?);
    }
    Ok(())
}

/// The ЄСВ that [`owe_esv`] leaves due with a payout on `date`, without changing anything: what 651
/// holds on `date`, less the transfers left due and not posted, plus the ЄСВ paid ahead of payrolls
/// not posted yet (left due, not charged on 651) and `ahead`, less `others`. A payout asks for it
/// before it spends the money (`volume::hr`): the story pays the taxes of the day later with that
/// date.
pub(crate) fn esv_due(
    demo: &mut Demo<'_, '_>,
    date: NaiveDate,
    ahead: Option<(Period, Amount)>,
    others: Amount,
) -> Result<Amount> {
    let settlement =
        engine::core_catalogs::require_tax_settlement(&demo.ctx.read(), Tax::ESV.code())?;
    let esv = settlement.id();
    let org = demo.org;
    let held = -demo.ctx.read().account_net(
        &org,
        &AccountQuery::new(settlement.account()).sub(0, esv),
        MomentBound::end_of_day(date),
    )?;
    let mut pending = Amount::ZERO;
    for d in demo.dues() {
        if d.tax == esv {
            pending += d.amount_value()?;
        }
    }
    let list: Vec<Ahead> = match demo.get(ESV_AHEAD) {
        Some(v) => serde_json::from_value(v.clone())?,
        None => Vec::new(),
    };
    let mut unaccrued = Amount::ZERO;
    for a in list {
        if !payroll_posted(demo, a.period)? {
            unaccrued += a.amount;
        }
    }
    let now = match ahead {
        Some((_, a)) if a.is_positive() => a,
        Some(_) | None => Amount::ZERO,
    };
    Ok(held - (pending - unaccrued) + now - others)
}

/// The value of the Дія Сіті minimums paid ahead ([`esv_ahead`] writes it): a payout that does not
/// go after all puts it back ([`restore_diia_ahead`]).
pub(crate) fn diia_ahead_mark(demo: &Demo<'_, '_>) -> Option<serde_json::Value> {
    demo.get(DIIA_AHEAD).cloned()
}

/// Puts back the value [`diia_ahead_mark`] read.
pub(crate) fn restore_diia_ahead(
    demo: &mut Demo<'_, '_>,
    mark: Option<serde_json::Value>,
) -> Result<()> {
    match mark {
        Some(v) => demo.put(DIIA_AHEAD, v),
        None => {
            demo.take(DIIA_AHEAD);
            Ok(())
        }
    }
}

/// The ЄСВ left due from `bank` for a day after `date`: a payout on `date` pays it along with
/// itself ([`owe_esv`]), so it takes that money today (the dues by `date` are already excluded from
/// `Demo::money_on`).
pub(crate) fn esv_later(demo: &mut Demo<'_, '_>, bank: Id, date: NaiveDate) -> Result<Amount> {
    let esv = tax(demo, Tax::ESV)?;
    let mut owed = Amount::ZERO;
    for d in demo.dues() {
        if d.account == bank && d.tax == esv.id() && d.date > date {
            owed += d.amount_value()?;
        }
    }
    Ok(owed)
}

/// The ЄСВ paid ahead of a month's payroll ([`owe_esv`]).
const ESV_AHEAD: &str = "payroll.esv_ahead";

/// An amount of ЄСВ paid ahead of the payroll of `period`.
#[derive(Serialize, Deserialize)]
struct Ahead {
    period: Period,
    amount: Amount,
}

/// Whether the monthly payroll of `period` is posted. It reads directly instead of through
/// `doc.list`, because every payout of the volume layer asks.
fn payroll_posted(demo: &mut Demo<'_, '_>, period: Period) -> Result<bool> {
    demo.ctx.read().document_exists(&DocFilter {
        org: Some(demo.org),
        types: Some(vec![PayrollAccrual::CODE.to_string()]),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })
}

/// The ЄСВ on the income of a separate accrual document (a vacation, a dismissal, the first half of
/// a month) paid before the payroll of its month charges it, with that month: the month's rate
/// (ст. 8 Закону № 2464-VI, `esv_rate`) applied to the accrued amounts in the document's taxes
/// table for the employees chosen by `paid`. There is none once that payroll is posted (651 already
/// holds it) or for an act (it charges its own). It is an estimate within kopecks: the payroll
/// charges the exact ЄСВ of the month, and the next payout pays the difference. Returns
/// `(month, the estimate by the rate, the minimum contributions)`: a payout adds its slack of
/// kopecks to the estimate only.
///
/// A specialist of a Дія Сіті resident (with the volume on) pays the month's minimum contribution
/// whatever the amount, the minimum wage × the rate (ч. 14¹ ст. 8 Закону № 2464-VI, one per person
/// and month, `crate::payroll::calc::esv::diia_esv_person_month`): it is paid whole with the
/// person's first payout in the month, and nothing more ahead of the payroll. Applying the rate to
/// the accrued amount would overpay it many times over (half a salary of ≈ 85 000 × 22 % against
/// 8 647 × 22 % a month): the IT company's 651 would stay in debit at the end of July and August
/// 2026 (the summer vacations paid ahead).
pub(crate) fn esv_ahead(
    demo: &mut Demo<'_, '_>,
    doc: &Document,
    paid: &dyn Fn(Id) -> bool,
) -> Result<Option<(Period, Amount, Amount)>> {
    let period = Period::of(doc.date);
    if doc.doc_type == GphAct::CODE || payroll_posted(demo, period)? {
        return Ok(None);
    }
    let rates = crate::payroll::model::rates::Rates::on(&demo.ctx.read(), doc.date)?;
    // The regime of Дія Сіті of the month, read only with the volume on (the story keeps its
    // readings).
    let diia = if demo.volume().is_on() {
        crate::payroll::model::rates::Rates::of_month(&demo.ctx.read(), &demo.org, period)?
            .diia_pdfo_rate
            .is_some()
    } else {
        false
    };
    let mut prepaid: Vec<(Id, Period)> = match demo.get(DIIA_AHEAD) {
        Some(v) => serde_json::from_value(v.clone())?,
        None => Vec::new(),
    };
    prepaid.retain(|(_, p)| *p >= period);
    let (mut accrued, mut minimum) = (Amount::ZERO, Amount::ZERO);
    for t in tax_rows(doc)? {
        let Some(employee) = t.employee.map(|e| e.id()) else {
            continue;
        };
        if !paid(employee) {
            continue;
        }
        let emp = if diia {
            Some(crate::hr::Employee::load(&demo.ctx.read(), &employee)?)
        } else {
            None
        };
        match emp.filter(crate::payroll::queries::diia::is_specialist) {
            Some(emp) => {
                // One minimum per month of action of the person's rows: the ЄСВ on vacation pay for
                // days of the next month is charged by this month's payroll (ст. 8, by the months
                // of action), so that month is paid ahead here and not again with that month's
                // advance.
                for action in action_months(doc, employee, period)? {
                    if prepaid.contains(&(employee, action)) {
                        continue;
                    }
                    prepaid.push((employee, action));
                    let rates = crate::payroll::model::rates::Rates::on(
                        &demo.ctx.read(),
                        action.first_day(),
                    )?;
                    let rate = crate::payroll::queries::diia::min_contribution_rate(
                        &rates,
                        &emp,
                        emp.disabled,
                    );
                    minimum += rates.min_wage.percent(rate, Rounding::Kopeck);
                }
            }
            None => accrued += t.accrued,
        }
    }
    if diia {
        demo.put(DIIA_AHEAD, prepaid)?;
    }
    Ok(Some((
        period,
        accrued.percent(rates.esv_rate, Rounding::Kopeck),
        minimum,
    )))
}

/// The months of action of `employee`'s accruals in a separate accrual document (`period`, the
/// document's month, for a row that names none).
fn action_months(doc: &Document, employee: Id, period: Period) -> Result<Vec<Period>> {
    let f = crate::payroll::documents::interim::InterimAccrualLine::F;
    let mut out: Vec<Period> = Vec::new();
    for row in doc.rows(crate::payroll::calc::T_ACCRUALS) {
        if row.read(f.employee)?.map(|e| e.id()) != Some(employee) {
            continue;
        }
        let action = match row.read(f.action_period)? {
            Some(action) => action.max(period),
            None => period,
        };
        if !out.contains(&action) {
            out.push(action);
        }
    }
    if out.is_empty() {
        out.push(period);
    }
    Ok(out)
}

/// Дія Сіті specialists whose minimum contribution for a month was paid ahead of the month's
/// payroll ([`esv_ahead`]): `[(employee, month)]`.
const DIIA_AHEAD: &str = "payroll.esv_ahead_diia";

/// A «Залишки по рахунках» row of an opening document (the `opening.accounts` that the template
/// collects, or the module's document): `account` with its first subconto and the debit or credit
/// balance. Every key is written, zeros too.
pub(crate) fn opening_row(
    account: Account,
    sub1: Option<Id>,
    dr: Option<Amount>,
    cr: Option<Amount>,
) -> Value {
    let f = AccountLine::F;
    let mut row = Row::new();
    row.write(f.account, account);
    if let Some(sub1) = sub1 {
        row.write(f.sub1, SubcontoValue::Ref(sub1));
    }
    if let Some(dr) = dr {
        row.write(f.dr, dr);
    }
    if let Some(cr) = cr {
        row.write(f.cr, cr);
    }
    Value::Object(row)
}

/// The credit balance `cr` of `account` with its first subconto `sub1` ([`opening_row`]).
pub(crate) fn opening_cr<K>(account: ChartAccount<K>, sub1: Id, cr: Amount) -> Value {
    opening_row(account.account(), Some(sub1), None, Some(cr))
}

/// Adds the rows to the opening balances of the template (`opening.accounts`).
pub(crate) fn push_opening(demo: &mut Demo<'_, '_>, rows: &[Value]) -> Result<()> {
    for r in rows {
        demo.push(OPENING_ACCOUNTS, r)?;
    }
    Ok(())
}

/// The opening balances of the payroll taxes on the accounts of their cards (641 ПДФО, 642 ВЗ,
/// 651 ЄСВ as seeded).
pub(crate) fn opening_taxes(
    demo: &mut Demo<'_, '_>,
    pdfo: Amount,
    levy: Amount,
    esv: Amount,
) -> Result<()> {
    let rows = [
        opening_tax(demo, Tax::PDFO, pdfo)?,
        opening_tax(demo, Tax::MILITARY_LEVY, levy)?,
        opening_tax(demo, Tax::ESV, esv)?,
    ];
    push_opening(demo, &rows)
}

/// The key of the «Залишки по рахунках» rows that the template collects (`mod-demo`).
pub(crate) const OPENING_ACCOUNTS: &str = "opening.accounts";

/// An employee from the template's `staff` value.
#[derive(Deserialize)]
pub(crate) struct Staff {
    pub employee: Id,
    /// The salary at the start of the year.
    #[serde(default)]
    pub salary: Option<Amount>,
    /// Hired before the demo year (a hire during the year is an order of the scenario).
    #[serde(default)]
    pub hired: bool,
}

impl Staff {
    /// The salary (a template without it is an error of the template).
    pub fn salary(&self) -> Result<Amount> {
        self.salary
            .ok_or_else(|| Error::internal("некоректний оклад у шаблоні"))
    }
}

pub(crate) fn staff(demo: &Demo<'_, '_>) -> Result<Vec<Staff>> {
    Ok(serde_json::from_value(demo.need("staff")?.clone())?)
}

/// The net salary of a month: the salary less the taxes withheld, `net_percent` % of it
/// (rounded to the kopeck, half up).
pub(crate) fn net(salary: Amount, net_percent: i64) -> Amount {
    salary.percent(Percent::from_int(net_percent), Rounding::Kopeck)
}

/// The key of the organization in a card of an organization-owned catalog (the platform's
/// `catalog.save`: the owner is a key in the card data).
pub(crate) const ORG: &str = "org";

/// The data of a card of a catalog kept by organizations: the organization first, as the
/// template always wrote it.
pub(crate) fn org_data(org: Id) -> Row {
    let mut data = Row::new();
    data.insert(ORG.into(), Value::String(org.to_string()));
    data
}

/// The parameters of `catalog.save`.
#[derive(Serialize)]
struct CatalogSave<'a> {
    #[serde(rename = "type")]
    catalog_type: &'a str,
    item: CatalogItem<'a>,
}

/// An item of `catalog.save`: a new one without `id`.
#[derive(Serialize)]
struct CatalogItem<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'a str>,
    name: &'a str,
    data: &'a Row,
}

/// Saves a card of the catalog `K` (`catalog.save`): a new one without `id`, the stored one
/// with its `id` (and `code`); returns its id.
pub(crate) fn save_card<K: Kind>(
    demo: &mut Demo<'_, '_>,
    id: Option<Id>,
    code: Option<&str>,
    name: &str,
    data: &Row,
) -> Result<Id> {
    save_card_of(demo, K::CODE, id, code, name, data)
}

/// [`save_card`] for a catalog given by its code (a catalog of another module whose marker this
/// module does not see: core cards that the module extends).
pub(crate) fn save_card_of(
    demo: &mut Demo<'_, '_>,
    catalog_type: &str,
    id: Option<Id>,
    code: Option<&str>,
    name: &str,
    data: &Row,
) -> Result<Id> {
    let params = CatalogSave {
        catalog_type,
        item: CatalogItem {
            id,
            code,
            name,
            data,
        },
    };
    let saved = demo.call("catalog.save", serde_json::to_value(params)?)?;
    engine::demo::id_of(&saved)
}

/// The card of a contract with `employee` (`payroll.gph_contract`): `(date, from, to)` are the date
/// and the term; `price` is the price as the template writes it (the card keeps the text:
/// `catalog.save` does not canonicalize an amount of a card); the expenses go to 92.
pub(crate) fn contract_data(
    org: Id,
    kind: GphContractKind,
    employee: Ref<Employee>,
    number: &str,
    subject: &str,
    (date, from, to): (NaiveDate, NaiveDate, NaiveDate),
    price: Option<&str>,
) -> Row {
    let f = GphContractData::F;
    let mut data = org_data(org);
    data.write(f.kind, kind);
    data.write(f.employee, employee);
    data.write(f.number, number.to_string());
    data.write(f.date, date);
    data.write(f.subject, subject.to_string());
    data.write(f.from, from);
    data.write(f.to, to);
    if let Some(price) = price {
        data.insert(f.price.name().into(), Value::String(price.into()));
    }
    data.write(
        f.expense,
        engine::analytics::CostAddress::new(
            acc::ADMINISTRATIVE_EXPENSES.account(),
            engine::analytics::Analytics::new(),
        ),
    );
    data
}

/// Posts the act of `contract` for the work of `(from, to)`, dated `to`, with one «послуга» service
/// of `(price, amount)`: the price of the work as written (its digits) and its amount. Returns the
/// stored act.
pub(crate) fn post_act(
    demo: &mut Demo<'_, '_>,
    contract: Id,
    (from, to): (NaiveDate, NaiveDate),
    work: &str,
    (price, amount): (Exact, Amount),
) -> Result<Document> {
    let f = GphActHeader::F;
    let mut header = Row::new();
    header.write(f.contract, Ref::new(contract));
    header.write(f.period_from, from);
    header.write(f.period_to, to);
    let works = [WorkLine {
        name: work.to_string(),
        unit: Some("послуга".into()),
        qty: Some(Exact::new(one().decimal().normalize())),
        price: Some(Exact::new(price.decimal())),
        amount,
    }];
    let act = demo.post(
        GphAct::CODE,
        to,
        Value::Object(header),
        table(GphActTables::F.works, &works),
    )?;
    stored(&act)
}

/// One: one service of an act, the full rate of a position (100 % as a fraction).
pub(crate) fn one() -> Exact {
    Exact::from(Percent::from_int(100))
}
