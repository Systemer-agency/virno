//! One field of two operations has one type.
use engine::typed::{DocOperation, Ref};

engine::catalog_kind!(Counterparty = "counterparty");

#[derive(DocOperation)]
enum PayOp {
    #[op(code = "SUPPLIER_PAYMENT", label = "Оплата постачальнику")]
    SupplierPayment {
        #[field(label = "Контрагент")]
        counterparty: Ref<Counterparty>,
    },
    #[op(code = "LOAN", label = "Кредит")]
    Loan { counterparty: String },
}

fn main() {}
