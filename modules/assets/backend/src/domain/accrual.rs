//! A month's depreciation as pure arithmetic: the balances of an asset before the month
//! ([`Balances`]), the months of use ([`months_used`]), the accounting and tax amounts of a month
//! by the card's plan from its base point ([`monthly_amounts`]) and the one-off part of a low-value
//! asset ([`one_off_first`]). The closing step, the documents that take an asset out of use and the
//! schedule read their own inputs and call these functions (there is no ctx here).

use crate::domain::method::MnmaMethod;
use engine::prelude::*;
use kernel::{BookCost, Exact, Percent, Rounding, TaxCost};

use crate::domain::estimates::{Base, PlanBases};
use crate::domain::method::{Method, Plan, YearBasis};
use crate::domain::term::Months;
use crate::model::AssetCard;

/// Ledger and tax balances of an asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Balances {
    /// Initial cost: debit balance of the asset account.
    pub cost: Amount,
    /// Accumulated depreciation: credit balance of 131/132/133.
    pub accumulated: Amount,
    /// Capital investments not yet commissioned: debit balance of 152/154.
    pub capital: Amount,
    /// Carrying amount of the asset held for sale: debit balance of 286.
    pub held_for_sale: Amount,
    /// Tax cost.
    pub tax_cost: Amount,
    /// Accumulated tax depreciation.
    pub tax_accumulated: Amount,
    /// The book residual value of an asset held for sale on the day of the reclassification,
    /// kept in the tax register until its disposal from 286; zero otherwise.
    pub held_book: BookCost,
}

/// The two sums of an asset held for sale (ПКУ п. 138.1 абз. 4, п. 138.2 абз. 3): the book residual
/// value on the day of the reclassification (row 1.1.2 at disposal from 286), and the tax residual
/// value, frozen since then because there is no tax depreciation after the month of the
/// reclassification (row 1.2.2). They are two types, so one cannot stand in for the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeldSums {
    /// The book residual value moved to 286 (not the balance of 286 after its valuation).
    pub book: BookCost,
    /// The tax residual value: the tax cost less the accumulated tax depreciation.
    pub tax: TaxCost,
}

impl HeldSums {
    /// The asset's tax base for deferred tax (НП(С)БО 17 п. 3, ред. від 17.02.2023: «оцінка активу
    /// …, яка використовується з метою оподаткування»; a deductible temporary difference lowers the
    /// taxable profit of future periods) at a carrying amount on 286. At disposal the financial
    /// result is charged with the carrying amount and adjusted by `+ book − tax` (rows 1.1.2,
    /// 1.2.2), so the deduction still ahead is `carrying − book + tax`. The valuation of 286 (Dt
    /// 946 / Ct 719) changes the carrying amount and creates no difference, so it moves the base
    /// with it.
    pub fn tax_base(&self, carrying: Amount) -> Amount {
        carrying - self.book.amount() + self.tax.amount()
    }
}

impl Balances {
    /// Book (carrying) value: cost − accumulated depreciation.
    pub fn book_value(&self) -> Amount {
        self.cost - self.accumulated
    }

    /// Carrying amount on the balance sheet: book value in use plus the amount held for sale.
    pub fn carrying_amount(&self) -> Amount {
        self.book_value() + self.held_for_sale
    }

    /// Tax book value.
    pub fn tax_book_value(&self) -> Amount {
        self.tax_cost - self.tax_accumulated
    }

    /// The two sums of an asset held for sale ([`HeldSums`]).
    pub fn held_sums(&self) -> HeldSums {
        HeldSums {
            book: self.held_book,
            tax: TaxCost::new(self.tax_book_value()),
        }
    }
}

/// Number of months of depreciation through `period`: depreciation starts in the month after
/// commissioning, so an asset commissioned in January has 1 month of use in February
/// (НП(С)БО 7 п. 29 абз. 3, the first sentence). The production method starts on the day after the
/// commissioning instead (the second sentence): [`monthly_amounts`] depreciates the month of the
/// commissioning by its output, with zero months of use.
pub fn months_used(commissioned_on: Date, period: Period) -> u32 {
    let start = Period::of(commissioned_on).next();
    // saturate: a count before the start of the use is no months of use
    u32::try_from(start.months_until(period) + 1).unwrap_or(0)
}

/// The accounting and tax depreciation of a month: zero before the first month of use and for the
/// one-off part (accounting class 111/112, tax groups 10/11, depreciated at commissioning and
/// disposal). The reducing-balance methods follow `basis`.
///
/// The estimates are those in effect for the month ([`AssetCard::for_period`]). Without a base
/// point the plan runs from the first month of use on the initial cost (less this month's
/// improvements, which are depreciated from the next month) and corrects itself: the month's amount
/// is the planned accumulated depreciation less what has been accrued, so months not closed in the
/// program are caught up. An asset of the opening balances starts from them instead: their
/// accumulated depreciation is a historical fact, the months after them get the amounts of the plan
/// by the original estimates, and the difference from the plan is neither caught up nor spread over
/// the rest of the useful life ([`after_opening`]). After a change of the estimates or an
/// improvement ([`PlanBases`]) the plan continues from the carrying amount at the start of the base
/// month over the rest of the useful life, so the change applies prospectively and the depreciation
/// of earlier months is not recalculated (НП(С)БО 6 п. 6–8; П(С)БО 7 п. 14, 24, 26).
pub fn monthly_amounts(
    card: &AssetCard,
    commissioned_on: Date,
    period: Period,
    before: &Balances,
    cumulative_output: Qty,
    basis: YearBasis,
    bases: &PlanBases,
) -> (u32, Amount, Amount) {
    let card = card.for_period(period);
    // НП(С)БО 7 п. 29 абз. 4: a paused month is not depreciated, and the paused months before it
    // are not months of use (п. 4)
    if bases.paused {
        return (0, Amount::ZERO, Amount::ZERO);
    }
    let months = months_used(commissioned_on, period).saturating_sub(bases.paused_before);
    // НП(С)БО 7 п. 29 абз. 3: «Нарахування амортизації при застосуванні виробничого методу
    // починається з дати, що настає за датою, на яку об'єкт … став придатним», so the month of the
    // commissioning is depreciated by the output after it (the output document rejects a date that
    // is not after the commissioning). Time-based plans give nothing for zero months of use.
    let started = months > 0 || period == Period::of(commissioned_on);
    if !started || card.fully_one_off() {
        return (months, Amount::ZERO, Amount::ZERO);
    }
    let first = Period::of(commissioned_on).next();
    let accounting = if card.accounting_one_off() {
        Amount::ZERO
    } else {
        match bases.accounting {
            None => {
                let plan = accounting_plan_of(&card, first, before, basis, bases);
                match bases.opening {
                    // The accumulated depreciation of the opening balances is not brought to the
                    // plan by the first month.
                    Some(o) => bases
                        .year_start
                        .and_then(|y| {
                            from_year_start(
                                &plan,
                                months,
                                (y.months_before, y.accumulated),
                                before.accumulated,
                            )
                        })
                        .unwrap_or_else(|| {
                            after_opening(
                                &plan,
                                (o.months, o.output),
                                (months, cumulative_output),
                                before.accumulated - o.accumulated - o.corrections,
                                before.accumulated,
                            )
                        }),
                    None => plan.monthly(months, cumulative_output, before.accumulated),
                }
            }
            Some(b) => continued(card.accounting_plan(b.book_value), &b, basis).monthly(
                months.saturating_sub(b.months_before),
                cumulative_output - b.output,
                before.accumulated - b.accumulated,
            ),
        }
    };
    // The output of the production method counts on the tax side only when the tax method is the
    // production one too (ПКУ пп. 138.3.1 абз. 1, from 23.05.2020).
    let tax_output = |output: Qty| {
        if card.tax_method == Method::Production {
            output
        } else {
            Qty::ZERO
        }
    };
    let tax = if !card.tax_one_off() && before.tax_cost.is_positive() {
        match bases.tax {
            None => {
                // The opening balances are the starting point of the tax side. The next month does
                // not catch up what they entered above or below the plan: each month gets its own
                // amount, within the tax carrying amount left. The tax register has no corrections
                // of its own; a past error is corrected by the taxpayer's return (ПКУ п. 50.1).
                let plan = tax_plan_of(&card, first, before, basis, bases);
                // Provisional: for a corrected card of an old database, the plan's monthly amount
                // follows the lawful estimates from the month of the correction, with no catch-up.
                if let Some(c) = bases.tax_correction {
                    after_opening(
                        &plan,
                        (c.months, tax_output(c.output)),
                        (months, tax_output(cumulative_output)),
                        before.tax_accumulated - c.accumulated,
                        before.tax_accumulated,
                    )
                } else {
                    match bases.tax_opening {
                        Some((covered, entered)) => bases
                            .year_start
                            .and_then(|y| {
                                from_year_start(
                                    &plan,
                                    months,
                                    (y.months_before, y.tax_accumulated),
                                    before.tax_accumulated,
                                )
                            })
                            .unwrap_or_else(|| {
                                // saturate: without an accounting opening, no output was entered
                                // with it
                                let opening_output = bases.opening.map_or(Qty::ZERO, |o| o.output);
                                after_opening(
                                    &plan,
                                    (covered, tax_output(opening_output)),
                                    (months, tax_output(cumulative_output)),
                                    before.tax_accumulated - entered,
                                    before.tax_accumulated,
                                )
                            }),
                        None => plan.monthly(
                            months,
                            tax_output(cumulative_output),
                            before.tax_accumulated,
                        ),
                    }
                }
            }
            Some(b) => continued(card.tax_plan(b.book_value), &b, basis).monthly(
                months.saturating_sub(b.months_before),
                tax_output(cumulative_output - b.output),
                before.tax_accumulated - b.accumulated,
            ),
        }
    } else {
        Amount::ZERO
    };
    // A provisional decision: on the special conditions of Дія Сіті no tax depreciation is computed
    // (пп. 137.10.1 ПКУ). The tax carrying amount of an asset put into use on them follows the
    // accounting one, within what is left of the tax carrying amount over the tax residual value.
    let tax =
        if bases.tax_follows_accounting && !card.tax_one_off() && before.tax_cost.is_positive() {
            let room = (before.tax_book_value() - card.tax_residual).max_of(Amount::ZERO);
            accounting.max_of(Amount::ZERO).min_of(room)
        } else {
            tax
        };
    (months, accounting, tax)
}

/// A month's accounting plan when there is no base point: from the first month of use, on the
/// initial cost (less this month's improvements).
fn accounting_plan_of(
    card: &AssetCard,
    first: Period,
    before: &Balances,
    basis: YearBasis,
    bases: &PlanBases,
) -> Plan {
    card.accounting_plan(before.cost - bases.improvements.0)
        .with_year_basis(basis, first)
}

/// The planned accumulated depreciation of a time-based plan, which continues after the useful life
/// by its last monthly amount (the production method goes by output and has no such continuation).
fn planned_running_on(plan: &Plan, months: u32, output: Qty) -> Amount {
    let n = plan.life.get();
    if plan.method == Method::Production || n == 0 || months <= n {
        return plan.planned(months, output);
    }
    let end = plan.planned_after_months(n);
    let last = end - plan.planned_after_months(n - 1);
    // The last monthly amount times whole months: no rounding happens.
    end + last.pro_rata(Months::new(months - n).exact(), Rounding::Kopeck)
}

/// A month's depreciation of an asset that came with the opening balances (one rule for the
/// accounting and the tax side): the amounts of the plan by the original estimates for the months
/// after the balances (the balances contain `covered` months and, for the production method, the
/// output) less what the program has accrued since (`accrued_since`; months not closed in the
/// program are caught up), within the carrying amount left over the residual value. The accumulated
/// depreciation of the balances is a historical fact: its difference from the plan is neither
/// caught up nor spread over the rest of the useful life. If less was entered, depreciation
/// continues after the useful life by the same monthly amount until the asset is depreciated
/// (НП(С)БО 7 п. 26, 29: a constant monthly amount of the straight-line method; НП(С)БО 6 п. 4: an
/// error of previous years is corrected through retained earnings by the accountant's own entry,
/// which is counted in `accumulated` only; ПКУ п. 50.1).
fn after_opening(
    plan: &Plan,
    (covered, opening_output): (u32, Qty),
    (months, output): (u32, Qty),
    accrued_since: Amount,
    accumulated: Amount,
) -> Amount {
    let due = planned_running_on(plan, months, output)
        - planned_running_on(plan, covered, opening_output)
        - accrued_since;
    let room = (plan.depreciable() - accumulated).max_of(Amount::ZERO);
    due.max_of(Amount::ZERO).min_of(room)
}

/// A month's depreciation by a reducing-balance method (by reporting years) for an asset of the
/// opening balances in a reporting year that began after them (`year_start`: the months before 1
/// January and the accumulated depreciation actually on the books then). НП(С)БО 7 п. 26 пп. 2:
/// «річна сума амортизації визначається як добуток залишкової вартості об'єкта на початок звітного
/// року або первісної вартості на дату початку нарахування амортизації та річної норми
/// амортизації»; пп. 3 says the same for the accelerated method. The base is the actual carrying
/// amount on 1 January (cost − the accumulated depreciation of the balances and since), and the
/// rate is that of the initial estimates ([`Plan::reducing_rate`]). A month gets `annual × m / 12`
/// accumulated in the year less what the year has got so far, and the last reporting year of the
/// useful life spreads what is left down to the residual value evenly over its months (as
/// [`Plan::planned_after_months`] does for an asset depreciated in the program). The historical
/// accumulated depreciation is still not caught up: it only lowers the base. `None` for another
/// method, years of use, or a year outside the useful life (then [`after_opening`]). Приклад:
/// 100 000,00, ліквідаційна 10 000,00, 5 років, у залишках на 31.12 знос 30 000,00 — 2-й рік 70 000
/// × 36,9043 % = 25 832,99, а не (100 000 − 36 904,27) × 36,9043 % = 23 285,02 плану.
fn from_year_start(
    plan: &Plan,
    months: u32,
    (months_before, accumulated_jan): (u32, Amount),
    accumulated: Amount,
) -> Option<Amount> {
    let n = plan.life.get();
    if plan.reporting_from.is_none()
        || n == 0
        || months_before >= n
        || months <= months_before
        || months > months_before + 12
    {
        return None;
    }
    let rate = plan.reducing_rate()?;
    let book = plan.cost.exact() - accumulated_jan.exact();
    let left = (book - plan.residual.exact()).max_of(Exact::ZERO);
    let m = Months::new(months - months_before).exact();
    let in_year = if months_before + 12 >= n {
        // The last reporting year of the useful life: the rest, evenly.
        (left * m)
            .checked_div(Months::new(n - months_before).exact())
            // saturate: the divisor is the months left of the last reporting year, positive while the asset depreciates
            .unwrap_or(Exact::ZERO)
    } else {
        (book * rate * m)
            .checked_div(Months::of_years(1).exact())
            // saturate: the divisor is a positive count of months of the year
            .unwrap_or(Exact::ZERO)
    };
    let due = in_year.min_of(left).round(Rounding::Kopeck) - (accumulated - accumulated_jan);
    let room = (plan.depreciable() - accumulated).max_of(Amount::ZERO);
    Some(due.max_of(Amount::ZERO).min_of(room))
}

/// The difference between the accounting plan on the date of the opening balances and the
/// accumulated depreciation they entered, with the corrections made since: planned − entered −
/// corrections (> 0 if less was entered, < 0 if more). It is for a card in a month without an
/// accounting base point; the closing step reports it in the first month after the opening.
pub fn opening_gap_of(
    card: &AssetCard,
    commissioned_on: Date,
    period: Period,
    before: &Balances,
    basis: YearBasis,
    bases: &PlanBases,
) -> Amount {
    let Some(o) = bases.opening.filter(|_| bases.accounting.is_none()) else {
        return Amount::ZERO;
    };
    let card = card.for_period(period);
    if card.accounting_one_off() {
        return Amount::ZERO;
    }
    let first = Period::of(commissioned_on).next();
    accounting_plan_of(&card, first, before, basis, bases).planned(o.months, o.output)
        - o.accumulated
        - o.corrections
}

/// The accumulated depreciation that the accounting estimates of the card plan on the date of the
/// opening balances; `None` for a one-off low-value asset.
pub fn planned_accumulated(
    card: &AssetCard,
    commissioned_on: Date,
    date: Date,
    cost: Amount,
    output: Qty,
    basis: YearBasis,
) -> Option<Amount> {
    let card = card.for_period(Period::of(date));
    if card.accounting_one_off() {
        return None;
    }
    Some(
        card.accounting_plan(cost)
            .with_year_basis(basis, Period::of(commissioned_on).next())
            .planned(opening_months(commissioned_on, date), output),
    )
}

/// A month's tax plan when there is no base point: from the first month of use, on the tax cost
/// (less this month's improvements).
fn tax_plan_of(
    card: &AssetCard,
    first: Period,
    before: &Balances,
    basis: YearBasis,
    bases: &PlanBases,
) -> Plan {
    card.tax_plan(before.tax_cost - bases.improvements.1)
        .with_year_basis(basis, first)
}

/// The difference between the plan on the date of the opening balances and the accumulated tax
/// depreciation they entered: planned − entered (> 0 if less was entered, < 0 if more). Each month
/// after the opening gets its amount by the plan, so the difference stays in the tax carrying
/// amount: the depreciation of the tax periods before the opening belongs to those periods (ПКУ
/// пп. 138.3.1: by the accounting standards; П(С)БО 7 п. 26: a monthly amount; п. 50.1: the
/// taxpayer corrects an error of a past period by its own act; by analogy п. 9-1.3.4 підрозд. 8
/// розд. XX: the carrying amount less the depreciation calculated under ст. 138 for all months, the
/// unclaimed ones included).
pub fn tax_opening_gap(plan: &Plan, bases: &PlanBases) -> Amount {
    // saturate: without opening balances on the tax side there is no gap
    bases.tax_opening.map_or(Amount::ZERO, |(months, entered)| {
        plan.planned(months, Qty::ZERO) - entered
    })
}

/// The [`tax_opening_gap`] difference for a card in a month without a tax base point (the closing
/// step reports it in the first month after the opening).
pub fn tax_opening_gap_of(
    card: &AssetCard,
    commissioned_on: Date,
    period: Period,
    before: &Balances,
    basis: YearBasis,
    bases: &PlanBases,
) -> Amount {
    if bases.tax.is_some() || bases.tax_opening.is_none() {
        return Amount::ZERO;
    }
    let card = card.for_period(period);
    if card.tax_one_off() {
        return Amount::ZERO;
    }
    let first = Period::of(commissioned_on).next();
    tax_opening_gap(&tax_plan_of(&card, first, before, basis, bases), bases)
}

/// The months of depreciation that the opening balances on `date` already contain: through the
/// month of `date` if it is the last day of a month, otherwise through the month before, since the
/// depreciation of a month is accrued on its last day.
pub fn opening_months(commissioned_on: Date, date: Date) -> u32 {
    let p = Period::of(date);
    let covered = if date == p.last_day() { p } else { p.prev() };
    months_used(commissioned_on, covered)
}

/// The accumulated tax depreciation that the tax estimates of the card plan on the date of the
/// opening balances; `None` for a one-off low-value asset, whose tax register follows the
/// accounting method.
pub fn planned_tax_accumulated(
    card: &AssetCard,
    commissioned_on: Date,
    date: Date,
    tax_cost: Amount,
    basis: YearBasis,
) -> Option<Amount> {
    let card = card.for_period(Period::of(date));
    if card.tax_one_off() {
        return None;
    }
    Some(
        card.tax_plan(tax_cost)
            .with_year_basis(basis, Period::of(commissioned_on).next())
            .planned(opening_months(commissioned_on, date), Qty::ZERO),
    )
}

/// The accumulated tax depreciation when the opening balances leave it empty. It is the accounting
/// one if the tax side matches the accounting one (the same cost, method, useful life and residual
/// value, or a low-value asset of groups 10, 11 whose tax register follows the accounting method).
/// Otherwise it is the amount planned by the tax estimates of the card on the date of the balances
/// (by analogy ПКУ п. 9-1.3.4 підрозд. 8 розд. XX: the amortization calculated under ст. 138 for
/// the whole time of use).
pub fn default_tax_accumulated(
    card: &AssetCard,
    commissioned_on: Date,
    date: Date,
    (cost, accumulated): (Amount, Amount),
    tax_cost: Amount,
    basis: YearBasis,
) -> Amount {
    let card = card.for_period(Period::of(date));
    let same = tax_cost == cost
        && card.tax_method == card.method
        && card.tax_life == card.life
        && card.tax_residual == card.residual;
    match planned_tax_accumulated(&card, commissioned_on, date, tax_cost, basis) {
        Some(planned) if !same => planned,
        _ => accumulated.min_of(tax_cost).max_of(Amount::ZERO),
    }
}

/// The plan continued from a base point: the carrying amount spread over the rest of the useful
/// life (and of the expected output, for the production method), with years counted from the base
/// month.
fn continued(plan: Plan, base: &Base, basis: YearBasis) -> Plan {
    Plan {
        life: plan.life.saturating_sub(Months::new(base.months_before)),
        expected_output: (plan.expected_output - base.output).max_of(Qty::ZERO),
        ..plan
    }
    .with_year_basis(basis, base.period)
}

/// The first depreciation of a one-off asset, at commissioning, by the policy: 100 % of the cost,
/// or `half` (the norm `assets.mnma_half_share`, 50 %) at that point and the rest at disposal
/// (НП(С)БО 7 п. 27 абз. 2), rounded to the kopeck half away from zero.
pub fn one_off_first(cost: Amount, method: MnmaMethod, half: Percent) -> Amount {
    match method {
        MnmaMethod::Full => cost,
        MnmaMethod::Half => cost.percent(half, Rounding::Kopeck),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CATALOG;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn lathe(history: serde_json::Value) -> AssetCard {
        let item = CatalogItem::new(CATALOG, "Токарний верстат").with_data(json!({
            "inventoryNumber": "0001", "account": "104", "expense": {"account": "92"},
            "method": "STRAIGHT_LINE", "usefulLife": 48, "taxGroup": "4", "taxUsefulLife": 60,
            "estimateHistory": history,
        }));
        AssetCard::parse(&item).unwrap()
    }

    #[test]
    fn a_change_of_the_useful_life_continues_from_the_carrying_amount() {
        // 360 000, 60 months from February 2026, 3 × 6 000 accrued; 48 months from May
        // (НП(С)БО 6 п. 6–8): (360 000 − 18 000) / (48 − 3) = 7 600.00
        let card = lathe(json!([
            {"validFrom": null, "method": "STRAIGHT_LINE", "usefulLife": 60, "residualValue": "0",
             "taxMethod": "STRAIGHT_LINE", "taxUsefulLife": 60, "taxResidualValue": "0"},
            {"validFrom": "2026-05-01", "method": "STRAIGHT_LINE", "usefulLife": 48,
             "residualValue": "0", "taxMethod": "STRAIGHT_LINE", "taxUsefulLife": 60,
             "taxResidualValue": "0"},
        ]));
        let on = kernel::parse_date("2026-01-20").unwrap();
        let before = Balances {
            cost: a("360000"),
            accumulated: a("18000"),
            tax_cost: a("360000"),
            tax_accumulated: a("18000"),
            ..Balances::default()
        };
        let may: Period = "2026-05".parse().unwrap();
        let bases = PlanBases {
            accounting: Some(Base {
                period: may,
                months_before: 3,
                book_value: a("342000"),
                accumulated: a("18000"),
                output: Qty::ZERO,
            }),
            ..PlanBases::default()
        };
        let (months, acc, tax) = monthly_amounts(
            &card,
            on,
            may,
            &before,
            Qty::ZERO,
            YearBasis::Reporting,
            &bases,
        );
        assert_eq!((months, acc, tax), (4, a("7600.00"), a("6000.00")));
        // April still follows the original 60 months (a re-closing of April after the change)
        let april: Period = "2026-04".parse().unwrap();
        let before_april = Balances {
            accumulated: a("12000"),
            tax_accumulated: a("12000"),
            ..before
        };
        let (_, acc, _) = monthly_amounts(
            &card,
            on,
            april,
            &before_april,
            Qty::ZERO,
            YearBasis::Reporting,
            &PlanBases::default(),
        );
        assert_eq!(acc, a("6000.00"));
    }

    #[test]
    fn the_production_method_depreciates_the_month_of_commissioning() {
        // НП(С)БО 7 п. 29 абз. 3: (500 000 − 20 000) / 4 000 = 120.00 per hour; 80 hours after the
        // commissioning on 15.01 make January 9 600.00. The straight-line tax side starts in
        // February.
        let mut card = lathe(Value::Null);
        card.method = Method::Production;
        card.expected_output = Qty::from_int(4000);
        card.residual = a("20000");
        card.tax_method = Method::StraightLine;
        card.tax_life = Months::new(60);
        let on = kernel::parse_date("2026-01-15").unwrap();
        let before = Balances {
            cost: a("500000"),
            tax_cost: a("500000"),
            ..Balances::default()
        };
        let jan: Period = "2026-01".parse().unwrap();
        let (months, acc, tax) = monthly_amounts(
            &card,
            on,
            jan,
            &before,
            Qty::from_int(80),
            YearBasis::Reporting,
            &PlanBases::default(),
        );
        assert_eq!((months, acc, tax), (0, a("9600.00"), Amount::ZERO));
        // A paused month gives nothing (НП(С)БО 7 п. 29 абз. 4).
        let paused = PlanBases {
            paused: true,
            ..PlanBases::default()
        };
        let (_, acc, tax) = monthly_amounts(
            &card,
            on,
            jan,
            &before,
            Qty::from_int(80),
            YearBasis::Reporting,
            &paused,
        );
        assert_eq!((acc, tax), (Amount::ZERO, Amount::ZERO));
    }

    #[test]
    fn an_improvement_of_the_month_is_depreciated_from_the_next_one() {
        // 120 000 / 120 months; 24 000 added in March: March still 1 000.00
        let item = CatalogItem::new(CATALOG, "Прес").with_data(json!({
            "inventoryNumber": "0007", "account": "104", "expense": {"account": "91"},
            "method": "STRAIGHT_LINE", "usefulLife": 120, "taxGroup": "4", "taxUsefulLife": 120,
        }));
        let card = AssetCard::parse(&item).unwrap();
        let on = kernel::parse_date("2026-01-15").unwrap();
        let before = Balances {
            cost: a("144000"),
            accumulated: a("1000"),
            tax_cost: a("144000"),
            tax_accumulated: a("1000"),
            ..Balances::default()
        };
        let bases = PlanBases {
            improvements: (a("24000"), a("24000")),
            ..PlanBases::default()
        };
        let march: Period = "2026-03".parse().unwrap();
        let (_, acc, tax) = monthly_amounts(
            &card,
            on,
            march,
            &before,
            Qty::ZERO,
            YearBasis::Reporting,
            &bases,
        );
        assert_eq!((acc, tax), (a("1000.00"), a("1000.00")));
    }

    #[test]
    fn on_the_special_conditions_the_tax_side_follows_the_accounting_one() {
        // верстат 360 000, бух. 48 міс., податковий 60 міс., введено 20.01.2026; лютий на
        // особливих умовах Дія Сіті: податкова = бухгалтерська 7 500,00, а не 6 000,00
        let card = lathe(serde_json::Value::Null);
        let on = kernel::parse_date("2026-01-20").unwrap();
        let before = Balances {
            cost: a("360000"),
            tax_cost: a("360000"),
            ..Balances::default()
        };
        let feb: Period = "2026-02".parse().unwrap();
        let special = PlanBases {
            tax_follows_accounting: true,
            ..PlanBases::default()
        };
        let amounts = |bases: &PlanBases| {
            monthly_amounts(
                &card,
                on,
                feb,
                &before,
                Qty::ZERO,
                YearBasis::Reporting,
                bases,
            )
        };
        assert_eq!(amounts(&special), (1, a("7500.00"), a("7500.00")));
        assert_eq!(
            amounts(&PlanBases::default()),
            (1, a("7500.00"), a("6000.00"))
        );
        // березень, перший місяць загальних умов: від податкової залишкової 352 500 за 59 міс.
        // (352 500 / 59 = 5 974,576… → 5 974,58)
        let march: Period = "2026-03".parse().unwrap();
        let after = Balances {
            accumulated: a("7500"),
            tax_accumulated: a("7500"),
            ..before
        };
        let bases = PlanBases {
            tax: Some(Base {
                period: march,
                months_before: 1,
                book_value: a("352500"),
                accumulated: a("7500"),
                output: Qty::ZERO,
            }),
            ..PlanBases::default()
        };
        let (_, acc, tax) = monthly_amounts(
            &card,
            on,
            march,
            &after,
            Qty::ZERO,
            YearBasis::Reporting,
            &bases,
        );
        assert_eq!((acc, tax), (a("7500.00"), a("5974.58")));
    }

    #[test]
    fn months_of_use_start_next_month() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        let p = |s: &str| -> Period { s.parse().unwrap() };
        assert_eq!(months_used(d("2026-01-20"), p("2026-01")), 0);
        assert_eq!(months_used(d("2026-01-20"), p("2026-02")), 1);
        assert_eq!(months_used(d("2026-01-31"), p("2027-01")), 12);
        assert_eq!(months_used(d("2025-12-01"), p("2026-01")), 1);
        assert_eq!(months_used(d("2026-05-01"), p("2026-02")), 0);
    }

    #[test]
    fn one_off_first_part() {
        let a = |s: &str| -> Amount { s.parse().unwrap() };
        assert_eq!(
            one_off_first(a("6000"), MnmaMethod::Full, Percent::from_int(50)),
            a("6000.00")
        );
        assert_eq!(
            one_off_first(a("6000"), MnmaMethod::Half, Percent::from_int(50)),
            a("3000.00")
        );
        // 5 000.01 × 50% = 2 500.005 → 2 500.01 (half away from zero)
        assert_eq!(
            one_off_first(a("5000.01"), MnmaMethod::Half, Percent::from_int(50)),
            a("2500.01")
        );
    }
}
