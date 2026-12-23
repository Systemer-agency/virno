//! Tax on real estate other than land of a legal entity (ст. 266 ПКУ): an annual tax paid by
//! quarterly advance payments (пп. 266.10.1 «б»), accrued monthly by the closing step
//! ([`super::quarterly`]):
//!
//! ```text
//! річна (к. 16) = round2(площа × ставка% × мінзарплата на 1.01 / 100) [+ 25 000]
//! до сплати (к. 22) = round2(річна / 12 × місяців − пільга)
//! кв. I–III = round2(к.22 / місяців × місяці кварталу), останній — залишок
//! ```
//!
//! Pure arithmetic: the minimum wage and the surcharge of пп. 266.7.1-1 are passed in as arguments,
//! and `queries::property` reads them.

use chrono::NaiveDate;
use engine::prelude::*;
use kernel::{Exact, Percent, Rounding};
use kernel::{Month, Year};

use super::land::relief_months;
use super::quarterly::{months_of, owned_months, period, quarter_months, quarters_of};
use super::units::{SquareMeters, exact_div, int, round_dp};
use crate::model::objects::{Community, Estate, Relief};

/// Why an object cannot be calculated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    RateMissing {
        community: String,
        class: String,
        residential: bool,
        date: NaiveDate,
    },
}

impl Problem {
    pub fn message(&self) -> String {
        match self {
            Problem::RateMissing {
                community,
                class,
                residential,
                date,
            } => format!(
                "У громаді «{community}» немає ставки податку на нерухоме майно для {} класу {class} на {} (пп. 266.5.1, 266.4.2 ПКУ). Додайте рішення ради в довідник «Територіальні громади»",
                if *residential {
                    "житлової нерухомості"
                } else {
                    "нежитлової нерухомості"
                },
                kernel::format_date_ua(*date)
            ),
        }
    }
}

/// The relief of the year of a property object (к. 17–21 J0312208): the first relief row with
/// months in the year; the months are counted as for the land payment (unverified).
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyRelief {
    pub code: String,
    pub percent: Percent,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub amount: Amount,
}

/// One object of real estate for a year.
#[derive(Debug, Clone)]
pub struct EstateYear {
    pub estate: Estate,
    pub year: i32,
    /// Area of the declarant: total area × share (к. 9), 4 digits.
    pub area: SquareMeters,
    /// % of the minimum wage on 1 January for 1 м².
    pub rate: Percent,
    /// The minimum wage on 1 January, as the parameter gives it.
    pub min_wage: Exact,
    /// Annual tax by the rate (к. 16 J0312208, к. 17 J0312108 without the surcharge part).
    pub base_annual: Amount,
    /// Surcharge of пп. 266.7.1-1 ПКУ (к. 16 J0312108), zero when none.
    pub surcharge: Amount,
    /// Tax for the whole year (base + surcharge).
    pub annual: Amount,
    pub owned: [bool; 12],
    pub quarter_months: [u32; 4],
    pub relief: Option<PropertyRelief>,
    /// To pay for the year (к. 22 / к. 23).
    pub due: Amount,
    pub quarters: [Amount; 4],
    pub months: [Amount; 12],
}

/// The months of ownership of an object in a year and the rate of the council in force at
/// their beginning.
#[derive(Debug, Clone, PartialEq)]
pub struct EstateBasis {
    pub owned: [bool; 12],
    pub count: u32,
    pub rate: Percent,
}

/// The basis of the object for `year`: `None` when it is exempt or not owned in the year.
pub fn estate_basis(
    estate: &Estate,
    community: &Community,
    year: Year,
) -> Option<std::result::Result<EstateBasis, Problem>> {
    if estate.exempt {
        return None;
    }
    let owned = owned_months(estate.owned_from, estate.owned_to, year);
    let count = owned.iter().map(|o| u32::from(*o)).sum::<u32>();
    // The rate in force at the beginning of the ownership in the year; with no owned month there is
    // no basis.
    let first = Month::all().zip(owned).find(|(_, o)| *o).map(|(m, _)| m)?;
    let date = period(year, first).first_day();
    let Some(rate) = community.property_rate(&estate.class, estate.residential, date) else {
        return Some(Err(Problem::RateMissing {
            community: community.name.clone(),
            class: estate.class.clone(),
            residential: estate.residential,
            date,
        }));
    };
    Some(Ok(EstateBasis {
        owned,
        count,
        rate: rate.rate,
    }))
}

/// пп. 266.7.1-1 ПКУ: a residential object over 300 м² (a flat) / 500 м² (a house) adds +25 000 грн
/// a year for each such object: `amount` when the total area is above `limit`. The area is the
/// total area of the object (unverified: the case of a share in joint ownership).
pub fn surcharge(
    total_area: SquareMeters,
    limit: Option<SquareMeters>,
    amount: Option<Amount>,
) -> Amount {
    match (limit, amount) {
        (Some(l), Some(s)) if total_area > l => s,
        (Some(_) | None, Some(_) | None) => Amount::ZERO,
    }
}

/// The object for `year` on its basis, with the minimum wage on 1 January and the surcharge.
pub fn estate_year(
    estate: &Estate,
    year: Year,
    basis: EstateBasis,
    min_wage: Exact,
    surcharge: Amount,
) -> EstateYear {
    let EstateBasis { owned, count, rate } = basis;
    // The area of the declarant (к. 9): 4 digits.
    let area = SquareMeters::new(round_dp(
        estate.total_area.value() * Exact::new(estate.share.value()),
        4,
    ));
    let base_annual = (area.value() * min_wage * rate).round(Rounding::Kopeck);
    let annual = base_annual + surcharge;
    let monthly = exact_div(annual.exact(), int(12));
    let relief = estate_relief(&estate.reliefs, &owned, year, monthly);
    // saturate: no relief means a zero amount
    let relief_amount = relief.as_ref().map_or(Amount::ZERO, |r| r.amount);
    let due = (monthly * int(i64::from(count))).round(Rounding::Kopeck) - relief_amount;
    let qm = quarter_months(&owned);
    let quarters = quarters_of(due, &qm, |n| {
        (exact_div(due.exact(), int(i64::from(count))) * int(i64::from(n))).round(Rounding::Kopeck)
    });
    let mut per_month = [Amount::ZERO; 12];
    for (month, m) in Month::all().zip(per_month.iter_mut()) {
        let pct = estate
            .reliefs
            .iter()
            .find(|r| relief_months(r, year).is_some_and(|(a, b)| (a..=b).contains(&month)))
            // saturate: no relief means a zero percentage
            .map_or(Percent::ZERO, |r| r.percent);
        // The part of the month that the relief leaves to pay: 100 % − the relief.
        *m = (monthly * Percent::new(Percent::HUNDRED.value() - pct.value()))
            .round(Rounding::Kopeck);
    }
    // With a relief the months differ (п. 284.2 ПКУ by analogy), while the form spreads
    // the year evenly over the quarters (примітка 18): the accruals follow the months of the
    // relief, the last month with an accrual takes the remainder of the year.
    let months = if relief.is_some() {
        let mut m = [Amount::ZERO; 12];
        for (i, v) in m.iter_mut().enumerate() {
            if owned[i] {
                *v = per_month[i];
            }
        }
        if let Some(last) = m.iter().rposition(|a| !a.is_zero()) {
            let others = m
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != last)
                .fold(Amount::ZERO, |a, (_, v)| a + *v);
            m[last] = due - others;
        }
        m
    } else {
        months_of(&owned, &quarters, &per_month)
    };
    EstateYear {
        estate: estate.clone(),
        year: year.get(),
        area,
        rate,
        min_wage,
        base_annual,
        surcharge,
        annual,
        owned,
        quarter_months: qm,
        relief,
        due,
        quarters,
        months,
    }
}

fn estate_relief(
    reliefs: &[Relief],
    owned: &[bool; 12],
    year: Year,
    monthly: Exact,
) -> Option<PropertyRelief> {
    let r = reliefs.iter().find(|r| relief_months(r, year).is_some())?;
    let (a, b) = relief_months(r, year)?;
    let months: Vec<Month> = Month::all()
        .zip(owned)
        .filter(|(m, o)| **o && (a..=b).contains(m))
        .map(|(m, _)| m)
        .collect();
    let (first, last) = (*months.first()?, *months.last()?);
    Some(PropertyRelief {
        code: r.code.clone(),
        percent: r.percent,
        from: period(year, first).first_day(),
        to: period(year, last).last_day(),
        amount: (monthly * int(months.iter().map(|_| 1i64).sum()) * r.percent)
            .round(Rounding::Kopeck),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn y2026() -> Year {
        Year::new(2026).unwrap()
    }
    use crate::model::expense::Expense;
    use crate::model::objects::PropertyRate;
    use engine::typed::Ref;
    use kernel::Share;
    use rust_decimal_macros::dec;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn estate(class: &str, residential: bool, area: Decimal, reliefs: Vec<Relief>) -> Estate {
        Estate {
            id: Ref::new(Id::new()),
            name: "Об'єкт".into(),
            community: Ref::new(Id::new()),
            katottg: None,
            address: String::new(),
            class: class.into(),
            residential,
            house: false,
            registry_number: String::new(),
            owned_from: d("2020-02-01"),
            owned_to: None,
            total_area: SquareMeters::new(Exact::new(area)),
            share_text: "1/1".into(),
            share: Share::WHOLE,
            exempt: false,
            expense: Expense {
                account: engine::acc::ADMINISTRATIVE_EXPENSES.account(),
                analytics: engine::analytics::Analytics::default(),
            },
            reliefs,
            asset: None,
        }
    }

    fn community(object_type: &str, residential: bool, rate: Decimal) -> Community {
        Community {
            id: Ref::new(Id::new()),
            name: "Громада".into(),
            katottg: "UA80000000000093317".parse().unwrap(),
            tax_office: None,
            land_rates: Vec::new(),
            property_rates: vec![PropertyRate {
                valid_from: d("2021-01-01"),
                object_type: object_type.into(),
                residential,
                rate: Percent::new(rate),
            }],
            budget_iban: String::new(),
        }
    }

    #[test]
    fn a_missing_rate_names_the_class_and_the_date() {
        let e = estate("1230", false, dec!(100), Vec::new());
        let c = community("122", false, dec!(1));
        let Some(Err(p)) = estate_basis(&e, &c, y2026()) else {
            panic!("no rate for the class 1230");
        };
        assert_eq!(
            p,
            Problem::RateMissing {
                community: "Громада".into(),
                class: "1230".into(),
                residential: false,
                date: d("2026-01-01"),
            }
        );
    }

    #[test]
    fn an_apartment_over_300_sqm_pays_the_surcharge() {
        // 320 м² × 0,5 % × 8 000,00 / 100 = 12 800,00 + 25 000,00 (пп. 266.7.1-1) = 37 800,00;
        // місяць 3 150,00, квартал 9 450,00
        let e = estate("1122", true, dec!(320), Vec::new());
        let c = community("112", true, dec!(0.5));
        let basis = estate_basis(&e, &c, y2026()).unwrap().unwrap();
        let s = surcharge(
            e.total_area,
            Some(SquareMeters::new(Exact::new(dec!(300)))),
            Some(a("25000")),
        );
        assert_eq!(s, a("25000.00"));
        let y = estate_year(&e, y2026(), basis, Exact::new(dec!(8000)), s);
        assert_eq!(y.base_annual, a("12800.00"));
        assert_eq!(y.annual, a("37800.00"));
        assert_eq!(y.due, a("37800.00"));
        assert_eq!(y.quarters, [a("9450.00"); 4]);
        assert_eq!(y.months, [a("3150.00"); 12]);
        assert_eq!(
            surcharge(
                SquareMeters::new(Exact::new(dec!(300))),
                Some(SquareMeters::new(Exact::new(dec!(300)))),
                Some(a("25000"))
            ),
            Amount::ZERO
        );
    }

    #[test]
    fn a_relief_moves_the_months_while_the_quarters_spread_the_year_evenly() {
        // 100 м² × 1 % × 6 000,00 / 100 = 6 000,00 a year, 500,00 a month; a 50 % relief from 10.06
        // applies from July: 6 × 500,00 × 50 % = 1 500,00, 4 500,00 to pay; the quarters are 4 500
        // / 12 × 3 = 1 125,00 (примітка 18); the months: January–June 500,00, July–December 250,00.
        let relief = Relief {
            from: d("2026-06-10"),
            to: None,
            code: "18010400".into(),
            percent: Percent::new(dec!(50)),
            basis: String::new(),
        };
        let e = estate("1220", false, dec!(100), vec![relief]);
        let c = community("122", false, dec!(1));
        let basis = estate_basis(&e, &c, y2026()).unwrap().unwrap();
        let y = estate_year(&e, y2026(), basis, Exact::new(dec!(6000)), Amount::ZERO);
        let r = y.relief.as_ref().unwrap();
        assert_eq!((r.from, r.to), (d("2026-07-01"), d("2026-12-31")));
        assert_eq!(r.amount, a("1500.00"));
        assert_eq!(y.due, a("4500.00"));
        assert_eq!(y.quarters, [a("1125.00"); 4]);
        assert!(y.months[..6].iter().all(|m| *m == a("500.00")));
        assert!(y.months[6..].iter().all(|m| *m == a("250.00")));
    }
}
