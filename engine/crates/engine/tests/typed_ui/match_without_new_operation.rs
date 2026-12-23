//! A `match` on the operation that does not handle every operation.
use engine::typed::{DocOperation, Ref};

engine::catalog_kind!(Tax = "tax");

#[derive(DocOperation)]
enum PayOp {
    #[op(code = "SUPPLIER_PAYMENT", label = "Оплата постачальнику")]
    SupplierPayment,
    #[op(code = "TAX_PAYMENT", label = "Сплата податку")]
    TaxPayment {
        #[field(label = "Податок")]
        tax: Ref<Tax>,
    },
    #[op(code = "BANK_FEE", label = "Банківська комісія")]
    BankFee,
}

fn purpose(op: &PayOp) -> &'static str {
    match op {
        PayOp::SupplierPayment => "Оплата",
        PayOp::TaxPayment { .. } => "Податок",
    }
}

fn main() {
    let _ = purpose(&PayOp::BankFee);
}
