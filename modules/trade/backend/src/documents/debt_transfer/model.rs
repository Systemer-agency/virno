//! The data structure of «Переведення боргу»: the header [`DebtTransferHeader`] and its totals
//! [`DebtTransferTotals`].
//!
//! Three parties take part in a transfer of a debt (ЦКУ ст. 520): the creditor, the original debtor
//! and the new debtor. The organization is one of them ([`DebtTransferRole`]); the other two are
//! the counterparty of the header and the new counterparty.

use engine::kinds::{Contract, Counterparty};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocTotals, FieldEnum, Ref};

use engine::settlements::{CUSTOMER_SIDE, SUPPLIER_SIDE};

use crate::documents::fields;

engine::document_kind!(
    /// «Переведення боргу».
    pub DebtTransfer = "trade.debt_transfer"
);
engine::typed_document!(DebtTransfer => header = DebtTransferHeader, totals = DebtTransferTotals);

/// The organization in a transfer of a debt (ЦКУ ст. 520).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebtTransferRole {
    /// Creditor: with our consent, the debt of our buyer passes to the new debtor: Дт 361 «новий
    /// боржник» Кт 361 «первісний боржник».
    #[value(
        code = "CREDITOR",
        label = "Ми — кредитор: борг покупця переведено на нового боржника"
    )]
    Creditor,
    /// Original debtor: with the supplier's consent, our debt to the supplier passes to the new
    /// debtor: Дт 631 «кредитор» Кт 685 «новий боржник».
    #[value(
        code = "ORIGINAL_DEBTOR",
        label = "Ми — первісний боржник: наш борг постачальнику переведено на нового боржника"
    )]
    OriginalDebtor,
    /// New debtor: we take over another person's debt to its creditor: Дт 377 «первісний боржник»
    /// Кт 685 «кредитор».
    #[value(
        code = "NEW_DEBTOR",
        label = "Ми — новий боржник: беремо борг іншої особи перед її кредитором"
    )]
    NewDebtor,
}

/// The header of «Переведення боргу». Both contracts are in hryvnias with residents (the first
/// version, `common::party_change`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DebtTransferHeader {
    #[field(
        label = "Наша роль",
        default_value(json!(DebtTransferRole::Creditor.code()))
    )]
    pub role: DebtTransferRole,
    /// The party of the obligation in our books before the transfer: the original debtor (we
    /// are the creditor) or the creditor (we are a debtor).
    #[field(label = "Контрагент", party(settles))]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = fields::party_contract(
            Self::F.counterparty.name(),
            Self::F.role.name(),
            &[
                (DebtTransferRole::Creditor.code(), CUSTOMER_SIDE),
                (DebtTransferRole::OriginalDebtor.code(), SUPPLIER_SIDE),
            ]
        ),
        hint = "Договір, за яким виник борг"
    )]
    pub contract: Ref<Contract>,
    /// The other party: the new debtor, or the original debtor whose debt we take over.
    #[field(label = "Новий контрагент", party(role = crate::model::roles::NEW_PARTY))]
    pub new_counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір нового контрагента",
        ctor = fields::party_contract(
            Self::F.new_counterparty.name(),
            Self::F.role.name(),
            &[(DebtTransferRole::Creditor.code(), CUSTOMER_SIDE)]
        )
    )]
    pub new_contract: Option<Ref<Contract>>,
    #[field(label = "Сума", hint = "Сума боргу, що переходить")]
    pub amount: Amount,
    /// The agreement of the transfer (ЦКУ ст. 521, 513: in the form of the contract the debt
    /// arose from).
    #[field(
        label = "Договір про переведення боргу",
        hint = "Номер і дата договору (тристороннього або між первісним і новим боржником)"
    )]
    pub transfer_agreement: Option<String>,
    /// The consent of the creditor (ЦКУ ст. 520 ч. 1): required when we are the original debtor.
    #[field(
        label = "Згода кредитора",
        hint = "Номер і дата письмової згоди кредитора або реквізити тристороннього договору (ЦКУ ст. 520 ч. 1)",
        visible_when(Condition::field_in(Self::F.role, &["ORIGINAL_DEBTOR"]))
    )]
    pub creditor_consent: Option<String>,
}

/// The totals of a transfer: its amount.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct DebtTransferTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}
