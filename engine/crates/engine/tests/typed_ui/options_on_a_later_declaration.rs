//! A field shared by several operations has its options on the first declaration; a later one that
//! gives options (here another hint) would silently overwrite them.
use engine::kinds::Counterparty;
use engine::typed::{DocOperation, Ref};

#[derive(DocOperation)]
enum PayOp {
    #[op(code = "SUPPLIER_PAYMENT", label = "Оплата постачальнику")]
    SupplierPayment {
        #[field(label = "Контрагент")]
        counterparty: Ref<Counterparty>,
    },
    #[op(code = "LOAN", label = "Кредит")]
    Loan {
        #[field(hint = "Кредитор")]
        counterparty: Ref<Counterparty>,
    },
}

fn main() {}
