//! The payroll's regulated XML forms, registered with `regforms::register_form` (J3001005, for
//! hires, is in [`crate::hr::regforms`]):
//!
//! * **J0500111**: «Податковий розрахунок сум доходу, нарахованого (сплаченого) на користь
//!   платників податків — фізичних осіб, і сум утриманого з них податку, а також сум нарахованого
//!   єдиного внеску» (наказ Мінфіну від 13.01.2015 № 4 у ред. наказу від 07.05.2026 № 243, з
//!   17.07.2026; monthly for legal entities, first period July 2026) with the annexes **Д1**
//!   (J0510111, ESV by person × category × month of action × accrual type) and **4ДФ** (J0510411,
//!   income, PDFO and military levy by person × income code). The main part has only the ESV
//!   (section I); PDFO and the military levy are in 4ДФ. Annex **Д5** (J0510511, labour relations,
//!   [`crate::payroll::regforms::d5`]) is added for a month with hires, dismissals, transfers,
//!   civil-law contracts or child-related leaves that start or end in it.
//! * **J0500110**: the same report in the edition of наказ МФУ від 24.01.2025 № 39 (зі змінами
//!   наказу № 53) for January 2025 – June 2026 ([`j0500110_package`]), with the annexes Д1
//!   (J0510110), 4ДФ (J0510410) and Д5 (J0510510). Same data, with that edition's header lines (ESV
//!   payer kind in рядок 09, headcount in рядок 10).
//!
//! * **F0500111**: the same report of a tax agent who is an individual entrepreneur ([`f0500111`]),
//!   quarterly with the months of the quarter (наказ № 243), with the annexes ФІЗ-Д1 and ФІЗ-4ДФ
//!   for every month and ФІЗ-Д5 for the quarter, from the same monthly data.
//!
//! * **S0301016**, **S0301121**, **S0220104**: the electronic forms of Держстат № 1-ПВ and № 3-борг
//!   ([`stat`]), built from the cells of the reports `payroll.stat_1pv`,
//!   `payroll.stat_1pv_quarterly`, `payroll.stat_3borg`.
//!
//! The data come from the month's posted documents ([`tax_calc::TaxCalc::build`]): the monthly
//! payroll, the separate accruals (vacation pay, dismissal, first half), the civil-law acts and the
//! month's payments. The payments fill 4ДФ columns 3, 4, 5, the paid income and the taxes withheld
//! on payment (пп. 168.1.2 ПКУ); a salary paid in term in the next month counts in the month it was
//! accrued for ([`tax_calc::df_payment_month`]).

#[macro_use]
mod annexes;
pub mod corrective;
pub mod d5;
pub mod f0500111;
pub mod j0500111;
pub mod katottg;
mod ktn13;
pub mod paid;
pub mod payer;
pub mod persons;
pub mod self_employed;
pub mod stat;
pub mod tax_calc;
pub mod transferred;

use crate::model::filed_by_employers;
use engine::prelude::*;

use crate::payroll::regforms::j0500111::{
    fill_j0500110, fill_j0500111, j0500110_package, j0500111_package,
};

/// Registers the forms J0500110 and J0500111 (their values: `regforms.values.get {form}`).
pub fn register(m: &mut ModuleBuilder<'_>) {
    // Adds the tab «Зарплата і ЄСВ» to «Регламентована звітність»; the Держстат forms have their
    // own tab.
    m.contribute::<regforms::FormAreas>(regforms::FormArea::new("payroll", "Зарплата і ЄСВ"));
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        filed_by_employers(j0500110_package()),
        fill_j0500110,
    ));
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        filed_by_employers(j0500111_package()),
        fill_j0500111,
    ));
    // A ФОП employer files quarterly, month by month (наказ № 243; пп. «б» п. 176.2 ПКУ).
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        filed_by_employers(f0500111::f0500111_package()),
        f0500111::fill_f0500111,
    ));
    // The Держстат forms № 1-ПВ (місячна, квартальна) and № 3-борг are built from the same values
    // as the reports.
    stat::register(m);
}
