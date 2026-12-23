//! The chart of accounts of Наказ 291: the built-in chart and its seeder.

mod account;
pub mod chart291;
mod correspondence;
mod correspondence291;
pub mod instruction291;
mod sets;
pub mod subconto;
mod sync;

pub use account::{AnyAccount, ChartAccount, Side, entry};
/// The typed account constants of the chart (`acc::SUPPLIERS` — 631), with the kinds of their
/// analytics in the type, and the entry built from them (`acc::entry`).
pub use chart291 as acc;
pub use sets::AccountSet;

pub use correspondence::{
    CORRESPONDENCE_ALLOWED, CorrespondenceAllowed, typical as typical_correspondence,
};

pub(crate) use sync::sync_chart;
pub use sync::{
    CHART_MATCHES_PROGRAM, CHART_SYNC, ChartMatchesProgram, Difference, account_used, differences,
    reference_revision,
};

use chart291::CHART_291;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::ledger::accounts::Account;

/// The built-in chart of accounts (Наказ 291) as `Account` values.
pub fn chart_291() -> Vec<Account> {
    let codes: Vec<&str> = CHART_291.iter().map(|r| r.0).collect();
    CHART_291
        .iter()
        .map(|(code, name, kind, flags, subconto)| {
            let parent = (1..code.len())
                .rev()
                .filter_map(|n| code.get(..n))
                .find(|p| codes.contains(p))
                .map(str::to_string);
            Account {
                code: code.to_string(),
                name: name.to_string(),
                kind: *kind,
                parent_code: parent,
                quantitative: flags.contains('q'),
                currency: flags.contains('c'),
                off_balance: flags.contains('o'),
                subconto: subconto.iter().map(|s| (*s).to_string()).collect(),
            }
        })
        .collect()
}

/// The standard chart of an application: the built-in chart with the patches of its modules (the
/// point `ChartPatches`; for example, the module of commission trade adds the subconto «Договори»
/// to 283 and 206).
pub fn standard_chart(app: &crate::App) -> Vec<Account> {
    let mut accounts = chart_291();
    if let Some(p) = app.slot::<crate::platform::ledger::accounts::ChartPatches>() {
        p.apply(&mut accounts);
    }
    accounts
}

/// Seeder: loads the Наказ 291 chart with the patches of the modules.
pub(crate) fn seed_chart(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let accounts = standard_chart(ctx.app());
    for account in accounts {
        ctx.upsert_account(&account)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::ledger::accounts::{AccountKind, Chart};

    #[test]
    fn built_in_chart_is_consistent() {
        let list = chart_291();
        let chart = Chart::from_accounts(list.clone());
        let mut seen = std::collections::HashSet::new();
        for a in &list {
            assert!(seen.insert(a.code.clone()), "duplicate {}", a.code);
            assert!(a.subconto.len() <= 3, "{}", a.code);
            if a.code.len() == 3 {
                assert_eq!(a.parent_code.as_deref(), Some(&a.code[..2]), "{}", a.code);
            } else {
                assert_eq!(a.parent_code, None, "{}", a.code);
            }
            if a.code.starts_with('0') && a.code != "00" {
                assert!(a.off_balance, "{} must be off-balance", a.code);
            } else {
                assert!(!a.off_balance, "{}", a.code);
            }
        }
        // Every class 1..9 must be represented.
        for class in 1..=9 {
            assert!(list.iter().any(|a| a.code.starts_with(&class.to_string())));
        }
        assert!(chart.get("00").is_some());
        assert_eq!(chart.get("643").unwrap().kind, AccountKind::Active);
        assert_eq!(chart.get("361").unwrap().kind, AccountKind::ActivePassive);
        assert_eq!(chart.get("681").unwrap().kind, AccountKind::Passive);
        assert!(chart.get("281").unwrap().quantitative);
        assert!(chart.get("312").unwrap().currency);
        assert_eq!(
            chart.get("361").unwrap().subconto,
            vec!["counterparty", "contract"]
        );
        assert_eq!(chart.get("641").unwrap().subconto, vec!["tax"]);
        // The part of the vacation provision is the expense item.
        assert_eq!(
            chart.get("471").unwrap().subconto,
            vec!["term", "expense_item"]
        );
    }

    /// The constants carry the code and the analytics of the chart that seeds the database.
    #[test]
    fn the_constants_are_the_accounts_of_the_chart() {
        let chart = Chart::from_accounts(chart_291());
        assert_eq!(acc::SUPPLIERS.code(), "631");
        assert_eq!(acc::CASH_UAH.code(), "301");
        assert_eq!(acc::RETAINED_EARNINGS.code(), "44");
        assert_eq!(acc::TAX_LIABILITIES.code(), "643");
        let kinds = |code: &str| chart.get(code).unwrap().subconto.clone();
        assert_eq!(acc::SUPPLIERS.kinds(), kinds("631"));
        assert_eq!(acc::TAXES.kinds(), kinds("641"));
        assert_eq!(acc::GOODS_IN_WAREHOUSE.kinds(), kinds("281"));
        assert!(acc::RETAINED_EARNINGS.kinds().len() == 1 && kinds("44") == ["equity_movement"]);
        assert_eq!(acc::OPENING_BALANCES.kinds(), Vec::<String>::new());
        assert_eq!(acc::REQUIRED.len(), chart_291().len());
    }

    /// The required analytics positions in the types are the analytics that the law names for the
    /// account (`engine.entry_required_subconto`, [`required_kinds`]), so the rule never rejects an
    /// entry built from a constant for a blank required subconto.
    ///
    /// [`required_kinds`]: crate::accounting::invariants::required_kinds
    #[test]
    fn the_required_analytics_of_the_types_is_the_rule() {
        use crate::accounting::invariants::required_kinds;
        let chart = Chart::from_accounts(chart_291());
        for (code, required) in acc::REQUIRED {
            let account = chart.get(code).unwrap();
            let typed: Vec<&str> = account
                .subconto
                .iter()
                .zip(required.iter())
                .filter(|(_, r)| **r)
                .map(|(k, _)| k.as_str())
                .collect();
            assert_eq!(typed, required_kinds(&chart, code), "{code}");
        }
    }

    /// An entry side from a constant: the values by position, empty for `None`.
    #[test]
    fn an_entry_of_typed_sides() {
        use crate::platform::typed::Ref;
        use kernel::{Amount, Id};
        let (cp, contract) = (Id::from_u128(1), Id::from_u128(2));
        let tax = Id::from_u128(3);
        let kind = Id::from_u128(4);
        let e = entry(
            acc::TAX_LIABILITIES.with((
                Some(Ref::new(cp)),
                Some(Ref::new(contract)),
                Ref::new(kind),
            )),
            acc::TAXES.with(Some(Ref::new(tax))),
            Amount::from_int(20),
        );
        let by_hand = crate::gl::GlEntry::new(
            acc::TAX_LIABILITIES.code(),
            acc::TAXES.code(),
            Amount::from_int(20),
        )
        .dr_subs([cp, contract, kind])
        .cr_subs([tax]);
        assert_eq!(e, by_hand);
        let e = entry(
            acc::SUPPLIERS.with((Ref::new(cp), None)),
            acc::OPENING_BALANCES.side(),
            Amount::from_int(5),
        );
        assert_eq!(
            e,
            crate::gl::GlEntry::new(
                acc::SUPPLIERS.code(),
                acc::OPENING_BALANCES.code(),
                Amount::from_int(5)
            )
            .dr_subs([cp])
        );
    }

    /// `Account::parse` accepts an account of the database's chart (an organization's sub-account
    /// included), trimmed. It rejects a code the chart does not have and an account whose place in
    /// the tree does not match its code (otherwise «covers» by code would be wrong).
    #[test]
    fn an_account_is_parsed_against_the_chart() {
        use crate::platform::typed::Account as Code;
        let mut list = chart_291();
        let sub = |code: &str, parent: &str| Account {
            code: code.into(),
            name: code.into(),
            kind: AccountKind::Active,
            parent_code: Some(parent.into()),
            quantitative: false,
            currency: false,
            off_balance: false,
            subconto: vec!["counterparty".into()],
        };
        // The organization's sub-account of 361, and two that break the order of the codes.
        list.push(sub("3611", "361"));
        list.push(sub("3612", "36")); // under 36 while 361 begins its code
        list.push(sub("9991", "36")); // under 36 with a code of its own
        let chart = Chart::from_accounts(list);
        let ok = Code::parse(" 3611 ", &chart).unwrap();
        assert_eq!(ok, "3611");
        assert!(acc::DOMESTIC_CUSTOMERS.covers(&ok) && acc::CUSTOMERS.covers(&ok));
        assert!(!acc::FOREIGN_CUSTOMERS.covers(&ok));
        assert_eq!(
            Code::parse("631", &chart).unwrap(),
            acc::SUPPLIERS.account()
        );
        let err = |code: &str| Code::parse(code, &chart).unwrap_err().to_string();
        assert!(
            err("999").contains("відсутній у плані рахунків"),
            "{}",
            err("999")
        );
        assert!(
            err("3612").contains("не є його субрахунком"),
            "{}",
            err("3612")
        );
        assert!(
            err("9991").contains("не починається з коду"),
            "{}",
            err("9991")
        );
        // For every account `parse` accepts, `covers` follows the chart tree.
        for a in chart.all() {
            let Ok(code) = Code::parse(&a.code, &chart) else {
                continue;
            };
            for b in chart_291() {
                let by_code = AnyAccountOf(&b.code).covers(&code);
                assert_eq!(
                    by_code,
                    chart.is_under(&a.code, &b.code),
                    "{} {}",
                    a.code,
                    b.code
                );
            }
        }
    }

    /// The code of an account of the chart as a set of one (the test of `covers` by code).
    struct AnyAccountOf<'a>(&'a str);
    impl AnyAccountOf<'_> {
        fn covers(&self, a: &crate::platform::typed::Account) -> bool {
            a.code().starts_with(self.0)
        }
    }

    /// The analytics of an entry read back typed: the values a side was built with, `None` on
    /// another account or a required position left empty.
    #[test]
    fn the_analytics_of_an_entry_read_typed() {
        use crate::platform::typed::Ref;
        use kernel::{Amount, Id};
        let (cp, contract, item) = (Id::from_u128(1), Id::from_u128(2), Id::from_u128(3));
        let e = entry(
            acc::SUPPLIERS.with((Ref::new(cp), Some(Ref::new(contract)))),
            acc::REVENUE_GOODS.with(Some(Ref::new(item))),
            Amount::from_int(7),
        );
        let (c, k) = acc::SUPPLIERS.dr_analytics(&e).unwrap().unwrap();
        assert_eq!((c.id(), k.map(|r| r.id())), (cp, Some(contract)));
        assert_eq!(
            acc::REVENUE_GOODS
                .cr_analytics(&e)
                .unwrap()
                .unwrap()
                .map(|r| r.id()),
            Some(item)
        );
        // 631 is not the credit; 702 is not the debit
        assert!(acc::SUPPLIERS.cr_analytics(&e).unwrap().is_none());
        assert!(acc::REVENUE_GOODS.dr_analytics(&e).unwrap().is_none());
        // A sub-account of 63 is covered, and the constant of 63 reads its analytics.
        assert!(acc::SUPPLIERS_GROUP.dr_analytics(&e).unwrap().is_some());
        // A required counterparty left empty is no value of the type.
        let blank = crate::gl::GlEntry::between(
            acc::SUPPLIERS.account(),
            acc::REVENUE_GOODS.account(),
            Amount::from_int(1),
        );
        assert!(acc::SUPPLIERS.dr_analytics(&blank).unwrap().is_none());
        assert_eq!(acc::REVENUE_GOODS.cr_analytics(&blank).unwrap(), Some(None));
        // A stored value that is not an id means damaged books: an error, not «no value».
        let damaged = blank.clone().dr_subs(["x"]);
        assert!(acc::SUPPLIERS.dr_analytics(&damaged).is_err());
    }

    /// A side on an account read from data puts the values at the positions of their kinds.
    #[test]
    fn a_side_by_kind_on_an_account_of_data() {
        use crate::platform::typed::Account as Code;
        let chart = Chart::from_accounts(chart_291());
        let stock = Code::parse("201", &chart).unwrap();
        let side = Side::by_kind(
            &chart,
            &stock,
            &[("warehouse", "W"), ("item", "I"), ("division", "D")],
        );
        assert_eq!(side.account(), &stock);
        assert_eq!(side.subs(), &[Some("I".into()), Some("W".into()), None]);
        let e = entry(
            side,
            acc::OPENING_BALANCES.side(),
            kernel::Amount::from_int(3),
        );
        assert_eq!((e.dr.as_str(), e.cr.as_str()), ("201", "00"));
    }

    #[test]
    fn tree_navigation() {
        let chart = Chart::from_accounts(chart_291());
        assert!(!chart.is_leaf("36"));
        assert!(chart.is_leaf("361"));
        assert!(chart.is_leaf("92"));
        let leaves: Vec<_> = chart.leaves("36").iter().map(|a| a.code.clone()).collect();
        assert_eq!(leaves, vec!["361", "362", "363"]);
        let sub: Vec<_> = chart.subtree("44").iter().map(|a| a.code.clone()).collect();
        assert_eq!(sub, vec!["44", "441", "442", "443"]);
        assert_eq!(chart.top_level("361"), "36");
        assert_eq!(chart.top_level("92"), "92");
        assert!(chart.is_under("361", "36"));
        assert!(!chart.is_under("361", "37"));
        assert!(chart.is_under("36", "36"));
        assert_eq!(chart.leaves("92").len(), 1);
        assert!(chart.require("999").is_err());
        assert_eq!(
            chart.get("361").unwrap().subconto_index("contract"),
            Some(1)
        );
        assert!(chart.roots().iter().all(|a| a.code.len() == 2));
    }
}
