//! `close_79` (90): moves the financial result to retained earnings, Дт 79 Кт 441 (profit) or Дт
//! 442 Кт 79 (loss). Runs at the year end, or every month if the accounting policy sets
//! `close79Monthly`.
//!
//! All sub-accounts of 79 are closed to the side of the total result, so 44 receives the net result
//! of the period on a single sub-account. The 44 side carries the equity movement «Чистий прибуток
//! (збиток) за звітний період» (`net_profit`, row 4100 of form № 4).

use crate::prelude::*;

use super::code;
use crate::accounting::closing::gl::{acc, closing_entry, end_of, net_by_side};
use crate::accounting::format::money;
use crate::accounting::invariants::notices::EngineClosingNotice;
use crate::notice::Notice;

pub struct Close79;

/// Equity movement of the net result of the period (row 4100 of form № 4).
pub const NET_PROFIT_MOVEMENT: &str = "net_profit";

impl ClosingStep for Close79 {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        code::CLOSE_79
    }

    /// Legal entity accounting (Закон № 996-XIV ст. 2 ч. 1): a step that did nothing for a ФОП is
    /// marked as not applying (it still runs, because the closing of a ФОП may need it).
    fn legal_entity_only(&self) -> bool {
        true
    }

    fn label(&self) -> &str {
        "Закриття фінансового результату (79 → 44)"
    }

    fn order(&self) -> u32 {
        90
    }

    fn posts_to(&self) -> &[&str] {
        &[acc::RESULT, acc::RETAINED]
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let policy = read.policy(org, period.last_day())?;
        if !period.is_year_end() && !policy.close79_monthly {
            let mut out = StepOutcome::skipped();
            out.diagnostics.push(
                Notice::new(
                    EngineClosingNotice::Close79Yearly,
                    "Рахунок 79 за обліковою політикою закривається на 44 наприкінці року",
                )
                .into(),
            );
            return Ok(out);
        }
        let balances = net_by_side(&read, org, acc::RESULT, end_of(period))?;
        let total: Amount = balances.values().copied().sum();
        if balances.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        // Credit total = profit → 441; debit total = loss → 442.
        let target = if total.is_positive() {
            acc::RETAINED_LOSS
        } else {
            acc::RETAINED_PROFIT
        };
        let mut out = StepOutcome::default();
        let chart = read.chart()?;
        let net_profit = read
            .catalog_by_code("equity_movement", NET_PROFIT_MOVEMENT)?
            .map(|i| i.id);
        for ((account, sub), net) in &balances {
            if let Some(mut e) = closing_entry(
                account,
                sub,
                *net,
                target,
                format!("Закриття фінансового результату (рахунок {account}) на рахунок {target}"),
            ) {
                if let Some(m) = &net_profit {
                    let kinds = [("equity_movement", *m)];
                    e = if e.cr == target {
                        e.cr_by_kind(&chart, kinds)
                    } else {
                        e.dr_by_kind(&chart, kinds)
                    };
                }
                out.movements.entry(e);
            }
        }
        out.diagnostics.push(Diagnostic::from(Notice::new(
            EngineClosingNotice::ResultClosed,
            if total.is_positive() {
                format!(
                    "Збиток {} віднесено на рахунок 442 «Непокриті збитки»",
                    money(total)
                )
            } else {
                format!(
                    "Прибуток {} віднесено на рахунок 441 «Прибуток нерозподілений»",
                    money(-total)
                )
            },
        )));
        Ok(out)
    }
}
