//! The module's rules for closing steps, declared with the closing-step template Т10
//! (`engine::closing::StepRecompute`): a closed month whose closing is current is closed again in a
//! dry run, and the rows the step recorded on the closing document are compared with the rows it
//! writes now.
//!
//! | Код | Рів. · ціль | Що |
//! |---|---|---|
//! | `finance.interest_accrued_each_period` | L3 · In·Bug | крок «Нарахування відсотків…» закритого місяця відтворюється: відсотки кожного процентного періоду до дати балансу нараховано, і саме ті |
//! | `finance.dividends_taxed_on_accrual` | L3 · In·Warn | з дивідендів учаснику — фізичній особі утримано ПДФО (5 % / 9 %; 0 за пп. 170.5.5 ПКУ) і військовий збір — документом «Нарахування дивідендів» чи ручною операцією |
//! | `finance.overdue_principal_on_605` | L3 · In·Bug | крок «Прострочена заборгованість…» закритого місяця відтворюється: тіло платежів графіка, строк яких минув, — на 605 / 606 |
//!
//! The accounting scenarios of the steps prove their arithmetic (the interest of a period by its
//! method, the overdue part of the schedule); these rules guarantee that a closed month keeps what
//! the step computes from its inputs. A difference is a defect of the step (the month's inputs are
//! those of its fingerprint), so the target is `In·Bug`: blocking the closing of a stale month is
//! the job of `engine.closed_month_is_current`.

use engine::closing::StepRecompute;
use engine::prelude::*;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use crate::closing::{INTEREST_STEP, OVERDUE_STEP};

pub mod dividends_taxed;
pub mod notices;

pub use dividends_taxed::DividendsTaxedOnAccrual;

/// The program version that introduced the rules.
const SINCE: &str = "0.8.0";

/// `finance.interest_accrued_each_period` (Т10): the interest up to the balance date.
pub const INTEREST_ACCRUED_EACH_PERIOD: StepRecompute = StepRecompute {
    code: "finance.interest_accrued_each_period",
    label: "Відсотки за кредитами, позиками, депозитами й орендою закритого місяця нараховано за кожен процентний період до дати балансу: крок нарахування відтворюється повторним розрахунком",
    norm: "НП(С)БО 1 розд. III п. 6 (принцип нарахування: доходи й витрати визнаються в періоді, до якого належать); НП(С)БО 31 «Фінансові витрати» п. 6–7 (відсотки — витрати періоду) (норму ще звіряємо); Інструкція № 291 субрах. 684, 373, 951, 952, 732",
    steps: &[INTEREST_STEP],
    meta: |m: RuleMeta| {
        m.norm(Basis::verified("НП(С)БО 1", "розд. III п. 6", 2025, 12, 23))
            .also(Basis::new("НП(С)БО 31 «Фінансові витрати»", "п. 6–7"))
            .also(Basis::verified(
                "Інструкція № 291",
                "субрах. 684, 373, 951, 952, 732",
                2025,
                12,
                23,
            ))
            .area("finance")
            .level(Level::L3)
            .gate(Gate::Integrity)
            // No accounting scenario and none of the 5 demo templates breaks this rule (checked as
            // Warn: 0 findings).
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
            .violation_test(engine::closing::recompute::VIOLATION_TEST)
    },
};

/// `finance.overdue_principal_on_605` (Т10): the principal due and not repaid is on 605 / 606.
pub const OVERDUE_PRINCIPAL_ON_605: StepRecompute = StepRecompute {
    code: "finance.overdue_principal_on_605",
    label: "Прострочене тіло кредиту закритого місяця перенесено на 605 / 606: крок «Прострочена заборгованість за кредитами і позиками» відтворюється повторним розрахунком",
    norm: "Інструкція № 291 рах. 60 (субрах. 605 «Прострочені позики в національній валюті», 606 «Прострочені позики в іноземній валюті») (норму ще звіряємо); НП(С)БО 1 розд. III п. 3 (достовірність)",
    steps: &[OVERDUE_STEP],
    meta: |m: RuleMeta| {
        m.norm(Basis::new("Інструкція № 291", "рах. 60, субрах. 605, 606"))
            .also(Basis::verified("НП(С)БО 1", "розд. III п. 3", 2025, 12, 23))
            .area("finance")
            .level(Level::L3)
            .gate(Gate::Integrity)
            // No accounting scenario and none of the 5 demo templates breaks this rule (checked as
            // Warn: 0 findings).
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[engine::closing::MONTH_CLOSING])
            .violation_test(engine::closing::recompute::VIOLATION_TEST)
    },
};

/// Registers the rules.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.notices::<notices::FinanceNotice>();
    m.rule(INTEREST_ACCRUED_EACH_PERIOD);
    m.rule(OVERDUE_PRINCIPAL_ON_605);
    m.rule(DividendsTaxedOnAccrual);
}
