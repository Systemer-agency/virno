//! No single contribution is accrued on an advance of a civil-law fee paid before the act: the act
//! accrues the ЄСВ on the whole fee on its date («до акта немає нарахованої винагороди; немає бази
//! нарахування ЄСВ»).
//!
//! So the program accrues the ЄСВ of a civil-law fee by the act, on its date (Закон № 2464-VI ст. 7
//! ч. 1 п. 1: the base is the fee accrued; ст. 9 ч. 8). The DPS reads ст. 9 ч. 8 as requiring a
//! payment with every payout of the fee: «Роботодавці зобов’язані сплачувати єдиний внесок при
//! кожній виплаті фізичній особі суми винагороди … за цивільно-правовими договорами одночасно з
//! такими виплатами» (ЗІР 201.04.01 № 34119, чинна, прочитано; про аванс до акта прямо не каже).
//! This is a supporting source, not a norm. Where the program acts otherwise, it warns the
//! accountant at every advance row of a performer under a civil-law contract (an advance is a row
//! on 663 / 685 that pays no act, `payroll.gph_act::advance`). A gig contract gets no warning,
//! because the answer is about an employer's civil-law contracts.

use engine::prelude::*;

use super::{PaymentLine, T_PAYMENTS, pay, person_name, row_act};
use crate::hr::{Employee, EmploymentType};

/// The settlement accounts of a fee (`gphSettlementAccount`).
const FEE_ACCOUNTS: &[&str] = &[
    engine::acc::OTHER_EMPLOYEE_PAYMENTS.code(),
    engine::acc::OTHER_CREDITORS.code(),
];

/// The text of the warning for the performer `name`.
fn message(name: &str) -> String {
    format!(
        "Аванс виконавцю «{name}» за договором ЦПХ до акта: програма нараховує ЄСВ з винагороди лише актом, у його даті — до акта немає нарахованої винагороди, а отже й бази ЄСВ. ДПС вважає, що ЄСВ з винагороди за цивільно-правовим договором сплачується одночасно з кожною її виплатою (ЗІР 201.04.01 № 34119), тож ЄСВ з авансу, сплачений лише після акта, перевірка може вважати сплаченим із запізненням"
    )
}

/// The warnings of the advance rows of a payment to performers under a civil-law contract.
pub(super) fn warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<engine::notice::Notice>> {
    let mut out = Vec::new();
    for (i, row) in doc.rows(T_PAYMENTS).iter().enumerate() {
        let Some(emp) = pay::employee(row)? else {
            continue;
        };
        if !FEE_ACCOUNTS.contains(&pay::account(row)?.as_str())
            || !pay::amount(row, PaymentLine::F.amount)?.is_positive()
            || row_act(ctx, doc, row)?.is_some()
        {
            continue;
        }
        if Employee::load(ctx, &emp)?.employment != EmploymentType::Gph {
            continue;
        }
        out.push(engine::notice::Notice::on(
            crate::payroll::rules::notices::PayrollDocNotice::PaymentGphAdvanceEsv,
            FieldError::new(
                format!("{T_PAYMENTS}[{i}].amount"),
                message(&person_name(ctx, Some(emp))?),
            ),
        ));
    }
    Ok(out)
}
