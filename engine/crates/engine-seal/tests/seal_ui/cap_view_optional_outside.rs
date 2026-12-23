//! An optional field of a marker is a field of its view, named by its identifier, so a name the
//! view does not have does not compile.
use engine::Cap;
use engine::cash::DealView;
use engine::settlements::Side;

engine::cap_kind!(
    pub SupplySupplierBank = Cap::Supply(Side::Supplier), view = DealView,
    optional = [bank_account]
);

fn main() {
    let _ = SupplySupplierBank;
}
