//! The data structure of «Відступлення права вимоги»: the header [`ClaimAssignmentHeader`] and its
//! totals [`ClaimAssignmentTotals`].
//!
//! Three parties take part in an assignment (ЦКУ ст. 512 ч. 1 п. 1, ст. 513–519): the original
//! creditor (цедент), the new creditor (цесіонарій) and the debtor. The organization is one of them
//! ([`AssignmentRole`]); the other two are the counterparty of the header and the new counterparty.

use engine::kinds::{Contract, Counterparty};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocTotals, FieldEnum, Ref};

use engine::settlements::{CUSTOMER_SIDE, SUPPLIER_SIDE};

use crate::documents::fields;

engine::document_kind!(
    /// «Відступлення права вимоги».
    pub ClaimAssignment = "trade.claim_assignment"
);
engine::typed_document!(
    ClaimAssignment => header = ClaimAssignmentHeader, totals = ClaimAssignmentTotals
);

/// The organization in an assignment of a claim (ЦКУ ст. 512).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AssignmentRole {
    /// Original creditor: we assign our claim against a buyer to the new creditor for a price: Дт
    /// 377 «новий кредитор» Кт 712 (ціна), Дт 943 Кт 361 «боржник» (сума вимоги).
    #[value(
        code = "ASSIGNOR",
        label = "Ми — первісний кредитор: відступаємо вимогу до покупця новому кредитору"
    )]
    Assignor,
    /// Debtor: our supplier assigned its claim against us to the new creditor: Дт 631 «первісний
    /// кредитор» Кт 631 «новий кредитор».
    #[value(
        code = "DEBTOR",
        label = "Ми — боржник: постачальник відступив свою вимогу до нас новому кредитору"
    )]
    Debtor,
    /// Debtor of an advance: our buyer paid an advance and assigned its claim to the goods to the
    /// new buyer (a replacement of the buyer in the contract): Дт 681 «первісний покупець» Кт 681
    /// «новий покупець» and, for the VAT of the advance, Дт 643 «новий» Кт 643 «первісний». The tax
    /// invoice on the advance stays with the original buyer.
    #[value(
        code = "ADVANCE_DEBTOR",
        label = "Ми — постачальник: покупець відступив право на товар за авансом"
    )]
    AdvanceDebtor,
    /// Original buyer of an advance: we paid a supplier an advance and assign our claim to the
    /// goods to the new buyer for a price: Дт 377 «новий покупець» Кт 712 (ціна), Дт 943 Кт 371
    /// «постачальник» (the advance assigned) and, for the liabilities of пп. «а» п. 198.5 ПКУ on
    /// the tax credit of the advance, Дт 644 «постачальник» Кт 641.
    #[value(
        code = "ADVANCE_ASSIGNOR",
        label = "Ми — покупець: відступаємо право на товар за сплаченим авансом"
    )]
    AdvanceAssignor,
    /// New creditor: we acquire a claim against a debtor for a price: Дт 377 «боржник» Кт 685
    /// «первісний кредитор» (ціна).
    #[value(
        code = "ASSIGNEE",
        label = "Ми — новий кредитор: набуваємо вимогу до боржника"
    )]
    Assignee,
}

/// The header of «Відступлення права вимоги». The contracts are in hryvnias with residents (the
/// first version, `common::party_change`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ClaimAssignmentHeader {
    #[field(
        key,
        label = "Наша роль",
        default_value(json!(AssignmentRole::Assignor.code()))
    )]
    pub role: AssignmentRole,
    /// The debtor when we assign (for our advance, the supplier we paid it to); the original
    /// creditor when we are the debtor or the new creditor (for the advance of a buyer, the
    /// original buyer).
    #[field(key, label = "Контрагент", party(settles))]
    pub counterparty: Ref<Counterparty>,
    #[field(
        key,
        label = "Договір",
        ctor = fields::party_contract(
            Self::F.counterparty.name(),
            Self::F.role.name(),
            &[
                (AssignmentRole::Assignor.code(), CUSTOMER_SIDE),
                (AssignmentRole::Debtor.code(), SUPPLIER_SIDE),
                (AssignmentRole::AdvanceDebtor.code(), CUSTOMER_SIDE),
                (AssignmentRole::AdvanceAssignor.code(), SUPPLIER_SIDE),
            ]
        ),
        hint = "Договір, за яким виникла вимога (для нового кредитора — договір відступлення з первісним кредитором)"
    )]
    pub contract: Ref<Contract>,
    /// The new creditor (we assign or we are the debtor; the new buyer of an advance, ours or
    /// of our buyer), the debtor (we are the new creditor).
    #[field(label = "Новий контрагент", party(role = crate::model::roles::NEW_PARTY))]
    pub new_counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір нового контрагента",
        ctor = fields::party_contract(
            Self::F.new_counterparty.name(),
            Self::F.role.name(),
            &[
                (AssignmentRole::Debtor.code(), SUPPLIER_SIDE),
                (AssignmentRole::AdvanceDebtor.code(), CUSTOMER_SIDE),
            ]
        )
    )]
    pub new_contract: Option<Ref<Contract>>,
    /// The claim (its face value): what the debtor owes (ЦКУ ст. 514).
    #[field(label = "Сума", hint = "Сума вимоги: що винен боржник (ЦКУ ст. 514)")]
    pub amount: Amount,
    /// The price of the claim between the original and the new creditor (ЦКУ ст. 656 ч. 3); zero
    /// means an assignment without compensation (пп. 14.1.255 ПКУ).
    #[field(
        label = "Ціна",
        hint = "Ціна відступлення: компенсація, яку новий кредитор сплачує первісному (0 — без компенсації)",
        visible_when(Condition::field_in(Self::F.role, &["ASSIGNOR", "ADVANCE_ASSIGNOR", "ASSIGNEE"]))
    )]
    pub price: Option<Amount>,
    /// The agreement of the assignment (ЦКУ ст. 513).
    #[field(
        label = "Договір відступлення права вимоги",
        hint = "Номер і дата договору (ЦКУ ст. 513)"
    )]
    pub assignment_agreement: Option<String>,
    /// The written notice of the debtor (ЦКУ ст. 516 ч. 2): until it the payment to the
    /// original creditor is a proper performance.
    #[field(
        label = "Повідомлення",
        hint = "Номер і дата письмового повідомлення про відступлення права вимоги — заміну кредитора (ЦКУ ст. 516 ч. 2)",
        visible_when(Condition::field_in(Self::F.role, &["DEBTOR", "ADVANCE_DEBTOR"]))
    )]
    pub notice: Option<String>,
}

/// The totals of an assignment: the claim.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ClaimAssignmentTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}
