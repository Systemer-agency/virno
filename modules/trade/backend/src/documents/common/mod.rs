//! Shared building blocks of trade documents, one file per concern:
//!
//! * [`vat`]: VAT modes of documents, the VAT payer and residency checks, export, warnings;
//! * [`vat_lines`]: line amounts and the rows prepared for posting (UAH allocation);
//! * [`vat_events`]: the VAT events of a document per rate;
//! * [`rows`]: row checks and the recalculation of trade tables;
//! * [`buyer_advance`]: the VAT of the buyer's advance that a supply closes on 643;
//! * [`basis`]: the rows of a document from the base document chosen in a header field;
//! * [`returns`]: copying rows and headers, the returnable quantities, and the rows and checks of a
//!   return against its base document;
//! * [`party_change`]: what the documents that replace a party to an obligation share;
//! * [`collect`]: gathering the messages of a validation error with the other errors.
//!
//! What every module shares lives in the accounting core instead: the VAT rate codes, basis points
//! and VAT of an amount (`engine::vat`), the VAT payer status of the organization
//! (`ctx.is_vat_payer`, `ctx.tax_profile`), the format of numbers in messages (`engine::format`);
//! the counterparty and contract of a document, the side of settlements, the balance of a contract,
//! the advance offset, the part of a return that exceeds the debt, the exchange difference of a
//! return and the settlements movement (`engine::settlements`), the contract currency and its
//! conversion (`engine::fx`). The names trade uses stay reachable as `crate::documents::common::…`.

pub mod basis;
pub(crate) mod buyer_advance;
pub mod due_date;
pub mod header;
pub mod party_change;
pub mod priced;
pub mod returns;
pub mod rows;
pub mod vat;
pub mod vat_events;
pub mod vat_lines;

use engine::prelude::{Amount, Error, FieldError, Result};
use kernel::{CurAmount, Valued};

pub(crate) use buyer_advance::{BuyerAdvance, close_buyer_advance, first_event_cover};
pub use due_date::*;
pub use engine::fx::currency_of as contract_currency;
pub use engine::fx::{DocumentValuation, deal_rate, document_valuation};
pub use engine::settlements::{
    Balance, Deal, SettlementMove, Side, advance_offset_in, balance as settlement_balance,
    excess_over_debt, load_deal, offset_advance_valued, return_excess_in, with_cur,
};
pub use header::{TradeHeader, required_counterparty};
pub use priced::{
    Priced, contract_price, priced_lines, priced_read_lines, refuse_free_rows, refuse_free_rows_but,
};
pub use returns::*;
pub use rows::*;
pub use vat::*;
pub use vat_events::*;
pub use vat_lines::*;

/// Table of goods.
pub const GOODS: &str = "goods";
/// Table of services.
pub const SERVICES: &str = "services";

/// Hryvnia currency code.
pub const UAH: &str = engine::fx::UAH;

/// Hidden header field: the document is in the foreign currency of its contract. Shows the
/// read-only «Валюта договору» and «Курс НБУ».
pub const FOREIGN_CURRENCY: &str = "foreignCurrency";
/// Hidden header field: the code of the contract currency (`USD`), for the totals line.
pub const CURRENCY_CODE: &str = "currencyCode";

/// Appends the messages of a validation error to `errors`; other errors are returned.
pub fn collect<T>(errors: &mut Vec<FieldError>, r: Result<T>) -> Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(Error::Validation { messages }) => {
            errors.extend(messages);
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Marks `m` (the `settlements` movement of a return or a decrease of the price) as settling the
/// debt of a currency contract at its hryvnias on the date of the document. By this declaration
/// (`engine::fx::debt::DebtValue::Rate`) the calculator `fx_settlement` books the exchange
/// difference of the settled part (НП(С)БО 21 п. 7–8). A hryvnia contract has none.
pub fn settles_at_rate(
    deal: &Deal,
    m: engine::registers::RegMovement,
) -> engine::registers::RegMovement {
    if deal.foreign() {
        engine::fx::debt::DebtValue::Rate.stamp(m)
    } else {
        m
    }
}

/// An amount in the currency of a contract with its hryvnias (for a hryvnia contract, the hryvnias
/// themselves).
pub fn valued(cur: CurAmount, uah: Amount) -> Valued {
    Valued::new(cur, uah).unwrap_or_else(|| Valued::in_uah(uah))
}
