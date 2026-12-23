//! `even-digit`: rounding to the even digit has a single owner, `kernel::Rounding::even_digit`, the
//! rule of labour statistics (Інструкція № 286, додаток, п. 3). Amounts in the books round half
//! away from zero (`kernel::Rounding`); a copy of even-digit rounding elsewhere is a second rule
//! that nobody checks against the norm. The check counts the identifier `MidpointNearestEven` in
//! the production code of every crate except `kernel`. The list is empty and stays so (a ban). Key:
//! file, count.

use crate::ratchet::{Findings, count};
use crate::workspace::Input;

pub fn run(input: &Input) -> Result<Findings, String> {
    let mut out = Findings::new();
    for (krate, units) in &input.sources {
        if krate == "kernel" {
            continue;
        }
        for u in units {
            for t in &u.code {
                if t.is_ident("MidpointNearestEven") {
                    count(&mut out, &u.path, format!("{}:{}", u.path, t.line));
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checks::fake;

    #[test]
    fn a_copy_of_the_even_digit_outside_the_kernel_is_found() {
        let copy = "fn f(x: Decimal) -> Decimal { x.round_dp_with_strategy(0, RoundingStrategy::MidpointNearestEven) }\n#[cfg(test)]\nmod t { fn g() { let _ = RoundingStrategy::MidpointNearestEven; } }";
        let input = fake::input(
            vec![fake::krate("kernel"), fake::krate("mod-a")],
            &[("kernel", "arith.rs", copy), ("mod-a", "stat.rs", copy)],
        );
        let found = run(&input).unwrap();
        assert_eq!(
            found.keys().collect::<Vec<_>>(),
            ["modules/a/backend/src/stat.rs"]
        );
        assert_eq!(found["modules/a/backend/src/stat.rs"].count, Some(1));
    }
}
