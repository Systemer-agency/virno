//! `mod-localtax` names the document type «Списання з банківського рахунку» of `mod-cash` (its
//! marker `BankPayment` exists). The module does not depend on `mod-cash`, so the type is out of
//! reach; the module's field on a bank payment extends the type by capability
//! (`document_extension_fields::<LocalTaxOnBankPayment>(Cap::MoneyPayment(…), …)`).
use engine::typed::{DocFields, Ref};
use mod_cash::documents::bank_payment::model::BankPayment;

#[derive(DocFields)]
struct Payment {
    #[field(label = "Платіж")]
    payment: Option<Ref<BankPayment>>,
}

fn main() {}
