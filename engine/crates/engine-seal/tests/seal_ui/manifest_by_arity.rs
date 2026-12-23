//! The manifest declares a point by its arity: `requires` for a service (`One`: `build` fails
//! without it), `uses` for an optional point, `gathers` for a `Many`.
fn manifest() -> engine::Manifest {
    engine::Manifest::new("m", "M")
        .applies_to_all("тестова реєстрація")
        .requires::<dyn engine::ports::DebtSettlement>()
        .uses::<engine::policy_checks::PolicyChecks>()
        .gathers::<dyn engine::stock::CostingProvider>()
}

fn main() {
    let _ = manifest;
}
