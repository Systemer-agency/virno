//! What the module adds to objects it does not own: one file per target, with its fields and
//! behavior together.
//!
//! * [`vehicle`]: the section «Транспортний податок» of the shared vehicle card;
//! * [`tax`]: the flag «Місцевий податок» in the core tax catalog;
//! * [`fixed_asset`]: the land plots and real estate of a fixed asset (its related objects);
//! * [`cash.bank_payment`]: on a bank payment, the community whose budget a local tax goes to, its
//!   check and the movement of `localtax.settlements` (with the service
//!   `crate::ports::budget_payee`).

pub mod bank_payment;
pub mod fixed_asset;
pub mod tax;
pub mod vehicle;

use engine::ModuleBuilder;

/// Registers the extensions.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<fixed_asset::LocalTaxObjectsOfAsset>()
        .extend::<vehicle::TransportTaxOnVehicle>()
        .extend::<tax::LocalOfTax>()
        .extend::<bank_payment::LocalTaxOnBankPayment>();
}
