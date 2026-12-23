//! Transport tax of a legal entity (ст. 267 ПКУ): 25 000 грн a year for a passenger car that is on
//! the list of the Ministry of Economy and not older than five years, paid in quarterly advances
//! (пп. 267.8.1 «б») and accrued monthly ([`super::quarterly`]):
//!
//! ```text
//! річна (к. 10) = round2(25 000 / 12 × місяців)
//! квартал = round2(25 000 / 12 × місяці кварталу), останній — залишок
//! ```
//!
//! This is pure arithmetic: the rate comes as an argument, and `queries::transport` reads it.

use engine::prelude::*;
use kernel::Rounding;
use kernel::{Month, Year};

use super::quarterly::{months_of, owned_months, period, quarter_months, quarters_of};
use super::units::{exact_div, int};
use crate::model::objects::Car;

/// One passenger car for a year.
#[derive(Debug, Clone)]
pub struct CarYear {
    pub car: Car,
    pub year: i32,
    /// The tax of a whole year (п. 267.4 ПКУ).
    pub rate: Amount,
    pub owned: [bool; 12],
    pub quarter_months: [u32; 4],
    /// Annual tax for the months (к. 10).
    pub annual: Amount,
    pub quarters: [Amount; 4],
    pub months: [Amount; 12],
}

/// The last month (inclusive) in which the car is not older than `age_years` (the norm
/// `localtax.transport_car_age_years`, five years): the month in which it reaches that age
/// (пп. 267.6.7 ПКУ: «до початку місяця, наступного за місяцем, в якому вік такого автомобіля досяг
/// (досягне) п'яти років»; the age counts from the date of manufacture, примітка 9).
pub fn age_limit_month(car: &Car, age_years: u32) -> Period {
    // saturate: a norm of years is far below i32::MAX
    let years = i32::try_from(age_years).unwrap_or(i32::MAX);
    Period::of(kernel::dates::add_years(
        car.manufactured.first_day(),
        years,
    ))
}

/// The months of the year in which the car is an object of the tax, ignoring the Ministry's list;
/// `age_years` is the age norm (пп. 267.2.1 ПКУ).
pub fn car_months(car: &Car, year: Year, age_years: u32) -> [bool; 12] {
    let mut owned = owned_months(car.registered_on, car.deregistered_on, year);
    let limit = age_limit_month(car, age_years);
    for (o, month) in owned.iter_mut().zip(Month::all()) {
        if period(year, month) > limit {
            *o = false;
        }
    }
    owned
}

/// Whether the car can be an object of the tax in the year: it is registered and is not older than
/// five years in at least one month (the Ministry's list decides the rest, пп. 267.2.1 ПКУ).
pub fn car_in_age(car: &Car, year: Year, age_years: u32) -> bool {
    car_months(car, year, age_years).iter().any(|o| *o)
}

/// What makes a car an object of the transport tax in a year (пп. 267.2.1 ПКУ): the engine volume
/// (2015) or the list of the Ministry of Economy (from 2016).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Object {
    /// A car used up to five years with an engine above `cc` см³ (ред. Закону № 71-VIII).
    EngineOver { cc: u32 },
    /// A car not older than five years that is marked as on the Ministry's list for the year.
    MarketValueList,
}

/// Why a car cannot be assessed: its card has no engine volume for a year in which the volume
/// decides whether it is an object of the tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoEngineVolume;

/// The car's taxed months in `year`. `None` if it is not an object of the tax (by its engine
/// volume, or because it is not marked as on the Ministry of Economy's list for the year) or is not
/// taxed in any month.
pub fn taxed_months(
    car: &Car,
    year: Year,
    age_years: u32,
    object: Object,
) -> std::result::Result<Option<[bool; 12]>, NoEngineVolume> {
    match object {
        Object::EngineOver { cc } => match car.engine_cc {
            None => return Err(NoEngineVolume),
            Some(v) if v <= i64::from(cc) => return Ok(None),
            Some(_) => {}
        },
        Object::MarketValueList => {
            if car.listed_in(year.get()) != Some(true) {
                return Ok(None);
            }
        }
    }
    let owned = car_months(car, year, age_years);
    Ok(owned.iter().any(|o| *o).then_some(owned))
}

/// The car for `year` in the taxed months `owned` ([`taxed_months`]) at the annual `rate`.
pub fn car_year(car: &Car, year: Year, owned: [bool; 12], rate: Amount) -> CarYear {
    let count: i64 = owned.iter().map(|o| i64::from(*o)).sum();
    let monthly = exact_div(rate.exact(), int(12));
    let annual = (monthly * int(count)).round(Rounding::Kopeck);
    let qm = quarter_months(&owned);
    let quarters = quarters_of(annual, &qm, |n| {
        (monthly * int(i64::from(n))).round(Rounding::Kopeck)
    });
    let per_month = [monthly.round(Rounding::Kopeck); 12];
    let months = months_of(&owned, &quarters, &per_month);
    CarYear {
        car: car.clone(),
        year: year.get(),
        rate,
        owned,
        quarter_months: qm,
        annual,
        quarters,
        months,
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    fn y2026() -> Year {
        Year::new(2026).unwrap()
    }
    use crate::model::expense::Expense;
    use engine::core_catalogs::VehicleFuel;
    use engine::typed::Ref;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn car(made: Period, listed: Option<bool>) -> Car {
        Car {
            id: Ref::new(Id::new()),
            name: "Автомобіль".into(),
            vin: "WDD0000000000T001".into(),
            brand: "Марка".into(),
            model: "Модель".into(),
            manufactured: made,
            fuel: Some(VehicleFuel::Petrol),
            engine_cc: Some(2999),
            registered_on: NaiveDate::from_ymd_opt(made.year(), made.month(), 15).unwrap(),
            deregistered_on: None,
            community: Ref::new(Id::new()),
            expense: Expense {
                account: engine::acc::ADMINISTRATIVE_EXPENSES.account(),
                analytics: engine::analytics::Analytics::default(),
            },
            listed: listed.map(|l| vec![(2026, l)]).unwrap_or_default(),
            asset: None,
        }
    }

    #[test]
    fn a_car_of_the_list_pays_the_whole_year_by_quarters() {
        // Made in 03.2022: it turns five in 03.2027, so 2026 is a full year; 25 000 / 12 =
        // 2 083,333…; a quarter is 6 250,00; January and February are 2 083,33 each, March is
        // 6 250,00 − 4 166,66.
        let c = car(Period::new(2022, 3).unwrap(), Some(true));
        let owned = taxed_months(&c, y2026(), 5, Object::MarketValueList)
            .unwrap()
            .unwrap();
        let y = car_year(&c, y2026(), owned, a("25000"));
        assert_eq!(y.annual, a("25000.00"));
        assert_eq!(y.quarters, [a("6250.00"); 4]);
        assert_eq!(&y.months[..3], &[a("2083.33"), a("2083.33"), a("2083.34")]);
    }

    #[test]
    fn the_tax_stops_after_the_month_the_car_is_five_years_old() {
        // Made in 07.2021: it turns five in July 2026, so the tax is for January–July
        // (пп. 267.6.7): 2 083,333… × 7 = 14 583,33; quarter III takes the remainder 2 083,33.
        let c = car(Period::new(2021, 7).unwrap(), Some(true));
        let owned = taxed_months(&c, y2026(), 5, Object::MarketValueList)
            .unwrap()
            .unwrap();
        assert_eq!(quarter_months(&owned), [3, 3, 1, 0]);
        let y = car_year(&c, y2026(), owned, a("25000"));
        assert_eq!(y.annual, a("14583.33"));
        assert_eq!(
            y.quarters,
            [a("6250.00"), a("6250.00"), a("2083.33"), Amount::ZERO]
        );
        assert_eq!(y.months[6], a("2083.33"));
        assert_eq!(y.months[7], Amount::ZERO);
    }

    #[test]
    fn a_car_not_marked_in_the_list_is_not_taxed() {
        assert_eq!(
            taxed_months(
                &car(Period::new(2022, 3).unwrap(), None),
                y2026(),
                5,
                Object::MarketValueList
            ),
            Ok(None)
        );
        assert_eq!(
            taxed_months(
                &car(Period::new(2022, 3).unwrap(), Some(false)),
                y2026(),
                5,
                Object::MarketValueList
            ),
            Ok(None)
        );
        // Older than five years in the whole year.
        assert_eq!(
            taxed_months(
                &car(Period::new(2020, 6).unwrap(), Some(true)),
                y2026(),
                5,
                Object::MarketValueList
            ),
            Ok(None)
        );
    }

    #[test]
    fn in_2015_the_object_is_the_volume_of_the_engine_not_the_list() {
        // пп. 267.2.1 ПКУ in the 2015 version: «використовувалися до 5 років і мають об'єм
        // циліндрів двигуна понад 3000 куб. см»; the mark of the list does not matter.
        let y2015 = Year::new(2015).unwrap();
        let rule = Object::EngineOver { cc: 3000 };
        let mut big = car(Period::new(2012, 3).unwrap(), None);
        big.registered_on = NaiveDate::from_ymd_opt(2012, 4, 15).unwrap();
        big.engine_cc = Some(4608);
        assert_eq!(taxed_months(&big, y2015, 5, rule), Ok(Some([true; 12])));
        let mut small = car(Period::new(2014, 5).unwrap(), Some(true));
        small.registered_on = NaiveDate::from_ymd_opt(2014, 6, 10).unwrap();
        small.engine_cc = Some(1991);
        small.listed = vec![(2015, true)];
        assert_eq!(taxed_months(&small, y2015, 5, rule), Ok(None));
        big.engine_cc = None;
        assert_eq!(taxed_months(&big, y2015, 5, rule), Err(NoEngineVolume));
    }
}
