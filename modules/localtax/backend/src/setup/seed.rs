//! The module's seeders: taxes with budget classification codes, expense items and the usual
//! pollutants of п. 243.1, 243.4 ПКУ (their rates are the norms `localtax.eco_air_rates` and
//! `localtax.eco_co2_rate`, not the cards). The structures of the catalogs write the cards (the
//! core `TaxData`, `ExpenseItemData`; the module `PollutantData`).

use engine::acc;
use engine::core_catalogs::{ExpenseItemData, ExpenseKind, TaxData};
use engine::kinds::{ExpenseItem, Tax};
use engine::prelude::*;
use engine::typed::{Body, Kind};

use crate::extensions::tax::LocalOfTax;
use crate::model::catalogs::{Pollutant, PollutantData};
use crate::model::taxes::{LocalTax, TaxExpense};

/// The module's taxes ([`LocalTax`]) with their account (641), budget classification code
/// (Класифікація доходів бюджету, наказ МФУ від 14.01.2011 № 11, ред. від 08.07.2026 —
/// zakon.rada.gov.ua/rada/show/v0011201-11) and whether they are paid to the budget of the object's
/// community.
pub const TAXES: [LocalTax; 11] = LocalTax::ALL;

/// The expense items of the module.
pub const EXPENSE_ITEMS: [TaxExpense; 6] = TaxExpense::ALL;

/// Pollutants: the codifier code (додаток 7 до декларації екологічного податку, наказ Мінфіну від
/// 17.08.2015 № 715 — zakon.rada.gov.ua/laws/show/z1052-15), the name in п. 243.1 ПКУ and whether
/// it is CO₂. The rate of a п. 243.1 row is looked up by the card's code
/// (`localtax.eco_air_rates`).
pub const POLLUTANTS: &[(&str, &str, bool)] = &[
    ("243.1.001", "Азоту оксиди", false),
    ("243.1.003", "Ангідрид сірчистий", false),
    ("243.1.009", "Вуглецю окис", false),
    ("243.1.012", "Тверді речовини", false),
    ("243.4.001", "Двоокис вуглецю", true),
];

/// A module tax's card: the core `TaxData`, then the flag `local`, written even when `false` so
/// that it matches the cards stored by earlier seeders (a structure leaves a `false` flag out).
fn tax_card(tax: LocalTax) -> Value {
    let card = TaxData {
        account: acc::TAXES.account(),
        budget_code: Some(tax.budget_code().to_string()),
        payee_name: None,
        payee_code: None,
        payee_iban: None,
    };
    Body::of(&card).set(LocalOfTax::F.local, tax.local()).into()
}

/// The card of a module expense item: administrative expenses (92).
fn expense_card() -> Value {
    Body::of(&ExpenseItemData {
        account: Some(acc::ADMINISTRATIVE_EXPENSES.account()),
        kind: Some(ExpenseKind::Admin),
        cost_element: None,
    })
    .into()
}

/// The card of a pollutant of [`POLLUTANTS`]: `co2` (`false` too) and the norm; the rate is the
/// norm of the row (the basis «названа в ПКУ» by default).
fn pollutant_card(co2: bool) -> Value {
    let f = PollutantData::F;
    let norm = if co2 {
        "п. 243.4 ПКУ"
    } else {
        "п. 243.1 ПКУ"
    };
    Body::new()
        .set(f.co2, co2)
        .set(f.norm, norm.to_string())
        .into()
}

/// The predefined items the seeder creates (`ModuleBuilder::predefined`). Code finds the taxes,
/// expense items and pollutants by their codes (a п. 243.1 ПКУ rate by the card's code), so the
/// codes must not change.
pub fn predefined() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> =
        TAXES.iter().map(|t| (Tax::CODE, t.code())).collect();
    out.extend(EXPENSE_ITEMS.iter().map(|e| (ExpenseItem::CODE, e.code())));
    out.extend(
        POLLUTANTS
            .iter()
            .map(|(code, _, _)| (Pollutant::CODE, *code)),
    );
    out
}

/// Seeder `localtax.catalogs`: adds the items that the database does not have yet.
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for tax in TAXES {
        engine::seeding::ensure_catalog_item(
            ctx,
            Tax::CODE,
            tax.code(),
            tax.name(),
            tax_card(tax),
        )?;
    }
    for item in EXPENSE_ITEMS {
        engine::seeding::ensure_catalog_item(
            ctx,
            ExpenseItem::CODE,
            item.code(),
            item.name(),
            expense_card(),
        )?;
    }
    for (code, name, co2) in POLLUTANTS {
        engine::seeding::ensure_catalog_item(
            ctx,
            Pollutant::CODE,
            code,
            name,
            pollutant_card(*co2),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The cards the seeder writes are the JSON it wrote before the structures.
    #[test]
    fn the_seeded_cards_are_the_same_json() {
        // Comparing as text also compares the order of the keys, which is that of the stored JSON
        // (the dumps of the demo databases).
        let same = |card: Value, expected: Value| {
            assert_eq!(card.to_string(), expected.to_string());
        };
        same(
            tax_card(LocalTax::Eco),
            json!({"account": "641", "budgetCode": "19010100", "local": false}),
        );
        same(expense_card(), json!({"account": "92", "kind": "ADMIN"}));
        same(
            pollutant_card(false),
            json!({"co2": false, "norm": "п. 243.1 ПКУ"}),
        );
    }
}
