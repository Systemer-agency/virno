//! The area «Зарплата» (`payroll`): the accruals of the month and their calculation (salary,
//! vacation and sick pay, averages, indexation, extra work, minimum wage top-up), the taxes and
//! contributions (PDFO, military levy, ESV), the deductions, the payments, the civil-law contracts,
//! the Дія Сіті regime, the closing steps, the reports and the tax calculation.
//!
//! The standard sub-layout: [`model`] (the catalogs of the accrual kinds and civil-law contracts,
//! the norms of the legislation), [`registers`], [`documents`] (one folder per document with its
//! print forms), [`calc`] (the pipeline of the month), [`domain`] (the pure arithmetic with unit
//! tests), [`diia`] (the Дія Сіті regime and the provisional [`domain::diia_decisions`]),
//! [`closing`], [`reports`], [`regforms`], [`queries`], [`print`](mod@print), [`usecases`],
//! [`explain`] (the explanations of the calculation) and [`extensions`] (the Дія Сіті kind of
//! activity on the core items and income items). The area reads the personnel data of [`crate::hr`]
//! everywhere (the employment, the absences, the cards).

pub mod calc;
pub mod calculators;
pub mod closing;
pub mod documents;
pub mod domain;
pub mod explain;
pub mod extensions;
pub mod model;
pub mod print;
pub mod queries;
pub mod regforms;
pub mod registers;
pub mod reports;
pub mod rules;
pub mod usecases;

// The facade of «Зарплата»: what the area gives «Кадри» (the boundary between the areas). «Кадри»
// names these items as `crate::payroll::<item>`, never by a path into a folder or file of the area;
// the xtask check `area-refs` counts every reference (`deep` is 0, `facade` is a ratchet). Four
// namespaces are exported whole: the pure rules of the calculation (`rules`), the interim accruals
// of a personnel order (`interim`), the explanation of the averages (`explain_average`) and the
// calculation that a print form reads from it (`traced`). A name that makes sense only together
// with its module gets a fuller one here (`Env` → `CalcEnv`). A new item is a conscious decision:
// add it to the group it belongs to.

// The accruals of the month and the environment of their calculation.
pub(crate) use calc::salary::{RowTraces, calc_of};
pub(crate) use calc::{
    ACCRUAL_DOC, AccrualRow, Env as CalcEnv, PayrollDocs, T_ACCRUALS, T_TAXES, accrual_rows,
    doc_period,
};
// The averages: the calculation, the arithmetic, the explanation.
pub(crate) use calc::average::{Average, AverageInputs};
pub(crate) use domain::rules::{
    PspCoefs, PspSize, average_pay_t, psp_right, split_by_days_t, zero_t,
};
/// The warning of a dismissal posted after the payroll of its month.
pub(crate) use rules::late_documents::dismissal_notice as late_dismissal_notice;
/// The notice catalogue of the module: «Кадри» emits its codes too (the check of the averages, the
/// stale stamp of a vacation).
pub(crate) use rules::notices::PayrollNotice;
// The reasons that a personnel order writes into its trace (the average of a vacation and a
// business trip, the benefit of the person card): exported by name, not as a path into a file of
// `rules`.
pub(crate) use domain::rules::average::avg_reasons::{AVG_BY_SALARY, AVG_LAST_PART_REST};
pub(crate) use domain::rules::taxes::reasons::{
    PSP_NO_APPLICATION, PSP_NOT_WAGE, PSP_OTHER_RECORD,
};
pub(crate) use explain::average as explain_average;
pub(crate) use explain::salary::PLANNED_BONUS;
// The accrual kinds, the civil-law contracts, the regulatory rates.
pub(crate) use model::catalogs::accrual_kind::{
    ACCRUAL_KIND, AccrualKindItem, Kinds, Method as AccrualMethod, SICK_PERCENTS, SickPercent,
    WageFund, kind_codes,
};
pub(crate) use model::catalogs::gph_contract::{GPH_CONTRACT, GphContractData, GphContractKind};
pub(crate) use model::norms::sick_pay_bands_on;
pub(crate) use model::rates::{Rates, min_wage};
// The interim accruals a personnel order makes, the documents of the area it reads.
pub(crate) use documents::average_payment::{AveragePaymentHeader, AverageReason};
pub(crate) use documents::extra_work::{ExtraKind, ExtraRow, posted_rows as posted_extra_rows};
pub(crate) use documents::interim;
// The typed fields of the «Зарплата» documents that «Кадри» reads with their declared labels
// (strict reads named by the declaration, not by a key).
pub(crate) use documents::interim::InterimAccrualLine;
pub(crate) use documents::maternity_leave::MaternityLeaveHeader;
pub(crate) use documents::payroll_accrual::model::AccrualLine;
pub(crate) use documents::salary_payment::{PAYMENT_DOC, T_PAYMENTS};
pub(crate) use documents::salary_payment::{PaymentLine, SalaryPaymentHeader};
pub(crate) use documents::sick_leave::SickLeaveHeader;
pub(crate) use documents::sick_leave::{SICK_CAUSES, SickCause};
// Who is paid sick leave in full regardless of the tenure: the check of the 100 % on the card.
pub(crate) use documents::sick_leave::full_pay::full_pay as sick_paid_in_full;
// The register of the accruals, the vacation reserve, the closed months.
pub(crate) use closing::payroll_vacation_reserve::vacation_balance;
pub(crate) use rules::closing_months;

/// What the labour forms read from «Зарплата» for a month ([`reports::stat::staff::LabourFacts`]):
/// the hours of the staff (those of № 1-ПВ ряд. 1060, [`reports::stat::hours::month_hours`], and
/// also of № 1-підприємництво ряд. 601) and the civil-law contracts of «Договори ЦПХ».
pub(crate) fn labour_facts(
    ctx: &dyn engine::prelude::PostingReads,
    org: &kernel::Id,
    p: kernel::Period,
) -> engine::prelude::Result<reports::stat::staff::LabourFacts> {
    let list = reports::stat::staff::StatList::load(ctx, org)?;
    Ok(reports::stat::staff::LabourFacts {
        hours: reports::stat::hours::month_hours(ctx, org, &list, p)?,
        contracts: list.contracts(),
    })
}
pub(crate) use registers::payroll_accruals::{
    ACCRUALS, AccrualMove, employee_average_facts, history_bound,
};

/// Fills a document of the area whose averages «Кадри» checks (`hr::documents::average_check`):
/// «Оплата за середнім заробітком», «Тимчасова непрацездатність», «Відпустка у зв'язку з вагітністю
/// та пологами». The fill is computed over bounded reads; a document of another type is left as it
/// is.
pub(crate) fn compute_averages(
    ctx: &dyn engine::BoundedReads,
    doc: &mut engine::prelude::Document,
) -> engine::prelude::Result<()> {
    use engine::typed::Kind;
    let t = doc.doc_type.as_str();
    if t == documents::average_payment::AveragePayment::CODE {
        documents::average_payment::compute(ctx, doc)
    } else if t == documents::sick_leave::SickLeave::CODE {
        documents::sick_leave::compute(ctx, doc)
    } else if t == documents::maternity_leave::MaternityLeave::CODE {
        documents::maternity_leave::compute(ctx, doc)
    } else {
        Ok(())
    }
}
// The employer's ЄСВ by document and person, for the port `Staffing`.
pub(crate) use registers::payroll_taxes::employer_contributions;
// The blocks of the print forms, the texts of the reports and the tax forms.
pub(crate) use print::common::{OrderData, average_block, employee_block, exact_daily};
pub(crate) use print::traced;
pub(crate) use regforms::d5::termination_text;
pub(crate) use regforms::tax_calc::tax_calc;
pub(crate) use reports::payslip::owed as payslip_owed;
pub(crate) use reports::payslip::print::payslip::deduction_label;
