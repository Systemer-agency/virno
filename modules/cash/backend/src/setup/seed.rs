//! The catalog items that the module seeds: the expense items its documents use by default, and the
//! payee details of the taxes paid to a Treasury account in м. Київ opened for the city as a whole
//! (the military levy and the VAT) and of the ЄСВ of an employer (the city account of ГУ ДПС у м.
//! Києві; `engine::accounting::cash::treasury`).

use engine::acc;
use engine::accounting::cash::treasury;
use engine::accounting::catalogs::{ExpenseItemData, ExpenseKind, TaxData, TaxDataDraft};
use engine::kinds::{ExpenseItem, Tax};
use engine::prelude::*;
use engine::typed::{Body, Kind, TypedRow};

use crate::documents::currency_sale::COST_ITEM;
use crate::documents::money_common::ACQUIRING_FEE_ITEM;

/// The expense item of the purchase of currency (Дт 942).
pub const CURRENCY_PURCHASE_ITEM: &str = "currency_purchase";

/// The predefined expense items the module seeds ([`seed`]), in its order.
pub const EXPENSE_ITEMS: [&str; 3] = [CURRENCY_PURCHASE_ITEM, COST_ITEM, ACQUIRING_FEE_ITEM];

/// The seeder `cash.items`: the expense items that the module's documents use by default, for the
/// purchase of currency, its sale and the acquiring commission (in this order).
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    seed_items(ctx)?;
    seed_currency_sale_items(ctx)?;
    seed_acquiring_items(ctx)
}

/// The expense item of the currency purchase. The amount paid above the НБУ rate goes to 942
/// (Інструкція № 291; the account of an item is only a hint, as the entry takes the account from
/// the policy option `cash.currencyPurchaseLossAccount`).
fn seed_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        CURRENCY_PURCHASE_ITEM,
        "Різниця від купівлі іноземної валюти",
        item_data(acc::CURRENCY_TRADING_EXPENSES.account(), ExpenseKind::Other),
    )?;
    Ok(())
}

/// The expense item of the negative difference of a sale of currency (Дт 942) used by «Продаж
/// валюти»: the book value of the currency sold is no expense (НП(С)БО 16 п. 9.6).
fn seed_currency_sale_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        COST_ITEM,
        "Різниця від продажу іноземної валюти",
        item_data(acc::CURRENCY_TRADING_EXPENSES.account(), ExpenseKind::Other),
    )?;
    Ok(())
}

/// Seeds the expense item of the acquiring commission («Комісія за еквайринг» → 92, administrative
/// expenses, П(С)БО 16 п. 18), unless mod-retail seeded it first.
fn seed_acquiring_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    engine::seeding::ensure_catalog_item(
        ctx,
        ExpenseItem::CODE,
        ACQUIRING_FEE_ITEM,
        "Комісія за еквайринг",
        item_data(acc::ADMINISTRATIVE_EXPENSES.account(), ExpenseKind::Admin),
    )?;
    Ok(())
}

/// The card of an expense item: its account and kind (in this order).
fn item_data(account: engine::typed::Account, kind: ExpenseKind) -> Value {
    let f = ExpenseItemData::F;
    Body::new().set(f.account, account).set(f.kind, kind).into()
}

/// The taxes paid to a Treasury account in м. Київ opened for the city as a whole
/// (`engine::accounting::cash::treasury`), as (code of the item, its code of the budget
/// classification, code of the table row that holds its account). They are the military levy of tax
/// agents (the core), of a FOP and of a legal entity on the single tax (`mod-fop`, which seeds its
/// own items after this module, fills them itself in a new database), the VAT (14060100) and the
/// ЄСВ of an employer (the city account of ГУ ДПС у м. Києві). The PDFO, the profit tax and the
/// single tax are credited by districts of Kyiv and are not listed: the accountant enters the payee
/// in the card of the tax, and a payment without one asks for it.
const KYIV_CITY_TAXES: &[(&str, &str, &str)] = &[
    ("military_levy", "11011000", "11011000"),
    ("military_levy_fop", "11011700", "11011700"),
    ("military_levy_legal", "11011800", "11011800"),
    // The levy of a FOP on the general system: the card keeps 11011000, the list of ГУ ДПС у м.
    // Києві has the account of the row 11011001 (річне декларування) for it.
    ("military_levy_fop_general", "11011000", "11011001"),
    (
        "vat",
        engine::accounting::catalogs::VAT_BUDGET_CODE,
        engine::accounting::catalogs::VAT_BUDGET_CODE,
    ),
    // The ЄСВ of an employer: the account of ГУ ДПС у м. Києві for the whole city (symbol 201).
    ("esv", "71040000", "71040000"),
];

/// The revision of [`seed_tax_payees`]: a release that changes the accounts of the city
/// ([`KYIV_CITY_TAXES`]) raises it, and a database of epoch 9 runs the seeder again, so the cards
/// still without a payee get the account in use.
pub const TAX_PAYEES_REVISION: &str = "3";

/// Fills the payee details of the basic taxes (`cash.tax_payees`): each tax of [`KYIV_CITY_TAXES`]
/// without a payee gets the account of the city in use today
/// (`engine::accounting::cash::treasury`), while a payment takes the account of its own date. What
/// the accountant entered is kept.
///
/// A database whose organizations are all outside м. Київ (by their КАТОТТГ codes; a run of a new
/// revision over an existing database) gets none: its taxes are credited to the budget of its own
/// community, and the program does not put the accounts of Київ there on its own (the organization
/// card names the tax cards that keep them, `engine.org_tax_payees_of_kyiv`).
///
/// Without the set of accounts (the reference data pack is not loaded) no payee is filled, as for a
/// district tax. The seeder runs again when the set first reaches the database
/// (`engine::app::Seed::reading`). A card with any of the three details counts as the accountant's.
pub fn seed_tax_payees(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let orgs = ctx.organizations()?;
    let mut all_outside = !orgs.is_empty();
    for o in &orgs {
        all_outside &= treasury::community_outside_kyiv(o)?.is_some();
    }
    if all_outside {
        return Ok(());
    }
    let today = ctx.today();
    let accounts = treasury::accounts(&*ctx)?;
    for (code, budget_code, row) in KYIV_CITY_TAXES {
        let Some(a) = treasury::account_on(&accounts, row, today) else {
            continue;
        };
        fill_payee(
            ctx,
            code,
            |card| {
                text(&card.budget_code) == *budget_code
                    && [&card.payee_name, &card.payee_code, &card.payee_iban]
                        .into_iter()
                        .all(|v| text(v).is_empty())
            },
            &a.payee,
            &a.payee_code,
            &a.iban,
        )?;
    }
    Ok(())
}

/// A payee detail of the card, trimmed (blank if not filled).
fn text(v: &Option<String>) -> &str {
    // saturate: a detail that is not filled is blank, and then the card is filled
    v.as_deref().map(str::trim).unwrap_or_default()
}

/// Writes the payee details into the card of the tax `code` if `when` allows it.
fn fill_payee(
    ctx: &mut WriteCtx<'_>,
    code: &str,
    when: impl Fn(&TaxDataDraft) -> bool,
    name: &str,
    payee_code: &str,
    iban: &str,
) -> Result<()> {
    let Some(item) = ctx.catalog_by_code(Tax::CODE, code)? else {
        return Ok(());
    };
    // saturate(input): `fill_payee` reads the input of a form, a card or a draft before its save — the generic check of the save names a malformed field
    if !when(&item.data_draft::<TaxData>().value) {
        return Ok(());
    }
    let f = TaxData::F;
    let mut data = item.data.clone();
    data.write(f.payee_name, name.to_string());
    data.write(f.payee_code, payee_code.to_string());
    data.write(f.payee_iban, iban.to_string());
    ctx.save_catalog_item(
        Tax::CODE,
        CatalogItemInput {
            id: Some(item.id),
            data: Some(data),
            ..Default::default()
        },
    )?;
    Ok(())
}
