//! The order of the form fields names every field.
use engine::kinds::{Counterparty, Tax};
use engine::typed::{DocOperation, Ref};

#[derive(DocOperation)]
#[op_fields(order(counterparty))]
enum PayOp {
    #[op(code = "SUPPLIER_PAYMENT", label = "Оплата постачальнику")]
    SupplierPayment {
        #[field(label = "Контрагент")]
        counterparty: Ref<Counterparty>,
    },
    #[op(code = "TAX_PAYMENT", label = "Сплата податку")]
    TaxPayment {
        #[field(label = "Податок")]
        tax: Ref<Tax>,
    },
}

fn main() {}
