//! Closing of income and expense accounts to the financial result (class 79).
//!
//! `close_income_expense` (70) runs **before** the profit tax and closes classes 7 and 9 except 98
//! (and except 91, which is distributed by `closing.overhead_allocation`):
//! 1. sales deductions 704 → 791 by item: «За кредитом субрахунку 704 відображається списання
//!    дебетових оборотів на рахунок 79» (Інструкція № 291, субрахунок 704). Closings by an earlier
//!    release closed them to the revenue of the same item (Дт 70x Кт 704), or to 701 when the item
//!    had no revenue in the month, so a deduction for a service of an earlier month landed on 701;
//!    [`months_with_deductions_closed_to_revenue`] finds such closed months;
//! 2. revenue 70x → 791 on the revenue without VAT (VAT was taken out by Дт 70x Кт 641/643): the
//!    net revenue of line 2000 is 70x less 704, both against 791;
//! 3. other income 71x/76 → 791, 72x/73x → 792, 74x → 793;
//! 4. expenses: Дт 791 Кт 90x/92/93/94x, Дт 792 Кт 95x/96x, Дт 793 Кт 97x.
//!
//! `close_profit_tax` (85) runs **after** `profit_tax` and closes 98 → 791, so the tax is computed
//! from the result before taxation.

use std::collections::BTreeMap;

use crate::prelude::*;

use super::code;
use crate::accounting::closing::gl::{
    BalanceKey, EXPENSE_ACCOUNTS, INCOME_ACCOUNTS, acc, closing_entry, end_of, net_by_side,
    result_account,
};
use crate::accounting::format::money;
use crate::accounting::invariants::notices::EngineClosingNotice;
use crate::codes::CodeEnum;
use crate::notice::Notice;
use crate::platform::closing::ClosingState;

type Key = BalanceKey;

pub struct CloseIncomeExpense;

impl ClosingStep for CloseIncomeExpense {
    // 2: every row of 70x–9x is closed by its side as read (the slots, the cost object, the set)
    fn version(&self) -> u32 {
        2
    }
    fn code(&self) -> &str {
        code::CLOSE_INCOME_EXPENSE
    }

    /// Legal entity accounting (Закон № 996-XIV ст. 2 ч. 1): a step that did nothing for a ФОП is
    /// marked as not applying (it still runs, because the closing of a ФОП may need it).
    fn legal_entity_only(&self) -> bool {
        true
    }

    fn label(&self) -> &str {
        "Закриття доходів і витрат на фінансовий результат"
    }

    fn order(&self) -> u32 {
        70
    }

    fn posts_to(&self) -> &[&str] {
        const {
            &[
                crate::acc::SALES_REVENUE.code(),
                crate::acc::OTHER_OPERATING_INCOME.code(),
                crate::acc::EQUITY_PARTICIPATION_INCOME.code(),
                crate::acc::OTHER_FINANCIAL_INCOME.code(),
                crate::acc::OTHER_INCOME.code(),
                crate::acc::INSURANCE_PAYMENTS.code(),
                crate::acc::COST_OF_SALES.code(),
                crate::acc::ADMINISTRATIVE_EXPENSES.code(),
                crate::acc::SELLING_EXPENSES.code(),
                crate::acc::OTHER_OPERATING_EXPENSES.code(),
                crate::acc::FINANCIAL_EXPENSES.code(),
                crate::acc::EQUITY_PARTICIPATION_LOSSES.code(),
                crate::acc::OTHER_EXPENSES.code(),
                acc::RESULT,
            ]
        }
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let at = end_of(period);
        let chart = read.chart()?;
        let mut balances: BTreeMap<Key, Amount> = BTreeMap::new();
        for account in INCOME_ACCOUNTS.iter().chain(EXPENSE_ACCOUNTS.iter()) {
            if chart.get(account).is_none() {
                continue;
            }
            balances.extend(net_by_side(&read, org, account, at)?);
        }
        if balances.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let mut out = StepOutcome::default();

        // 1–4. Sales deductions, income and expense accounts → 79x (704 → 791 like the revenue).
        let (mut income, mut expenses) = (Amount::ZERO, Amount::ZERO);
        for ((account, sub), net) in &balances {
            let target = result_account(&chart, account);
            if account.starts_with('7') {
                income -= *net;
            } else {
                expenses += *net;
            }
            let content = if account == acc::SALES_DEDUCTIONS {
                format!("Закриття вирахувань з доходу (рахунок {account}) на рахунок {target}")
            } else {
                format!("Закриття рахунку {account} на рахунок {target}")
            };
            if let Some(e) = closing_entry(account, sub, *net, target, content) {
                out.movements.entry(e);
            }
        }
        if out.movements.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let result = income - expenses;
        out.diagnostics.push(Diagnostic::from(Notice::new(
            EngineClosingNotice::IncomeExpenseClosed,
            format!(
                "Закрито на 79: доходи {}, витрати {}; фінансовий результат місяця до оподаткування — {} {}",
                money(income),
                money(expenses),
                if result.is_negative() {
                    "збиток"
                } else {
                    "прибуток"
                },
                money(result.abs())
            ),
        )));
        Ok(out)
    }
}

pub struct CloseProfitTax;

impl ClosingStep for CloseProfitTax {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        code::CLOSE_PROFIT_TAX
    }

    /// Legal entity accounting (Закон № 996-XIV ст. 2 ч. 1): a step that did nothing for a ФОП is
    /// marked as not applying (it still runs, because the closing of a ФОП may need it).
    fn legal_entity_only(&self) -> bool {
        true
    }

    fn label(&self) -> &str {
        "Закриття витрат з податку на прибуток (98 → 79)"
    }

    fn order(&self) -> u32 {
        85
    }

    fn posts_to(&self) -> &[&str] {
        &[acc::PROFIT_TAX_EXPENSE, acc::RESULT]
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let chart = read.chart()?;
        if chart.get(acc::PROFIT_TAX_EXPENSE).is_none() {
            return Ok(StepOutcome::skipped());
        }
        let mut out = StepOutcome::default();
        for ((account, sub), net) in
            net_by_side(&read, org, acc::PROFIT_TAX_EXPENSE, end_of(period))?
        {
            let target = result_account(&chart, &account);
            if let Some(e) = closing_entry(
                &account,
                &sub,
                net,
                target,
                format!(
                    "Закриття витрат з податку на прибуток (рахунок {account}) на рахунок {target}"
                ),
            ) {
                out.movements.entry(e);
            }
        }
        if out.movements.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        Ok(out)
    }
}

/// The closed months of `org` whose closing wrote a sales deduction off to a revenue sub-account
/// (Дт 70x Кт 704 of the step «Закриття доходів і витрат» in an earlier release). The step now
/// writes 704 off to 791 (Інструкція № 291, субрахунок 704), so such a month no longer closes the
/// same way (`engine.closing_recompute_stable`): the months from the first of them are to be closed
/// again after the upgrade, like the months of the corrected write-off of class 8. A month closed
/// by the corrected step has no such entry, so the list empties once they are closed again.
pub fn months_with_deductions_closed_to_revenue(
    ctx: &crate::ctx::ReadCtx<'_>,
    org: &Id,
) -> Result<Vec<Period>> {
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT DISTINCT p.period FROM pri_core_closing_periods p
           JOIN led_core_gl_entries e ON e.recorder_id = p.doc_id AND e.source = ?2 AND e.cr_account = ?3
          WHERE p.org_id = ?1 AND p.state = ?4 AND substr(e.dr_account, 1, 2) = '70'
          ORDER BY 1",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![
            org,
            code::CLOSE_INCOME_EXPENSE,
            acc::SALES_DEDUCTIONS,
            ClosingState::Closed.sql()
        ],
        |r| r.get::<_, Period>(0),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;
    use crate::testing::TestApp;

    #[test]
    fn a_month_whose_deductions_went_to_revenue_is_found() {
        let mut t = TestApp::builder()
            .today(kernel::parse_date("2026-03-20").unwrap())
            .build();
        let org = t.org("ТОВ «Вирахування»");
        t.manual(
            org,
            "2026-01-15",
            &[("685", "703", "5000"), ("704", "685", "1000")],
        );
        let january: Period = "2026-01".parse().unwrap();
        let r = t.write(|ctx| {
            crate::accounting::closing::orchestrator::close_month(ctx, &org, january, false)
        });
        assert!(r.closed);
        // The corrected step: Дт 791 Кт 704 1 000,00, 703 → 791 the whole 5 000,00.
        assert_eq!(
            t.net(org, "791", "2026-01-31"),
            crate::testing::amount("-4000")
        );
        let found = t.read(|ctx| super::months_with_deductions_closed_to_revenue(ctx, &org));
        assert!(found.is_empty(), "{found:?}");
        // Fakes the data of an earlier release: Дт 703 Кт 704 instead of Дт 791 Кт 704.
        crate::testing::unguarded(|| {
            t.conn.execute(
                "UPDATE led_core_gl_entries SET dr_account = '703'
                  WHERE source = 'close_income_expense' AND cr_account = '704' AND org_id = ?1",
                [org],
            )
        })
        .unwrap();
        let found = t.read(|ctx| super::months_with_deductions_closed_to_revenue(ctx, &org));
        assert_eq!(found, vec![january]);
    }
}
