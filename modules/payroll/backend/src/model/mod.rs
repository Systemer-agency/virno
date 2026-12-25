//! The parts of the model shared by the areas: the module code, the section `payroll` of the
//! accounting policy and who files the regulated forms of both areas.

pub mod changed_rules;
pub mod policy;
pub mod settings;

use engine::{ModuleBuilder, Visibility};
use regforms::FormPackage;

/// The code of the module (`payroll`, «Зарплата і кадри»).
pub const MODULE: &str = "payroll";

/// Registers the check of the policy section `payroll` and the catalogue of the notices.
pub fn register(m: &mut ModuleBuilder<'_>) {
    // Registers the module's catalogue of notices.
    m.notices::<crate::payroll::rules::notices::PayrollNotice>();
    m.notices::<crate::payroll::rules::notices::PayrollClosingNotice>();
    m.notices::<crate::payroll::rules::notices::PayrollDocNotice>();
    m.notices::<crate::hr::rules::notices::HrClosingNotice>();
    m.notices::<crate::hr::rules::notices::HrDocNotice>();
    m.notices::<crate::hr::rules::notices::HrCardNotice>();
    m.notices::<crate::payroll::rules::notices::PayrollCardNotice>();
    m.notices::<crate::payroll::rules::notices::PayrollFormNotice>();
    m.notices::<crate::payroll::rules::notices::PayrollStatNotice>();
    m.notices::<crate::payroll::rules::notices::PayrollReportNotice>();
    m.notices::<crate::hr::rules::notices::HrReportNotice>();
    policy::register(m);
    settings::register(m);
}

/// Who files a payroll or HR form: an employer (ПКУ пп. 168.1.1, Закон № 2464-VI ст. 4) of the kind
/// its code implies. A legal entity files the J-forms monthly and the forms of Держстат (S…); a
/// ФОП-роботодавець files the individual's form F0500111 quarterly, with the months (пп. «б»
/// п. 176.2 ПКУ; наказ № 4 у ред. наказу № 243). This is declared for `regforms`
/// ([`regforms::audience`]).
pub fn filed_by_employers(package: FormPackage) -> FormPackage {
    let kind = regforms::PayerKind::of_code(&package.code);
    package.for_payer(kind).filed_when(
        Visibility::flag(engine::ProfileFlag::HasEmployees),
        "Організація не має найманих працівників (профіль організації)",
    )
}

/// The organizations the module applies to: those with employees. A ФОП of the 1st group has none
/// (пп. 1 п. 291.4 ПКУ), so «Є наймані працівники» switches nothing on for it.
pub fn applies() -> Visibility {
    Visibility::all([
        Visibility::flag(engine::ProfileFlag::HasEmployees),
        Visibility::flag(engine::ProfileFlag::SingleTax1).not(),
    ])
}

/// The reason of [`applies`] shown to the accountant.
pub const APPLIES_REASON: &str = "наймані працівники";

/// The finding that records the module's document types without their own print form
/// (`Manifest::unprinted`, checked by `App::build`). It is a gap of the product, and the list only
/// shrinks (`server/tests/it/d13_exceptions.txt`).
pub(crate) const UNPRINTED: &str = "the document type has no print form of its own yet";
