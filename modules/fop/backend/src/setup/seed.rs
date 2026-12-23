//! The seeder `fop.catalogs`: creates the payer's taxes and the expense items for their accruals
//! (`model::taxes`), each once, and gives the military levy a default payee (the Treasury account
//! in м. Київ). The kinds of activity are the classes of the core classifier `kved` (ДК 009:2010,
//! all 615 classes).

use engine::core_catalogs::{ExpenseItemData, TaxData};
use engine::kinds::{ExpenseItem, Tax};
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

use engine::accounting::cash::treasury;

use crate::model::taxes::{FopExpense, FopTax};

/// The Treasury account in м. Київ (for the city as a whole) that the tax is paid to on `date`
/// (`engine::accounting::cash::treasury`). It covers the military levy of a FOP and of a legal
/// entity on the single tax, and the military levy of a FOP on the general system; the last one
/// goes to the account of the row 11011001 (річне декларування) in the list of ГУ ДПС у м. Києві,
/// while its item keeps the code 11011000 of the classification (the classification has no
/// 11011001). The single tax and the PDFO are credited by the districts of Kyiv, and the ЄСВ is
/// paid to an account of the tax body, so there is none for them. The account is picked among
/// `accounts` (the set of the reference data pack in the database); without it there is none.
fn kyiv_account(
    accounts: &[treasury::TreasuryAccount],
    t: FopTax,
    date: chrono::NaiveDate,
) -> Option<treasury::TreasuryAccount> {
    match t {
        FopTax::MilitaryLevyFop | FopTax::MilitaryLevyLegal => {
            treasury::account_on(accounts, t.budget_code(), date)
        }
        FopTax::MilitaryLevyFopGeneral => {
            treasury::account_on(accounts, MILITARY_LEVY_DECLARED, date)
        }
        FopTax::SingleTaxFop | FopTax::SingleTaxLegal | FopTax::EsvSelf | FopTax::PdfoFop => None,
    }
}

/// The code of the row of the list of ГУ ДПС у м. Києві the military levy of the individuals by
/// their annual declaration is paid to (not a code of the classification).
const MILITARY_LEVY_DECLARED: &str = "11011001";

/// The predefined items the seeder creates (`ModuleBuilder::predefined`): the taxes and the expense
/// items of the payer are found by their codes, so the codes must not change.
pub fn predefined() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> =
        FopTax::ALL.iter().map(|t| (Tax::CODE, t.code())).collect();
    out.extend(
        FopExpense::ALL
            .iter()
            .map(|e| (ExpenseItem::CODE, e.code())),
    );
    out
}

pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let today = ctx.today();
    let accounts = treasury::accounts(&*ctx)?;
    for t in FopTax::ALL {
        if ctx.read().catalog_by_code(Tax::CODE, t.code())?.is_none() {
            let mut data = Row::new();
            // The sub-account of the kind of the payment (Інструкція № 291, рах. 64, 65).
            data.write(
                TaxData::F.account,
                engine::typed::Account::parse(t.root().code(), &ctx.chart()?)?,
            );
            data.write(TaxData::F.budget_code, t.budget_code().to_string());
            if let Some(a) = kyiv_account(&accounts, t, today) {
                // The default payee, as `mod-cash` seeds it for the base taxes. `mod-cash` runs
                // before this module, so the items of a new database are filled here.
                data.write(TaxData::F.payee_name, a.payee);
                data.write(TaxData::F.payee_code, a.payee_code);
                data.write(TaxData::F.payee_iban, a.iban);
            }
            engine::seeding::ensure_catalog_item(
                ctx,
                Tax::CODE,
                t.code(),
                t.name(),
                Value::Object(data),
            )?;
        }
    }
    for e in FopExpense::ALL {
        if ctx
            .read()
            .catalog_by_code(ExpenseItem::CODE, e.code())?
            .is_none()
        {
            let mut data = Row::new();
            // The accruals of the taxes of the payer go to 949 (the technical ledger of a FOP).
            data.write(
                ExpenseItemData::F.account,
                engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),
            );
            engine::seeding::ensure_catalog_item(
                ctx,
                ExpenseItem::CODE,
                e.code(),
                e.name(),
                Value::Object(data),
            )?;
        }
    }
    Ok(())
}
