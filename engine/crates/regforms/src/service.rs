//! Domain operations behind the `regforms.*` use cases: build a package from the books, export
//! it into the journal, give back an exported file.

use base64::Engine as _;
use engine::notice::Notice;
use engine::{Error, FieldError, ReadCtx, Result, WriteCtx};
use kernel::Id;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::assemble::{self, Assembled, Numbering, Role};
use crate::document::{DocState, Issue, IssueSource};
use crate::format::XmlFormat;
use crate::journal::{self, NewSubmission, Prior, Status};
use crate::package::{FillRequest, Filled};
use crate::period::ReportPeriod;
use crate::previous::{PreviousFiling, PreviousForm};
use crate::registry::{self, RegisteredForm};
use crate::rules::RegformsNotice;
use crate::taxpayer::Taxpayer;
use crate::zip;

/// What to build.
#[derive(Debug, Clone)]
pub struct BuildParams {
    pub org: Id,
    pub form: String,
    pub period: ReportPeriod,
    pub state: DocState,
    pub doc_id: Option<Id>,
    pub params: Map<String, Value>,
}

/// A built (not yet exported) package.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformBuilt")]
pub struct Built {
    pub form: String,
    pub title: String,
    pub period: ReportPeriod,
    pub period_label: String,
    pub state: DocState,
    pub c_doc_type: u32,
    /// The package can be exported: no errors.
    pub ok: bool,
    #[serde(flatten)]
    pub assembled: Assembled,
    /// The last day to file the form for the period (п. 49.18, 49.20 ПКУ); absent for forms
    /// made for a document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deadline: Option<chrono::NaiveDate>,
    /// Who receives the form by that deadline and under which norm (financial statements filed on
    /// their own go to the bodies of statistics, Порядок № 419 п. 5), or why there is no deadline.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deadline_note: Option<String>,
    /// Today is after the deadline: a correction is filed as «уточнюючий», not as «звітний
    /// новий» (п. 50.1 ПКУ).
    pub after_deadline: bool,
    /// The warning that the reporting period has not ended as of today: the figures are not
    /// complete.
    // The form is filed after the period ends (its deadline counts from the last day of the period,
    // п. 49.18 ПКУ). The text is also the first warning among the issues; the client asks the user
    // to confirm the export.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_not_ended: Option<String>,
    /// The warnings the accountant confirms before the export: `regforms.export` without each
    /// of them in `confirmed` refuses (1006 `CONFIRMATION_REQUIRED`).
    // [`crate::Issue::confirm`], also among the issues. The VAT return that does not match the
    // turnovers of 641 is filed only on the accountant's confirmation. A plain comment: the budget
    // of `api.module regforms` (`MODULE_FULL_BUDGET`).
    pub confirm: Vec<String>,
    /// The previous filed document of the same key, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<journal::Submission>,
    /// Що вже подано чи вивантажено за період.
    // Describes the file and its receipt, the mark or the opening data: the client uses it to
    // propose «звітний новий» / «уточнюючий» without judging anything itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filed_before: Option<String>,
    /// The requested state contradicts the journal (п. 50.1 ПКУ): a business-rule error of the
    /// export (1006); also listed among the issues.
    #[serde(skip)]
    pub state_problem: Option<String>,
    /// Key of a keyed package.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submission_key: Option<String>,
    /// The fingerprint of the package files as they would be recorded ([`fingerprint`]):
    /// `regforms.export` given it records the package only if the build still gives the same files
    /// the accountant saw (1006 otherwise).
    pub fingerprint: String,
}

/// The fingerprint of the files of a package: SHA-256 of the names and bytes of every file in
/// package order (they include the numbering, the fill date and every value).
pub fn fingerprint(files: &[assemble::BuiltFile]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for f in files {
        h.update(f.file_name.as_bytes());
        h.update([0]);
        h.update(&f.bytes);
        h.update([0]);
    }
    hex::encode(h.finalize())
}

fn issues_to_error(issues: &[Issue]) -> Error {
    let messages = issues
        .iter()
        .filter(|i| i.is_error())
        .map(|i| {
            let field = match (&i.field, &i.row) {
                // A data path of a card (`organization.taxOffice`, `community.taxOffice`), not a
                // tag of the form (tags are upper case).
                (Some(f), _) if f.starts_with(|c: char| c.is_ascii_lowercase()) => f.clone(),
                (Some(f), Some(r)) => format!("{}.{f}[{r}]", i.form),
                (Some(f), None) => format!("{}.{f}", i.form),
                (None, _) => String::new(),
            };
            let e = FieldError::new(field, i.message.clone());
            // A remark made from a notice keeps its code (`error: {rule: …}` of the cases).
            match &i.code {
                Some(code) => e.with_code(code),
                None => e,
            }
        })
        .collect();
    Error::Validation { messages }
}

/// The fill request of `form` for the parameters; problems of the request are errors 1001
/// with field paths (`period`, `document`, `organization.taxOffice`).
pub fn request(ctx: &ReadCtx<'_>, form: &RegisteredForm, p: &BuildParams) -> Result<FillRequest> {
    let mut errors = Vec::new();
    if let Err(m) = form.package.applies_to(&p.period) {
        // Name the version of the report that applies to the period (J0500110 for 06.2026).
        let other = registry::version_for(ctx, &form.package.code, &p.period)
            .filter(|f| f.package.code != form.package.code);
        let m = match other {
            Some(f) => format!("{m} — {}", f.package.code),
            None => m,
        };
        errors.push(FieldError::new("period", m));
    }
    if let Some(t) = &form.package.per_document
        && p.doc_id.is_none()
    {
        let label = ctx
            .app()
            .document_meta(t)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| t.clone());
        errors.push(FieldError::new(
            "document",
            format!(
                "Форма {} складається на документ «{label}»: оберіть документ",
                form.package.code
            ),
        ));
    }
    let taxpayer = match Taxpayer::load_for(ctx, &p.org, form.package.format)? {
        Ok(t) => Some(t),
        Err(issues) => {
            for i in issues {
                // saturate: an issue of a whole form (no field) is shown without a field path
                errors.push(FieldError::new(i.field.unwrap_or_default(), i.message));
            }
            None
        }
    };
    // Only legal entities file the five Держстат forms in the program («Подають: юридичні особи,
    // відокремлені підрозділи юридичних осіб…» on every official form), so an individual
    // entrepreneur does not file them.
    if form.package.format == XmlFormat::Derzhstat
        && taxpayer
            .as_ref()
            .is_some_and(|t| t.kind == crate::taxpayer::TaxpayerKind::Fop)
    {
        errors.push(FieldError::new(
            "org",
            format!(
                "Форму {} Держстату подають юридичні особи: фізична особа — підприємець її не подає",
                form.package.code
            ),
        ));
    }
    Error::check(errors)?;
    let Some(taxpayer) = taxpayer else {
        return Err(Error::internal("реквізити організації не прочитано"));
    };
    let submission_key = form.package.submission_key_of(&p.params, p.doc_id.as_ref());
    let (sequence, previous) = match &submission_key {
        Some(key) => (
            journal::filed_count_of_key(ctx, &p.org, &form.package.code, &p.period, key)? + 1,
            previous_filing(ctx, &p.org, &form.package.code, &p.period, key)?,
        ),
        None => (
            journal::filed_count(ctx, &p.org, &form.package.code, &p.period)? + 1,
            None,
        ),
    };
    Ok(FillRequest {
        org: p.org,
        form: form.package.code.clone(),
        period: p.period,
        state: p.state,
        doc_id: p.doc_id,
        params: p.params.clone(),
        taxpayer,
        today: ctx.today(),
        sequence,
        submission_key,
        previous,
        linked_to: None,
    })
}

/// The last filed (not rejected) document of the key `key` with the values of its files.
fn previous_filing(
    ctx: &ReadCtx<'_>,
    org: &Id,
    form: &str,
    period: &ReportPeriod,
    key: &str,
) -> Result<Option<PreviousFiling>> {
    let Some(cnt) = journal::key_doc_count(ctx, org, form, period, key)? else {
        return Ok(None);
    };
    let Some(last) = journal::prior(ctx, org, form, period, cnt)?.last else {
        return Ok(None);
    };
    let forms = journal::package_files(ctx, &last.package_id)?
        .into_iter()
        .map(|(s, bytes)| {
            // The files of the package are the program's own exports, so an unreadable one means a
            // damaged database, never a filing without that form.
            PreviousForm::read(&s.form, &bytes).ok_or_else(|| {
                Error::internal(format!(
                    "Подану форму {} ({}) не вдалося прочитати з бази. Перевірте базу або відновіть її з резервної копії",
                    s.form, last.file_name
                ))
            })
        })
        .collect::<Result<_>>()?;
    Ok(Some(PreviousFiling {
        state: last.state,
        c_doc_type: last.c_doc_type,
        file_name: last.file_name,
        d_fill: last.d_fill,
        forms,
    }))
}

/// `C_DOC_CNT` of a keyed document: the number its key already has for the period, or the next
/// free one.
fn key_doc_count(ctx: &ReadCtx<'_>, p: &BuildParams, form: &str, key: &str) -> Result<u32> {
    Ok(
        match journal::key_doc_count(ctx, &p.org, form, &p.period, key)? {
            Some(n) => n,
            None => journal::max_doc_count(ctx, &p.org, form, &p.period)? + 1,
        },
    )
}

/// `C_DOC_TYPE` for the requested state (наказ № 729; п. 50.1 ПКУ). A report to Derzhstat is
/// corrected by a «звітний новий» at any time, numbered the same way (таблиця 3 формату Держстату:
/// `C_DOC_TYPE` — «номер виправного документа»; п. 3.8 Порядку).
fn numbering(
    form: &str,
    format: XmlFormat,
    period: &ReportPeriod,
    state: DocState,
    prior: &Prior,
) -> std::result::Result<u32, String> {
    // A report filed without a program file (the accountant's mark, the opening data) counts as
    // filed just like an exported one (the journal of submissions is the only record of «подано»):
    // a second «звітний» is rejected, and a «звітний новий» follows it.
    if let (DocState::Original, Some(fact)) = (state, &prior.last_fact) {
        return Err(format!(
            "За {} звіт {form} уже подано ({}). Щоб замінити його до граничного строку подання, сформуйте «звітний новий»; після строку — «уточнюючий» (п. 50.1 ПКУ). Якщо позначка «подано» помилкова — зніміть її",
            period.label(),
            crate::filing::fact_text(fact)
        ));
    }
    let filed = prior.last.is_some() || prior.last_fact.is_some();
    match (state, &prior.last) {
        (DocState::Original, None) => Ok(0),
        (DocState::Original, Some(last)) if format == XmlFormat::Derzhstat => Err(format!(
            "За {} уже вивантажено звіт {form} (файл {}, {} {}). Щоб виправити його, сформуйте «звітний новий»: Держстат уважає оригіналом останній надісланий звіт (п. 3.8 Порядку подання електронної звітності до органів державної статистики). Якщо звіт не прийнято, позначте це в журналі подань — тоді його можна подати знову як звітний",
            period.label(),
            last.file_name,
            last.state.label(),
            last.status.label_for(format)
        )),
        (DocState::Original, Some(last)) => Err(format!(
            "За {} уже вивантажено документ {form} (файл {}, {} {}). Щоб замінити його до граничного строку подання, сформуйте «звітний новий»; після строку — «уточнюючий» (п. 50.1 ПКУ). Якщо ДПС документ не прийняла, позначте це в журналі подань — тоді його можна подати знову як звітний",
            period.label(),
            last.file_name,
            last.state.label(),
            last.status.label()
        )),
        (_, None) if !filed => Err(format!(
            "За {} ще не подано звітного документа {form}: «{}» подається лише після звітного",
            period.label(),
            state.label()
        )),
        (_, _) => {
            // saturate: the first file of the period has C_DOC_TYPE 1 (none filed before)
            let next = prior.max_doc_type.unwrap_or(0) + 1;
            if next > 99 {
                Err(format!(
                    "За {} подано вже 99 нових і уточнюючих документів {form}: номер C_DOC_TYPE вичерпано",
                    period.label()
                ))
            } else {
                Ok(next)
            }
        }
    }
}

/// Builds the package (a preview: nothing is written).
pub fn build(ctx: &ReadCtx<'_>, p: &BuildParams) -> Result<Built> {
    let form = registry::require(ctx, &p.form)?;
    let mut req = request(ctx, &form, p)?;
    let mut filled: Filled = (form.fill)(ctx, &req)?;
    let own_deadline = filled.deadline;
    let no_deadline = filled.no_deadline;
    let own_note = filled.deadline_note.take();
    let mut extra_issues = Vec::new();
    // The form uses the community's tax office instead of the organization's.
    if let Some(office) = filled.recipient.take() {
        req.taxpayer.tax_office = office;
    }
    for (field, message) in std::mem::take(&mut filled.errors) {
        let issue = Issue::error(IssueSource::Data, &form.package.code, message);
        extra_issues.push(if field.is_empty() {
            issue
        } else {
            issue.at(&field)
        });
    }
    if let Some(key) = &req.submission_key
        && filled.main.doc_count.is_none()
    {
        filled.main.doc_count = Some(key_doc_count(ctx, p, &form.package.code, key)?);
    }
    let mut linked_regs = Vec::new();
    let mut linked_filled = Vec::new();
    // The fill function may choose which of the linked forms this package files.
    let linked_codes: Vec<&String> = match &filled.linked {
        None => form.package.linked.iter().collect(),
        Some(chosen) => {
            for code in chosen {
                if !form.package.linked.contains(code) {
                    extra_issues.push(Issue::error(
                        IssueSource::Data,
                        &form.package.code,
                        format!(
                            "Форму {code} не описано серед пов'язаних форм {} (FormPackage::linked)",
                            form.package.code
                        ),
                    ));
                }
            }
            form.package
                .linked
                .iter()
                .filter(|c| chosen.contains(c))
                .collect()
        }
    };
    for code in linked_codes {
        match registry::find(ctx, code) {
            Some(lf) => {
                let mut lreq = req.clone();
                lreq.form = code.clone();
                lreq.linked_to = Some(form.package.code.clone());
                match (lf.fill)(ctx, &lreq) {
                    Ok(f) => {
                        linked_regs.push(lf.clone());
                        linked_filled.push(f);
                    }
                    Err(e) => extra_issues.push(Issue::error(
                        IssueSource::Data,
                        code,
                        format!("Пов'язану форму {code} не заповнено: {e}"),
                    )),
                }
            }
            // A defect of the build, not of the data (D10 of `RegForms::verify` reports it): the
            // package without a form filed with it is not a file to send.
            None => extra_issues.push(Issue::error(
                IssueSource::Data,
                &form.package.code,
                format!(
                    "Форму {code}, яка подається разом з {}, у застосунку не зареєстровано: файл пакета без неї",
                    form.package.code
                ),
            )),
        }
    }
    // saturate: a form without a count of copies is one document (C_DOC_CNT = 1)
    let cnt = filled.main.doc_count.unwrap_or(1);
    let mut prior = journal::prior(ctx, &p.org, &form.package.code, &p.period, cnt)?;
    // A document-based form that is already in the journal: the build is a preview of the same
    // document (e.g. after its registration number was entered) with the same number, and the
    // export refuses to file it twice.
    let mut exported_before = None;
    if form.package.per_document.is_some()
        && p.doc_id.is_some()
        && let Some(last) = &prior.last
        && last.doc_id == p.doc_id
        // saturate: a package without its own head state is filed in the state of the submission
        && last.state == form.package.head_state.unwrap_or(p.state)
    {
        exported_before = Some(last.clone());
        prior.max_doc_type = Some(last.c_doc_type);
        prior.last = None;
    }
    let (c_doc_type, state_issue) = match &exported_before {
        Some(last) => (last.c_doc_type, None),
        None => match numbering(
            &form.package.code,
            form.package.format,
            &p.period,
            p.state,
            &prior,
        ) {
            Ok(n) => (n, None),
            // The state contradicts the journal (the period is already filed). This is not a file
            // error: the XML is checked on its own, and the export rejects it through
            // `state_problem` (1006). As an error it would read «Помилок: 1 — вивантаження
            // неможливе» right after a successful export.
            Err(m) => (
                // saturate: the first file of the period has C_DOC_TYPE 0 (none filed before)
                prior.max_doc_type.map(|m| m + 1).unwrap_or(0).min(99),
                Some(Issue {
                    source: IssueSource::Data,
                    ..Issue::notice(
                        &form.package.code,
                        Notice::new(RegformsNotice::StateConflictsJournal, m),
                    )
                }),
            ),
        },
    };
    if let Some(last) = &exported_before {
        prior.last = Some(last.clone());
    }
    let linked: Vec<_> = linked_regs
        .iter()
        .map(|r| &r.package)
        .zip(linked_filled)
        .collect();
    // The program's name («chekchek») in the head of every file. Every form XSD in
    // engine/crates/regforms/xsd types SOFTWARE as plain `xs:string` (no length, no pattern).
    let software = Some(format!("chekchek {}", ctx.app().version()));
    let mut assembled = assemble::assemble(
        &form.package,
        &req,
        Numbering { c_doc_type },
        software,
        filled,
        linked,
    );
    let mut state_problem = state_issue.as_ref().map(|i| i.message.clone());
    if let Some(i) = state_issue {
        assembled.issues.insert(0, i);
    }
    if let Some(last) = &exported_before {
        let m = format!(
            "Документ уже вивантажено у файл {} ({}, {}): повторно у журнал подань він не записується, файл можна завантажити з журналу",
            last.file_name,
            last.d_fill.format("%d.%m.%Y"),
            last.status.label()
        );
        assembled.issues.push(Issue::notice(
            &form.package.code,
            Notice::new(RegformsNotice::AlreadyExported, m.clone()),
        ));
        state_problem = Some(m);
    }
    assembled.issues.extend(extra_issues);
    // The deadline is the document's own one (the return after losing Дія Сіті status), otherwise
    // that of the period kind (п. 49.18 ПКУ).
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let deadline = if no_deadline {
        None
    } else {
        match own_deadline {
            Some(d) => Some(d),
            None => form.package.deadline_for(ctx, &cal, &p.period)?,
        }
    };
    let deadline_note = match own_note {
        Some(n) => Some(n),
        None => form.package.deadline_note_for(ctx, &cal, &p.period)?,
    };
    // Adds the notice of an annual form for a year whose books started after 1 January.
    if let Some(n) = crate::year_start::notice(ctx, &form.package, &req)? {
        assembled.issues.insert(
            0,
            Issue {
                source: IssueSource::Data,
                ..Issue::notice(&form.package.code, n)
            },
        );
    }
    // The official form was changed and its XSD is not published yet.
    if let Some(n) = form
        .package
        .pending_edition_notice(&p.period, p.state, ctx.today())
    {
        assembled.issues.insert(
            0,
            Issue {
                source: IssueSource::Data,
                ..Issue::notice(&form.package.code, n)
            },
        );
    }
    let not_ended = period_not_ended(ctx, &p.period, deadline, form.package.format);
    let period_not_ended = not_ended.as_ref().map(|n| n.message().to_string());
    if let Some(n) = not_ended {
        assembled.issues.insert(
            0,
            Issue {
                source: IssueSource::Data,
                ..Issue::notice(&form.package.code, n)
            },
        );
    }
    let confirm = assembled
        .issues
        .iter()
        .filter(|i| i.confirm)
        .map(|i| i.message.clone())
        .collect();
    Ok(Built {
        fingerprint: fingerprint(&assembled.files),
        form: form.package.code.clone(),
        title: form.package.title.clone(),
        period: p.period,
        period_label: p.period.label(),
        state: p.state,
        c_doc_type,
        ok: assembled.passed(),
        assembled,
        deadline,
        deadline_note,
        after_deadline: deadline.is_some_and(|d| ctx.today() > d),
        period_not_ended,
        confirm,
        filed_before: match (&prior.last_fact, &prior.last) {
            (Some(f), _) => Some(crate::filing::fact_text(f)),
            (None, Some(s)) => Some(format!(
                "файл {}, {} {}",
                s.file_name,
                s.state.label(),
                s.status.label_for(form.package.format)
            )),
            (None, None) => None,
        },
        previous: prior.last,
        state_problem,
        submission_key: req.submission_key.clone(),
    })
}

/// The warning for a form built before the end of its reporting period. A declaration is filed for
/// the reporting (tax) period — «протягом … календарних днів, що настають за останнім календарним
/// днем звітного (податкового) …» (п. 49.18 ПКУ), so its figures are complete only after that day,
/// and one filed earlier must later be replaced by a «Звітний новий» or «Уточнюючий» (п. 50.1 ПКУ).
/// Forms whose deadline falls inside the period (an annual declaration of local taxes due by 20
/// February, п. 286.2) and document-based forms get no such warning. The Code does not expressly
/// forbid filing before the end **(unverified** whether the electronic filing system of the ДПС
/// accepts it**)**, so it is a warning, not an error.
///
/// A report of Держстат (`format` [`XmlFormat::Derzhstat`]) is not a tax return, so its notice
/// cites no norm of the Tax Code: the deadline is the one on the official form, and the
/// respondent's duty comes from ст. 26 Закону № 2524-IX (unverified), as carried by the catalog
/// ([`RegformsNotice::StatPeriodNotEnded`]).
fn period_not_ended(
    ctx: &ReadCtx<'_>,
    period: &ReportPeriod,
    deadline: Option<chrono::NaiveDate>,
    format: XmlFormat,
) -> Option<Notice> {
    let last = period.last_day();
    let today = ctx.today();
    let after = deadline.is_some() && !crate::package::files_inside(period, deadline);
    (after && today <= last).then(|| {
        let (label, today, last) = (
            period.label(),
            kernel::format_date_ua(today),
            kernel::format_date_ua(last),
        );
        match format {
            XmlFormat::Dps => Notice::new(
                RegformsNotice::PeriodNotEnded,
                format!(
                    "Звітний період «{label}» ще не закінчився (сьогодні {today}): звітність за період подається після його останнього дня {last} (п. 49.18 ПКУ), тож показники ще неповні. Сформувати форму для перегляду можна, а вивантажувати й подавати — після закінчення періоду; поданий раніше документ доведеться замінювати «Звітним новим» або «Уточнюючим» (п. 50.1 ПКУ)"
                ),
            ),
            XmlFormat::Derzhstat => Notice::new(
                RegformsNotice::StatPeriodNotEnded,
                format!(
                    "Звітний період «{label}» ще не закінчився (сьогодні {today}): звіт до Держстату за період подається після його останнього дня {last} у строк, зазначений на бланку форми, тож показники ще неповні. Сформувати форму для перегляду можна, а вивантажувати й подавати — після закінчення періоду"
                ),
            ),
        }
    })
}

/// A file to download.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformDownload")]
pub struct Download {
    pub file_name: String,
    pub content_type: String,
    pub size: usize,
    pub base64: String,
}

/// A package too big for ZIP (no ZIP64) is refused with the reason.
fn zip_bytes(files: &[(String, Vec<u8>)], d_fill: chrono::NaiveDate) -> Result<Vec<u8>> {
    zip::write(files, d_fill).map_err(|e| Error::business(e.0))
}

fn download_of(files: &[(String, Vec<u8>)], d_fill: chrono::NaiveDate) -> Result<Download> {
    let (file_name, content_type, bytes) = if files.len() == 1 {
        (files[0].0.clone(), "application/xml", files[0].1.clone())
    } else {
        let stem = files[0].0.trim_end_matches(".xml").to_string();
        (
            format!("{stem}.zip"),
            "application/zip",
            zip_bytes(files, d_fill)?,
        )
    };
    Ok(Download {
        file_name,
        content_type: content_type.to_string(),
        size: bytes.len(),
        base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
    })
}

/// A ZIP of `files` named `file_name` to download (`regforms.documents.export`).
pub fn zip_download(
    file_name: &str,
    files: &[(String, Vec<u8>)],
    d_fill: chrono::NaiveDate,
) -> Result<Download> {
    let bytes = zip_bytes(files, d_fill)?;
    Ok(Download {
        file_name: file_name.to_string(),
        content_type: "application/zip".to_string(),
        size: bytes.len(),
        base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
    })
}

/// An exported package as stored in the journal of submissions.
// The answer of `regforms.export` after the commit, and again for a repeat of its `requestId`.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformExported")]
pub struct Exported {
    /// Always `true`: a package with errors is not exported (1001).
    pub ok: bool,
    /// The recorded files with their XML text.
    // The values and the remarks of the build are those of `regforms.preview`.
    pub files: Vec<ExportedFile>,
    pub package_id: Id,
    pub submissions: Vec<journal::Submission>,
    #[serde(flatten)]
    pub download: Download,
}

/// A recorded file of a package.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformExportedFile")]
pub struct ExportedFile {
    pub form: String,
    pub title: String,
    pub role: Role,
    pub file_name: String,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub state: DocState,
    /// The XML (Unicode text of the recorded windows-1251 file).
    pub xml: String,
}

/// The package `package_id` as stored in the journal: its files, its submissions and the file to
/// download (the XML, or a ZIP of the package dated with its fill date).
pub fn exported(reads: &dyn engine::BoundedReads, package_id: &Id) -> Result<Exported> {
    let stored = journal::package_files(reads, package_id)?;
    let Some((main, _)) = stored.first() else {
        return Err(Error::not_found(
            "taxSubmission",
            package_id,
            "Подання з таким ідентифікатором немає в журналі",
        ));
    };
    let d_fill = main.d_fill;
    let mut files = Vec::new();
    let mut download_files = Vec::new();
    for (s, bytes) in &stored {
        let (xml, _) = crate::xml::decode(bytes)
            .map_err(|e| Error::internal(format!("файл {} у журналі подань: {e}", s.file_name)))?;
        files.push(ExportedFile {
            form: s.form.clone(),
            title: s.title.clone(),
            role: s.role,
            file_name: s.file_name.clone(),
            c_doc_type: s.c_doc_type,
            c_doc_cnt: s.c_doc_cnt,
            state: s.state,
            xml,
        });
        download_files.push((s.file_name.clone(), bytes.clone()));
    }
    Ok(Exported {
        ok: true,
        files,
        package_id: *package_id,
        submissions: stored.into_iter().map(|(s, _)| s).collect(),
        download: download_of(&download_files, d_fill)?,
    })
}

/// The rejection of a package whose files changed after the build the accountant saw.
pub const CHANGED_SINCE_PREVIEW: &str = "Дані форми змінилися після перегляду (інший документ, нумерація чи показники): перегляньте форму ще раз і вивантажте її";

pub(crate) fn now() -> String {
    engine::Stamp::now()
        .moment()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

/// The kind of the refusal (1006) of a package exported with warnings to confirm the accountant
/// has not confirmed.
pub const CONFIRMATION_REQUIRED: &str = "CONFIRMATION_REQUIRED";

/// The data of the rejection [`CONFIRMATION_REQUIRED`]: every warning of the package that needs
/// confirmation ([`Built::confirm`]) and those of them that `confirmed` does not list.
#[derive(Serialize)]
struct ConfirmationRequired<'a> {
    kind: &'static str,
    confirm: &'a [String],
    unconfirmed: Vec<&'a String>,
}

/// The warnings of `built` that need confirmation and that the accountant has not confirmed.
/// `confirmed` holds the texts they saw (`confirm` of the preview), compared word for word, so a
/// warning whose sum has changed since must be confirmed again.
pub fn unconfirmed<'a>(built: &'a Built, confirmed: &[String]) -> Vec<&'a String> {
    built
        .confirm
        .iter()
        .filter(|c| !confirmed.contains(c))
        .collect()
}

/// Records the package of `p` in the journal of submissions and returns its id ([`exported`] reads
/// the package back). The build must have no errors, every warning to confirm must be among
/// `confirmed` (the texts of [`Built::confirm`] the accountant saw), and, if `fingerprint` is given
/// (from `regforms.preview`), the files must be the same as in the build the accountant saw.
pub fn export(
    ctx: &mut WriteCtx<'_>,
    p: &BuildParams,
    confirmed: &[String],
    seen: Option<&str>,
) -> Result<Id> {
    let built = build(&ctx.read(), p)?;
    if let Some(m) = &built.state_problem {
        return Err(Error::business(m.clone()));
    }
    if !built.ok {
        return Err(issues_to_error(&built.assembled.issues));
    }
    // The server, not the client, enforces the confirmation: an agent or another client calling the
    // method gets the same rejection with the same texts
    let open = unconfirmed(&built, confirmed);
    if !open.is_empty() {
        let texts: Vec<&str> = open.iter().map(|s| s.as_str()).collect();
        return Err(Error::refused(
            format!(
                "Вивантаження потребує підтвердження: {} Якщо все одно подаєте форму, перегляньте попередження й вивантажте її з підтвердженням",
                texts.join(" ")
            ),
            serde_json::to_value(ConfirmationRequired {
                kind: CONFIRMATION_REQUIRED,
                confirm: &built.confirm,
                unconfirmed: open,
            })
            .map_err(Error::internal)?,
        ));
    }
    if seen.is_some_and(|f| f != built.fingerprint) {
        return Err(Error::business(CHANGED_SINCE_PREVIEW));
    }
    let main = &built.assembled.files[0];
    let package_id = Id::new();
    let created = now();
    for (i, f) in built.assembled.files.iter().enumerate() {
        let id = if i == 0 { package_id } else { Id::new() };
        journal::insert(
            ctx,
            &NewSubmission {
                id,
                package_id,
                org: p.org,
                form: &f.form,
                package_form: &main.form,
                title: &f.title,
                role: f.role,
                period: p.period,
                state: f.state,
                c_doc_type: f.c_doc_type,
                c_doc_cnt: f.c_doc_cnt,
                doc_id: if f.role == Role::Main { p.doc_id } else { None },
                file_name: &f.file_name,
                bytes: &f.bytes,
                d_fill: ctx.today(),
                created_at: &created,
                submission_key: built.submission_key.as_deref(),
            },
        )?;
    }
    ctx.notify(crate::RegformsEntity::Regforms, package_id, "EXPORTED");
    Ok(package_id)
}

/// The exported package of `id` (any of its files), byte for byte as first given.
pub fn download(ctx: &ReadCtx<'_>, id: &Id) -> Result<Download> {
    let s = journal::get(ctx, id)?.ok_or_else(|| {
        Error::not_found(
            "taxSubmission",
            id,
            "Подання з таким ідентифікатором немає в журналі",
        )
    })?;
    let files: Vec<(String, Vec<u8>)> = journal::package_files(ctx, &s.package_id)?
        .into_iter()
        .map(|(s, b)| (s.file_name, b))
        .collect();
    download_of(&files, s.d_fill)
}

/// Marks the package of `id` as accepted by the DPS (on the business date `filed_on`, today if not
/// given, with the registration number `receipt` of the receipt) or rejected, and returns the
/// package id ([`package_submissions`] reads its files).
pub fn set_status(
    ctx: &mut WriteCtx<'_>,
    id: &Id,
    status: Status,
    note: Option<&str>,
    filed_on: Option<chrono::NaiveDate>,
    receipt: Option<&str>,
) -> Result<Id> {
    let s = journal::get(ctx, id)?.ok_or_else(|| {
        Error::not_found(
            "taxSubmission",
            id,
            "Подання з таким ідентифікатором немає в журналі",
        )
    })?;
    if status == Status::Exported {
        return Err(Error::field(
            "status",
            "Статус «вивантажено» встановлюється лише під час вивантаження",
        ));
    }
    if s.status != Status::Exported {
        return Err(Error::business(format!(
            "Подання {} уже має статус «{}»: змінити його не можна. Для виправлення сформуйте новий документ",
            s.file_name,
            s.status.label()
        )));
    }
    let accepted = status == Status::Accepted;
    let receipt = journal::Receipt {
        status,
        filed_on: accepted.then(|| filed_on.unwrap_or_else(|| ctx.today())),
        receipt: receipt.filter(|r| accepted && !r.is_empty()),
        note,
    };
    journal::set_status(ctx, &s, &receipt, &now())?;
    ctx.notify(crate::RegformsEntity::Regforms, s.package_id, "CHANGED");
    Ok(s.package_id)
}

/// The submissions of the package `package_id` as stored in the journal (the response of
/// `regforms.submission.setStatus`).
pub fn package_submissions(
    reads: &dyn engine::BoundedReads,
    package_id: &Id,
) -> Result<Vec<journal::Submission>> {
    Ok(journal::package_files(reads, package_id)?
        .into_iter()
        .map(|(s, _)| s)
        .collect())
}
