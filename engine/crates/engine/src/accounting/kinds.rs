//! The core's marker types for typed references (`Ref<Counterparty>`, `CapRef<InvoiceForPayment>`):
//! the catalog types of `engine::accounting` and the document capabilities. A module refers to a
//! core type by its marker, never by a code string; the markers for a module's own types live in
//! the module.
//!
//! The first markers here serve the money documents of `mod-cash`; the others are declared next to
//! their types.

use crate::accounting::caps::Cap;

crate::catalog_kind!(
    /// «Організація».
    pub Organization = "organization"
);
crate::catalog_kind!(
    /// «Контрагент».
    pub Counterparty = "counterparty"
);
crate::catalog_kind!(
    /// «Договір».
    pub Contract = "contract"
);
crate::catalog_kind!(
    /// «Працівник».
    pub Employee = crate::accounting::people::EMPLOYEE
);
crate::catalog_kind!(
    /// «Податок».
    pub Tax = "tax"
);
crate::catalog_kind!(
    /// «Стаття витрат».
    pub ExpenseItem = "expense_item"
);
crate::catalog_kind!(
    /// «Стаття руху грошових коштів».
    pub CashFlowItem = "cash_flow_item"
);
crate::catalog_kind!(
    /// «Вид діяльності (КВЕД)».
    pub Kved = crate::accounting::catalogs::KVED
);
crate::catalog_kind!(
    /// «Банківський рахунок».
    pub BankAccount = crate::accounting::cash::BANK_ACCOUNT
);
crate::catalog_kind!(
    /// «Каса».
    pub CashDesk = crate::accounting::cash::CASH_DESK
);

// «Валюта», «Номенклатура», «Склад», «Підрозділ»: their markers are declared next to the catalogs,
// one marker per code (`App::build`).
pub use crate::accounting::catalogs::{Currency, Division, Item, Warehouse};

crate::cap_kind!(
    /// A document that is an invoice for payment to a customer (`Cap::InvoiceForPayment`).
    pub InvoiceForPayment = Cap::InvoiceForPayment
);
crate::cap_kind!(
    /// An invoice for payment that the customer's payment is entered «на підставі», read through
    /// [`PaidDealView`](crate::cash::PaidDealView): the deal party, plus the contract and the bank
    /// account in its details, which another type with this capability may lack.
    pub InvoiceForPaymentPaid = Cap::InvoiceForPayment, view = crate::cash::PaidDealView,
    optional = [bank_account]
);
