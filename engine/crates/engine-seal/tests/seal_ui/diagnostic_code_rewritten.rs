//! A closing diagnostic has the code and the severity of the notice it was made from. A module
//! reads them (`code()`, `severity()`) and raises one to an error only by `Diagnostic::blocking`;
//! it cannot give it another code or kind.
fn rewrite(d: &mut engine::closing::Diagnostic) {
    d.code = String::new();
    d.severity = engine::closing::Severity::Info;
}

fn main() {
    let _ = rewrite;
}
