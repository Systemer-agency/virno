//! The structures the money documents share: the totals of the settlement plan ([`MoneyTotals`],
//! all four types), the tail of the header with the cash-flow item, the NBU rate and the hryvnia
//! amount ([`MoneyTail`]), and the details of a payment instruction in the bank documents
//! ([`BankRequisites`]). The headers and the operations of each document are in its own folder
//! (`model.rs`).
//!
//! The metadata of a field is generated from its declaration; the shared choice links of an
//! operation field are the functions of `money_common::meta` (`meta = …`), one source for all the
//! documents.

use engine::kinds::CashFlowItem;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocTotals, Ref};

/// The totals of a money document (`recalc`): the amount, its VAT and its hryvnia figures, and the
/// settlement plan shown under the form.
///
/// `total` and `vat` are in the currency of the account (cash desk), as the totals of every
/// document are in its currency (the generic form and the line under the form read them so); the
/// hryvnia figures are the `…Uah` ones (otherwise the generic form would print the hryvnia VAT
/// 8 250,00 of 1 200 USD as «вісім тисяч двісті п'ятдесят доларів США»).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct MoneyTotals {
    #[field(no_meta, default)]
    pub total: Amount,
    /// The VAT inside `total`, in its currency.
    #[field(no_meta)]
    pub vat: Option<Amount>,
    /// The VAT in hryvnias, the tax figure of the posting and of the VAT event (`vatAmount`,
    /// Порядок № 1307 п. 4). It is filled only for an account (cash desk) in a foreign currency.
    #[field(label = "У т. ч. ПДВ, грн")]
    pub vat_uah: Option<Amount>,
    #[field(no_meta)]
    pub amount_uah: Option<Amount>,
    #[field(label = "Погашення боргу")]
    pub debt: Option<Amount>,
    #[field(label = "Аванс")]
    pub advance: Option<Amount>,
    #[field(label = "Курсова різниця")]
    pub fx_difference: Option<Amount>,
}

impl MoneyTotals {
    /// The labels of the totals the line under the form shows besides the ones of the
    /// structure (`meta.documentTypes[].totalLabels`).
    pub const LABELS: [(&'static str, &'static str); 3] = [
        engine::meta::total_labels::TOTAL,
        engine::meta::total_labels::VAT,
        ("amountUah", "Сума, грн"),
    ];
}

/// The fields after the operation: the cash-flow item and, only for a currency account or cash
/// desk, the NBU rate and the hryvnia amount. `recalc` sets `foreignHolder`; documents saved before
/// it have it blank and show these fields.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MoneyTail {
    #[field(label = "Стаття руху грошових коштів", facet = "Облік")]
    pub cash_flow_item: Option<Ref<CashFlowItem>>,
    #[field(
        label = "Курс НБУ",
        read_only,
        hint = "Курс НБУ валюти рахунку (каси) на дату документа",
        visible_when(Condition::field_in(Self::F.foreign_holder, &["", "true"])),
        facet = "Сума"
    )]
    pub rate: Option<Rate>,
    #[field(
        label = "Сума, грн",
        read_only,
        hint = "Рахується: сума × курс НБУ",
        visible_when(Condition::field_in(Self::F.foreign_holder, &["", "true"])),
        facet = "Сума"
    )]
    pub amount_uah: Option<Amount>,
    /// Hidden: the bank account or cash desk of the document is in a foreign currency (the NBU
    /// rate and the hryvnia amount are shown only then).
    #[field(label = "Рахунок (каса) у валюті", read_only, hidden)]
    pub foreign_holder: bool,
}

/// The payment instruction details of a bank document.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BankRequisites {
    #[field(label = "Призначення платежу", ctor = text, facet = "Платіжна інструкція")]
    pub purpose: Option<String>,
    /// The purpose generated for a payment instruction
    /// ([`crate::documents::bank_payment::purpose`]): while the purpose equals it, the text
    /// follows the document; once the user edits the purpose, the key is dropped.
    #[field(label = "Призначення платежу, сформоване програмою", ctor = text, hidden)]
    pub purpose_auto: Option<String>,
    #[field(label = "Номер платіжного документа", facet = "Платіжна інструкція")]
    pub ext_number: Option<String>,
    #[field(label = "Рахунок контрагента (IBAN)", facet = "Платіжна інструкція")]
    pub counterparty_iban: Option<String>,
    /// The IBAN of the counterparty filled from its card
    /// ([`crate::documents::bank_payment::purpose::fill_iban`]).
    #[field(label = "IBAN контрагента з картки", hidden)]
    pub counterparty_iban_auto: Option<String>,
    /// A service key of the statement import (it guards against loading a line twice): the
    /// accountant neither fills nor reads it.
    #[field(
        key,
        label = "Ключ імпорту виписки",
        read_only,
        hidden,
        hint = "Заповнюється під час імпорту; захищає від повторного завантаження"
    )]
    pub import_key: Option<String>,
}
