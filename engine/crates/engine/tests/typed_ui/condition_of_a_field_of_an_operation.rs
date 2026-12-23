//! The visibility of an operation field comes from the variants: a separate `visible_when` would
//! silently overwrite it.
use engine::kernel::Amount;
use engine::typed::DocOperation;

#[derive(DocOperation)]
enum PayOp {
    #[op(code = "BANK_FEE", label = "Комісія")]
    BankFee {
        #[field(label = "Сума комісії", visible_when(engine::meta::Condition::field_in("foreign", &["true"])))]
        fee: Option<Amount>,
    },
}

fn main() {}
