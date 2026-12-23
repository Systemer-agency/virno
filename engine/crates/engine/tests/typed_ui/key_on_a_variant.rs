//! A key of search is the merged field of the header (`#[op_fields(keys(..))]`), not a
//! declaration of a variant.
use engine::kinds::{Counterparty, Tax};
use engine::typed::{DocOperation, Ref};

#[derive(DocOperation)]
enum PayOp {
    #[op(code = "SUPPLIER_PAYMENT", label = "Оплата постачальнику")]
    SupplierPayment {
        #[field(label = "Контрагент", key)]
        counterparty: Ref<Counterparty>,
    },
    #[op(code = "TAX_PAYMENT", label = "Сплата податку")]
    TaxPayment {
        #[field(label = "Податок")]
        tax: Ref<Tax>,
    },
}

fn main() {}
