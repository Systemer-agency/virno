//! `decimal-pub-fields`: a public field of an accounting model typed as a bare `Decimal` does not
//! say whether it is a percent, a share, a rate or a coefficient, so a percent passes where a share
//! is taken (`pub …: Decimal` in payroll). The value types of `kernel` (`Percent`, `Share`,
//! `Exact`, `Hours`…) carry the meaning and the range. A `pub` field of the type `Decimal` or
//! `Option<Decimal>` of a struct in `engine` or `mod-*` is a violation.

use super::{Gate, Pending, Rule, Violation, Z2, structs, type_is};
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "decimal-pub-fields",
    guarantee: "T-MONEY",
    about: "A pub field of the type Decimal (or Option<Decimal>) in a struct of engine or mod-* — \
            Percent, Share, Exact or another value type of kernel.",
    run,
    gate: Gate::AllBut(PENDING),
};

const PENDING: &[Pending] = &[Pending::zone(
    "engine/crates/engine/src/platform/ledger/",
    Z2,
)];

pub fn run(input: &Input) -> Vec<Violation> {
    let mut out = Vec::new();
    for (_, u) in super::units(input, super::is_engine_or_module) {
        for s in structs(&u.code) {
            for f in s.fields.iter().filter(|f| f.public) {
                if type_is(&u.code, f.ty.clone(), &["Decimal"]) {
                    out.push(Violation::new(
                        &u.path,
                        f.line,
                        format!("{}.{}: Decimal", s.name, f.name),
                    ));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::found;

    #[test]
    fn a_bare_decimal_in_a_public_field() {
        let src = "pub struct Rate {
            pub percent: Decimal,
            pub(crate) share: Option<rust_decimal::Decimal>,
            factor: Decimal,
            pub typed: Percent,
        }";
        assert_eq!(
            found(run, "mod-x", "modules/x/backend/src/a.rs", src),
            vec!["2 Rate.percent: Decimal", "3 Rate.share: Decimal"]
        );
    }
}
