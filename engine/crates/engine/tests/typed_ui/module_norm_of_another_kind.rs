//! A key of a module whose description does not match the kind of its value: an amount for a
//! parameter of the kind `DECIMAL` does not compile, because the constructor checks the kind in a
//! `const` (`engine::norms::keys`).
use engine::norms::NormKind;
use engine::norms::keys::{self, Norm};

const FEE: Norm<engine::kernel::Amount> = Norm::amount(keys::def(
    "test_fee",
    "Тест: збір, грн",
    NormKind::Decimal,
    Some(2),
));

fn main() {
    let _ = FEE.code();
}
