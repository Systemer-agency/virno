//! The rules of the non-current assets. The ledger is the source of truth about the amounts (the
//! asset accounts 10–12, the wear 13, the capital investments 15, the assets held for sale 286,
//! each with the asset as the subconto); the registers of the module keep the state
//! (`assets.in_use`, `assets.held_for_sale`) and the tax depreciation (`assets.tax_depreciation`).
//! The rules keep the two consistent:
//!
//! | Code | Level · target | What |
//! |---|---|---|
//! | `assets.single_state` | L2 · Cm·Bus | an asset is in one state: in use ∈ {0, 1}, held for sale ∈ {0, 1}, together ≤ 1 |
//! | `assets.card_register_ledger_agree` | L3 · Cl·Warn | a balance on 10–12 for the asset ⇔ the asset is in use (both directions) |
//! | `assets.capital_investment_cleared` | L3 · Cl·Warn | 152 / 153 / 154 have no balance for the asset once it is commissioned (an improvement goes through the document «Поліпшення») |
//! | `assets.held_for_sale_matches_286` | L3 · In·Warn | a balance on 286 for the asset ⇔ the asset is held for sale |
//! | `assets.disposal_clears_balances` | L3 · In·Bug | after the disposal, 10–12, 13, 286 and the tax register are zero for the asset |
//! | `assets.wear_within_depreciable` | L3 · In·Warn | accumulated depreciation ≤ initial cost − residual value (for МНМА at 100 %, ≤ initial cost) |
//! | `assets.tax_register_bounds` | L3 · In·Warn | 0 ≤ tax depreciation ≤ tax cost − residual value |
//! | `assets.held_for_sale_tax_frozen` | L3 · In·Bug | the tax accounting of an asset on 286 does not move after the reclassification and keeps the carrying amount moved to 286; an asset not held for sale has no such amount |
//! | `assets.depreciation_accrued_monthly` | L3 · In·Bug | recomputing the step «Нарахування амортизації» of a closed month gives the same result (Т10) |
//! | `assets.tax_min_useful_life` | L2 · Cm·Bus | the tax useful life ≥ the minimum of the group on the commissioning date, and that minimum is defined on the date (Т4 + Т11) |
//! | `assets.tax_cost_threshold` | L2 · Cm·Bus | the tax group matches the cost threshold on the commissioning date, and the threshold is defined on the date (Т4 + Т11) |
//! | `assets.tax_residual_value` | L3 · In·Warn | the tax residual value = the accounting one (пп. 138.3.1 ПКУ; for МНМА with a group of fixed assets, 0) |
//! | `assets.mnma_policy` | L3 · In·Bug | the depreciation of МНМА at commissioning is 100 % or 50 %, by the policy on the date of the document (Т10) |
//!
//! The step `assets.depreciation` runs the rules of the closing gate,
//! `assets.card_register_ledger_agree` and `assets.capital_investment_cleared`; the preview of the
//! depreciation shows the same findings.

pub mod commissioned;
pub mod ledger_state;
pub mod mnma_policy;
pub mod notices;
pub mod single_state;
pub mod state;
pub mod tax_cost_threshold;
pub mod tax_min_useful_life;
pub mod tax_residual_value;

use engine::closing::StepRecompute;
use engine::prelude::*;
use engine::{Area, Basis, Cost, Gate, Level, Outcome, RuleMeta};

pub use ledger_state::{CAPITAL_INVESTMENT_CLEARED, CARD_REGISTER_LEDGER_AGREE};

/// The edition of НП(С)БО 7 that the references were checked against.
pub(crate) const RNP7: kernel::trace::Redaction = (2022, 7, 29);
/// The edition of Інструкція № 291.
pub(crate) const R291: kernel::trace::Redaction = (2025, 12, 23);
/// The program version that introduced the rules.
pub(crate) const SINCE: &str = "0.5.0";

pub(crate) fn np7(article: &str) -> Basis {
    Basis::verified("НП(С)БО 7", article, RNP7.0, RNP7.1, RNP7.2)
}

pub(crate) fn i291(article: &str) -> Basis {
    Basis::verified("Інструкція № 291", article, R291.0, R291.1, R291.2)
}

/// The moment a state rule judges: the end of the area (the month a closing step checks), or
/// after every movement (`integrity.start` of the whole base).
pub(crate) fn moment(area: &Area) -> MomentBound {
    match area.to {
        Some(to) => MomentBound::end_of_day(to),
        None => crate::queries::state::far_future(),
    }
}

/// `assets.depreciation_accrued_monthly` (Т10): a dry run of the closing of a closed month
/// reproduces the depreciation the step recorded (НП(С)БО 7 п. 29: щомісячно).
pub const DEPRECIATION_ACCRUED_MONTHLY: StepRecompute = StepRecompute {
    code: "assets.depreciation_accrued_monthly",
    label: "Амортизація закритого місяця відтворюється повторним розрахунком кроку «Нарахування амортизації»",
    norm: "НП(С)БО 7 «Основні засоби», п. 29 абз. 1 (амортизація нараховується щомісячно); ПКУ п. 138.3 (податкова амортизація)",
    steps: &[crate::closing::depreciation::STEP_CODE],
    meta: |m: RuleMeta| {
        m.norm(np7("п. 29 абз. 1"))
            .also(Basis::new("Податковий кодекс України", "п. 138.3"))
            .area("assets")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
            .violation_test(engine::closing::recompute::VIOLATION_TEST)
    },
};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<notices::AssetsNotice>();
    single_state::register(m);
    ledger_state::register(m);
    state::register(m);
    m.rule(DEPRECIATION_ACCRUED_MONTHLY);
    m.rule(tax_min_useful_life::TaxMinUsefulLife);
    m.rule(tax_cost_threshold::TaxCostThreshold);
    m.rule(tax_residual_value::TaxResidualValue);
    m.rule(mnma_policy::MNMA_POLICY);
}
