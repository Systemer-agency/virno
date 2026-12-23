//! Property tests of the pure rules of the income book.

use kernel::Amount;
use mod_fop::domain::income_split::{Flow, SplitRules, YearState, income_parts, split_by_limit};
use mod_fop::model::status::RateClass;
use mod_fop::registers::fop_income::IncomeKind;
use proptest::prelude::*;

fn amount() -> impl Strategy<Value = Amount> {
    (1i64..500_000_000).prop_map(Amount::from_scaled)
}

proptest! {
    /// The parts of a split always add up to the receipt, and the part within the limit never
    /// takes the cumulative income over the limit (п. 293.4 ПКУ).
    #[test]
    fn split_keeps_the_amount_and_the_limit(cum in 0i64..200_000_000_000, a in amount(), limit in 1i64..200_000_000_000) {
        let (cum, limit) = (Amount::from_scaled(cum), Amount::from_scaled(limit));
        let (within, excess) = split_by_limit(cum, a, limit);
        prop_assert_eq!(within + excess, a);
        prop_assert!(!within.is_negative() && !excess.is_negative());
        if within.is_positive() {
            prop_assert!(cum + within <= limit);
        }
        if excess.is_positive() {
            prop_assert!(cum + within >= limit);
        }
    }

    /// For a sequence of receipts, the income taxed at 15 % equals the cumulative income over the
    /// limit, and the rest is taxed at the group rate; the VAT parts add up to the VAT of each
    /// receipt.
    #[test]
    fn receipts_over_the_limit_are_taxed_at_15(receipts in prop::collection::vec((amount(), 0i64..10_000), 1..30), limit in 1i64..10_000_000_000) {
        let limit = Amount::from_scaled(limit);
        let mut st = YearState::default();
        let (mut at15, mut total) = (Amount::ZERO, Amount::ZERO);
        for (net, vat) in receipts {
            let vat = Amount::from_scaled(vat);
            let parts = income_parts(&mut st, SplitRules { class: RateClass::R5, limit: Some(limit), legal: false }, Flow { kind: IncomeKind::Sale, refund: false, net, vat, counterparty: None, kved: None });
            let sum: Amount = parts.iter().fold(Amount::ZERO, |s, p| s + p.amount);
            let vsum: Amount = parts.iter().fold(Amount::ZERO, |s, p| s + p.vat);
            prop_assert_eq!(sum, net);
            prop_assert_eq!(vsum, vat);
            for p in &parts {
                prop_assert_eq!(p.gross, p.amount + p.vat);
                if p.class == Some(RateClass::R15) {
                    at15 += p.amount;
                }
            }
            total += net;
        }
        prop_assert_eq!(st.cum, total);
        prop_assert_eq!(at15, (total - limit).max_of(Amount::ZERO));
    }
}
