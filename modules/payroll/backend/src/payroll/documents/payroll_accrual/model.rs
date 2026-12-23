//! «Нарахування зарплати» as structures: the header [`PayrollAccrualHeader`], the rows of accruals
//! [`AccrualLine`], of taxes [`TaxLine`], of ESV by months of action [`EsvLine`] and of deductions
//! [`DeductionLineRow`], and the totals [`PayrollAccrualTotals`]. The form metadata is generated
//! from them. The calculation keeps its own values ([`crate::payroll::calc::AccrualRow`], the
//! results of [`crate::payroll::calc::taxes`]) and writes them by the identifiers of these fields.

use chrono::NaiveDate;
use engine::kinds::{Contract, Counterparty, Employee};
use engine::links::{Executes, Source};
use engine::prelude::*;
use engine::typed::{Account, AnyDoc, DocFields, DocTables, DocTotals, Kind, Link, Ref, TableId};
use kernel::{Hours, Percent};

/// The rate (ставка) of a row's position: the same type as in the employment terms, with the same
/// JSON (`"0.5"`).
pub(crate) use crate::hr::WorkRate;

use crate::payroll::documents::deduction_order::{DeductionKind, DeductionOrder};
use crate::payroll::model::catalogs::accrual_kind::AccrualKindItem;

/// The header: the month of the payroll and the mark that it was set by hand.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PayrollAccrualHeader {
    #[field(
        key,
        label = "Місяць нарахування",
        hint = "Береться з дати документа, доки його не змінено вручну; заповнюється розрахунком зарплати",
        derived(crate::documents::follow::MONTH_OF_DATE_RULE, &["date"])
    )]
    pub period: Period,
}

/// A row of «Нарахування»: an accrual of an employee by kind for a month of action.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AccrualLine {
    #[field(party(role = EMPLOYEE),
        label = "Працівник",
        choice(crate::hr::worked_in_month())
    )]
    pub employee: Ref<Employee>,
    #[field(label = "Вид нарахування")]
    pub kind: Ref<AccrualKindItem>,
    /// Blank means the month of the document.
    #[field(label = "Період дії")]
    pub action_period: Option<Period>,
    #[field(label = "З")]
    pub date_from: Option<NaiveDate>,
    #[field(label = "По")]
    pub date_to: Option<NaiveDate>,
    /// The days of the row, by the method of the kind: worked (working) days of a salary row,
    /// calendar days of a vacation or a sick leave.
    #[field(label = "Дні", default)]
    pub days: i64,
    #[field(label = "Норма днів")]
    pub norm_days: Option<i64>,
    #[field(label = "Ставка")]
    pub work_rate: Option<WorkRate>,
    #[field(label = "Оклад / середньоденна")]
    pub base: Option<Amount>,
    /// The percent of the pay: of sick pay by tenure (50–100 %) or of extra work (a night hour: 20
    /// % and more, ст. 108 КЗпП). So it is a percent without a range, and the field is a number.
    #[field(label = "Відсоток оплати", ctor = decimal)]
    pub percent: Option<Percent>,
    #[field(label = "Сума")]
    pub amount: Amount,
    /// The document the row was accrued by (a sick leave, an order): of any type.
    #[field(label = "Підстава", read_only, ctor = reference("document"))]
    pub source_doc: Option<Link<Source, AnyDoc>>,
    #[field(label = "Години")]
    pub hours: Option<Hours>,
    #[field(
        label = "Премія за період з",
        hint = "Для квартальних і річних премій: період, за який нараховано (середній заробіток)"
    )]
    pub bonus_from: Option<NaiveDate>,
    #[field(label = "Премія за період по")]
    pub bonus_to: Option<NaiveDate>,
    #[field(
        label = "Не оподатковується ПДФО і ВЗ",
        read_only,
        hint = "Нецільова благодійна допомога, у тому числі матеріальна, за рік сукупно в межах граничного розміру доходу (ПКУ пп. 170.7.3)"
    )]
    pub exempt: Option<Amount>,
    #[field(label = "Розрахунок", ctor = text)]
    pub note: Option<String>,
    /// The month of the ESV base of a back-dated wage, set by the calculation.
    #[field(no_meta)]
    pub esv_period: Option<Period>,
    /// Overrides the kind's alimony base flag for the row (Перелік № 146, п. 12 пп. 2).
    #[field(no_meta)]
    pub alimony_base: Option<bool>,
}

/// A row of «Податки й утримання»: the taxes and the amount to pay of an employee.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TaxLine {
    /// The employees of the accruals: a payment «на підставі» the payroll pays them (while
    /// it is posted they are not removed from the accruals).
    #[field(party(role = EMPLOYEE),
        label = "Працівник",
        read_only,
        computed_from(&[ACCRUAL_EMPLOYEES])
    )]
    pub employee: Option<Ref<Employee>>,
    #[field(label = "Нараховано", read_only, default)]
    pub accrued: Amount,
    #[field(
        label = "Нараховано окремими документами (оплата відпустки, перша половина місяця)",
        read_only,
        default
    )]
    pub other_accrued: Amount,
    #[field(label = "Дохід без виплати (оподатковується)", read_only, default)]
    pub benefit: Amount,
    #[field(label = "Дохід для ПДФО за місяць", read_only, default)]
    pub pdfo_base: Amount,
    #[field(label = "ПСП", read_only, default)]
    pub psp: Amount,
    #[field(label = "Вид ПСП", read_only)]
    pub psp_kind: Option<String>,
    #[field(label = "ПДФО, утриманий раніше", read_only, default)]
    pub other_pdfo: Amount,
    #[field(label = "Військовий збір, утриманий раніше", read_only, default)]
    pub other_military_levy: Amount,
    #[field(label = "ПДФО", read_only, default)]
    pub pdfo: Amount,
    #[field(label = "Військовий збір", read_only, default)]
    pub military_levy: Amount,
    #[field(label = "ЄСВ", read_only, default)]
    pub esv: Amount,
    #[field(label = "Утримання", read_only, default)]
    pub deductions: Amount,
    #[field(label = "До виплати", read_only, default)]
    pub to_pay: Amount,
}

/// The field the employees of «Податки й утримання» are computed from.
pub const ACCRUAL_EMPLOYEES: &str = "accruals.employee";

/// A row of «ЄСВ за місяцями дії».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EsvLine {
    #[field(party(role = EMPLOYEE), label = "Працівник", read_only)]
    pub employee: Option<Ref<Employee>>,
    #[field(label = "Період дії", read_only)]
    pub action_period: Option<Period>,
    #[field(label = "Нараховано за місяць дії", read_only, default)]
    pub base: Amount,
    #[field(label = "Нараховано за місяць дії всього", read_only, default)]
    pub accrued: Amount,
    #[field(label = "База ЄСВ за місяць", read_only, default)]
    pub total_base: Amount,
    #[field(label = "Приріст бази цим документом", read_only, default)]
    pub base_delta: Amount,
    #[field(label = "Різниця до мінімальної зарплати", read_only, default)]
    pub min_add: Amount,
    /// The rate (22 %, or 8,41 % for a person with a disability); the field is a number.
    #[field(label = "Ставка, %", read_only, ctor = decimal)]
    pub rate_percent: Option<Percent>,
    #[field(label = "ЄСВ", read_only, default)]
    pub esv: Amount,
    #[field(label = "Примітка", read_only, ctor = text)]
    pub note: Option<String>,
}

/// A row of «Утримання»: what an order withheld this month.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeductionLineRow {
    #[field(party(role = EMPLOYEE), label = "Працівник", read_only)]
    pub employee: Option<Ref<Employee>>,
    #[field(label = "Документ утримання", read_only, ctor = reference(DeductionOrder::CODE))]
    pub order: Option<Link<Executes, DeductionOrder>>,
    #[field(label = "Вид утримання", read_only)]
    pub kind: Option<DeductionKind>,
    #[field(party(role = PAYEE, extra), label = "Одержувач", read_only)]
    pub recipient: Option<Ref<Counterparty>>,
    #[field(label = "Договір", read_only)]
    pub contract: Option<Ref<Contract>>,
    #[field(label = "Рахунок", read_only)]
    pub account: Option<Account>,
    #[field(label = "База", read_only, default)]
    pub base: Amount,
    #[field(label = "Належить за місяць", read_only, default)]
    pub due: Amount,
    #[field(label = "Борг минулих місяців", read_only, default)]
    pub carried: Amount,
    /// What the separate payments of the month (vacation pay paid before the vacation, compensation
    /// of a vacation) already withheld under the order. The payroll withholds only the rest of the
    /// month's amount (ст. 69 ч. 1 Закону № 1404-VIII).
    #[field(label = "Утримано при окремих виплатах місяця", read_only, default)]
    pub interim_withheld: Amount,
    #[field(label = "Утримано", read_only, default)]
    pub withheld: Amount,
    #[field(label = "Залишок боргу", read_only, default)]
    pub remaining: Amount,
    #[field(label = "Розрахунок", read_only, ctor = text)]
    pub note: Option<String>,
}

/// The table parts of «Нарахування зарплати».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct PayrollAccrualTables {
    #[table(label = "Нарахування")]
    pub accruals: Vec<AccrualLine>,
    #[table(label = "Податки й утримання")]
    pub taxes: Vec<TaxLine>,
    #[table(label = "ЄСВ за місяцями дії")]
    pub esv: Vec<EsvLine>,
    #[table(label = "Утримання")]
    pub deductions: Vec<DeductionLineRow>,
}

/// The totals of the payroll (`calc::taxes::write_taxes`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct PayrollAccrualTotals {
    #[field(no_meta, default)]
    pub total: Amount,
    #[field(no_meta, default)]
    pub accrued: Amount,
    #[field(no_meta, default)]
    pub psp: Amount,
    #[field(no_meta, default)]
    pub pdfo: Amount,
    #[field(no_meta, default)]
    pub military_levy: Amount,
    #[field(no_meta, default)]
    pub esv: Amount,
    #[field(no_meta, default)]
    pub to_pay: Amount,
    /// The withheld deductions; the client does not know this key.
    #[field(label = "Утримання", default)]
    pub deductions: Amount,
    /// Income that is taxed but not paid out. The client has no separate label for it; the name is
    /// that of the column in the rows.
    #[field(label = "Дохід без виплати (оподатковується)", default)]
    pub benefit: Amount,
}

pub const ACCRUALS: TableId<AccrualLine, PayrollAccrualTables> = PayrollAccrualTables::F.accruals;
pub const TAXES: TableId<TaxLine, PayrollAccrualTables> = PayrollAccrualTables::F.taxes;
pub const ESV: TableId<EsvLine, PayrollAccrualTables> = PayrollAccrualTables::F.esv;
pub const DEDUCTIONS: TableId<DeductionLineRow, PayrollAccrualTables> =
    PayrollAccrualTables::F.deductions;
