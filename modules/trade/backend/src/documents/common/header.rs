//! The header fields that trade documents name alike (the counterparty, contract, warehouse, VAT
//! mode and payment term). Their keys are declared once and read typed from the header of any trade
//! document (`doc.header.read(TradeHeader::F.counterparty)`), so a helper shared by several
//! documents names no key by a string (`no_string_fields`). Each document declares the same fields
//! with its own labels and choices in its own structure.

use engine::kinds::{Contract, Counterparty, Warehouse};
use engine::prelude::*;
use engine::typed::{DocFields, Ref};

use super::VatMode;

/// The header fields common to trade documents (read only: never a separate form).
#[derive(DocFields, Debug, Clone, PartialEq, Default)]
pub struct TradeHeader {
    #[field(no_meta)]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(no_meta)]
    pub contract: Option<Ref<Contract>>,
    #[field(no_meta)]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(no_meta)]
    pub vat_mode: Option<VatMode>,
    #[field(no_meta)]
    pub due_date: Option<Date>,
}

/// The counterparty of a header that requires one. A blank field gives «Не заповнено поле
/// «`label`»» on its key, with the label the document gives it: «Покупець», «Постачальник»,
/// «Контрагент».
pub fn required_counterparty(header: &Row, label: &str) -> Result<Ref<Counterparty>> {
    use engine::typed::TypedRow;
    let f = TradeHeader::F.counterparty;
    header
        .read(f)?
        .ok_or_else(|| Error::field(f.name(), format!("Не заповнено поле «{label}»")))
}
