//! Report `hr.military_control` «Контроль військового обліку»: the notices to the
//! ТЦК due and overdue (п. 34 Порядку № 1487), the reconciliations and the reservations.

use chrono::NaiveDate;
use engine::Severity;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, ReportRowValues};

use crate::domain::text::fmt_date;
use crate::hr::documents::tck_notice::*;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::military::{MilitaryDuty, military_duty};
use crate::hr::reports::common::{OnDateParams, read_params};

/// A row of «Контроль військового обліку»: a check and its state. The rows of the
/// reconciliations and the reservations come from [`crate::hr::queries::military::control_rows`]
/// with the same keys.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq, Default)]
pub struct MilitaryControlRow {
    #[column(label = "Перевірка")]
    pub check: String,
    #[column(label = "Працівник")]
    pub name: String,
    /// The order or the change of the registration data of the notice.
    #[column(label = "Наказ або зміна даних")]
    pub document: Option<String>,
    #[column(label = "Строк")]
    pub deadline: Option<NaiveDate>,
    /// The tone in words ([`Severity::state_word`]), set by [`with_tone`].
    #[column(label = "Стан")]
    pub state_name: String,
}

/// The explanation of the state: the column «Пояснення» after the columns of the row.
pub const STATE_LABEL: ColumnKey<String> = ColumnKey::flow("stateLabel");

/// The tone code of a row (`error`, `warning`), held in a cell that has no column, for the test
/// cases and the API.
pub const STATE: ColumnKey<String> = ColumnKey::flow("state");

/// The tone of a row: the word in «Стан» with its colour and the code in [`STATE`].
pub fn with_tone(row: ReportRow, tone: Severity) -> ReportRow {
    let key = MilitaryControlRow::F.state_name.name();
    row.cell(key, tone.state_word())
        .put(&STATE, &tone.state_code().to_string())
        .tone(key, tone)
}

/// `error` past the deadline, `warning` before it.
pub fn tone_of(overdue: bool) -> Severity {
    if overdue {
        Severity::Error
    } else {
        Severity::Warning
    }
}

/// `hr.military_control` «Контроль військового обліку»: notices to ТЦК with their deadline (7 days
/// of the order) and the employees without military data.
pub struct MilitaryControl;

impl Report for MilitaryControl {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.military_control", "Контроль військового обліку")
            .params(OnDateParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: OnDateParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let mut result = ReportResult::new(
            "Контроль військового обліку",
            format!("на {}", fmt_date(date)),
            {
                let mut columns = MilitaryControlRow::columns();
                columns.push(STATE_LABEL.column("Пояснення"));
                columns
            },
        );
        // Before 01.04.2014 the age limit of the reserve is not in force (it depended on the rank),
        // so the report says that instead of excluding anybody by age.
        if crate::hr::model::norms::keys::MILITARY_AGE_LIMIT
            .on(ctx, date)?
            .is_none()
        {
            result.notice(engine::notice::Notice::new(
                crate::hr::rules::notices::HrReportNotice::MilitaryAgeLimitUnknown,
                crate::hr::model::norms::keys::MILITARY_AGE_LIMIT_BEFORE_2014,
            ));
        }
        for p in pending(ctx, &org, None)? {
            let Some(deadline) = p.deadline else {
                continue;
            };
            let overdue = date > deadline;
            let row = MilitaryControlRow {
                check: "Повідомлення до ТЦК".into(),
                name: p.employee.name.clone(),
                document: Some(p.reference()),
                deadline: Some(deadline),
                ..MilitaryControlRow::default()
            };
            let label = if overdue && p.monthly() && date == deadline + chrono::Days::new(1) {
                // «щомісяця до 5 числа»: the Порядок does not say whether the 5th is within the
                // term, so the 4th is the safe day and the 5th is «after the safe day».
                format!(
                    "після безпечного дня: строк до {}, норма — «щомісяця до 5 числа»",
                    fmt_date(deadline)
                )
            } else if overdue {
                format!("прострочено: строк до {}", fmt_date(deadline))
            } else {
                format!("подати до {}", fmt_date(deadline))
            };
            let mut out =
                with_tone(ReportRow::of(0, &row), tone_of(overdue)).put(&STATE_LABEL, &label);
            if let Some(d) = &p.order {
                out = out.drill(MilitaryControlRow::F.document, Drill::document(d.id));
            }
            result.rows.push(out);
        }
        for emp in Employee::list(ctx, &org)? {
            let tl = Timeline::load(ctx, &org, &emp)?;
            if !tl.is_employed_on(date) {
                continue;
            }
            // Citizens of Ukraine, men by the card, within the ages: a card without the birth date
            // or the sex is not dropped, the control asks for it.
            let (check, label) = match military_duty(ctx, &emp, date)? {
                MilitaryDuty::NotSubject | MilitaryDuty::Recorded => continue,
                MilitaryDuty::NoBirthDate => (
                    "Не вказано дату народження",
                    "вкажіть дату народження в картці фізичної особи: без неї програма не знає, чи підлягає працівник військовому обліку (чоловіки — з року, в якому виповнюється 17 років, до 60 років, ст. 14, 28 Закону № 2232-XII); для чоловіка заповніть таблицю «Військовий облік»",
                ),
                MilitaryDuty::Missing => (
                    "Немає облікових даних",
                    "заповніть таблицю «Військовий облік» картки фізичної особи: чоловіки підлягають військовому обліку з року, в якому виповнюється 17 років, до 60 років (ст. 14, 28 Закону № 2232-XII)",
                ),
                MilitaryDuty::NoSex => (
                    "Не вказано стать",
                    "вкажіть стать у картці фізичної особи: чоловіки підлягають військовому обліку з року, в якому виповнюється 17 років, до 60 років (ст. 14, 28 Закону № 2232-XII); для чоловіка заповніть таблицю «Військовий облік»",
                ),
            };
            let row = MilitaryControlRow {
                check: check.into(),
                name: emp.name.clone(),
                ..MilitaryControlRow::default()
            };
            result.rows.push(
                with_tone(ReportRow::of(0, &row), Severity::Warning)
                    .put(&STATE_LABEL, &label.to_string()),
            );
        }
        // reconciliations, deferrals and reservations
        result
            .rows
            .extend(crate::hr::queries::military::control_rows(ctx, &org, date)?);
        Ok(result)
    }
}
