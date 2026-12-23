//! `statements.controls` — the controls and diagnostics of the financial statements in the light
//! review. When the period of the review ends with a quarter or a year and the organization is a
//! legal entity, the statements package for the period ending `to` is built as
//! `statements.package.get` builds it, and what it reports becomes remarks: a control in a form
//! that does not hold (`ControlResult`), a control between the forms (`CrossControl`), a diagnostic
//! of a form or of the package. The gate itself reports what blocks the approval: the refusals of
//! `Gate::Approve` of the reporting rules, evaluated by the core (`ReviewCtx::refusals`; the rules
//! claim every error of the set), as `ERROR` with the block. This review gives the warnings and
//! notes of the set with their figures (a module has no `ERROR` of its own). A failed control in a
//! form is also a diagnostic `control_failed` of the form: the remark is the control's, and the
//! diagnostic is not repeated.
//!
//! [`signals`] — the signal «Фінансова звітність не затверджена» of «Звітність»; [`receipts`] —
//! «Вивантажено без квитанції» and its setting.

pub mod calendar;
pub mod receipts;
pub mod signals;

use chrono::Datelike;
use engine::access::{Perm, ProcAction};
use engine::closing::{Diagnostic, Severity};
use engine::invariants::Basis;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{
    Identity, MarkRule, Remark, RemarkObject, Review, ReviewCtx, ReviewMeta, ReviewScope, Source,
};
use serde_json::json;

use crate::model::edition::ControlSeverity;
use crate::queries::package::{CrossControl, Package, package};
use crate::queries::run::{ControlResult, FormRun};
use crate::rules::notices::StatementsNotice;

/// The code of the review.
pub const CODE: &str = "statements.controls";

/// Who sees it: the screen of the statements package.
const SUBJECTS: &[Perm] = &[Perm::processor(
    crate::sections::PACKAGE_SCREEN,
    ProcAction::View,
)];

/// The severity of a control remark.
fn severity_of(severity: ControlSeverity) -> Severity {
    match severity {
        ControlSeverity::Error => Severity::Error,
        ControlSeverity::Warning => Severity::Warning,
        ControlSeverity::Info => Severity::Info,
    }
}

/// The remark for a set item that does not block (a warning, a note). Returns `None` for an error:
/// the gate's own refusal (the reporting rules, `ReviewCtx::refusals`) blocks the approval, not
/// this review.
fn own(severity: Severity, message: String) -> Option<Remark> {
    match severity {
        Severity::Error => None,
        Severity::Warning => Some(Remark::warning(CODE, message)),
        Severity::Info => Some(Remark::info(CODE, message)),
    }
}

/// The remark for a non-blocking diagnostic, with its texts and link.
fn own_of(d: &Diagnostic) -> Option<Remark> {
    let Diagnostic {
        message,
        cause,
        fix,
        link,
        deadline,
        table,
        ..
    } = d;
    let mut r = own(d.severity(), message.clone())?;
    if let Some(c) = cause {
        r = r.why(c.clone());
    }
    if let Some(f) = fix {
        r = r.fix(f.clone());
    }
    if let Some(l) = link {
        r = r.link(l.clone());
    }
    if let Some(d) = deadline {
        r = r.until(*d);
    }
    if let Some(t) = table {
        r = r.table(t.clone());
    }
    Some(r)
}

/// The package screen.
fn target() -> Target {
    Target::Processor {
        code: crate::sections::PACKAGE_SCREEN.to_string(),
        period: None,
    }
}

/// A form control that does not hold, as a remark; `None` for an error (the approval refusal
/// reports it).
pub fn remark_of_control(
    form: &str,
    title: &str,
    period: &str,
    c: &ControlResult,
) -> Option<Remark> {
    let ControlResult {
        id,
        severity,
        label,
        column,
        exact_ok,
        presented_ok,
        left,
        right,
    } = c;
    let why = why_of(c);
    let r = own(
        severity_of(*severity),
        format!("Форма {form}: не виконано контроль «{label}»"),
    )?;
    Some(
        r.why(why)
            .object(RemarkObject::form(form, title.to_string()))
            .key(json!({"form": form, "id": id, "column": column, "period": period}))
            .magnitude((*left - *right).decimal())
            .details(json!({
                "form": form,
                "id": id,
                "severity": severity,
                "column": column,
                "exactOk": exact_ok,
                "presentedOk": presented_ok,
                "left": left,
                "right": right,
            }))
            .essence(json!({"left": left, "right": right}))
            .target(target()),
    )
}

/// A control between the forms that does not hold, as a remark.
pub fn remark_of_cross(period: &str, c: &CrossControl) -> Option<Remark> {
    let CrossControl {
        id,
        label,
        ok,
        severity,
        message,
    } = c;
    if *ok {
        return None;
    }
    Some(
        own(severity_of(*severity), message.clone())?
            .why(label.clone())
            .key(json!({"form": "package", "id": id, "column": null, "period": period}))
            .details(json!({"id": id, "label": label, "severity": severity}))
            .target(target()),
    )
}

/// A non-blocking diagnostic of a form or of the package, as a remark (the approval refusal reports
/// an error).
pub fn remark_of_diagnostic(
    form: Option<(&str, &str)>,
    period: &str,
    d: &Diagnostic,
    ordinal: usize,
) -> Option<Remark> {
    let form_code = form.map(|(f, _)| f);
    let mut r = own_of(d)?
        .key(json!({"form": form_code, "id": d.code(), "column": null, "period": period, "n": ordinal}))
        .details(json!({"form": form_code, "code": d.code()}))
        .target(target());
    if let Some((f, title)) = form {
        r = r.object(RemarkObject::form(f, title.to_string()));
    }
    Some(r)
}

/// The remarks of a package.
pub fn remarks_of(p: &Package) -> Vec<Remark> {
    let Package {
        org: _,
        period,
        framework: _,
        forms,
        controls,
        diagnostics,
    } = p;
    let period = format!("{:04}-{:02}", period.to.year(), period.to.month());
    let mut out = Vec::new();
    // The n-th diagnostic of a code in a form (the key of two diagnostics of one code).
    let mut seen: std::collections::HashMap<(String, String), usize> =
        std::collections::HashMap::new();
    let mut nth = |form: &str, code: &str| {
        let n = seen
            .entry((form.to_string(), code.to_string()))
            .or_default();
        *n += 1;
        *n
    };
    for f in forms {
        let f: &FormRun = f;
        let form = f.edition.form.as_str();
        let title = f.edition.title.as_str();
        for c in f
            .controls
            .iter()
            .filter(|c| !(c.exact_ok && c.presented_ok))
        {
            out.extend(remark_of_control(form, title, &period, c));
        }
        for d in f.diagnostics.iter().filter(|d| !is_control(d.code())) {
            let n = nth(form, d.code());
            out.extend(remark_of_diagnostic(Some((form, title)), &period, d, n));
        }
    }
    for c in controls {
        out.extend(remark_of_cross(&period, c));
    }
    for d in diagnostics {
        let n = nth("", d.code());
        out.extend(remark_of_diagnostic(None, &period, d, n));
    }
    out
}

/// Whether a diagnostic of a form is a failed control relation of the edition (shown from the
/// results of the controls, not as a diagnostic).
fn is_control(code: &str) -> bool {
    use engine::notice::NoticeCatalog;
    [
        StatementsNotice::ControlFailed,
        StatementsNotice::ControlFailedEntered,
    ]
    .iter()
    .any(|c| c.code() == code)
}

/// Whether `date` ends a quarter.
fn ends_quarter(date: Date) -> bool {
    let next = date.succ_opt();
    matches!(date.month(), 3 | 6 | 9 | 12) && next.is_some_and(|n| n.day() == 1)
}

/// The review `statements.controls`.
pub struct StatementControls;

impl Review for StatementControls {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Контролі фінансової звітності",
            "Контрольні співвідношення форм і між формами фінансової звітності, які не виконуються, і помилки комплекту, що не дають затвердити звітність",
            Identity::PerPeriod,
            MarkRule::Same,
            // The source: `statements.package.get` and `statements.check`, the screen of the
            // package.
            Source::any_of(SUBJECTS),
        )
        .area("Фінансова звітність")
        .norm(Basis::new("НП(С)БО 1", "розд. III"))
        .since("0.18.0")
        .default_on(true)
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        if !ends_quarter(scope.to) {
            return Ok(());
        }
        let read = ctx.read();
        if read.org_profile(&scope.org)?.is_some_and(|p| p.is_fop()) {
            return Ok(());
        }
        let p = package(&read, &scope.org, scope.to, None)?;
        // What blocks the approval: the refusals of its gate, evaluated as the approval evaluates
        // them (the reporting rules claim every error of the set, `invariants::package_rules`),
        // with the figures of a failed form control taken from the set that this review built.
        for refusal in ctx.refusals(scope)? {
            out.push(with_figures(refusal.remark(), &p).target(target()));
        }
        out.extend(remarks_of(&p));
        Ok(())
    }
}

/// Why a control does not hold: the left and the right parts in its column, or the rounding.
fn why_of(c: &ControlResult) -> String {
    if c.exact_ok && !c.presented_ok {
        "У гривнях з копійками контроль сходиться, у поданих одиницях (тисячах) — ні: перевірте округлення рядків"
            .to_string()
    } else {
        format!(
            "Ліва частина {} ≠ права частина {} (графа «{}»)",
            engine::format::amount(c.left),
            engine::format::amount(c.right),
            c.column
        )
    }
}

/// Adds to an approval refusal that names a failed form control (a diagnostic `control_failed` of
/// the form) the figures of that control: the form as its object, the difference as its size, the
/// explanation with the left and the right parts, and both parts in the details (an error «рядок ≠
/// рядку» without its sums tells the accountant nothing). The gate still decides the severity and
/// the block.
fn with_figures(r: Remark, p: &Package) -> Remark {
    let mut details = r.details_value().clone();
    if details["code"] != engine::notice::NoticeCatalog::code(StatementsNotice::ControlFailed) {
        return r;
    }
    let Some(form) = details["form"].as_str().map(str::to_string) else {
        return r;
    };
    let Some(f) = p.forms.iter().find(|f| f.edition.form == form) else {
        return r;
    };
    let failed: Vec<&ControlResult> = f
        .controls
        .iter()
        .filter(|c| severity_of(c.severity) == Severity::Error && !(c.exact_ok && c.presented_ok))
        .collect();
    // The diagnostic text names the control and the column: «Контроль B1 (форма …, на кінець
    // звітного періоду): …» (`queries::run`, the controls of a form). One control can fail in two
    // columns, and the column tells them apart.
    let names = |c: &ControlResult| {
        let column = match f.columns.iter().find(|col| col.key == c.column) {
            Some(col) => col.label.to_lowercase(),
            None => c.column.clone(),
        };
        let what = r.what();
        what.starts_with(&format!("Контроль {} (", c.id))
            && what.contains(&format!(", {column}): "))
    };
    let Some(c) = failed.iter().find(|c| names(c)) else {
        return r;
    };
    if let serde_json::Value::Object(m) = &mut details {
        m.insert("control".to_string(), json!(c.id));
        m.insert("column".to_string(), json!(c.column));
        m.insert("left".to_string(), json!(c.left));
        m.insert("right".to_string(), json!(c.right));
    }
    r.object(RemarkObject::form(&form, f.edition.title.clone()))
        .magnitude((c.left - c.right).decimal())
        .why(why_of(c))
        .details(details)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.review(StatementControls);
    signals::register(m);
    // «Вивантажено без квитанції» of «Звітність» and its setting
    receipts::register(m);
    // «Строки звітів і податків» of «Звітність»: the reporting calendar on the panel.
    calendar::register(m);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn control(id: &str, exact_ok: bool) -> ControlResult {
        ControlResult {
            id: id.into(),
            severity: ControlSeverity::Warning,
            label: "1300 = 1900".into(),
            column: "end".into(),
            exact_ok,
            presented_ok: false,
            left: Amount::from_int(9_300),
            right: Amount::from_int(8_300),
        }
    }

    /// `review_sources_complete`: the remark holds every field of a control, of a control between
    /// the forms and of a diagnostic.
    #[test]
    fn every_field_of_a_control_is_in_the_remark() {
        let r = remark_of_control("1-м", "Баланс", "2026-12", &control("B1", false)).unwrap();
        let v = serde_json::to_value(&r).unwrap().to_string();
        for needle in [
            "B1",
            "WARNING",
            "1300 = 1900",
            "\"end\"",
            "\"exactOk\":false",
            "\"presentedOk\":false",
            "9300.00",
            "8300.00",
            "1-м",
            "Баланс",
            "2026-12",
        ] {
            assert!(v.contains(needle), "«{needle}» is lost: {v}");
        }
        let rounding = remark_of_control("1-м", "Баланс", "2026-12", &control("B1", true)).unwrap();
        assert!(
            serde_json::to_value(&rounding)
                .unwrap()
                .to_string()
                .contains("у поданих одиницях")
        );
        let other = remark_of_control("1-м", "Баланс", "2026-12", &control("B2", false)).unwrap();
        assert_ne!(r.key_value(), other.key_value());
        // An error is the gate's word (the refusal of the approval), not this review's.
        let mut error = control("B1", false);
        error.severity = ControlSeverity::Error;
        assert!(remark_of_control("1-м", "Баланс", "2026-12", &error).is_none());
        let cross = remark_of_cross(
            "2026-12",
            &CrossControl {
                id: "X1",
                label: "Чистий прибуток форми 2 = зміна нерозподіленого прибутку".into(),
                ok: false,
                severity: ControlSeverity::Warning,
                message: "Не сходиться на 10,00".into(),
            },
        )
        .unwrap();
        let v = serde_json::to_value(&cross).unwrap().to_string();
        for needle in [
            "X1",
            "Чистий прибуток форми 2",
            "WARNING",
            "Не сходиться на 10,00",
        ] {
            assert!(v.contains(needle), "«{needle}» is lost: {v}");
        }
        assert!(
            remark_of_cross(
                "2026-12",
                &CrossControl {
                    id: "X2",
                    label: String::new(),
                    ok: true,
                    severity: ControlSeverity::Error,
                    message: String::new()
                }
            )
            .is_none()
        );
    }
}
