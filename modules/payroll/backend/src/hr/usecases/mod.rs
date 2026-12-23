//! The `hr.*` JSON-RPC methods of the area as use cases: the commands of the HR document forms and
//! the reads of the personnel records.

pub(crate) mod disciplinary_action_list;
mod event_list;
mod military_reconciliation_fill;
mod personal_card_get;
mod profession_import;
mod salary_change_fill;
mod shift_roster_fill;
mod staff_schedule_fill;
pub(crate) mod staffing_get;
mod tck_notice_fill;
mod tenure_get;
mod time_sheet_fill;
pub(crate) mod time_sheet_grid_get;
mod vacation_rights_get;
mod vacation_schedule_fill;

pub use disciplinary_action_list::{DisciplinaryActionList, DisciplinaryActiveInput};
pub use event_list::{EventList, EventsInput};
pub use military_reconciliation_fill::{
    MilitaryReconciliationFill, MilitaryReconciliationFillInput,
};
pub use personal_card_get::{PersonalCardGet, PersonalCardInput};
pub use profession_import::{ProfessionImport, ProfessionsImportInput};
pub use salary_change_fill::{SalaryChangeFill, SalaryChangeFillInput};
pub use shift_roster_fill::{ShiftRosterFill, ShiftRosterFillInput};
pub use staff_schedule_fill::{StaffScheduleFill, StaffScheduleFillInput};
pub use staffing_get::{StaffingGet, VacanciesInput};
pub use tck_notice_fill::{TckNoticeFill, TckNoticeFillInput};
pub use tenure_get::{TenureGet, TenureInput};
pub use time_sheet_fill::{TimeSheetFill, TimesheetFillInput};
pub use time_sheet_grid_get::{TimeSheetGridGet, TimesheetMatrixInput};
pub use vacation_rights_get::{VacationRightsGet, VacationRightsInput};
pub use vacation_schedule_fill::{VacationScheduleFill, VacationScheduleFillInput};

use engine::ModuleBuilder;

/// Registers the methods `hr.*`.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(TimeSheetFill);
    m.usecase(ShiftRosterFill);
    m.usecase(StaffScheduleFill);
    m.usecase(StaffingGet);
    m.usecase(ProfessionImport);
    m.usecase(VacationRightsGet);
    m.usecase(SalaryChangeFill);
    m.usecase(VacationScheduleFill);
    m.usecase(PersonalCardGet);
    m.usecase(TenureGet);
    m.usecase(EventList);
    m.usecase(TimeSheetGridGet);
    m.usecase(TckNoticeFill);
    m.usecase(DisciplinaryActionList);
    m.usecase(MilitaryReconciliationFill);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order.

    use engine::prelude::*;
    use kernel::FractionalDays;
    use schemars::generate::SchemaSettings;

    fn schema<T: schemars::JsonSchema>() -> Value {
        let schema = SchemaSettings::draft07()
            .into_generator()
            .into_root_schema_for::<T>();
        serde_json::to_value(schema).unwrap()
    }

    fn property_names<T: schemars::JsonSchema>() -> Vec<String> {
        schema::<T>()["properties"]
            .as_object()
            .expect("an object schema")
            .keys()
            .cloned()
            .collect()
    }

    fn keys(v: &impl serde::Serialize) -> Vec<String> {
        serde_json::to_value(v)
            .unwrap()
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    }

    use super::disciplinary_action_list::{ActiveAction, ActiveActions};
    use super::staffing_get::{Staffing, StaffingRow, StaffingSchedule, StaffingTotals};
    use super::time_sheet_grid_get::{
        Matrix, MatrixCell, MatrixCode, MatrixDay, MatrixEmployee, MatrixSchedule, MatrixTotals,
    };
    use crate::hr::model::catalogs::profession::{ImportError, ImportResult};
    use crate::hr::model::work_rate::WorkRate;
    use crate::hr::queries::card::{
        CardAbsence, CardDeadline, CardEmployee, CardTerms, Tenure, TenurePeriod, Ymd,
    };
    use crate::hr::queries::events::{Change, HrEvent};
    use crate::hr::queries::staffing::Holder;
    use crate::hr::queries::vacation_rights::{KindBalance, KindTotal, Rights, YearBalance};

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let d = kernel::parse_date("2026-11-01").unwrap();
        let action = ActiveAction {
            doc: Id::new(),
            number: "ДС-1".into(),
            date: d,
            kind: "REPRIMAND".into(),
            kind_label: "Догана".into(),
            violation: "Запізнення".into(),
            from: d,
            valid_to: d,
        };
        assert_eq!(keys(&action), property_names::<ActiveAction>());
        let active = ActiveActions {
            actions: vec![action],
        };
        assert_eq!(keys(&active), property_names::<ActiveActions>());
        let holder = Holder {
            employee: Id::new(),
            name: "Іваненко І. І.".into(),
            tab_number: "0001".into(),
            rate: WorkRate::new(Decimal::ONE),
            salary: Amount::ZERO,
            employment: "MAIN".into(),
            since: Some(d),
            absent: false,
            replaced: false,
        };
        assert_eq!(keys(&holder), property_names::<Holder>());
        let row = StaffingRow {
            division: Some(Id::new()),
            division_name: Some("Бухгалтерія".into()),
            position: Some(Id::new()),
            position_name: Some("Бухгалтер".into()),
            classifier_code: "2411.2".into(),
            units: "1".into(),
            salary: Amount::ZERO,
            monthly_fund: Amount::ZERO,
            occupied: "1".into(),
            temporarily_absent: "0".into(),
            vacant: "0".into(),
            outside: false,
            employees: vec![holder],
        };
        assert_eq!(keys(&row), property_names::<StaffingRow>());
        let totals = StaffingTotals {
            units: "1".into(),
            occupied: "1".into(),
            temporarily_absent: "0".into(),
            vacant: "0".into(),
            monthly_fund: Amount::ZERO,
        };
        assert_eq!(keys(&totals), property_names::<StaffingTotals>());
        let schedule = StaffingSchedule {
            doc: Id::new(),
            number: "ШР-1".into(),
            effective_date: Some(d),
        };
        assert_eq!(keys(&schedule), property_names::<StaffingSchedule>());
        let staffing = Staffing {
            schedule: Some(schedule),
            rows: vec![row],
            totals,
        };
        assert_eq!(keys(&staffing), property_names::<Staffing>());
        let day = MatrixDay {
            date: d,
            day: 1,
            weekday: 7,
            working: false,
            holiday: false,
            norm_hours: "0".into(),
        };
        assert_eq!(keys(&day), property_names::<MatrixDay>());
        let cell = MatrixCell {
            code: "Р".into(),
            hours: Some("8".into()),
            source: None,
            manual: true,
        };
        assert_eq!(keys(&cell), property_names::<MatrixCell>());
        let sched = MatrixSchedule {
            id: None,
            code: "5x40".into(),
            name: "П'ятиденка".into(),
        };
        assert_eq!(keys(&sched), property_names::<MatrixSchedule>());
        let mtotals = MatrixTotals {
            worked_days: 1,
            worked_hours: "8".into(),
            evening_hours: "0".into(),
            night_hours: "0".into(),
            overtime_hours: "0".into(),
            weekend_hours: "0".into(),
            absences: Default::default(),
        };
        assert_eq!(keys(&mtotals), property_names::<MatrixTotals>());
        let emp = MatrixEmployee {
            employee: Id::new(),
            name: "Іваненко І. І.".into(),
            tab_number: "0001".into(),
            position: None,
            position_name: None,
            schedule: sched,
            rate: Some("1".into()),
            norm_days: 21,
            norm_hours: "168".into(),
            cells: [("01".to_string(), vec![cell])].into_iter().collect(),
            totals: mtotals,
        };
        assert_eq!(keys(&emp), property_names::<MatrixEmployee>());
        let code = MatrixCode {
            code: "Р".into(),
            digit_code: "01".into(),
            group: "WORK".into(),
            name: "Робочі години".into(),
            presence: true,
            add_on: false,
        };
        assert_eq!(keys(&code), property_names::<MatrixCode>());
        let matrix = Matrix {
            period: Period::of(d),
            division: None,
            days: vec![day],
            employees: vec![emp],
            codes: vec![code],
        };
        assert_eq!(keys(&matrix), property_names::<Matrix>());
        let ymd = Ymd::default();
        assert_eq!(keys(&ymd), property_names::<Ymd>());
        let period = TenurePeriod {
            from: d,
            to: d,
            origin: crate::hr::queries::card::TenureOrigin::Card,
            employer: "ТОВ «Приклад»".into(),
        };
        assert_eq!(keys(&period), property_names::<TenurePeriod>());
        let tenure = Tenure {
            insurance: ymd,
            general: ymd,
            ours: ymd,
            sick_percent: 100,
            periods: vec![period],
        };
        assert_eq!(keys(&tenure), property_names::<Tenure>());
        let kind = KindBalance {
            kind: "ANNUAL".into(),
            kind_label: "Щорічна основна".into(),
            entitled: FractionalDays::new(Decimal::from(24)),
            accrued: FractionalDays::new(Decimal::from(24)),
            opening: FractionalDays::ZERO,
            used: FractionalDays::ZERO,
            compensated: FractionalDays::ZERO,
            balance: FractionalDays::new(Decimal::from(24)),
            deferred_martial: FractionalDays::ZERO,
        };
        assert_eq!(keys(&kind), property_names::<KindBalance>());
        let year = YearBalance {
            calendar: false,
            from: d,
            to: d,
            excluded: 0,
            counted: 365,
            kinds: vec![kind],
        };
        assert_eq!(keys(&year), property_names::<YearBalance>());
        let total = KindTotal {
            kind: "ANNUAL".into(),
            kind_label: "Щорічна основна".into(),
            balance: FractionalDays::new(Decimal::from(24)),
            deferred_martial: FractionalDays::ZERO,
            advance: FractionalDays::ZERO,
        };
        assert_eq!(keys(&total), property_names::<KindTotal>());
        let rights = Rights {
            employee: Id::new(),
            date: d,
            work_years: vec![year],
            totals: vec![total],
            parts: Vec::new(),
        };
        assert_eq!(keys(&rights), property_names::<Rights>());
        let error = ImportError {
            line: 2,
            message: "Немає коду".into(),
        };
        assert_eq!(keys(&error), property_names::<ImportError>());
        let import = ImportResult {
            errors: vec![error],
            ..ImportResult::default()
        };
        assert_eq!(keys(&import), property_names::<ImportResult>());
        let change = Change {
            field: "salary".into(),
            label: "Оклад".into(),
            before: json!("10000.00"),
            after: json!("12000.00"),
        };
        assert_eq!(keys(&change), property_names::<Change>());
        let event = HrEvent {
            doc: Id::new(),
            doc_type: "hr.transfer".into(),
            number: "КП-1".into(),
            date: d,
            effective_date: d,
            employee: Some(Id::new()),
            employee_name: "Іваненко І. І.".into(),
            event: Some(crate::hr::queries::events::HrEventKind::Transfer),
            event_label: "Переведення".into(),
            summary: String::new(),
            changes: vec![change],
        };
        assert_eq!(keys(&event), property_names::<HrEvent>());
        let card_employee = CardEmployee {
            id: Id::new(),
            name: "Іваненко І. І.".into(),
            tab_number: "0001".into(),
            rnokpp: "1234567890".into(),
            employment: "MAIN".into(),
            employment_name: "Основне місце роботи".into(),
            hire_date: Some(d),
            dismissal_date: None,
            contract_kind: json!("INDEFINITE"),
            contract_kind_name: "Безстроковий".into(),
            contract_end: Value::Null,
            probation_end: Value::Null,
            person: Id::new(),
        };
        assert_eq!(keys(&card_employee), property_names::<CardEmployee>());
        let terms = CardTerms {
            division: None,
            division_name: None,
            position: None,
            position_name: None,
            salary: Amount::ZERO,
            rate: "1".into(),
            schedule: None,
        };
        assert_eq!(keys(&terms), property_names::<CardTerms>());
        let absence = CardAbsence {
            doc: Id::new(),
            number: "ВД-1".into(),
            kind: "відпустка".into(),
            from: d,
            to: d,
        };
        assert_eq!(keys(&absence), property_names::<CardAbsence>());
        let deadline = CardDeadline {
            kind: "probation".into(),
            date: d,
            label: "Випробування до 01.11.2026".into(),
        };
        assert_eq!(keys(&deadline), property_names::<CardDeadline>());
    }
}
