//! The rules of the taxes of a single tax payer that the closing accrues:
//!
//! * `fop.single_tax_rate` (Т10 `StepRecompute` of the step `fop.single_tax`, with Т5 inside the
//!   step). The tax of the 3rd group = the income of the declaration rows × the rate of the
//!   parameters `fop.g3_rate_vat` / `fop.g3_rate_novat` / `fop.excess_rate`, ПКУ п. 293.3, 293.4,
//!   293.5; the fixed tax of groups 1–2 is the rate of the policy within the maximum of п. 293.2;
//! * `fop.military_levy` (Т10 `StepRecompute` of `fop.military_levy`): 10 % of the minimum wage a
//!   month for groups 1, 2, 4; 1 % of the income of the 3rd group, **a legal entity included** (a
//!   provisional decision);
//! * `fop.esv_minimum` (Т4 `Bounded`): the ESV that an entrepreneur accrues for himself for a month
//!   is at least the minimum contribution: the minimum wage of the month × `esv_rate` for every
//!   month in which he is registered and not exempt (Закон № 2464-VI ст. 8 ч. 5 абз. 2; ст. 4 ч. 4
//!   for the exemptions; Інструкція № 449 розд. IV: the month of the registration or of the
//!   termination counts whole).
//!
//! The rates are dated norms (`model::rates`). The tax of a step is a deterministic function of the
//! data of the closed month: the template Т10 re-closes the month in a dry run and compares the
//! rows. A closed month changed later is «потребує перезакриття» by its fingerprint, so a finding
//! is a defect of the program: `In·Bug`, as for `closing.profit_tax_equals_rate_times_object`.

mod esv_minimum;
pub mod notices;

pub use esv_minimum::{ESV_MINIMUM, ESV_MINIMUM_CODE};

use engine::closing::StepRecompute;
use engine::prelude::*;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

/// The version the rules of the module appear in.
pub(crate) const SINCE: &str = "0.8.0";

/// `fop.single_tax_rate`.
pub const SINGLE_TAX_RATE: StepRecompute = StepRecompute {
    code: "fop.single_tax_rate",
    label: "Єдиний податок закритого місяця відтворюється повторним розрахунком кроку «Нарахування єдиного податку»: ставка групи × дохід (група 3), фіксована ставка (груп 1–2)",
    norm: "ПКУ п. 293.2 (фіксовані ставки 1–2 груп), п. 293.3 (3 % / 5 % доходу групи 3), п. 293.4 (15 %), п. 293.5 (подвійна ставка), п. 295.1–295.3 (строки сплати)",
    steps: &["fop.single_tax"],
    meta: |m: RuleMeta| {
        m.norm(Basis::verified("ПКУ", "п. 293.2, 293.3", 2026, 11, 1))
            .also(Basis::verified("ПКУ", "п. 293.4, 293.5", 2026, 11, 1))
            .area("fop")
            .level(Level::L3)
            // The step computes the tax; a closed month changed later needs re-closing (the
            // fingerprint), so a finding is a defect of the program.
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
            .violation_test(engine::closing::recompute::VIOLATION_TEST)
    },
};

/// `fop.military_levy`.
pub const MILITARY_LEVY: StepRecompute = StepRecompute {
    code: "fop.military_levy",
    label: "Військовий збір закритого місяця відтворюється повторним розрахунком кроку «Нарахування військового збору (ЄП)»: 10 % МЗП (груп 1, 2, 4), 1 % доходу (група 3, зокрема юридична особа — тимчасове рішення, правило уточнюється)",
    norm: "ПКУ п. 16¹ підрозд. 10 розд. XX: пп. 1.1 пп. 2–3 (платники — ФОП 1, 2, 4 груп; платники ЄП групи 3, крім е-резидентів), пп. 1.2 пп. 3 (об'єкт — доходи ст. 292), пп. 1.3 пп. 2–3 (10 % МЗП; 1 %), ред. Закону № 4113-IX; дата застосування для юросіб — розд. II п. 1 абз. 2 Закону № 4113-IX (норму ще звіряємо)",
    steps: &["fop.military_levy"],
    meta: |m: RuleMeta| {
        m.norm(Basis::verified(
            "ПКУ",
            "п. 16¹ підрозд. 10 розд. XX, пп. 1.1, 1.3",
            2026,
            11,
            1,
        ))
        .also(Basis::new(
            "Закон № 4113-IX",
            "розд. II п. 1 абз. 2 (дата для юросіб; перевірити)",
        ))
        .area("fop")
        .level(Level::L3)
        // Variant (а), provisional: the legal entity of the 3rd group pays 1 %.
        .gate(Gate::Integrity)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .legal_paths(&[engine::closing::MONTH_CLOSING])
        .violation_test(engine::closing::recompute::VIOLATION_TEST)
    },
};

/// Registers the rules.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<notices::FopNotice>();
    m.rule(SINGLE_TAX_RATE);
    m.rule(MILITARY_LEVY);
    m.rule(ESV_MINIMUM);
}
