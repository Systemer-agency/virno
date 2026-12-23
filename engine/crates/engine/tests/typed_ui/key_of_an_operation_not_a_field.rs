//! A search key of an operation names a field of one of its variants.
use engine::kinds::{Counterparty, Tax};
use engine::typed::{DocOperation, Ref};

#[derive(DocOperation)]
#[op_fields(keys(employee))]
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
