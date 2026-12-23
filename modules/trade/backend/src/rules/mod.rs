//! The module's rules of the books, one per file.
//!
//! | Code | Level · target | Template | What |
//! |---|---|---|---|
//! | `trade.mutual_debts_offset` | L3 · Cl·Info | — | mutual debts with the same counterparty: they may be offset (step `trade.settlements_check`) |
//! | `trade.offset_within_limitation` | L2 · Cm·Warn | Т4 | a debt offset does not set off claims older than the limitation period |
//! | `trade.reconciliation_act_equals_ledger` | L4 · In·Warn | — | the balance of the reconciliation act with a counterparty = the balance of the settlement accounts with it |

pub mod mutual_debts;
pub mod notices;
pub mod offset_within_limitation;
pub mod reconciliation_act;

use engine::prelude::*;

pub use mutual_debts::MutualDebtsOffset;
pub use notices::TradeNotice;
pub use offset_within_limitation::OFFSET_WITHIN_LIMITATION;
pub use reconciliation_act::ReconciliationActEqualsLedger;

/// Registers the rules.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(MutualDebtsOffset);
    m.rule(OFFSET_WITHIN_LIMITATION);
    m.rule(ReconciliationActEqualsLedger);
}
