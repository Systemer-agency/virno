//! Typed reads of a «Виплати» row by the fields of [`PaymentLine`] (a blank amount is zero, a blank
//! account is empty, as the getters read them).

use engine::prelude::*;
use engine::typed::{FieldId, TypedRow};

use super::{PaymentAccount, PaymentLine};

/// The employee of the row.
pub fn employee(row: &Row) -> Result<Option<Id>> {
    Ok(row.read(PaymentLine::F.employee)?.map(|e| e.id()))
}

/// The employee of the row, required.
pub fn employee_req(row: &Row) -> Result<Id> {
    Ok(row.read_req(PaymentLine::F.employee)?.id())
}

/// The contract of an advance of the row.
pub fn contract(row: &Row) -> Result<Option<Id>> {
    Ok(row.read(PaymentLine::F.contract)?.map(|c| c.id()))
}

/// The act the row pays (its own field).
pub fn act(row: &Row) -> Result<Option<Id>> {
    Ok(row.read(PaymentLine::F.act)?.map(|a| a.id()))
}

/// The settlement account of the row (`661`, `663`, `685`), or none if it is blank or unknown.
pub fn account_opt(row: &Row) -> Result<Option<String>> {
    Ok(row
        .read(PaymentLine::F.account)?
        .map(|a| a.code().to_string()))
}

/// [`account_opt`], with a blank account as empty.
pub fn account(row: &Row) -> Result<String> {
    // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
    Ok(account_opt(row)?.unwrap_or_default())
}

/// Sets the settlement account of the row (a code of [`PaymentAccount`]).
pub fn set_account(row: &mut Row, code: &str) {
    if let Some(a) = PaymentAccount::parse(code) {
        row.write(PaymentLine::F.account, a);
    }
}

/// An amount of the row (blank — zero).
pub fn amount(row: &Row, field: FieldId<Amount, impl Sized>) -> Result<Amount> {
    // saturate: a field of the document or its row: a blank or malformed value reads as not
    // entered; the typed check of the document reports a malformed one
    Ok(row.read(field)?.unwrap_or_default())
}
