//! Rules shared by every way of entering opening balances: the «Нове підприємство» wizard
//! (`org.create`, [`crate::setup`]) and the migration from BAS / 1С (`mod-migration`).

use chrono::NaiveDate;
use kernel::{Amount, Id};

use crate::error::Result;
use crate::posting::PostingReads;

/// A debt of a counterparty on the opening date (a row of `opening_balance.settlements` with a
/// positive amount).
#[derive(Debug, Clone, Copy)]
pub struct OpeningDebt<'a> {
    /// The organization is a VAT payer on the opening date.
    pub org_vat_payer: bool,
    pub counterparty: &'a Id,
    pub contract: Option<&'a Id>,
    /// `customer` or `supplier`.
    pub side: &'a str,
    /// The currency of the settlement; `None` for hryvnia.
    pub currency: Option<&'a Id>,
    /// The debt with VAT.
    pub amount: Amount,
    /// The opening date (the standard VAT rate in force on it).
    pub on: NaiveDate,
}

/// The VAT inside a debt on the opening date when the accountant gave none.
///
/// The debt comes from a shipment before the start of accounting: the first event has already taken
/// place (ПКУ п. 187.1 for sales, п. 198.2 for purchases), and its VAT was charged or credited in
/// the previous accounting system; the opening document only records the VAT inside the debt
/// (`vat_events`). The VAT is `amount × rate / (100 + rate)` at the basic rate on the opening date
/// (ПКУ п. 193.1, the list `vat_rates`) when the organization is a VAT payer, the settlement is in
/// hryvnia, the contract is neither an export (0 %, пп. 195.1.1 ПКУ) nor «без ПДВ» (regardless of a
/// buyer's residence), and a supplier is a VAT payer (a non-payer issues no tax invoice and charges
/// no VAT, п. 198.6 ПКУ); otherwise it is 0.
pub fn debt_vat_default(ctx: &dyn PostingReads, debt: &OpeningDebt<'_>) -> Result<Amount> {
    if !debt.org_vat_payer || debt.currency.is_some() {
        return Ok(Amount::ZERO);
    }
    let party = ctx.catalog_item_of("counterparty", debt.counterparty)?.data;
    // The mode of the contract decides, not the residence of the buyer: a debt of a nonresident
    // buyer under a contract of an ordinary mode bears VAT like a resident's (пп. «а» п. 185.1,
    // п. 186.1 ПКУ); a nonresident supplier is never a VAT payer (see below).
    if let Some(contract) = debt.contract
        && crate::accounting::catalogs::contract_vat_mode(ctx, contract)?
            .is_some_and(|m| m.is_export() || m.is_exempt())
    {
        return Ok(Amount::ZERO);
    }
    // The supplier's status on the date of the balance (dated card data).
    if debt.side != "CUSTOMER"
        && !crate::accounting::vat::counterparty_vat_payer_on(&party, debt.on)?
    {
        return Ok(Amount::ZERO);
    }
    // The basic rate on the opening date (the row «основна» of the list `vat_rates`).
    let rate = crate::accounting::vat::VatRates::on(ctx, debt.on)?.standard_percent()?;
    Ok(kernel::GrossAmount::from_amount(debt.amount)
        .split_vat(rate, kernel::Rounding::Kopeck)
        .vat())
}
