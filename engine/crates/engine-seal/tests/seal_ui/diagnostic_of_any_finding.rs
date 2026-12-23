//! A finding of a rule of integrity is made by anyone
//! (`Finding::new`), so its diagnostic outside the closing names a rule of the registry: a module
//! calls `Diagnostic::of_registered_finding`, which refuses a code that is not a rule. It cannot
//! give a finding any code itself.
fn any_code(f: &engine::Finding) -> engine::closing::Diagnostic {
    engine::closing::Diagnostic::of_finding(engine::closing::Severity::Warning, "", f)
}

fn main() {
    let _ = any_code;
}
