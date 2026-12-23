//! JSON-RPC methods of `regforms`, one use case per file (the engine use-case layer:
//! `engine::input!` validates the params with LIVR and reports all field errors together as error
//! 1001; `execute` runs in the dispatcher's transaction and only orchestrates [`crate::service`]).
//!
//! | Method | Use case | Kind |
//! |---|---|---|
//! | `regforms.form.list` | [`list_forms`]: registered forms | read |
//! | `regforms.preview` | [`build_report`]: preview of a package (files, XML, problems) | read |
//! | `regforms.export` | [`export_report`]: export into the journal, XML or ZIP | write |
//! | `regforms.documents.export` | [`documents_export`]: the forms of a month's documents (ПН, РК) in one ZIP | write |
//! | `regforms.submission.list` | [`list_submissions`]: journal of submissions | read |
//! | `regforms.submission.download` | [`download_submission`]: an exported file again, byte for byte | read |
//! | `regforms.submission.setStatus` | [`set_submission_status`]: accepted / rejected by the DPS | write |
//! | `regforms.validate` | [`validate_file`]: checks any DPS file against the embedded XSD | read |
//! | `regforms.values.get` | [`values_get`]: values of one form without XML | read |
//! | `regforms.calendar.list` | [`calendar_list`]: the reporting calendar, with reports and taxes by their last days | read |
//! | `regforms.filing.set` | [`filing_set`]: the accountant marks a report or a declaration document as filed (or removes the mark) | write |
//! | `regforms.calendar.setFormFiled` | [`calendar_set_form_filed`]: a Держстат form switched off for the organization | write |

pub mod calendar_list;
pub mod calendar_set_form_filed;
pub mod documents_export;
pub mod export;
pub mod filing_set;
pub mod form_list;
pub mod preview;
pub mod submission_download;
pub mod submission_list;
pub mod submission_set_status;
pub mod validate;
pub mod values_get;

use engine::{Error, ModuleBuilder, Result};

use crate::document::DocState;
use crate::period::ReportPeriod;
use engine::platform::api::target::RegformState;
use engine::usecase::OneOf;

/// Labels of the input fields of the `regforms.*` methods for validation messages.
pub const LABELS: &[(&str, &str)] = &[
    ("org", "Організація"),
    ("form", "Форма звітності"),
    ("period", "Звітний період"),
    ("state", "Стан документа"),
    ("document", "Документ"),
    ("params", "Параметри форми"),
    ("id", "Подання"),
    ("status", "Статус подання"),
    ("note", "Примітка"),
    ("year", "Рік"),
    ("mainOnly", "Лише основні документи"),
    ("fileName", "Ім'я файлу"),
    ("base64", "Вміст файлу (Base64)"),
    ("xml", "Текст XML"),
    ("forms", "Форми"),
    ("scope", "Які документи"),
    ("area", "Вкладка"),
    ("from", "Початок періоду"),
    ("to", "Кінець періоду"),
    ("filed", "Подано"),
    ("key", "Документ періоду"),
    ("filedOn", "Дата подання"),
    ("receipt", "Реєстраційний номер квитанції"),
    ("files", "Подаємо форму"),
    (
        "confirmed",
        "Підтверджені попередження (тексти з перегляду пакета)",
    ),
];

/// Registers every method of the module.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(form_list::RegformsFormList)
        .usecase(preview::RegformsPreview)
        .usecase(export::RegformsExport)
        .usecase(documents_export::RegformsDocumentsExport)
        .usecase(submission_list::RegformsSubmissionList)
        .usecase(submission_download::RegformsSubmissionDownload)
        .usecase(submission_set_status::RegformsSubmissionSetStatus)
        .usecase(validate::RegformsValidate)
        .usecase(values_get::RegformsValuesGet)
        .usecase(calendar_list::RegformsCalendarList)
        .usecase(filing_set::RegformsFilingSet)
        .usecase(calendar_set_form_filed::RegformsCalendarSetFormFiled);
}

/// The reporting period of the params: `2026-10`, `2026-Q3`, `2026-H1`, `2026-9M`, `2026`.
pub fn period(raw: &str) -> Result<ReportPeriod> {
    ReportPeriod::parse(raw).map_err(|_| {
        Error::field(
            "period",
            format!(
                "Поле «Звітний період»: «{raw}» — очікується 2026-10 (місяць), 2026-Q3 (квартал), 2026-H1 (півріччя), 2026-9M (9 місяців) або 2026 (рік)"
            ),
        )
    })
}

/// A date of the params (`2026-12-04`); the rule `iso_date` checked its form already.
pub fn date(raw: &str, field: &str) -> Result<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| Error::field(field, format!("«{raw}» — очікується дата РРРР-ММ-ДД")))
}

/// The state from the params (`ORIGINAL` by default).
pub fn state(state: Option<OneOf<RegformState>>) -> DocState {
    // saturate: no state means «звітний» (`DocState::Original`), the default of the methods
    // (`state?`)
    state.map(|s| DocState::from(s.get())).unwrap_or_default()
}
