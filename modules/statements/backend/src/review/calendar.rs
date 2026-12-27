//! «Строки звітів і податків» of «Звітність» and the deadlines of the reporting calendar on the
//! panel «Потребує уваги» (only what is overdue and what is due within the days set by the one
//! setting of the panel, «Строки панелі, днів наперед», 7 by default, the same as for the tax
//! calendar of a ФОП and the local taxes). The calendar itself (the lines, their states and sums)
//! is `regforms::calendar`. This module shows it on the panel, as «Вивантажено без квитанції»
//! ([`super::receipts`]) shows the journal of submissions, and keeps the setting for how many
//! months an unfiled report stays in it ([`OVERDUE_MONTHS`], contributed to
//! `regforms::calendar::OverdueReports`), because the crate of the regulated reports reads no
//! setting of the program (`cargo xtask check-deps`, settings-scope).

use chrono::NaiveDate;
use engine::access::{Perm, ProcAction};
use engine::norms::NormGroup;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{Deadline, DeadlineMeta, DeadlineSignal, DeadlineSource, ReviewCtx};
use engine::sections::Section;
use engine::settings::{Setting, SettingDef, about, bounds};
use engine::{ModuleBuilder, Result};
use kernel::Months;
use regforms::calendar::{
    LineKind, LineState, OverdueReports, SCREEN, deadline_of, horizon, lines,
};

/// The code of the deadline source.
pub const CODE: &str = "statements.reporting_calendar";
/// The code of the «Звітність» group.
pub const SIGNAL: &str = "statements.reporting_deadlines";

/// How many months an unfiled report stays in the reporting calendar and on the panel as
/// «прострочено» after the month of its deadline (3 months by default). It is not a norm (the
/// obligation to file does not end) but how long the calendar reminds of it: a habit of the
/// program, so it is a setting. The range is from 0 (only the current and the next month) to 12:
/// the calendar reads the books from 1 January of the previous year, and the twelve months before
/// the current one never go past that date.
pub const OVERDUE_MONTHS: Setting<Months> = Setting::months(
    about(
        "statements.calendar_overdue_months",
        "Календар звітності: прострочений звіт, місяців",
        "Скільки місяців після місяця свого строку неподаний звіт лишається в календарі звітності й у «Потребує уваги» як «прострочено» (3 — строк у будь-якому з трьох місяців перед поточним). Вивантажений без квитанції звіт календар у ці місяці теж показує, щоб його можна було позначити поданим; на панелі його показує «Вивантажено без квитанції». 0 — лише поточний і наступний місяць. Несплачені податки лишаються, доки їх не сплачено (від 1 січня попереднього року)",
    ),
    3,
    bounds(0, 12),
)
.group(NormGroup::General);

/// Who sees the calendar on the panel: those with access to its screen; each line additionally
/// requires the right to view its form (`regforms::calendar::deadline_of`).
const SUBJECTS: &[Perm] = &[Perm::processor(SCREEN, ProcAction::View)];

/// The source of the deadlines: the lines of the calendar not filed and not paid, due before the
/// setting's days run out or overdue.
struct ReportingCalendar;

impl DeadlineSource for ReportingCalendar {
    fn meta(&self) -> DeadlineMeta {
        DeadlineMeta::new(CODE, "Календар звітності", SUBJECTS)
    }

    fn list(
        &self,
        ctx: &ReviewCtx<'_>,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        out: &mut Vec<Deadline>,
    ) -> Result<()> {
        let read = ctx.read();
        // The forms and the journal are of `regforms`: a build without it has no calendar.
        if !regforms::in_app(read.app()) {
            return Ok(());
        }
        // The screen's window up to the horizon of the panel (`to`, the setting «Строки панелі,
        // днів наперед»); the overdue reports of earlier months are included as on the screen.
        let (window, _) = horizon(from);
        for l in lines(&read, org, window, to)? {
            if l.kind == LineKind::File && l.state == LineState::Exported && l.due < from {
                // Exported and not marked after the deadline: «Вивантажено без квитанції» reports
                // it.
                continue;
            }
            if let Some(d) = deadline_of(&l)? {
                out.push(d);
            }
        }
        Ok(())
    }
}

/// The group «Строки звітів і податків» of «Звітність»: the lines of the source on the panel.
fn signal() -> DeadlineSignal {
    DeadlineSignal::new(
        SIGNAL,
        "Строки звітів і податків",
        "Звіти, які ще не подано, і податки, які ще не сплачено, зі строком, що минув або настане \
         в найближчі 7 днів (налаштування програми «Строки панелі, днів наперед»); прострочені — \
         окремим числом, неподаний звіт — 3 місяці після місяця строку (налаштування «Календар \
         звітності: прострочений звіт, місяців»). Строк подання \
         — за ПКУ (п. 49.18, 49.20) і бланками форм Держстату, строк сплати — 10 днів після \
         граничного строку подання (п. 57.1 ПКУ), ЄСВ — до 20 числа наступного місяця (ч. 8 \
         ст. 9 Закону № 2464-VI). Звіт вважається поданим, коли в журналі подань відмічено \
         квитанцію «прийнято» або коли ви позначили його поданим у календарі звітності",
        CODE,
        Target::Processor {
            code: SCREEN.to_string(),
            period: None,
        },
    )
    .task("Подати звіти й сплатити податки")
    .place(Section::Reporting, 15)
    // Checking whether a tax is paid reads the entries of the period (`led_core_gl_entries` row by
    // row, ≈ 1,3 млн кроків VM на demo_trade), so this is not a light signal for every refresh
    // (`read_budget`).
    .heavy()
    // A ФОП sees its taxes and reports in «Податки й звіти ФОП» (`fop.calendar`).
    .visible(engine::Visibility::legal_entity())
    // The screen of the calendar and the forms are of `regforms`: without it no group.
    .with_point::<regforms::RegForms>()
}

/// The calendar setting declarations.
const SETTING_DEFS: &[SettingDef] = &[OVERDUE_MONTHS.def()];

/// The months of [`OVERDUE_MONTHS`] for the calendar of `regforms` (its screen and this panel).
fn overdue_months(ctx: &engine::ReadCtx<'_>) -> Result<u32> {
    Ok(OVERDUE_MONTHS.get(ctx)?.get())
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.settings(SETTING_DEFS);
    m.contribute::<OverdueReports>(OverdueReports {
        months: std::sync::Arc::new(overdue_months),
    });
    m.deadlines(ReportingCalendar);
    m.deadline_signal(signal());
}
