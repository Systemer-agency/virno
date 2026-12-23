//! A remark of a filing package with the code of a rule (`regforms::Filled::filing`) is a finding
//! of that rule, made only by `FormLine::filing`. A module cannot write one by hand, with no code
//! or with a code that does not belong to the rule.
fn by_hand() -> engine::invariants::Filing {
    engine::invariants::Filing {
        code: "",
        errors: Vec::new(),
        warnings: vec!["Текст без коду".into()],
    }
}

fn main() {
    let _ = by_hand;
}
