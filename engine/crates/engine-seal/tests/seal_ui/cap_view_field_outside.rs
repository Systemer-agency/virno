//! A consumer reads only the fields of the view of its marker — those
//! `App::build` checks in every type with the capability. The bank account is not a field of
//! `DealView`: reading it through `SupplySupplierDeal` does not compile (`SupplySupplierPaid`
//! reads it, optional).
use engine::caps::refs::SupplySupplierDeal;
use engine::typed::{Basis, ByCap};

fn bank_account(basis: &<ByCap<SupplySupplierDeal> as Basis>::Read) -> bool {
    basis.view.bank_account.is_some()
}

fn main() {
    let _ = bank_account;
}
