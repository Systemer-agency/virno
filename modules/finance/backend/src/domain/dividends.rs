//! The pure rules of dividends: which payments settle which accrued dividends ([`allocate`]) and
//! the years that the exemption of пп. 170.5.5 ПКУ looks at ([`exemption_years`]).
//!
//! **The payments.** A participant is paid what is left after the ПДФО and the military levy
//! withheld at the accrual (пп. 170.5.4 ПКУ: «остаточно оподатковуються податковим агентом під час
//! їх нарахування»). The 4ДФ of the month of a payment shows the dividends paid before the taxes
//! (графа 3) and the taxes that fall on them (графи 4, 5; Порядок № 4 розд. II п. 4 пп. 2, practice
//! of ДПС, (unverified)). For a resident of Дія Сіті on the special conditions, the tax on
//! withdrawn capital is due on the date of the payment, from the dividends paid before the taxes
//! (пп. 135.2.1.1, 137.10.4.1, 170.5.4 ПКУ). The payments of a participant settle his accrued
//! dividends in the order of the decisions (FIFO). The part of a payment takes the same share of
//! the gross dividends and of each tax as of the net amount, and the last payment of a decision
//! takes the remainder (no kopeck drifts).

use std::collections::{BTreeMap, VecDeque};

use kernel::{Amount, Date, Id};

/// The accepted reading (ІПК ГУ ДПС у м. Києві від 12.03.2026 № 1425 за переказом, (unverified)):
/// the «два календарні роки поспіль» of пп. 170.5.5 ПКУ are full calendar years in the status of a
/// payer on the special conditions, so the years before the transition are not counted. `false`
/// means any two calendar years without payments of dividends before the year of the accrual.
pub const FULL_YEARS_IN_SPECIAL_STATUS: bool = true;

/// The two calendar years before the year of the accrual that пп. 170.5.5 ПКУ looks at («не
/// здійснювалася виплата дивідендів … протягом двох календарних років поспіль»):
/// `(year − 2, year − 1)`.
pub fn exemption_years(accrual_year: i32) -> (i32, i32) {
    (accrual_year - 2, accrual_year - 1)
}

/// Accrued dividends of one participant by one decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub doc: Id,
    pub date: Date,
    pub counterparty: String,
    /// The dividends accrued (Дт 443 Кт 671).
    pub amount: Amount,
    /// The ПДФО and the military levy withheld (Дт 671 Кт 641 / 642).
    pub pdfo: Amount,
    pub military_levy: Amount,
}

impl Line {
    /// What is paid in money: the dividends less the taxes withheld.
    pub fn net(&self) -> Amount {
        self.amount - self.pdfo - self.military_levy
    }
}

/// A dividend payment (Дт 671 Кт 30 / 31) to a participant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pay {
    pub payment: Id,
    pub date: Date,
    pub counterparty: Option<String>,
    pub net: Amount,
}

/// The part of a payment that settles the dividends of one decision. `doc: None` is a payment above
/// the dividends of the documents, or without a participant: its gross is its amount.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portion {
    pub payment: Id,
    pub date: Date,
    pub counterparty: Option<String>,
    pub doc: Option<Id>,
    pub net: Amount,
    pub gross: Amount,
    pub pdfo: Amount,
    pub military_levy: Amount,
}

/// What of a line is still unpaid.
struct Open {
    line: Line,
    net_left: Amount,
    gross_left: Amount,
    pdfo_left: Amount,
    ml_left: Amount,
}

/// Settles the payments (in date order) against the lines of the same participant (in date
/// order), FIFO.
pub fn allocate(lines: &[Line], pays: &[Pay]) -> Vec<Portion> {
    let mut open: BTreeMap<String, VecDeque<Open>> = BTreeMap::new();
    let mut sorted: Vec<&Line> = lines.iter().collect();
    sorted.sort_by_key(|l| l.date);
    for l in sorted {
        if !l.net().is_positive() {
            continue;
        }
        open.entry(l.counterparty.clone())
            .or_default()
            .push_back(Open {
                line: l.clone(),
                net_left: l.net(),
                gross_left: l.amount,
                pdfo_left: l.pdfo,
                ml_left: l.military_levy,
            });
    }
    let mut pays: Vec<&Pay> = pays.iter().collect();
    pays.sort_by_key(|p| p.date);
    let mut out = Vec::new();
    for p in pays {
        let mut left = p.net;
        if let Some(cp) = &p.counterparty
            && let Some(queue) = open.get_mut(cp)
        {
            while left.is_positive() {
                let Some(o) = queue.front_mut() else { break };
                let take = left.min_of(o.net_left);
                let full = take == o.net_left;
                let share = |total: Amount, rest: Amount| -> Amount {
                    if full {
                        rest
                    } else {
                        Amount::new(take.decimal() * total.decimal() / o.line.net().decimal())
                    }
                };
                let gross = share(o.line.amount, o.gross_left);
                let pdfo = share(o.line.pdfo, o.pdfo_left);
                let ml = share(o.line.military_levy, o.ml_left);
                out.push(Portion {
                    payment: p.payment,
                    date: p.date,
                    counterparty: Some(cp.clone()),
                    doc: Some(o.line.doc),
                    net: take,
                    gross,
                    pdfo,
                    military_levy: ml,
                });
                o.net_left -= take;
                o.gross_left -= gross;
                o.pdfo_left -= pdfo;
                o.ml_left -= ml;
                left -= take;
                if full {
                    queue.pop_front();
                }
            }
        }
        if left.is_positive() {
            out.push(Portion {
                payment: p.payment,
                date: p.date,
                counterparty: p.counterparty.clone(),
                doc: None,
                net: left,
                gross: left,
                pdfo: Amount::ZERO,
                military_levy: Amount::ZERO,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn a_payment_in_two_halves_takes_the_remainder_last() {
        let doc = Id::from_u128(1);
        // 300 000,00 − 15 000,00 − 15 000,00 = 270 000,00 to pay
        let lines = [Line {
            doc,
            date: d("2026-12-15"),
            counterparty: "a".into(),
            amount: a("300000"),
            pdfo: a("15000"),
            military_levy: a("15000"),
        }];
        let pays = [
            Pay {
                payment: Id::from_u128(2),
                date: d("2027-01-11"),
                counterparty: Some("a".into()),
                net: a("100000"),
            },
            Pay {
                payment: Id::from_u128(3),
                date: d("2027-02-20"),
                counterparty: Some("a".into()),
                net: a("170000"),
            },
        ];
        let p = allocate(&lines, &pays);
        // 100 000 × 300 000 / 270 000 = 111 111,111… → 111 111,11; taxes 5 555,555… → 5 555,56
        assert_eq!(p[0].gross, a("111111.11"));
        assert_eq!(p[0].pdfo, a("5555.56"));
        // The remainder: 300 000 − 111 111,11 = 188 888,89; 15 000 − 5 555,56 = 9 444,44.
        assert_eq!(p[1].gross, a("188888.89"));
        assert_eq!(p[1].pdfo, a("9444.44"));
        assert_eq!(p[1].military_levy, a("9444.44"));
    }

    #[test]
    fn a_payment_above_the_documents_is_gross() {
        let p = allocate(
            &[],
            &[Pay {
                payment: Id::from_u128(2),
                date: d("2027-01-11"),
                counterparty: None,
                net: a("1000"),
            }],
        );
        assert_eq!((p[0].gross, p[0].doc), (a("1000"), None));
    }

    #[test]
    fn the_years_of_170_5_5() {
        assert_eq!(exemption_years(2027), (2025, 2026));
    }
}
