//! The payee of «Інше списання» (`OTHER`): the counterparty or the employee chosen in the analytics
//! of the corresponding account (a refund of money credited by mistake, Дт 685 with the
//! counterparty; a payment to an employee, Дт 663 with the employee). The operation has no
//! «Контрагент» field of its own, so the payment instruction and the payee's IBAN take the party
//! from the analytics. A payment instruction names its payee (Інструкція НБУ № 163, розд. II п. 37
//! пп. 7, ред. від 21.10.2026: «унікальний ідентифікатор отримувача або найменування/прізвище,
//! власне ім'я, по батькові (за наявності)», the code and the account of the payee).
//!
//! The analytics are read by their kind in the chart of accounts (where the kind «Контрагенти» or
//! «Працівники» sits among the subconto of the account), not by their order: 685 keeps the
//! counterparty first and the contract second, 663 keeps the employee.

use engine::kinds::{Counterparty, Employee};
use engine::prelude::*;
use engine::typed::{Kind, Ref};

use crate::documents::money_common::shared::MoneyShared;

/// The party in the analytics of «Інше списання» that the money is paid to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnalyticsPayee {
    Counterparty(Ref<Counterparty>),
    Employee(Ref<Employee>),
}

/// The payee in the analytics of the corresponding account of `doc` (an «Інше списання»): the
/// counterparty if the account keeps counterparties, otherwise the employee if it keeps employees.
/// `None` if the account keeps neither or the analytics are blank.
pub(crate) fn analytics_payee(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<AnalyticsPayee>> {
    let shared = MoneyShared::of(doc)?;
    let Some(account) = shared.corr_account else {
        return Ok(None);
    };
    let Some(acc) = ctx.chart()?.get(account.code()).cloned() else {
        return Ok(None);
    };
    let subs = [shared.corr_sub1, shared.corr_sub2, shared.corr_sub3];
    // The item chosen in the place of the kind `kind` among the subconto of the account.
    let at = |kind: &str| -> Option<Id> {
        let i = acc.subconto_index(kind)?;
        subs.get(i)?.as_ref()?.id()
    };
    if let Some(id) = at(Counterparty::CODE) {
        return Ok(Some(AnalyticsPayee::Counterparty(Ref::new(id))));
    }
    Ok(at(Employee::CODE).map(|id| AnalyticsPayee::Employee(Ref::new(id))))
}
