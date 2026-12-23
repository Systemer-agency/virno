//! `closing.doubtful_reserve_within_receivable` (template Т4 `Bounded`): a debtor's reserve for
//! doubtful debts (Кт 38 by counterparty) is not larger than that debtor's receivable, which is the
//! bills received (34), the trade receivable (36) and the other receivables (37) together. Under
//! НП(С)БО 10 п. 7 a current receivable that is a financial asset is shown at its net realizable
//! value, that is, less the reserve, and under п. 8 the reserve is the doubtful part of the
//! receivable. So a reserve above the receivable has nothing to reduce. The articles of the reserve
//! (the second analytics of 38) are not compared one by one: a bad debt written off against the
//! reserve without an article still comes out of the same debtor's reserve. A reserve kept without
//! a debtor (the coefficient of doubtfulness for a group, П(С)БО 10 п. 8) is compared with the
//! whole receivable.
//!
//! The core rule `engine.contra_not_exceeding_base` compares 38 with 36 only; a reserve for another
//! receivable (377, a debtor that is not a customer) is legal and is covered here. The rule is
//! evaluated at the end of the checked date range and is a warning of the full check (`In·Warn`,
//! the catalogue's target): the closing step `closing.doubtful_debts_reserve` itself keeps the
//! reserve within the assessed debt.

use engine::acc;
use engine::invariants::templates::bounded::{Scope, area_end};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded, Unkeyed};
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::Kind;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::SINCE;
use crate::domain::format::money;

/// Code of the rule.
pub const CODE: &str = "closing.doubtful_reserve_within_receivable";

fn message(b: &BoundBreach<'_>) -> String {
    let debtor = b
        .key
        .first()
        .filter(|k| !k.value.is_empty())
        .map_or_else(|| "без контрагента".to_string(), |k| k.name.clone());
    format!(
        "Резерв сумнівних боргів (38) за дебітором {debtor} {} більший за його дебіторську заборгованість (34, 36, 37) {} на {}",
        money(Amount::new(b.subject.decimal())),
        money(Amount::new(b.limit.decimal())),
        money(Amount::new(b.excess.decimal()))
    )
}

fn link(b: &BoundBreach<'_>) -> Link {
    match b.scope {
        Scope::Moment { org, area, .. } => crate::closing::links::account_card(
            org,
            area.from,
            area.to,
            acc::DOUBTFUL_DEBTS_PROVISION.code(),
        ),
        Scope::Document { doc } => Link::Document { id: doc.id },
    }
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "НП(С)БО 10 «Дебіторська заборгованість»",
        "п. 7, 8",
        2020,
        11,
        3,
    ))
    .also(Basis::verified("Інструкція № 291", "рах. 38", 2025, 12, 23))
    .area("closing")
    .level(Level::L3)
    .gate(Gate::Integrity)
    .outcome(Outcome::Warn)
    .since(SINCE)
    .cost(Cost::PerOrgPeriod)
    .legal_paths(&[engine::closing::MONTH_CLOSING, "manual_operation"])
}

/// The rule declaration (see the module documentation).
pub const DOUBTFUL_RESERVE_WITHIN_RECEIVABLE: Bounded = Bounded::state(
    CODE,
    "Резерв сумнівних боргів за дебітором не більший за його дебіторську заборгованість",
    "НП(С)БО 10 п. 7 (поточна дебіторська заборгованість, яка є фінансовим активом, — за чистою реалізаційною вартістю), п. 8 (резерв — сумнівна частина заборгованості); Інструкція № 291 рах. 38",
    area_end,
)
.bounds(&[Bound::at_most(
    Aggregate::credit(&[acc::DOUBTFUL_DEBTS_PROVISION.code()]).by(&[Counterparty::CODE]),
    Aggregate::debit(&[
        acc::SHORT_TERM_BILLS_RECEIVED.code(),
        acc::CUSTOMERS.code(),
        acc::OTHER_DEBTORS_GROUP.code(),
    ])
    .by(&[Counterparty::CODE]),
)
.unkeyed(Unkeyed::AgainstTotal)
.named(acc::DOUBTFUL_DEBTS_PROVISION.code(), "34, 36, 37")])
.message(message)
.cause("Резерв сумнівних боргів зменшує дебіторську заборгованість дебітора до чистої реалізаційної вартості й не може бути більшим за неї")
.fix("Перевірте списання безнадійної заборгованості за рахунок резерву (Дт 38 Кт 36) і перегляд резерву на дату балансу: надлишок резерву відновлюється (Дт 38 Кт 719)")
.link(link)
.meta(meta);
