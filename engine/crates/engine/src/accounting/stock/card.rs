//! «Картка складського обліку»: the `stock` movements of one item in one warehouse over a period,
//! with the running balance. The module that keeps the report provides the drill-down to it
//! (`m.contribute::<StockCard>(StockCardDrill(drill))`). Reports of other modules open it by its
//! meaning ([`inventory.stock_card`]: the drill-down from «Відомість руху ПММ» to the card of a
//! fuel in a tank), not by the code of another module's report.

use chrono::NaiveDate;
use kernel::Id;

use crate::platform::app::{App, Optional, Point};
use crate::platform::report::Drill;

/// The drill-down to the card of `item` in `warehouse` (the values of the `stock` dimensions, ids
/// as text) of `org` over `from`–`to`.
pub type CardDrill =
    fn(org: &Id, from: NaiveDate, to: NaiveDate, warehouse: &str, item: &str) -> Drill;

/// The extension point of the card (`Optional`): the drill-down of the report's module. If none is
/// provided, the application has no card; a second module providing one is D08.
pub struct StockCard;

/// What [`StockCard`] takes: the drill-down to the card.
pub struct StockCardDrill(pub CardDrill);

// surface: the StockCard extension point (`Optional`)
impl Point for StockCard {
    type Item = StockCardDrill;
    type Arity = Optional;
    const NAME: &'static str = "stock_card_drill";
}

/// The drill-down to the card of `item` in `warehouse` of `org` over `from`–`to`; `None` if no
/// module of the application keeps the card.
pub fn stock_card(
    app: &App,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    warehouse: &str,
    item: &str,
) -> Option<Drill> {
    let StockCardDrill(drill) = app.port::<StockCard>()?;
    Some(drill(org, from, to, warehouse, item))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::platform::app::{AppBuilder, Module};

    fn card(org: &Id, from: NaiveDate, to: NaiveDate, warehouse: &str, item: &str) -> Drill {
        Drill::report(
            "card",
            Value::String(format!("{org} {from} {to} {warehouse} {item}")),
        )
    }

    #[repr(transparent)]
    struct Keeper(&'static str);

    /// The owner of the extension point (the core in the application).
    struct Owner;

    impl Module for Owner {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("owner", "owner")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            m.app().core().point::<StockCard>();
        }
    }

    impl Module for Keeper {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            m.contribute::<StockCard>(StockCardDrill(card));
        }
    }

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn the_drill_is_the_one_its_module_gives() {
        let none = AppBuilder::new().module(Owner).build().unwrap();
        let org = Id::new();
        assert_eq!(
            stock_card(
                &none,
                &org,
                date("2026-11-01"),
                date("2026-11-30"),
                "w",
                "i"
            ),
            None
        );
        let app = AppBuilder::new()
            .module(Owner)
            .module(Keeper("keeper"))
            .build()
            .unwrap();
        assert_eq!(
            stock_card(&app, &org, date("2026-11-01"), date("2026-11-30"), "w", "i"),
            Some(card(&org, date("2026-11-01"), date("2026-11-30"), "w", "i"))
        );
    }

    #[test]
    fn a_second_module_giving_the_card_fails_the_build() {
        let err = match AppBuilder::new()
            .module(Owner)
            .module(Keeper("first"))
            .module(Keeper("second"))
            .build()
        {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains(
                "D08 [second] точка «stock_card_drill» має лише один внесок, а внесли «first» і «second»"
            ),
            "{err}"
        );
    }
}
