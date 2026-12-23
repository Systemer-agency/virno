//! The role of a field shared by several operations follows the operation, its flags do not:
//! the deal party of one operation is not an additional party of another.
use engine::kinds::Counterparty;
use engine::typed::{DocOperation, Ref};

#[derive(DocOperation)]
enum PayOp {
    #[op(code = "SUPPLIER_PAYMENT", label = "Оплата постачальнику")]
    SupplierPayment {
        #[field(label = "Контрагент", party(role = SUPPLIER, settles))]
        counterparty: Ref<Counterparty>,
    },
    #[op(code = "LOAN", label = "Кредит")]
    Loan {
        #[field(party(role = LENDER, extra))]
        counterparty: Ref<Counterparty>,
    },
}

fn main() {}
