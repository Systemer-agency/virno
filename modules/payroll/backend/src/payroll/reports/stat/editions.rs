//! Editions of the Держстат forms that the module makes, as data with the period they apply to (the
//! program prints the codes of the rows; the accountant moves them into «Кабінет респондента» or
//! M.E.Doc by hand; the XML of the electronic forms is built from the same data):
//!
//! * № 1-ПВ (місячна) і № 1-ПВ (квартальна) «Звіт із праці»: наказ Держстату від 15.04.2024 № 117
//!   «за січень 2025 року» / «за І квартал 2025 року» (п. 1); before it, наказ від 30.03.2023 № 128
//!   with the same rows. Держстат announced without a date that the monthly form will be dropped
//!   (новина від 10.02.2026): when an order cancels it, its edition gets `to`, and the report then
//!   says that the form is not filed;
//! * № 3-борг (місячна) «Звіт про заборгованість з оплати праці»: наказ Держстату від 15.04.2024
//!   № 115 «починаючи зі звіту за січень 2025 року»; before it, наказ від 23.06.2022 № 195 with the
//!   same rows.
//!
//! The form states the deadline: «не пізніше 7-го числа місяця, наступного за звітним періодом»
//! (1-ПВ), «не пізніше 7-го числа кожного місяця» (3-борг), the norms `payroll.stat_1pv_due_day`,
//! `payroll.stat_3borg_due_day`. The date itself is the one in the «Календар подання форм державних
//! статистичних спостережень і фінансової звітності» of Держстат for the year of the submission
//! (the norm-list `payroll.stat_deadline_calendar`, a version per year): the calendar moves the 7th
//! off a day off (2026: 09.02, 10.03, 08.06, 09.11). A year without its calendar moves the 7th from
//! a Saturday or a Sunday to the Monday, the same rule as for 9-ЗЕЗ (the norm of the move is not
//! found, unverified). That rule does not reproduce every calendar date (10.03.2026: the calendar
//! gives the Tuesday), so the calendar of a new year is a new version of the data when Держстат
//! publishes it, not a release.

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::Form;

use crate::payroll::model::norms::{
    STAT_1PV_DUE_DAY, STAT_3BORG_DUE_DAY, STAT_DEADLINE_CALENDAR, StatCalendarRow,
};

/// Row «1-ПВ (місячна)» of the calendars.
pub const ROW_PV_MONTHLY: &str = "1-ПВ (місячна)";
/// Row «1-ПВ (квартальна)».
pub const ROW_PV_QUARTERLY: &str = "1-ПВ (квартальна)";
/// Row «3-борг (місячна)».
pub const ROW_BORG3: &str = "3-борг (місячна)";

/// Where the deadline of a report comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DueSource {
    /// The Держстат calendar for the year of the submission (the norm-list
    /// `payroll.stat_deadline_calendar`; `act` is its basis).
    Calendar { year: i32, act: String },
    /// The program has no calendar for that year: the day of the form, moved off a weekend.
    Blank,
}

/// The due day printed on a form: the norm of the Держстат order for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueDay {
    /// № 1-ПВ (місячна і квартальна): «не пізніше 7-го числа місяця, наступного за звітним
    /// періодом» — `payroll.stat_1pv_due_day`.
    Pv1,
    /// № 3-борг: «не пізніше 7-го числа кожного місяця» — `payroll.stat_3borg_due_day`.
    Borg3,
}

impl DueDay {
    /// The day in force on the last day of the reporting period `last`. The norm is a day printed
    /// on a form: it is not in force before the first edition of the program (January 2023) and is
    /// read only after the edition of the period is found ([`edition`] rejects an earlier period),
    /// so a missing version here is an error in the data.
    fn on(self, ctx: &dyn PostingReads, last: Period) -> Result<u32> {
        let key = match self {
            DueDay::Pv1 => STAT_1PV_DUE_DAY,
            DueDay::Borg3 => STAT_3BORG_DUE_DAY,
        };
        key.on(ctx, last.last_day())?.ok_or_else(|| {
            Error::internal(format!(
                "норма «{}» не діє на {}, а редакція бланка за цей період є",
                key.code(),
                kernel::format_date_ua(last.last_day())
            ))
        })
    }
}

/// An edition of a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edition {
    /// The name of the form as printed on it.
    pub form: &'static str,
    /// The order that approved the form.
    pub order: &'static str,
    /// Code of the electronic form (Перелік форм … в електронному вигляді у 2026–2027 роках);
    /// empty for the earlier editions (not checked).
    pub electronic: &'static str,
    /// The first reporting month the edition applies to.
    pub from: (i32, u32),
    /// The last reporting month (`None` while in force).
    pub to: Option<(i32, u32)>,
    /// The day of the month after the period by which the form is filed: the norm of the form.
    pub due_day: DueDay,
    /// The row of the form in the Держстат calendars (`payroll.stat_deadline_calendar`).
    pub calendar_row: &'static str,
}

/// The deadline of a report for a period ending with month `last`, from the day `day` of the form
/// and the rows of the Держстат calendar for the year of the submission (`calendar` is `None`
/// without one): the date in the calendar, otherwise the day of the form moved to the next working
/// day of the core calendar `cal`, the core's rule for Держстат forms
/// ([`engine::calendar::NormCalendar::stat_form_due`]).
pub fn due_from(
    cal: &engine::calendar::NormCalendar,
    last: Period,
    row: &str,
    day: u32,
    calendar: Option<&[StatCalendarRow]>,
) -> (NaiveDate, bool) {
    let next = last.next();
    let nominal =
        NaiveDate::from_ymd_opt(next.year(), next.month(), day).unwrap_or_else(|| next.last_day());
    cal.stat_form_due(nominal, row, calendar)
}

impl Edition {
    fn covers(&self, p: Period) -> bool {
        let key = (p.year(), p.month());
        self.from <= key && self.to.is_none_or(|t| key <= t)
    }

    /// The report's deadline for a period ending with month `last`, and where it comes from: the
    /// date in the Держстат calendar for the year of the submission (the norm-list
    /// `payroll.stat_deadline_calendar`, read on the first day of the submission month), otherwise
    /// the day of the form ([`DueDay`]) moved to the next working day ([`due_from`]).
    pub fn due_with_source(
        &self,
        ctx: &dyn PostingReads,
        last: Period,
    ) -> Result<(NaiveDate, DueSource)> {
        let next = last.next();
        let calendar = STAT_DEADLINE_CALENDAR.version(ctx, next.first_day())?;
        let day = self.due_day.on(ctx, last)?;
        let (d, by_calendar) = due_from(
            &engine::calendar::NormCalendar::load(ctx)?,
            last,
            self.calendar_row,
            day,
            calendar.as_ref().map(|(rows, _)| rows.as_slice()),
        );
        let source = match calendar {
            Some((_, v)) if by_calendar => DueSource::Calendar {
                year: next.year(),
                act: v.act,
            },
            _ => DueSource::Blank,
        };
        Ok((d, source))
    }

    /// How the deadline of `last` was set, for the subtitle of the report.
    pub fn due_note(last: Period, source: &DueSource) -> String {
        match source {
            DueSource::Calendar { year, .. } => {
                format!("дата — за календарем подання форм Держстату на {year} рік")
            }
            DueSource::Blank => format!(
                "календаря подання форм Держстату на {} рік у програмі немає: строк узято з бланка (із суботи чи неділі — на понеділок), звірте його з календарем",
                last.next().year()
            ),
        }
    }
}

/// № 1-ПВ (місячна).
pub const PV_MONTHLY: &[Edition] = &[
    Edition {
        form: "№ 1-ПВ (місячна) «Звіт із праці»",
        order: "наказ Держстату від 30.03.2023 № 128",
        electronic: "",
        from: (2023, 1),
        to: Some((2024, 12)),
        due_day: DueDay::Pv1,
        calendar_row: ROW_PV_MONTHLY,
    },
    Edition {
        form: "№ 1-ПВ (місячна) «Звіт із праці»",
        order: "наказ Держстату від 15.04.2024 № 117",
        electronic: "S0301016",
        from: (2025, 1),
        to: None,
        due_day: DueDay::Pv1,
        calendar_row: ROW_PV_MONTHLY,
    },
];

/// № 1-ПВ (квартальна); `from` / `to` are the first months of the quarters.
pub const PV_QUARTERLY: &[Edition] = &[
    Edition {
        form: "№ 1-ПВ (квартальна) «Звіт із праці»",
        order: "наказ Держстату від 30.03.2023 № 128",
        electronic: "",
        from: (2023, 1),
        to: Some((2024, 12)),
        due_day: DueDay::Pv1,
        calendar_row: ROW_PV_QUARTERLY,
    },
    Edition {
        form: "№ 1-ПВ (квартальна) «Звіт із праці»",
        order: "наказ Держстату від 15.04.2024 № 117",
        electronic: "S0301121",
        from: (2025, 1),
        to: None,
        due_day: DueDay::Pv1,
        calendar_row: ROW_PV_QUARTERLY,
    },
];

/// № 3-борг (місячна).
pub const BORG3: &[Edition] = &[
    Edition {
        form: "№ 3-борг (місячна) «Звіт про заборгованість з оплати праці»",
        order: "наказ Держстату від 23.06.2022 № 195",
        electronic: "",
        from: (2023, 1),
        to: Some((2024, 12)),
        due_day: DueDay::Borg3,
        calendar_row: ROW_BORG3,
    },
    Edition {
        form: "№ 3-борг (місячна) «Звіт про заборгованість з оплати праці»",
        order: "наказ Держстату від 15.04.2024 № 115",
        electronic: "S0220104",
        from: (2025, 1),
        to: None,
        due_day: DueDay::Borg3,
        calendar_row: ROW_BORG3,
    },
];

/// The edition of a form for a reporting month; an error when no edition applies.
pub fn edition(editions: &'static [Edition], p: Period) -> Result<&'static Edition> {
    editions.iter().find(|e| e.covers(p)).ok_or_else(|| {
        // saturate: a missing key or an empty list adds nothing, so the total is zero
        let first = editions.first().map(|e| e.form).unwrap_or_default();
        Error::field(
            "period",
            format!(
                "Форма {first} за {} не подається: у програмі є редакції бланка лише з січня 2023 року{}",
                p.label_ua(),
                editions
                    .last()
                    .and_then(|e| e.to)
                    .map(|(y, m)| format!(" до {m:02}.{y}"))
                    // saturate: a report or a read method shows a missing value as empty (0 /
                    // blank); it writes nothing to the books
                    .unwrap_or_default()
            ),
        )
    })
}

/// Rows of № 1-ПВ (місячна), розділ I, графа 1 «За звітний місяць» (the same in № 128 and № 117):
/// code, the name of the indicator on the form. № 1-ПВ (місячна): the lines of розділ I
/// ([`PV_MONTHLY_ROWS`]). A line that the form does not have does not compile
/// ([`kernel::FormLine::of`] in a `const`).
pub struct Pv1Monthly;

impl Form for Pv1Monthly {
    const CODE: &'static str = "S0301016";
    const LABEL: &'static str = ROW_PV_MONTHLY;
    const LINES: Option<&'static [&'static str]> = Some(&["1020", "1030", "1040", "1060", "1070"]);
}

/// № 1-ПВ (квартальна): the lines of розділи I–V come with the tables of the form
/// ([`PV_QUARTERLY_ROWS`], the components of the fund, the hours lost). It is an open form: the
/// general rule checks the code.
pub struct Pv1Quarterly;

impl Form for Pv1Quarterly {
    const CODE: &'static str = "S0301121";
    const LABEL: &'static str = ROW_PV_QUARTERLY;
}

/// № 3-борг (місячна): the lines of [`BORG3_ROWS`].
pub struct Borg3;

impl Form for Borg3 {
    const CODE: &'static str = "S0220104";
    const LABEL: &'static str = ROW_BORG3;
    const LINES: Option<&'static [&'static str]> = Some(&["2010", "2020", "2030", "2040", "2050"]);
}

pub const PV_MONTHLY_ROWS: &[(&str, &str)] = &[
    (
        "1020",
        "Фонд оплати праці усіх працівників, тис.грн (з одним десятковим знаком)",
    ),
    (
        "1030",
        "Сума податку з доходів фізичних осіб, що відрахована з фонду оплати праці усіх працівників (крім тимчасової непрацездатності), тис.грн (з одним десятковим знаком)",
    ),
    (
        "1040",
        "Середньооблікова кількість штатних працівників, осіб (у цілих числах)",
    ),
    (
        "1060",
        "Кількість відпрацьованого робочого часу штатними працівниками, люд.год (у цілих числах)",
    ),
    (
        "1070",
        "Фонд оплати праці штатних працівників, тис.грн (з одним десятковим знаком) (із ряд.1020)",
    ),
];

/// A row of a form: the section heading before it (`None` if the section is the same), the code,
/// the name, its columns and whether it is filled only in the report for the IV quarter.
#[derive(Debug, Clone, Copy)]
pub struct RowDef {
    pub section: Option<&'static str>,
    pub code: &'static str,
    pub label: &'static str,
    pub cols: &'static [u8],
    pub q4_only: bool,
}

const fn row(
    section: Option<&'static str>,
    code: &'static str,
    label: &'static str,
    cols: &'static [u8],
    q4_only: bool,
) -> RowDef {
    RowDef {
        section,
        code,
        label,
        cols,
        q4_only,
    }
}

/// Rows of № 1-ПВ (квартальна), розділи I–V (the same in № 128 and № 117).
// not-a-norm: form: the rows and columns of form № 1-ПВ (quarterly): the structure of the Держстат
// form
pub const PV_QUARTERLY_ROWS: &[RowDef] = &[
    row(
        Some(
            "Розділ I. Кількість штатних працівників, осіб (гр. 1 — усього, гр. 2 — у т. ч. жінки)",
        ),
        "3020",
        "Кількість прийнятих штатних працівників",
        &[1, 2],
        false,
    ),
    row(
        None,
        "3040",
        "Кількість звільнених штатних працівників",
        &[1, 2],
        false,
    ),
    row(
        None,
        "3050",
        "Кількість звільнених штатних працівників із причини змін в організації виробництва і праці (реорганізація, скорочення кількості або штату працівників) (із ряд.3040)",
        &[1, 2],
        false,
    ),
    row(
        None,
        "3060",
        "Кількість звільнених штатних працівників із причини плинності кадрів (за власним бажанням, за угодою сторін, порушення трудової дисципліни, ін.) (із ряд.3040)",
        &[1, 2],
        false,
    ),
    row(
        None,
        "3070",
        "Облікова кількість штатних працівників на кінець звітного періоду",
        &[1, 2],
        false,
    ),
    row(
        None,
        "3080",
        "Облікова кількість штатних працівників, прийнятих на умовах неповного робочого дня (тижня), станом на 31 грудня",
        &[1, 2],
        true,
    ),
    row(
        None,
        "3090",
        "Облікова кількість штатних працівників, які знаходяться у відпустці у зв'язку з вагітністю та пологами, станом на 31 грудня",
        &[2],
        true,
    ),
    row(
        None,
        "3100",
        "Облікова кількість штатних працівників, які знаходяться у відпустці по догляду за дитиною до досягнення нею віку, установленого чинним законодавством, станом на 31 грудня",
        &[1, 2],
        true,
    ),
    row(
        Some("Розділ II. Втрати робочого часу штатних працівників (гр. 1 — люд.год, гр. 2 — осіб)"),
        "4080",
        "Кількість невідпрацьованого робочого часу через відпустки без збереження заробітної плати (на період припинення виконання робіт)",
        &[1, 2],
        false,
    ),
    row(
        None,
        "4090",
        "Кількість невідпрацьованого робочого часу через переведення на неповний робочий день (тиждень) з економічних причин",
        &[1, 2],
        false,
    ),
    row(
        None,
        "4100",
        "Кількість невідпрацьованого робочого часу через масові невиходи на роботу (страйки)",
        &[1, 2],
        false,
    ),
    row(
        Some(
            "Розділ III. Склад фонду оплати праці штатних працівників, тис.грн (з одним десятковим знаком)",
        ),
        "5010",
        "Фонд оплати праці штатних працівників, усього (ряд.5020 + ряд.5030 + ряд.5060)",
        &[1],
        false,
    ),
    row(None, "5020", "Фонд основної заробітної плати", &[1], false),
    row(
        None,
        "5030",
        "Фонд додаткової заробітної плати",
        &[1],
        false,
    ),
    row(
        None,
        "5040",
        "Надбавки та доплати до тарифних ставок та посадових окладів (із ряд.5030)",
        &[1],
        false,
    ),
    row(
        None,
        "5050",
        "Премії та винагороди, що носять систематичний характер (щомісячні, щоквартальні) (із ряд.5030)",
        &[1],
        false,
    ),
    row(
        None,
        "5051",
        "Виплати, пов'язані з індексацією заробітної плати (із ряд.5030)",
        &[1],
        false,
    ),
    row(
        None,
        "5052",
        "Компенсація втрати частини заробітку у зв'язку з порушенням термінів її виплати (із ряд.5030)",
        &[1],
        false,
    ),
    row(
        None,
        "5060",
        "Заохочувальні та компенсаційні виплати",
        &[1],
        false,
    ),
    row(
        None,
        "5070",
        "Матеріальна допомога (із ряд.5060)",
        &[1],
        false,
    ),
    row(
        None,
        "5080",
        "Соціальні пільги, що мають індивідуальний характер (із ряд.5060)",
        &[1],
        false,
    ),
    row(
        None,
        "5090",
        "Оплата за невідпрацьований робочий час (із ряд.5030, 5060)",
        &[1],
        false,
    ),
    row(
        Some(
            "Розділ IV. Кількість і фонд оплати праці окремих категорій працівників (гр. 1 — середньооблікова (середня) кількість, осіб; гр. 2 — фонд оплати праці, тис.грн; гр. 3 — відпрацьовано люд.год)",
        ),
        "7010",
        "Із середньооблікової кількості штатних працівників: жінки",
        &[1, 2, 3],
        false,
    ),
    row(
        None,
        "7030",
        "Працівники, які не перебувають в обліковому складі (позаштатні): зовнішні сумісники",
        &[1, 2],
        false,
    ),
    row(
        None,
        "7040",
        "Працівники, які не перебувають в обліковому складі (позаштатні): працюють за цивільно-правовими договорами",
        &[1, 2],
        false,
    ),
    row(
        Some(
            "Розділ V. Інформація про укладання колективних договорів станом на 31 грудня (заповнюється вручну з колективного договору)",
        ),
        "8010",
        "Кількість укладених і зареєстрованих колективних договорів, од",
        &[1],
        true,
    ),
    row(
        None,
        "8020",
        "Кількість штатних працівників, які охоплені колективними договорами, осіб (у цілих числах)",
        &[1],
        true,
    ),
    row(
        None,
        "8030",
        "Розмір мінімальної місячної тарифної ставки (окладу), установлений у колективному договорі, грн (із двома десятковими знаками)",
        &[1],
        true,
    ),
    row(
        None,
        "8040",
        "Розмір мінімальної місячної тарифної ставки (окладу), установлений у галузевій угоді, грн (із двома десятковими знаками)",
        &[1],
        true,
    ),
];

/// Rows of № 3-борг (місячна).
pub const BORG3_ROWS: &[(&str, &str)] = &[
    (
        "2010",
        "Сума заборгованості з виплати заробітної плати, тис.грн (з одним десятковим знаком)",
    ),
    (
        "2020",
        "Сума заборгованості з виплати заробітної плати, утворена у попередні роки, тис.грн (з одним десятковим знаком) (із ряд.2010)",
    ),
    (
        "2030",
        "Кількість працівників, яким своєчасно не виплачено заробітну плату, осіб (у цілих числах)",
    ),
    (
        "2040",
        "Сума заборгованості з оплати перших п'яти днів тимчасової непрацездатності за рахунок коштів роботодавця, тис.грн (з одним десятковим знаком)",
    ),
    (
        "2050",
        "Сума заборгованості з виплати заробітної плати, яка фінансується за рахунок бюджетних коштів, тис.грн (з одним десятковим знаком) (із ряд.2010)",
    ),
];

/// The block «Інформація щодо відсутності даних» of 1-ПВ lists reasons (verbatim from the form);
/// the program marks the last one when there is nothing to show.
pub const NO_DATA_REASON: &str = "Відсутнє явище, яке спостерігається";

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn p(y: i32, m: u32) -> Period {
        Period::new(y, m).unwrap()
    }

    fn row(form: &str, month: u32, day: u32) -> StatCalendarRow {
        StatCalendarRow {
            form: form.into(),
            month,
            day,
        }
    }

    // Rows of the Держстат calendar for 2026: 07.11.2026 is a Saturday, and the calendar gives
    // Monday 09.11; 07.03.2026 is a Saturday, and the calendar gives Tuesday 10.03 (the full
    // calendar is the version of `payroll.stat_deadline_calendar`).
    #[test]
    fn the_date_of_the_calendar_comes_first() {
        let cal = [
            row(ROW_PV_MONTHLY, 11, 9),
            row(ROW_PV_MONTHLY, 3, 10),
            row(ROW_BORG3, 11, 9),
        ];
        assert_eq!(
            due_from(
                &engine::calendar::NormCalendar::builtin(),
                p(2026, 10),
                ROW_PV_MONTHLY,
                7,
                Some(&cal)
            ),
            (d(2026, 11, 9), true)
        );
        assert_eq!(
            due_from(
                &engine::calendar::NormCalendar::builtin(),
                p(2026, 2),
                ROW_PV_MONTHLY,
                7,
                Some(&cal)
            ),
            (d(2026, 3, 10), true)
        );
        assert_eq!(
            due_from(
                &engine::calendar::NormCalendar::builtin(),
                p(2026, 10),
                ROW_BORG3,
                7,
                Some(&cal)
            ),
            (d(2026, 11, 9), true)
        );
        // A row that the calendar does not have takes the day of the form.
        assert_eq!(
            due_from(
                &engine::calendar::NormCalendar::builtin(),
                p(2026, 9),
                ROW_PV_QUARTERLY,
                7,
                Some(&cal)
            ),
            (d(2026, 10, 7), false)
        );
    }

    // A year without its calendar takes the day of the form, moved from a weekend to the Monday.
    #[test]
    fn without_a_calendar_the_day_of_the_blank_moves_off_a_weekend() {
        // 07.02.2027 is a Sunday.
        assert_eq!(
            due_from(
                &engine::calendar::NormCalendar::builtin(),
                p(2027, 1),
                ROW_PV_MONTHLY,
                7,
                None
            ),
            (d(2027, 2, 8), false)
        );
        // 07.04.2027 is a Wednesday.
        assert_eq!(
            due_from(
                &engine::calendar::NormCalendar::builtin(),
                p(2027, 3),
                ROW_PV_MONTHLY,
                7,
                None
            ),
            (d(2027, 4, 7), false)
        );
        assert!(
            Edition::due_note(p(2027, 1), &DueSource::Blank)
                .contains("на 2027 рік у програмі немає")
        );
    }
}

#[cfg(test)]
mod lines_tests {
    use super::*;

    /// The form lines listed in the code are the lines of the forms' tables.
    #[test]
    fn the_lines_of_the_forms_are_those_of_the_blanks() {
        fn codes(rows: &[(&'static str, &'static str)]) -> Vec<&'static str> {
            rows.iter().map(|(c, _)| *c).collect()
        }
        assert_eq!(Pv1Monthly::LINES, Some(codes(PV_MONTHLY_ROWS).as_slice()));
        assert_eq!(Borg3::LINES, Some(codes(BORG3_ROWS).as_slice()));
    }
}
