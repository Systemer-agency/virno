//! The category of an enterprise (Закон № 996-XIV, ст. 2 ч. 2) is determined by the assets on 31.12
//! of the previous year (line 1300), the net revenue of the previous year (line 2000) and the
//! average number of employees. The thresholds are in euros, and the figures are converted at the
//! average annual official NBU rate of that year (`statements.eur_avg_rate_<рік>`). An enterprise
//! belongs to a category when it meets at least two of the three criteria; when the criteria give
//! three different categories, it belongs to the middle one. Both rules are the median of the
//! three. Borders are inclusive («до … включно»). The conversion is exact: `A / k ≤ T` is checked
//! as `A ≤ T × k`.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// A decimal figure of the category, with its meaning in the type. Method responses write it as the
/// decimal number it is (a string of its digits with the scale kept: `"350000"`, `"47.0635"`), and
/// it has its own name in `rpc.discover`.
macro_rules! decimal_figure {
    ($(#[$doc:meta])* $name:ident, $schema:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        #[repr(transparent)]
        pub struct $name(Decimal);

        impl $name {
            pub const ZERO: $name = $name(Decimal::ZERO);

            pub fn new(value: Decimal) -> Self {
                $name(value)
            }

            /// The figure as a decimal number (the views, the store).
            pub fn decimal(self) -> Decimal {
                self.0
            }

            pub fn is_zero(self) -> bool {
                self.0.is_zero()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(&self.0, f)
            }
        }

        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                $schema.into()
            }

            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "type": "string",
                    "pattern": "^-?\\d+(\\.\\d+)?$",
                })
            }
        }
    };
}

decimal_figure!(
    /// An amount in euros: a threshold of a category or an indicator converted at the average
    /// annual rate. Not hryvnias: it is compared with hryvnias only through [`EurRate`].
    Eur,
    "StatementsEur"
);

decimal_figure!(
    /// An indicator of the previous year in hryvnias as the books or the comparatives give it (line
    /// 1300, line 2000). The type does not round it to the kopeck; comparatives in thousands give
    /// whole hryvnias.
    Hryvnias,
    "StatementsHryvnias"
);

decimal_figure!(
    /// The average annual official NBU euro rate of a year (`statements.eur_avg_rate_<рік>`), in
    /// hryvnias per euro.
    EurRate,
    "StatementsEurRate"
);

impl EurRate {
    /// The hryvnias of `eur` at the rate, exact (the borders of the category are checked as
    /// `A ≤ T × k`, without a rounding).
    pub fn hryvnias(self, eur: Eur) -> Hryvnias {
        Hryvnias(eur.0 * self.0)
    }

    /// `uah` in euros at this rate, rounded to the cent half away from zero by the program's money
    /// rounding rule (`Rounding::Kopeck`; scenario
    /// `statements/category-eur-half-cent-away-from-zero`). Used for display only: the category is
    /// decided by [`EurRate::hryvnias`]. Zero without a rate.
    pub fn euros(self, uah: Hryvnias) -> Eur {
        if self.0.is_zero() {
            return Eur::ZERO;
        }
        Eur(kernel::Rounding::Kopeck.apply(uah.0 / self.0))
    }
}

/// Category of an enterprise.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    Hash,
    schemars::JsonSchema,
    engine::CodeEnum,
)]
#[schemars(rename = "StatementsCategory")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[code_enum(closed)]
pub enum Category {
    #[value(code = "MICRO", label = "мікропідприємство")]
    Micro,
    #[value(code = "SMALL", label = "мале підприємство")]
    Small,
    #[value(code = "MEDIUM", label = "середнє підприємство")]
    Medium,
    #[value(code = "LARGE", label = "велике підприємство")]
    Large,
}

impl Category {
    /// The category on the organization card (`enterpriseCategory`).
    pub fn of(c: engine::core_catalogs::EnterpriseCategory) -> Category {
        use engine::core_catalogs::EnterpriseCategory as E;
        match c {
            E::Micro => Category::Micro,
            E::Small => Category::Small,
            E::Medium => Category::Medium,
            E::Large => Category::Large,
        }
    }

    /// The simplest set of statements the category may file (ст. 11 Закону № 996-XIV): micro files
    /// 1-мс/2-мс, small 1-м/2-м, medium and large the full set.
    pub fn simplest_framework(self) -> crate::model::edition::Framework {
        use crate::model::edition::Framework;
        match self {
            Category::Micro => Framework::Micro,
            Category::Small => Framework::Small,
            Category::Medium | Category::Large => Framework::Full,
        }
    }
}

/// Thresholds of a category: assets and revenue in euros, average number of employees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsThreshold")]
#[serde(rename_all = "camelCase")]
pub struct Threshold {
    pub assets_eur: Eur,
    pub revenue_eur: Eur,
    pub employees: i64,
}

/// Thresholds of micro, small and medium enterprises (a large one is above medium).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsThresholds")]
#[serde(rename_all = "camelCase")]
pub struct Thresholds {
    pub micro: Threshold,
    pub small: Threshold,
    pub medium: Threshold,
}

/// Indicators of the previous year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsIndicators")]
#[serde(rename_all = "camelCase")]
pub struct Indicators {
    /// Line 1300 on 31.12, hryvnias.
    pub assets: Hryvnias,
    /// Line 2000 for the year, hryvnias.
    pub revenue: Hryvnias,
    /// Average number of employees (Інструкція № 286).
    pub employees: i64,
    /// Average annual NBU rate of the euro.
    pub rate: EurRate,
}

/// Result of the computation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsCategorized")]
#[serde(rename_all = "camelCase")]
pub struct Categorized {
    pub by_assets: Category,
    pub by_revenue: Category,
    pub by_employees: Category,
    pub category: Category,
}

fn by_money(
    value: Hryvnias,
    rate: EurRate,
    t: &Thresholds,
    pick: fn(&Threshold) -> Eur,
) -> Category {
    let fits = |th: &Threshold| value <= rate.hryvnias(pick(th));
    if fits(&t.micro) {
        Category::Micro
    } else if fits(&t.small) {
        Category::Small
    } else if fits(&t.medium) {
        Category::Medium
    } else {
        Category::Large
    }
}

/// Category by the three indicators (median, inclusive borders).
pub fn categorize(ind: &Indicators, t: &Thresholds) -> Categorized {
    let by_assets = by_money(ind.assets, ind.rate, t, |x| x.assets_eur);
    let by_revenue = by_money(ind.revenue, ind.rate, t, |x| x.revenue_eur);
    let by_employees = if ind.employees <= t.micro.employees {
        Category::Micro
    } else if ind.employees <= t.small.employees {
        Category::Small
    } else if ind.employees <= t.medium.employees {
        Category::Medium
    } else {
        Category::Large
    };
    let mut v = [by_assets, by_revenue, by_employees];
    v.sort();
    Categorized {
        by_assets,
        by_revenue,
        by_employees,
        category: v[1],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The thresholds of Закон № 996-XIV, ст. 2 ч. 2 (у редакції Закону № 2164-VIII, з 01.01.2018)
    /// — the built-in versions of the norms `statements.category_*`.
    fn law_2018() -> Thresholds {
        let t = |a: i64, r: i64, n: i64| Threshold {
            assets_eur: Eur(Decimal::from(a)),
            revenue_eur: Eur(Decimal::from(r)),
            employees: n,
        };
        Thresholds {
            micro: t(350_000, 700_000, 10),
            small: t(4_000_000, 8_000_000, 50),
            medium: t(20_000_000, 40_000_000, 250),
        }
    }
    use rust_decimal_macros::dec;

    fn ind(assets: Decimal, revenue: Decimal, employees: i64) -> Indicators {
        Indicators {
            assets: Hryvnias::new(assets),
            revenue: Hryvnias::new(revenue),
            employees,
            rate: EurRate::new(dec!(47.0635)),
        }
    }

    /// Приклад: рік 2026 за показниками 2025 року, курс 47,0635.
    #[test]
    fn fs3_examples() {
        let t = law_2018();
        // A: 335 716,64 € (micro), 764 923,99 € (small), 12 (small) → small
        let a = categorize(&ind(dec!(15800000), dec!(36000000), 12), &t);
        assert_eq!(
            (a.by_assets, a.by_revenue, a.by_employees, a.category),
            (
                Category::Micro,
                Category::Small,
                Category::Small,
                Category::Small
            )
        );
        // B: micro, micro, small → micro
        let b = categorize(&ind(dec!(10000000), dec!(30000000), 15), &t);
        assert_eq!(b.category, Category::Micro);
        assert_eq!(b.by_employees, Category::Small);
        // C: 3 000 000 € small, 30 000 000 € medium, 8 micro → small (медіана)
        let c = categorize(&ind(dec!(141190500), dec!(1411905000), 8), &t);
        assert_eq!(
            (c.by_assets, c.by_revenue, c.by_employees, c.category),
            (
                Category::Small,
                Category::Medium,
                Category::Micro,
                Category::Small
            )
        );
        // D: exactly 350 000,00 €, and the border is inclusive, so micro.
        let d = categorize(&ind(dec!(16472225), dec!(33000000), 10), &t);
        assert_eq!(
            (d.by_assets, d.by_revenue, d.by_employees, d.category),
            (
                Category::Micro,
                Category::Small,
                Category::Micro,
                Category::Micro
            )
        );
        // D′: 16 472 225,01 → 350 000,0002 € > межі → small, small, micro → small
        let d2 = categorize(&ind(dec!(16472225.01), dec!(33000000), 10), &t);
        assert_eq!(d2.by_assets, Category::Small);
        assert_eq!(d2.category, Category::Small);
    }

    #[test]
    fn large_and_frameworks() {
        let t = law_2018();
        let l = categorize(&ind(dec!(2000000000), dec!(3000000000), 300), &t);
        assert_eq!(l.category, Category::Large);
        assert_eq!(
            Category::Medium.simplest_framework(),
            crate::model::edition::Framework::Full
        );
        assert_eq!(Category::parse("SMALL"), Some(Category::Small));
        assert_eq!(Category::Small.label(), "мале підприємство");
    }
}
