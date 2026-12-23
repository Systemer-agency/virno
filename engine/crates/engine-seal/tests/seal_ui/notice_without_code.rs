//! A warning reaches the accountant only as a `Notice` of a catalogue, with its code. Each way to
//! give a warning as bare text (or with a string code rather than a code of a catalogue) is a line
//! here that does not compile:
//! * a warning of a document, of a card of an extension, of the setup, of the policy;
//! * a text pushed into the warnings of the setup or of the policy, or into the notices of a
//!   report;
//! * a closing diagnostic with a string code, by its constructor or by a literal.
use engine::extension::{Checks, Extension};
use engine::{
    DocChecks, Diagnostic, FieldError, PolicyIssues, ReportResult, SetupState, Severity,
};

fn document(c: &mut DocChecks) {
    c.warning(FieldError::new("counterparty", "Текст без коду"));
    c.warnings(vec![FieldError::new("counterparty", "Текст без коду")]);
}

#[allow(dead_code)]
fn card<E: Extension>(c: &mut Checks<E>) {
    c.warning("data.vin", "Текст без коду");
}

fn setup(s: &mut SetupState) {
    s.warn("draft.organization", "Текст без коду");
    s.warnings.push(FieldError::new("draft", "Текст без коду"));
}

fn policy(p: &mut PolicyIssues) {
    p.warning("policy.x", "Текст без коду");
    p.warnings.push(FieldError::new("policy.x", "Текст без коду"));
}

fn report(r: &mut ReportResult) {
    r.notices.push("Текст без коду".to_string());
}

fn closing() -> Vec<Diagnostic> {
    vec![
        Diagnostic::warning("x.warning", "Текст без коду"),
        Diagnostic::new(Severity::Info, "x.info", "Текст без коду"),
        Diagnostic {
            severity: Severity::Warning,
            code: "x.literal".into(),
            message: "Текст без коду".into(),
            cause: None,
            fix: None,
            link: None,
            deadline: None,
            table: None,
        },
    ]
}

fn main() {
    let _ = (document, setup, policy, report, closing);
}
