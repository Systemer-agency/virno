//! Places the module in the client's sections: its documents, catalogs and reports in «Кадри»,
//! «Зарплата» and «Звітність», the payroll and Дія Сіті requirements processors, and the screen of
//! its DPS forms. The numbers set the order inside a group (`meta.sections` sorts by them), so they
//! keep the standard layout wherever the module is registered. The personnel record processors come
//! first.

use engine::accounting::sections::standard_processor;
use engine::app::{ItemRef, Menu};
use engine::sections::{Action, Section};
use engine::{ModuleBuilder, Placement, ProcessorMeta, Visibility};

use crate::hr::documents::dismissal::Dismissal;
use crate::hr::documents::hire::Hire;
use crate::hr::documents::hr_transfer::HrTransfer;
use crate::hr::documents::time_sheet::TimeSheet;
use crate::hr::documents::vacation::Vacation;
use crate::payroll::documents::gph_act::GphAct;
use crate::payroll::documents::payroll_accrual::PayrollAccrual;
use crate::payroll::documents::payroll_accrual::print::payroll_sheet::PAYROLL_SHEET;
use crate::payroll::documents::payroll_history::PayrollHistory;
use crate::payroll::documents::salary_advance::SalaryAdvance;
use crate::payroll::documents::salary_payment::SalaryPayment;
use crate::payroll::documents::sick_leave::SickLeave;
use crate::payroll::model::catalogs::accrual_kind::AccrualKindItem;
use crate::payroll::reports::payslip::print::payslip::PAYSLIP;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // Special screens of the client: the client opens `route`, the method feeds it. The timesheet
    // has none, because its cells are edited in the form of the document (the matrix of the table
    // `cells`); `hr.timeSheetGrid.get` is only an API method.
    // not-a-norm: technical: the order of the items of the menu of the module: the structure of the
    // interface, not a norm
    // `on_month`: the screen shows the working period (the journal of a month), and a target may
    // open it on another month (`ProcessorMeta::on_month`).
    for (code, label, order, route, method, hint, on_month) in [
        (
            "hr.personalFile",
            "Особова справа",
            5,
            "/hr/personal-file",
            "hr.personalCard.get",
            "Картка, кадрова історія, відпустки за робочими роками, стаж, військовий облік",
            false,
        ),
        (
            "hr.staffing",
            "Штатний розпис і розстановка",
            6,
            "/hr/staffing",
            "hr.staffing.get",
            "Чинний штатний розпис, зайняті й вакантні посади",
            false,
        ),
        (
            "hr.vacationPlan",
            "Графік відпусток на рік",
            8,
            "/hr/vacation-schedule",
            "hr.vacationRights.get",
            "Планові й фактичні відпустки за місяцями",
            false,
        ),
        (
            "hr.journal",
            "Кадровий журнал",
            9,
            "/hr/journal",
            "hr.event.list",
            "Усі кадрові накази й відсутності за період",
            true,
        ),
    ] {
        let processor = ProcessorMeta::new(code, label, "hr", order)
            .route(route)
            .method(method)
            .hint(hint);
        m.menu(Menu::processor(if on_month {
            processor.on_month()
        } else {
            processor
        }));
    }
    let doc = |s: &str, o: u32| Placement::new(s, "documents", o);
    let cat = |s: &str, o: u32| Placement::new(s, "catalogs", o);
    let rep = |s: &str, o: u32| Placement::new(s, "reports", o);
    // The cards of the core `employee` (in «Кадри» 10, in «Зарплата» 20) and `position` («Кадри»
    // 20) are placed by the extensions of the area (`crate::hr::extensions`)
    for (item, placement) in [
        // 9 Кадри
        (ItemRef::of::<Hire>(), doc("hr", 10)),
        (ItemRef::of::<HrTransfer>(), doc("hr", 20)),
        (ItemRef::of::<Dismissal>(), doc("hr", 30)),
        (ItemRef::of::<Vacation>(), doc("hr", 40)),
        (ItemRef::of::<SickLeave>(), doc("hr", 50)),
        (ItemRef::of::<TimeSheet>(), doc("hr", 60)),
        // 10 Зарплата
        (ItemRef::of::<PayrollAccrual>(), doc("payroll", 10)),
        (ItemRef::of::<SalaryAdvance>(), doc("payroll", 20)),
        (ItemRef::of::<SalaryPayment>(), doc("payroll", 30)),
        (ItemRef::of::<PayrollHistory>(), doc("payroll", 40)),
        (ItemRef::of::<AccrualKindItem>(), cat("payroll", 10)),
        (ItemRef::report(PAYROLL_SHEET), rep("payroll", 10)),
        (ItemRef::report(PAYSLIP), rep("payroll", 20)),
        // What is unpaid after the latest payment day: the screen of the «Зарплата» indicators.
        (
            ItemRef::report(crate::payroll::reports::pay_terms::PAY_TERMS),
            rep("payroll", 25),
        ),
        // A month's figures by person. A ФОП-роботодавець reads them too (its quarterly F0500111 is
        // made of the same months), under a name without the code J0500111, which it does not file
        // (ПКУ п. 51.1 абз. 2); among the forms for ДПС, only a legal entity has it.
        (
            ItemRef::report("payroll.tax_report"),
            rep("payroll", 30).visible(Visibility::legal_entity()),
        ),
        (
            ItemRef::report("payroll.tax_report"),
            rep("payroll", 30)
                .label(crate::payroll::reports::payroll_tax_report::TITLE_FOP)
                .visible(Visibility::fop()),
        ),
        // 12 Звітність: an employer's regulatory reports, J0500111 for a legal entity (a
        // ФОП-роботодавець files F0500111 quarterly, наказ № 4 у ред. № 243). The summary lists the
        // name, the РНОКПП and the income of every employee, so the placement grants the bricks of
        // «Звітність» no permission (otherwise the tax accountant would get it through
        // `reporting_work`); whoever runs it from «Зарплата» sees it here too.
        (
            ItemRef::report("payroll.tax_report"),
            Placement::new("reporting", "regulatory", 20)
                .visible(Visibility::all([
                    Visibility::flag(engine::ProfileFlag::HasEmployees),
                    Visibility::legal_entity(),
                ]))
                .without_grant(),
        ),
        // A ФОП-роботодавець's tax calculation is the quarterly «Розрахунок ФОП / НПД» (F0500111;
        // ПКУ п. 51.1 абз. 2; наказ № 4, розд. I п. 5–6), as on the tab of the forms for ДПС.
        (
            ItemRef::report("payroll.tax_quarterly"),
            Placement::new("reporting", "regulatory", 20)
                .visible(Visibility::all([
                    Visibility::flag(engine::ProfileFlag::HasEmployees),
                    Visibility::fop(),
                ]))
                .without_grant(),
        ),
    ] {
        m.menu(Menu::place(item, placement));
    }
    m.menu(Menu::processor(
        standard_processor("payroll.calculate", "Розрахувати зарплату", "payroll", 10)
            .route("/payroll")
            .method("payroll.calculate")
            .on_month(),
    ));
    // The monthly check of the requirements of ст. 5 Закону № 1667-IX and the manual records of
    // Мінцифри.
    m.menu(Menu::processor(
        standard_processor(
            "payroll.diiaCityCompliance",
            "Дія Сіті: відповідність вимогам",
            "payroll",
            20,
        )
        .route("/diia-city/compliance")
        .method("payroll.diiaCityCompliance.get")
        .on_month()
        .hint("Вимоги ст. 5 Закону № 1667-IX за місяцями, донарахування")
        .visible(Visibility::flag(engine::ProfileFlag::DiiaCityResident)),
    ));
    // The screen of the module's forms (J0500111 with its annexes: [`crate::payroll::regforms`]).
    let screen = regforms::screen(m.id(), "payroll", 50);
    m.menu(Menu::processor(screen));
    // Places the module's program settings in both its sections: the horizons and tolerances of
    // «Кадри» and the cap on union dues of «Зарплата».
    for section in ["hr", "payroll"] {
        m.menu(Menu::processor(engine::settings::screen(
            m.id(),
            section,
            900,
        )));
    }
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of the «Кадри» and «Зарплата» workplaces (plan «Робоче місце ділянки»,
/// §9), ordered by how often the area makes them: keys 1…5 of the page. The names are those of the
/// document types; the other kinds of the area are in the index of the section and in the Ins menu.
/// Each is shown to users with the right to create the type (to run the processor); the sections
/// themselves are shown when there are employees.
fn actions() -> Vec<Action> {
    vec![
        // «Кадри»: the orders of the personnel records
        Action::create::<Hire>(Section::Hr, 10).hint("наказ за формою П-1"),
        Action::create::<Dismissal>(Section::Hr, 20).hint("наказ за формою П-4"),
        Action::create::<Vacation>(Section::Hr, 30).hint("наказ за формою П-3"),
        Action::create::<SickLeave>(Section::Hr, 40).hint("листок непрацездатності"),
        Action::create::<HrTransfer>(Section::Hr, 50).hint("зміна посади, окладу чи ставки"),
        // «Зарплата»: the month first, then the documents one by one. The processor and the accrual
        // make the same document: the processor calculates the month for everybody and shows it
        // before writing it; the accrual opens an empty one (a bonus, a single accrual; «Заповнити»
        // is the same calculation). The hints say which is which, the accrual's by the primary
        // document it prints.
        Action::processor("payroll.calculate", Section::Payroll, 10)
            .hint("за місяць усім працівникам, з переглядом перед записом"),
        Action::create::<PayrollAccrual>(Section::Payroll, 20)
            .hint("розрахунково-платіжна відомість; премії й разові нарахування"),
        Action::create::<SalaryPayment>(Section::Payroll, 30).hint("платіжна відомість"),
        Action::create::<SalaryAdvance>(Section::Payroll, 40).hint("за дні з 1 по 15 число"),
        Action::create::<GphAct>(Section::Payroll, 50).hint("винагорода виконавцю за договором"),
    ]
}

#[cfg(test)]
mod tests {
    use crate::PayrollModule;
    use engine::testing::TestApp;

    /// The module places every one of its types (without the core's default layout) and keeps its
    /// processors and the screen of its forms (the regforms module registers its method
    /// `regforms.form.list`; without that the screen is dropped).
    #[test]
    fn the_module_alone_places_its_types() {
        let t = TestApp::builder()
            .platform(regforms::RegformsModule)
            .module(PayrollModule)
            .build();
        assert!(
            t.app.unplaced_types().is_empty(),
            "{:?}",
            t.app.unplaced_types()
        );
        let employee = t.app.catalog_meta("employee").unwrap();
        let sections: Vec<&str> = employee
            .placements()
            .iter()
            .map(|p| p.section.as_str())
            .collect();
        assert_eq!(sections, vec!["hr", "payroll"]);
        let processors: Vec<(&str, &str)> = t
            .app
            .processors()
            .filter(|p| p.section == "payroll")
            .map(|p| (p.code.as_str(), p.module()))
            .collect();
        assert_eq!(
            processors,
            vec![
                ("payroll.calculate", "payroll"),
                ("payroll.diiaCityCompliance", "payroll"),
                ("payroll.regforms", "payroll"),
                // The module's program settings, filtered by the module.
                ("payroll.programSettings", "payroll"),
            ]
        );
    }
}
