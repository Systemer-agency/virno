//! The documents of the module. Each document type has one folder with everything about it (the
//! metadata, the recalculation, the checks, the posting and its print forms in `print/`);
//! [`common`] holds what several documents share.
//!
//! * [`finance.schedule`] «Графік платежів»: the schedule in force from its date (posts nothing;
//!   the accrual, the overdue step and the current part read it);
//! * [`finance.lease_recognition`] «Отримання в оренду», [`finance.lease_return`] «Повернення
//!   орендованого об'єкта»: the lessee recognizes a finance lease (Дт 152 Кт 531) or keeps an
//!   operating one on 01;
//! * [`finance.dividends_accrual`] «Нарахування дивідендів»: the decision of the participants, Дт
//!   443 Кт 671 by participant, with the ПДФО and the military levy of an individual withheld at
//!   the accrual;
//! * [`finance.opening`] «Введення залишків за фінансовими договорами»: the registers of a contract
//!   taken over in the middle of its term.
//!
//! The print forms carry the mandatory details of ст. 9 Закону № 996-XIV; the helpers that several
//! forms share are in `print/common.rs`.

pub(crate) mod common;
pub mod dividends_accrual;
pub mod finance_opening;
pub mod finance_schedule;
pub mod lease_recognition;
pub mod lease_return;

use engine::ModuleBuilder;

/// Registers the document types with their print forms, in the order of the section page.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    finance_schedule::register(m);
    lease_recognition::register(m);
    lease_return::register(m);
    finance_opening::register(m);
    dividends_accrual::register(m);
}
