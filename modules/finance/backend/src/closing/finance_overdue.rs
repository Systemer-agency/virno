//! Closing step 12 `finance.overdue`: the principal of the scheduled payments that is due by the
//! end of the month and not repaid becomes overdue: Дт 611/50x/60x Кт 605 (606 in a currency) for
//! bank loans (Інструкція 291, рах. 60: позики, «термін погашення яких минув»). The closing warns
//! about every overdue contract. The step runs before the interest, because the overdue rate
//! depends on the status.

use engine::acc;
use engine::format;
use engine::notice::Notice;
use engine::prelude::*;
use serde::Serialize;

use crate::domain::book_value::Carried;
use crate::model::accounts::is_long_term_account;
use crate::model::at::At;
use crate::model::contract;
use crate::model::fin_kind::FinKind;
use crate::queries::balances::{debt, gl_net};
use crate::queries::timeline::Timeline;
use crate::registers::{DebtPart, debt_movement};
use crate::reports::finance_contracts::CONTRACTS;
use crate::rules::notices::FinanceNotice;

/// Parameters of the link to «Реєстр кредитів, позик, депозитів і оренди».
#[derive(Serialize)]
struct ContractsLink {
    org: Id,
    date: Date,
}

/// Code of the step.
pub const OVERDUE_STEP: &str = "finance.overdue";

pub struct OverdueStep;

impl ClosingStep for OverdueStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        OVERDUE_STEP
    }
    fn label(&self) -> &str {
        "Прострочена заборгованість за кредитами і позиками"
    }
    fn order(&self) -> u32 {
        12
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        const {
            &[
                acc::LONG_TERM_LOANS.code(),
                acc::SHORT_TERM_LOANS.code(),
                acc::CURRENT_PORTION_OF_LONG_TERM_DEBT.code(),
            ]
        }
    }

    /// The principal falling due moves to the overdue part.
    fn registers(&self) -> &[&str] {
        &[crate::registers::finance_debt::DEBT]
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let date = period.last_day();
        let at = At::end_of(date);
        let mut out = StepOutcome::default();
        let chart = read.chart()?;
        for c in contract::of_org(&read, org)? {
            if !c.kind.has_principal() {
                continue;
            }
            let tl = Timeline::load(&read, &c, at)?;
            let overdue = tl.overdue_at(date);
            if !overdue.is_positive() {
                continue;
            }
            let since = tl.overdue_since(date);
            if c.kind == FinKind::LoanReceived {
                let have = debt(&read, &c, DebtPart::Overdue, at)?.owed();
                let mut left = c.cur(overdue).checked_sub(have)?;
                if left.is_positive() {
                    let foreign = c.is_foreign();
                    let target = if foreign {
                        acc::OVERDUE_LOANS_FOREIGN.code()
                    } else {
                        acc::OVERDUE_LOANS_UAH.code()
                    };
                    let account = c.account();
                    let current = if foreign {
                        acc::CURRENT_PORTION_OF_LONG_TERM_DEBT_FOREIGN.code()
                    } else {
                        acc::CURRENT_PORTION_OF_LONG_TERM_DEBT_UAH.code()
                    };
                    let mut sources = Vec::new();
                    if is_long_term_account(&account) {
                        sources.push(current.to_string());
                    }
                    sources.push(account.clone());
                    for src in sources {
                        if !left.is_positive() {
                            break;
                        }
                        // The credit balance of the account as a positive one.
                        let balance: Carried = gl_net(&read, &c, &src, at.bound)?.negated();
                        if !balance.owed().is_positive() {
                            continue;
                        }
                        let take = left.min_of(balance.owed())?;
                        let uah = balance.book_of(take)?;
                        let mut e = GlEntry::between(
                            engine::typed::Account::parse(&src, &chart)?,
                            engine::typed::Account::parse(target, &chart)?,
                            uah,
                        )
                        .dr_subs(c.subs(&chart, &src))
                        .cr_subs(c.subs(&chart, target))
                        .content(format!(
                            "Перенесення простроченого тіла за договором {} (строк погашення {})",
                            c.title(),
                            // saturate: a debt without a date of its start shows none
                            since.map(kernel::format_date_ua).unwrap_or_default()
                        ));
                        if foreign {
                            e = e.dr_cur(take).cr_cur(take);
                        }
                        out.movements.entry(e);
                        let moved = Carried::new(take, uah);
                        out.movements
                            .movement(debt_movement(&c, DebtPart::Principal, -1, moved));
                        out.movements
                            .movement(debt_movement(&c, DebtPart::Overdue, 1, moved));
                        left = left.checked_sub(take)?;
                    }
                }
            }
            out.diagnostics.push(
                Notice::new(
                    FinanceNotice::LoanOverdue,
                    format!(
                        "Прострочено погашення за договором {}: {} {} з {}",
                        c.title(),
                        format::amount(overdue),
                        c.currency(),
                        // saturate: a debt without a date of its start shows none
                        since.map(kernel::format_date_ua).unwrap_or_default()
                    ),
                )
                .cause("Тіло платежів графіка, строк яких минув, не сплачено; відсотки з дати строку рахуються за ставкою прострочення")
                .link(Link::Report {
                    code: CONTRACTS.into(),
                    params: serde_json::to_value(ContractsLink { org: *org, date })?,
                })
                .into(),
            );
        }
        out.skipped = out.movements.is_empty() && out.diagnostics.is_empty();
        Ok(out)
    }
}
