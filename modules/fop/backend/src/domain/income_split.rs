//! How an income or a refund is divided into parts in the income book by the status and the limit.
//! The part of a receipt over the group's limit goes to the excess rate: 15 % for a FOP (п. 293.4
//! ПКУ), the double rate for a legal entity (п. 293.5 ПКУ). A refund reduces the income in the
//! class of the latest receipt (`fop.refundAfterExcess`, one value). The code is pure; the
//! calculator `fop.income` writes the parts.

use engine::kinds::{Counterparty, Kved};
use engine::prelude::*;
use engine::typed::Ref;
use kernel::Rounding;

use crate::model::status::RateClass;
use crate::registers::fop_income::IncomeKind;

/// One record to write to `fop.income`.
#[derive(Debug, Clone, PartialEq)]
pub struct IncomePart {
    pub kind: IncomeKind,
    pub class: Option<RateClass>,
    /// +1 receipt (income), −1 expense (refund).
    pub sign: i8,
    pub amount: Amount,
    pub gross: Amount,
    pub vat: Amount,
    pub counterparty: Option<Ref<Counterparty>>,
    pub kved: Option<Ref<Kved>>,
}

/// Running state of the year: cumulative income for the limit and the class of the latest
/// income.
#[derive(Debug, Clone, Default)]
pub struct YearState {
    pub year: i32,
    pub cum: Amount,
    pub last_class: Option<RateClass>,
}

/// Splits an amount by the limit: `(within, excess)`.
pub fn split_by_limit(cum_before: Amount, amount: Amount, limit: Amount) -> (Amount, Amount) {
    if cum_before >= limit {
        return (Amount::ZERO, amount);
    }
    if cum_before + amount <= limit {
        return (amount, Amount::ZERO);
    }
    let within = limit - cum_before;
    (within, amount - within)
}

/// The VAT of `part` of a net amount `net` with the VAT `vat`: `vat × part / net`, rounded once
/// to the kopeck (0 for a zero net amount).
pub fn vat_part(vat: Amount, part: Amount, net: Amount) -> Amount {
    (vat.exact() * part.exact())
        .checked_div(net.exact())
        // saturate: a zero total splits no VAT
        .map_or(Amount::ZERO, |v| v.round(Rounding::Kopeck))
}

/// The rules an income is split by: the class of the status, the limit of the group, whether
/// the payer is a legal entity (the double rate of п. 293.5 ПКУ over the limit).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitRules {
    pub class: RateClass,
    pub limit: Option<Amount>,
    pub legal: bool,
}

/// One income to split: a receipt or (`refund`) a refund, net of VAT.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flow {
    pub kind: IncomeKind,
    pub refund: bool,
    pub net: Amount,
    pub vat: Amount,
    pub counterparty: Option<Ref<Counterparty>>,
    pub kved: Option<Ref<Kved>>,
}

/// The parts of an income or refund under the status and the limit.
pub fn income_parts(state: &mut YearState, rules: SplitRules, flow: Flow) -> Vec<IncomePart> {
    let SplitRules {
        class,
        limit,
        legal,
    } = rules;
    let Flow {
        kind,
        refund,
        net,
        vat,
        counterparty,
        kved,
    } = flow;
    let part = |k: IncomeKind, c: RateClass, sign: i8, amount: Amount, vat: Amount| IncomePart {
        kind: k,
        class: Some(c),
        sign,
        amount,
        gross: amount + vat,
        vat,
        counterparty,
        kved,
    };
    // Under п. 9 підрозд. 8 розд. XX ПКУ the income of a month of the 2 % regime is taxed by the
    // month and does not count toward the annual limit (пп. 9-1.4.1), so it is neither split nor
    // added up.
    if class == RateClass::R2 {
        return if refund {
            vec![part(IncomeKind::Refund, class, -1, net, vat)]
        } else {
            vec![part(kind, class, 1, net, vat)]
        };
    }
    if refund {
        // A refund reduces the income of the class of the latest receipt: the excess of the period
        // is reduced first (ПКУ пп. 3 п. 293.8: 15 % «до суми перевищення»; пп. 5 п. 292.11: a
        // refunded advance is no income). There is no variant that reduces the normal class.
        // saturate: with no receipt before it in the year, a refund takes its own class
        let c = state.last_class.unwrap_or(class);
        state.cum -= net;
        return vec![part(IncomeKind::Refund, c, -1, net, vat)];
    }
    let mut out = Vec::new();
    match limit {
        Some(limit) if !class.is_excess() => {
            // Under п. 293.4 ПКУ a ФОП pays 15 % on the excess; under п. 293.5 ПКУ a legal entity
            // pays the double rate of п. 293.3.
            let over = class.excess_for(legal);
            let (within, excess) = split_by_limit(state.cum, net, limit);
            let vat_within = vat_part(vat, within, net);
            if !within.is_zero() {
                out.push(part(kind, class, 1, within, vat_within));
                state.last_class = Some(class);
            }
            if !excess.is_zero() {
                out.push(part(kind, over, 1, excess, vat - vat_within));
                state.last_class = Some(over);
            }
        }
        _ => {
            out.push(part(kind, class, 1, net, vat));
            state.last_class = Some(class);
        }
    }
    state.cum += net;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn limit_split_follows_section_7_4() {
        // FOP-3: 9 900 000,00 before, 300 000,00 received, limit 10 091 049,00
        let (w, e) = split_by_limit(a("9900000"), a("300000"), a("10091049"));
        assert_eq!((w, e), (a("191049.00"), a("108951.00")));
        // After the limit everything is 15 %.
        assert_eq!(
            split_by_limit(a("10200000"), a("20000"), a("10091049")),
            (Amount::ZERO, a("20000"))
        );
        // within the limit
        assert_eq!(
            split_by_limit(a("0"), a("45000"), a("10091049")),
            (a("45000"), Amount::ZERO)
        );
    }

    #[test]
    fn refund_reduces_the_class_of_the_latest_income() {
        let mut st = YearState::default();
        let limit = Some(a("100"));
        let p = income_parts(
            &mut st,
            SplitRules {
                class: RateClass::R5,
                limit,
                legal: false,
            },
            Flow {
                kind: IncomeKind::Sale,
                refund: false,
                net: a("150"),
                vat: Amount::ZERO,
                counterparty: None,
                kved: None,
            },
        );
        assert_eq!(p.len(), 2);
        assert_eq!(p[1].class, Some(RateClass::R15));
        let r = income_parts(
            &mut st,
            SplitRules {
                class: RateClass::R5,
                limit,
                legal: false,
            },
            Flow {
                kind: IncomeKind::Refund,
                refund: true,
                net: a("20"),
                vat: Amount::ZERO,
                counterparty: None,
                kved: None,
            },
        );
        assert_eq!(r[0].class, Some(RateClass::R15));
        assert_eq!(st.cum, a("130"));
    }

    /// п. 293.5 ПКУ: the excess of a legal entity is taxed at the double rate of its class.
    #[test]
    fn excess_of_a_legal_entity_is_the_double_rate() {
        for (normal, double) in [
            (RateClass::R5, RateClass::Double5),
            (RateClass::R3, RateClass::Double3),
        ] {
            let mut st = YearState::default();
            let p = income_parts(
                &mut st,
                SplitRules {
                    class: normal,
                    limit: Some(a("100")),
                    legal: true,
                },
                Flow {
                    kind: IncomeKind::Sale,
                    refund: false,
                    net: a("150"),
                    vat: Amount::ZERO,
                    counterparty: None,
                    kved: None,
                },
            );
            assert_eq!(p[0].class, Some(normal));
            assert_eq!(p[1].class, Some(double));
            assert_eq!(p[1].amount, a("50"));
        }
        assert_eq!(RateClass::R5.excess_for(false), RateClass::R15);
        assert!(RateClass::Double3.is_excess());
    }
}
