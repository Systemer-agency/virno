//! «Виплата зарплати»: the codes of its fields (the method, the settlement account of a row),
//! its totals and the metadata of the type built from the structures of [`super`].

use engine::prelude::*;
use engine::typed::{DocTotals, FieldEnum};

use super::dates::BaseDates;
use super::{FILL, PAYMENT_DOC, PaymentLine, SalaryPaymentHeader, SalaryPaymentTables, T_PAYMENTS};
use crate::hr::doc_types;
use crate::payroll::calc::{ACCRUAL_DOC, T_TAXES};
use crate::payroll::documents::gph_act::GPH_ACT;
use crate::payroll::documents::interim::ADVANCE_DOC;
use crate::payroll::documents::payroll_accrual::model::TaxLine;
use crate::payroll::registers::payroll_settlements::SETTLEMENTS;

/// How the wages are paid.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaymentMethod {
    #[value(code = "BANK", label = "Через банк")]
    Bank,
    #[value(code = "CASH", label = "З каси")]
    Cash,
}

/// The account a row pays from: the wages (661), the other payments (663) or a civil-law fee
/// kept on 685 by the policy (`gphSettlementAccount`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaymentAccount {
    #[value(code = "661", label = "Заробітна плата (661)")]
    Wages,
    #[value(
        code = "663",
        label = "Інші виплати, допомога по тимчасовій непрацездатності, ЦПД (663)"
    )]
    OtherPayments,
    #[value(code = "685", label = "Інші кредитори — ЦПД за політикою (685)")]
    OtherCreditors,
}

pub const SETTLEMENT_ACCOUNTS: &[(&str, &str)] = PaymentAccount::OPTIONS;

/// The totals: the sum of the rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct SalaryPaymentTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

/// The metadata of the type.
pub(super) fn type_meta() -> DocumentTypeMeta {
    DocumentTypeMeta::of(
        PAYMENT_DOC,
        "Виплата зарплати",
        "Виплати зарплати",
    )
.total_labels(&[engine::meta::total_labels::TOTAL])
    .moves(&[engine::cash::REGISTER, SETTLEMENTS])
    .capability(Cap::SalaryPayout)
    .number_prefix("ВЗП-")
    .printable()
    .based_on(&[
        ACCRUAL_DOC,
        ADVANCE_DOC,
        doc_types::VACATION,
        doc_types::DISMISSAL,
        doc_types::VACATION_COMPENSATION,
        crate::payroll::documents::gph_act::GPH_ACT,
    ])
    // Checks the date against the base document (`dates`).
    .with_base_dates()
    .header_of::<SalaryPaymentHeader>()
    .tables_of::<SalaryPaymentTables>()
    // A payment «на підставі» an act pays the performer of the act: the analytics of 663 are kept
    // for every employee (Інструкція № 291, рахунок 66), the PDFO of the row is withheld from the
    // performer's fee (пп. 168.1.1 ПКУ), and another payee needs another payment (Положення № 88
    // п. 4.8, 4.9). The rows that pay the act (its own `act`, or blank) keep its performer; the
    // employee is read-only there.
    .base_side(
        BaseSide::column(T_PAYMENTS, PaymentLine::F.employee)
            .row_ref(PaymentLine::F.act)
            .of(&[GPH_ACT])
            .fixed()
            .message("«{base}» складено з виконавцем «{expected}»: виплата на підставі акта — це виплата цьому виконавцю, а не працівникові «{value}»"),
    )
    // A payment «на підставі» an accrual, the first-half accrual, a vacation or a dismissal pays
    // what that document accrued. A row of it (without its own act) pays the parts of the base
    // document for its employee, in 4ДФ графи 3–5 too (`regforms::paid::spread_payments`: the row
    // pays that document only). An employee whom the base document does not pay would be tied to
    // nothing: the income paid would be left out of 4ДФ, and the employee's accruals of the month
    // would stay unpaid (ПКУ п. 176.2 «б»; Інструкція № 291, рахунок 66: analytics for every
    // employee). Such an employee is paid by a payment for the month or without a base document.
    .base_side(
        BaseSide::column(T_PAYMENTS, PaymentLine::F.employee)
            .row_ref(PaymentLine::F.act)
            .base_column(T_TAXES, TaxLine::F.employee)
            .of(&[
                ACCRUAL_DOC,
                ADVANCE_DOC,
                doc_types::VACATION,
                doc_types::DISMISSAL,
                doc_types::VACATION_COMPENSATION,
            ])
            .message("Виплату введено на підставі «{base}», що нараховує до виплати «{expected}»: вона виплачує нараховане цим документом, а не працівникові «{value}»"),
    )
    .command(
        DocumentCommand::new(FILL, "Заповнити")
            .hint("Усе до виплати за місяць: зарплата за проведеним нарахуванням і невиплачені акти за договорами ЦПХ і гіг-контрактами")
            .needs(&[SalaryPaymentHeader::F.period.name()]),
    )
}
