//! A module cannot rewrite the code of a rule finding that it got at the gate of a filing
//! (`FormLine::filing`), nor add its own text to it.
fn rewritten(mut f: engine::invariants::Filing) -> engine::invariants::Filing {
    f.code = "x.not_a_rule";
    f.warnings.push("Текст без коду".into());
    f
}

fn main() {
    let _ = rewritten;
}
