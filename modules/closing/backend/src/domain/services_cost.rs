//! What part of the costs on 23 goes to the cost of the services provided (903) in a month: the
//! rules of the step `closing.services_cost` without `ctx`.
//!
//! There is one order for the three cases:
//! 1. what a posted inventory count keeps on 23 for an object (or for the pool «без об'єкта») stays
//!    there, even if it is 0,00; a count may instead write off the whole work in progress of an
//!    object ([`WipWriteOff`]: the contract completed (НП(С)БО 16 п. 7) or the recovery not
//!    probable (НП(С)БО 15 п. 14));
//! 2. an object of costs (a service or a project): in a month without its revenue, its costs stay
//!    on 23 (НП(С)БО 9 п. 6); with revenue, the share of the costs from the start equals the share
//!    of the revenue from the start in the price of the contract, less what is already on 903,
//!    cumulatively; once the whole price is recognized, the share is 1, also for the costs that
//!    come later; for a contract without a price (or several contracts behind one object), it is
//!    the whole remainder, with a warning;
//! 3. the pool «без об'єкта»: by the policy option `closing.unassignedServiceCosts`.

use engine::ports::WipWriteOff;
use kernel::{Amount, Exact, Rounding};

use crate::model::policy::UnassignedServiceCosts;

/// What an object's revenue tells about its contract.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ContractTerms {
    /// One contract with its price without VAT.
    Priced(Amount),
    /// One contract without a price, or no contract on the revenue.
    WithoutPrice,
    /// The revenue of one object comes from several contracts (the fallback key «Номенклатура»
    /// cannot tell their costs apart).
    Several,
}

/// A posted work-in-progress count of an object or of the pool.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Counted {
    /// What stays on 23.
    pub amount: Amount,
    pub write_off: Option<WipWriteOff>,
}

/// What the ledger shows for an object of costs in the month being closed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectFacts {
    /// The object's balance on 23 at the end of the month.
    pub balance: Amount,
    /// The object's revenue in the month (70x, without VAT).
    pub revenue_month: Amount,
    /// The object's revenue from the start, including the month.
    pub revenue_to_date: Amount,
    /// The debit turnover of 23 of the object from the start.
    pub costs_to_date: Amount,
    /// What went from 23 to 903 for the object from the start, before this step.
    pub written_to_date: Amount,
    pub terms: ContractTerms,
    pub count: Option<Counted>,
    /// The object is a product: an output from 23 to 25, 26 or an item of the kind «Готова
    /// продукція»: its work in progress is not the cost of a service.
    pub product: bool,
}

/// Why the step writes off (or keeps) what it does for an object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ObjectWhy {
    /// A count writes off the whole work in progress.
    CountWritesOff(WipWriteOff),
    /// A count fixes what stays; in a month with revenue, the rest goes to 903.
    CountKeeps,
    /// The whole price is recognized: share 1.
    WholeShare,
    /// The recognized revenue's share of the price (below 1).
    Share(Exact),
    /// Revenue in the month, the contract has no price: the whole remainder.
    WithoutPrice,
    /// Revenue in the month from several contracts: the whole remainder.
    SeveralContracts,
    /// The object has no revenue in the month or before: the work in progress.
    NoRevenue,
    /// No revenue in the month, but some earlier: costs after the revenue.
    AfterEarlierRevenue,
    /// The object is a product: kept, the step warns (temporary).
    Product,
}

/// The amount the step writes off for an object (0 means it keeps the costs) and why.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Decision<W> {
    pub write_off: Amount,
    pub why: W,
}

fn clamp(amount: Amount, balance: Amount) -> Amount {
    amount.max_of(Amount::ZERO).min_of(balance)
}

/// The rule for an object of costs.
pub fn object_decision(f: &ObjectFacts) -> Decision<ObjectWhy> {
    let balance = f.balance.max_of(Amount::ZERO);
    let decide = |write_off: Amount, why| Decision {
        write_off: clamp(write_off, balance),
        why,
    };
    if let Some(Counted {
        write_off: Some(reason),
        ..
    }) = f.count
    {
        return decide(balance, ObjectWhy::CountWritesOff(reason));
    }
    if f.product {
        return decide(Amount::ZERO, ObjectWhy::Product);
    }
    let kept = f.count.map(|c| c.amount);
    let whole_price = match f.terms {
        ContractTerms::Priced(price) => price.is_positive() && f.revenue_to_date >= price,
        ContractTerms::WithoutPrice | ContractTerms::Several => false,
    };
    if !f.revenue_month.is_positive() {
        if whole_price {
            // НП(С)БО 16 п. 7: the costs after the whole price is recognized belong to it
            let kept = match kept {
                Some(k) => k,
                None => Amount::ZERO,
            };
            return decide(balance - kept, ObjectWhy::WholeShare);
        }
        let why = if f.revenue_to_date.is_positive() {
            ObjectWhy::AfterEarlierRevenue
        } else {
            ObjectWhy::NoRevenue
        };
        return decide(Amount::ZERO, why);
    }
    if let Some(kept) = kept {
        return decide(balance - kept, ObjectWhy::CountKeeps);
    }
    match f.terms {
        ContractTerms::Priced(price) if price.is_positive() => {
            if whole_price {
                return decide(f.costs_to_date - f.written_to_date, ObjectWhy::WholeShare);
            }
            let share = match Exact::from(f.revenue_to_date).checked_div(Exact::from(price)) {
                Some(s) => s,
                None => Exact::ZERO,
            };
            let target = f.costs_to_date.pro_rata(share, Rounding::Kopeck) - f.written_to_date;
            decide(target, ObjectWhy::Share(share))
        }
        ContractTerms::Priced(_) | ContractTerms::WithoutPrice => {
            decide(balance, ObjectWhy::WithoutPrice)
        }
        ContractTerms::Several => decide(balance, ObjectWhy::SeveralContracts),
    }
}

/// Why the step writes off (or keeps) what it does for the pool «без об'єкта».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoolWhy {
    CountWritesOff(WipWriteOff),
    /// EXPENSE_WITH_REVENUE in a month with revenue from services: the rest above the count.
    WithRevenue,
    /// EXPENSE_WITH_REVENUE in a month without revenue from services: kept.
    NoRevenue,
    /// KEEP_AS_WIP: kept.
    KeptByPolicy,
    /// EXPENSE_WITH_REVENUE, but the organization outputs products from 23 (Кт 23 Дт 25, 26): what
    /// is on 23 without an object may be the work in progress of the products, so it is kept, with
    /// a warning (the default never writes off the work in progress of products; the mixed case is
    /// an open reading).
    ProductOutput,
}

/// What the organization did in the month, for the pool «без об'єкта»: earned a revenue of the
/// services, output products from 23.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthActivity {
    pub service_revenue: bool,
    pub product_output: bool,
}

/// The rule for the pool «без об'єкта».
pub fn pool_decision(
    balance: Amount,
    month: MonthActivity,
    count: Option<Counted>,
    mode: UnassignedServiceCosts,
) -> Decision<PoolWhy> {
    let balance = balance.max_of(Amount::ZERO);
    let decide = |write_off: Amount, why| Decision {
        write_off: clamp(write_off, balance),
        why,
    };
    if let Some(Counted {
        write_off: Some(reason),
        ..
    }) = count
    {
        return decide(balance, PoolWhy::CountWritesOff(reason));
    }
    match mode {
        UnassignedServiceCosts::KeepAsWip => decide(Amount::ZERO, PoolWhy::KeptByPolicy),
        UnassignedServiceCosts::ExpenseWithRevenue if !month.service_revenue => {
            decide(Amount::ZERO, PoolWhy::NoRevenue)
        }
        UnassignedServiceCosts::ExpenseWithRevenue if month.product_output => {
            decide(Amount::ZERO, PoolWhy::ProductOutput)
        }
        UnassignedServiceCosts::ExpenseWithRevenue => {
            let kept = match count {
                Some(c) => c.amount,
                None => Amount::ZERO,
            };
            decide(balance - kept, PoolWhy::WithRevenue)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn facts(balance: &str, month: &str, to_date: &str, costs: &str, written: &str) -> ObjectFacts {
        ObjectFacts {
            balance: a(balance),
            revenue_month: a(month),
            revenue_to_date: a(to_date),
            costs_to_date: a(costs),
            written_to_date: a(written),
            terms: ContractTerms::Priced(a("900000")),
            count: None,
            product: false,
        }
    }

    #[test]
    fn the_stages_are_written_off_cumulatively() {
        // 420 000 × 300 000 / 900 000 = 140 000
        let jan = object_decision(&facts("420000", "300000", "300000", "420000", "0"));
        assert_eq!(jan.write_off, a("140000"));
        assert!(matches!(jan.why, ObjectWhy::Share(_)));
        // 540 000 × 600 000 / 900 000 − 140 000 = 220 000
        let feb = object_decision(&facts("400000", "300000", "600000", "540000", "140000"));
        assert_eq!(feb.write_off, a("220000"));
        // 630 000 × 1 − 360 000 = 270 000: the remainder
        let mar = object_decision(&facts("270000", "300000", "900000", "630000", "360000"));
        assert_eq!(mar.write_off, a("270000"));
        assert_eq!(mar.why, ObjectWhy::WholeShare);
    }

    #[test]
    fn a_count_has_the_priority_also_at_zero() {
        let mut f = facts("420000", "300000", "300000", "420000", "0");
        f.count = Some(Counted {
            amount: Amount::ZERO,
            write_off: None,
        });
        assert_eq!(object_decision(&f).write_off, a("420000"));
        f.count = Some(Counted {
            amount: a("40000"),
            write_off: None,
        });
        assert_eq!(object_decision(&f).write_off, a("380000"));
    }

    #[test]
    fn without_revenue_the_costs_stay() {
        let f = facts("150000", "0", "0", "150000", "0");
        assert_eq!(
            object_decision(&f),
            Decision {
                write_off: Amount::ZERO,
                why: ObjectWhy::NoRevenue
            }
        );
        let mut later = facts("20000", "0", "150000", "120000", "100000");
        later.terms = ContractTerms::WithoutPrice;
        assert_eq!(object_decision(&later).why, ObjectWhy::AfterEarlierRevenue);
        assert_eq!(object_decision(&later).write_off, Amount::ZERO);
    }

    #[test]
    fn after_the_whole_price_later_costs_go_to_903() {
        let mut f = facts("10000", "0", "80000", "60000", "50000");
        f.terms = ContractTerms::Priced(a("80000"));
        assert_eq!(object_decision(&f).write_off, a("10000"));
    }

    #[test]
    fn a_product_is_never_written_off_by_the_revenue() {
        let mut f = facts("40000", "50000", "50000", "100000", "0");
        f.terms = ContractTerms::WithoutPrice;
        f.product = true;
        assert_eq!(
            object_decision(&f),
            Decision {
                write_off: Amount::ZERO,
                why: ObjectWhy::Product
            }
        );
    }

    #[test]
    fn a_count_writes_off_whatever_the_revenue() {
        let mut f = facts("80000", "0", "0", "80000", "0");
        f.count = Some(Counted {
            amount: Amount::ZERO,
            write_off: Some(WipWriteOff::Unrecoverable),
        });
        assert_eq!(object_decision(&f).write_off, a("80000"));
    }

    #[test]
    fn a_contract_without_a_price_writes_off_the_remainder() {
        let mut f = facts("420000", "300000", "300000", "420000", "0");
        f.terms = ContractTerms::WithoutPrice;
        assert_eq!(object_decision(&f).write_off, a("420000"));
        f.terms = ContractTerms::Several;
        assert_eq!(object_decision(&f).why, ObjectWhy::SeveralContracts);
    }

    #[test]
    fn the_pool_by_the_option() {
        let mode = UnassignedServiceCosts::ExpenseWithRevenue;
        let count = Some(Counted {
            amount: a("150000"),
            write_off: None,
        });
        assert_eq!(
            pool_decision(
                a("500000"),
                MonthActivity {
                    service_revenue: true,
                    product_output: false
                },
                count,
                mode
            )
            .write_off,
            a("350000")
        );
        assert_eq!(
            pool_decision(
                a("207282.46"),
                MonthActivity {
                    service_revenue: true,
                    product_output: false
                },
                None,
                mode
            )
            .write_off,
            a("207282.46")
        );
        assert_eq!(
            pool_decision(
                a("10000"),
                MonthActivity {
                    service_revenue: false,
                    product_output: false
                },
                None,
                mode
            )
            .why,
            PoolWhy::NoRevenue
        );
        let keep = pool_decision(
            a("24400"),
            MonthActivity {
                service_revenue: true,
                product_output: false,
            },
            None,
            UnassignedServiceCosts::KeepAsWip,
        );
        assert_eq!(keep.write_off, Amount::ZERO);
        assert_eq!(keep.why, PoolWhy::KeptByPolicy);
        // A manufacturer: the work in progress of the products is never written off by default.
        let plant = pool_decision(
            a("8200"),
            MonthActivity {
                service_revenue: true,
                product_output: true,
            },
            None,
            mode,
        );
        assert_eq!(plant.write_off, Amount::ZERO);
        assert_eq!(plant.why, PoolWhy::ProductOutput);
    }
}
