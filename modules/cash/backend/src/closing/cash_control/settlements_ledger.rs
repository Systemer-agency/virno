//! Settlements under a contract whose debt and advance are not netted as the register says: the
//! core rule `engine.settlements_debt_advance_split` (`engine::settlements::invariants`,
//! `Cl·Warn`), which the step calls through the registry (one check, one rule). What remains after
//! `engine::settlements::split`, which keeps documents consistent, comes from a debt and an advance
//! left under one contract by the opening balances or a manual operation, or from settlement
//! entries typed by hand. The code of a diagnostic is the code of the rule.
//!
//! The step also calls `engine.settlements_party_account`: a debt that documents posted before the
//! sub-account followed the party left on 361 / 631 for a nonresident; the warning names the
//! transfer to 362 / 632.
//!
//! A ledger balance (361/362 − 681, 631/632 − 371) that differs from the `settlements` register is
//! not checked here: the month-end rule of the mirror `engine.register_matches_ledger_month_end`
//! (Закон № 996-XIV ст. 9 ч. 3 абз. 2) reports it, and the step «Контрольні перевірки» calls it
//! through the registry.

use engine::prelude::*;
use engine::settlements::invariants::{SETTLEMENTS_DEBT_ADVANCE_SPLIT, SETTLEMENTS_PARTY_ACCOUNT};
use engine::{Gate, RuleScope};

/// The findings of `engine.settlements_debt_advance_split` and `engine.settlements_party_account`
/// for the month, as diagnostics of the step. They are warnings: НП(С)БО 1 розд. IV п. 3 (a debt
/// and an advance are shown apart until the advance is offset) and Інструкція № 291 рах. 36, 63
/// (the sub-account of the party).
pub(super) fn settlements_ledger(
    cx: &mut StepCtx<'_, '_>,
    org: &Id,
    period: Period,
    out: &mut StepOutcome,
) -> Result<()> {
    out.diagnostics.extend(cx.check_rules(
        org,
        period,
        &RuleScope::rules(&[SETTLEMENTS_DEBT_ADVANCE_SPLIT, SETTLEMENTS_PARTY_ACCOUNT]),
        Gate::Close,
    )?);
    Ok(())
}
