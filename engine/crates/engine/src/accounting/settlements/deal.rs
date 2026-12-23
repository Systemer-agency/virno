//! A document's counterparty and contract (checked against each other and against the side of
//! settlements), with the contract currency and its other terms.
//!
//! A contract is an agreement between the parties (ЦКУ ст. 626): a document cannot settle under a
//! contract of another organization or of another counterparty, and the kind of the contract must
//! suit the side of the document (the registry [`super::kinds`]).

use kernel::Id;

use super::Side;
use super::kinds::{SettlementsReadExt, contract_kind_message};
use crate::accounting::fx;
use crate::catalog::CatalogItem;
use crate::document::Document;
use crate::error::{Error, FieldError, Result};
use crate::fields::Fields;
use crate::kinds::Contract;
use crate::posting::PostingReads;
use crate::typed::Kind;
use crate::typed::TypedRow;

/// The counterparty and contract of a document, checked against each other.
#[derive(Debug, Clone, PartialEq)]
pub struct Deal {
    pub counterparty: Id,
    pub contract: Id,
    /// Contract currency code (`UAH` when not set).
    pub currency: String,
    /// `contract.paymentDays`.
    pub payment_days: i64,
    /// `contract.kind`.
    pub kind: String,
    /// `contract.vatMode` as stored (`INCLUDED`, `EXCLUDED`, `NONE`, `EXPORT`; empty when not
    /// set): the module that prices the document interprets it.
    pub vat_mode: String,
    /// The counterparty is a nonresident (`counterparty.kind = NONRESIDENT`).
    pub nonresident: bool,
}

impl Deal {
    /// The contract is in a foreign currency.
    pub fn foreign(&self) -> bool {
        fx::is_foreign(&self.currency)
    }

    /// Whether the debts of the contract go to the sub-accounts of foreign parties, 362 / 632: the
    /// counterparty is a nonresident, whatever the currency of the contract (the rule
    /// [`super::accounts::foreign_accounts`]).
    pub fn foreign_accounts(&self) -> bool {
        self.nonresident
    }

    /// `[counterparty, contract]`, the subconto of a settlement account.
    pub fn parties(&self) -> [Id; 2] {
        [self.counterparty, self.contract]
    }
}

/// Reads the counterparty (`cp_field`) and contract (`contract_field`) of a document and checks
/// that the contract belongs to the organization and the counterparty and suits the side: all
/// problems together (1001).
pub fn load_deal(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    side: Side,
    cp_field: &str,
    contract_field: &str,
) -> Result<Deal> {
    let counterparty = doc.header.req_id(cp_field, "Контрагент")?;
    let contract_id = doc.header.req_id(contract_field, "Договір")?;
    let contract = ctx.catalog_item_of(Contract::CODE, &contract_id)?;
    let mut errors = Vec::new();
    if contract.org.is_some_and(|o| o != doc.org) {
        errors.push(FieldError::new(
            contract_field,
            crate::choice::fill_placeholder(
                "Договір «{value}» укладено іншою організацією. Оберіть договір цієї організації.",
                "value",
                &contract.name,
            ),
        ));
    }
    if contract.data.get_id("counterparty")? != Some(counterparty) {
        // The text is the same as that of the choice condition of the contract fields, so the user
        // sees it once.
        let text = "Договір «{value}» укладено з іншим контрагентом. Оберіть договір контрагента «{expected}».";
        let text = crate::choice::fill_placeholder(text, "value", &contract.name);
        let text = crate::choice::fill_placeholder(
            &text,
            "expected",
            &ctx.repr(&counterparty.to_string())?,
        );
        errors.push(FieldError::new(contract_field, text));
    }
    let kind = contract
        .data
        .read_or_default(crate::core_catalogs::ContractData::F.kind)?;
    let kinds = ctx.app().settlements().contract_kinds(side);
    if !kinds.contains(&kind.as_str()) {
        let builtin = match side {
            Side::Customer => super::SALE_CONTRACTS,
            Side::Supplier => super::PURCHASE_CONTRACTS,
        };
        errors.push(FieldError::new(
            contract_field,
            contract_kind_message(builtin),
        ));
    }
    Error::check(errors)?;
    deal_of(ctx, counterparty, &contract)
}

/// The contract field of the deal party: the deal is always `counterparty` and its `contract`.
pub const DEAL_CONTRACT_FIELD: &str = "contract";

/// [`load_deal`] for the deal party of the document, found by its role in the metadata
/// ([`crate::document::party::deal_field_of`]: the field declared `party(…, settles)`) and its
/// `contract`, not by a field name that the caller spells.
pub fn load_document_deal(ctx: &dyn PostingReads, doc: &Document, side: Side) -> Result<Deal> {
    let Some(cp) = crate::document::party::deal_field_of(ctx.app(), &doc.doc_type) else {
        return Err(Error::internal(format!(
            "документ «{}» не має сторони угоди (поле-сторона з `settles`)",
            doc.doc_type
        )));
    };
    load_deal(ctx, doc, side, cp, DEAL_CONTRACT_FIELD)
}

/// Builds the deal from a contract item as it is (no checks).
pub fn deal_of(
    ctx: &dyn crate::posting::BoundedReads,
    counterparty: Id,
    contract: &CatalogItem,
) -> Result<Deal> {
    Ok(Deal {
        counterparty,
        contract: contract.id,
        currency: fx::currency_of(ctx, contract)?,
        payment_days: contract.data.get_i64("paymentDays")?,
        kind: contract
            .data
            .read_or_default(crate::core_catalogs::ContractData::F.kind)?,
        vat_mode: contract
            .data
            .read_code(crate::core_catalogs::ContractData::F.vat_mode)?,
        nonresident: super::accounts::is_nonresident(ctx, &counterparty)?,
    })
}
