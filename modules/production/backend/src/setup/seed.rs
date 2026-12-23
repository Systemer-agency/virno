//! Seeder `production.expense_items`: the cost articles that the module's postings and closing
//! steps need, and the attributes of the core expense items that the module maps to its costing
//! articles (the extension fields of the expense item card).
//!
//! The inventory items (`production_materials`, `overhead_materials`) are not saved here: a new
//! card with a code of the module gets its typical attributes from the extension
//! (`ArticleAttrsOfExpenseItem::fill`), whichever seeder creates it first, so the database does not
//! depend on the order of the modules (D12).

use engine::acc::{self, ChartAccount};
use engine::core_catalogs::{ExpenseItemData, ExpenseKind};
use engine::kinds::{Division, ExpenseItem};
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

use crate::model::articles::{code, default_attrs, write};

/// A class 8 account that an expense item names as its element of operating costs (`costElement`:
/// 80–84, the accounts with the subconto «стаття витрат», «підрозділ»). Every item the module seeds
/// names one: if it were blank, an expense posted with the item that bypasses the stocks (energy
/// from a supplier, Кт 631) would go to 84 under the scheme «Класи 8 і 9»
/// (`engine::costs::cost_element`), regardless of the article's element.
type ElementAccount = ChartAccount<(Option<ExpenseItem>, Option<Division>)>;

/// Expense items that the module seeds: `(code, name, element)`, all on 23, kind direct. The
/// element is that of the costing article ([`default_attrs`], НП(С)БО 16 п. 21–26; the test below
/// keeps the two together): semis use 802 «Витрати комплектуючих виробів і напівфабрикатів», fuel
/// and energy use 803 «Витрати палива й енергії» (НП(С)БО 16 п. 22). The services of the auxiliary
/// shops, the distributed overhead and the defects are transfers inside the cost accounts (23, 91,
/// 24: no expense by element) and get 84 for completeness.
const SEEDED: &[(&str, &str, ElementAccount)] = &[
    (
        code::SEMIS_OWN,
        "Напівфабрикати власного виробництва",
        acc::COMPONENT_COSTS,
    ),
    (
        code::PURCHASED_SEMIS,
        "Купівельні напівфабрикати та комплектуючі",
        acc::COMPONENT_COSTS,
    ),
    (
        code::FUEL_ENERGY,
        "Паливо й енергія на технологічні цілі",
        acc::FUEL_AND_ENERGY_COSTS,
    ),
    (
        code::AUX_SERVICES,
        "Послуги допоміжних виробництв",
        acc::OTHER_OPERATING_COSTS,
    ),
    (
        code::OVERHEAD_VARIABLE,
        "ЗВВ змінні (розподілені)",
        acc::OTHER_OPERATING_COSTS,
    ),
    (
        code::OVERHEAD_FIXED,
        "ЗВВ постійні (розподілені)",
        acc::OTHER_OPERATING_COSTS,
    ),
    (
        code::DEFECTS,
        "Втрати від браку",
        acc::OTHER_OPERATING_COSTS,
    ),
];

/// Core items that get an explicit row of attributes at seeding: the core seeds them before every
/// module, so the order of the modules does not matter for them.
const MAPPED: &[&str] = &["salary", "esv", "depreciation", "utilities", "rent"];

/// The predefined items that [`seed`] creates (`ModuleBuilder::predefined`): the cost articles are
/// found by their codes, so their codes are fixed.
pub fn predefined() -> impl Iterator<Item = (&'static str, &'static str)> {
    SEEDED.iter().map(|(c, ..)| (ExpenseItem::CODE, *c))
}

/// Seeder `production.expense_items`: creates the module's cost articles with their attributes in
/// the first version of the card; a core item gets them through the catalog API (as its next
/// version).
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for (c, name, element) in SEEDED {
        if ctx.read().catalog_by_code(ExpenseItem::CODE, c)?.is_none() {
            // A direct cost on 23 «Виробництво» (Інструкція № 291, рахунок 23).
            let f = ExpenseItemData::F;
            let mut data = Row::new();
            data.write(f.account, acc::PRODUCTION.account());
            data.write(f.kind, ExpenseKind::Direct);
            data.write(f.cost_element, element.account());
            write(&mut data, default_attrs(c));
            engine::seeding::ensure_catalog_item(
                ctx,
                ExpenseItem::CODE,
                c,
                name,
                Value::Object(data),
            )?;
        }
    }
    for c in MAPPED {
        let Some(item) = ctx.read().catalog_by_code(ExpenseItem::CODE, c)? else {
            continue;
        };
        let mut data = item.data.clone();
        write(&mut data, default_attrs(c));
        if data == item.data {
            continue;
        }
        let input = CatalogItemInput {
            id: Some(item.id),
            data: Some(data),
            ..CatalogItemInput::default()
        };
        ctx.save_catalog_item(ExpenseItem::CODE, input)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::articles::Element;

    /// The class 8 element of every seeded item is a leaf of the chart and equals the element of
    /// its costing article: one element, declared on the core's card.
    #[test]
    fn seeded_elements_match_the_articles() {
        let chart = engine::Chart::from_accounts(engine::accounts::chart_291());
        for (c, name, element) in SEEDED {
            let e = element.code();
            assert!(chart.is_leaf(e), "{name}: {e} is not a leaf");
            assert_eq!(
                Element::of_class8(e),
                Some(default_attrs(c).element),
                "{name}: {e} is not the element of the article"
            );
        }
    }
}
