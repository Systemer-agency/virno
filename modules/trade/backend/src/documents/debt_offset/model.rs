//! The data structure of «Взаємозалік заборгованостей»: the header [`DebtOffsetHeader`] and its
//! totals [`DebtOffsetTotals`].
//!
//! One counterparty has two roles, which come from the contracts: the buyer by `customerContract`
//! (it owes us, 361) and the supplier by `supplierContract` (we owe it, 631). The counterparty is
//! the deal party of both and has no separate role.

use engine::kinds::{Contract, Counterparty};
use engine::meta::Condition;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{DocFields, DocTotals, FieldEnum, Ref};

use crate::documents::fields;

engine::document_kind!(
    /// «Взаємозалік заборгованостей».
    pub DebtOffset = "trade.debt_offset"
);
engine::typed_document!(DebtOffset => header = DebtOffsetHeader, totals = DebtOffsetTotals);

/// The header of «Взаємозалік заборгованостей». Both contracts are in hryvnias (`validate`), so
/// the amount is a hryvnia amount.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DebtOffsetHeader {
    #[field(label = "Контрагент", party(settles))]
    pub counterparty: Ref<Counterparty>,
    /// The contract under which the counterparty owes us, as our buyer.
    #[field(
        label = "Договір з покупцем",
        ctor = fields::settled_contract(Self::F.counterparty.name(), Side::Customer),
        hint = "Договір, за яким контрагент винен нам (рахунок 361)"
    )]
    pub customer_contract: Ref<Contract>,
    /// The contract under which we owe the counterparty, as our supplier.
    #[field(
        label = "Договір з постачальником",
        ctor = fields::settled_contract(Self::F.counterparty.name(), Side::Supplier),
        hint = "Договір, за яким ми винні контрагенту (рахунок 631)"
    )]
    pub supplier_contract: Ref<Contract>,
    #[field(label = "Сума заліку")]
    pub amount: Amount,
    /// How the offset is made (ЦКУ ст. 601 ч. 2): a bilateral act (blank) or a notice of one party,
    /// in which case only the claims that have fallen due are offset (ч. 1).
    #[field(
        label = "Спосіб оформлення",
        hint = "Порожнє — двосторонній акт. Заява однієї сторони зараховує лише вимоги, строк виконання яких настав (ст. 601 ЦК)"
    )]
    pub offset_form: Option<OffsetForm>,
    /// How the notice is sent to the other party (a letter with a list of attachments, a courier,
    /// an electronic document).
    #[field(
        label = "Спосіб надіслання заяви",
        hint = "Цінний лист з описом вкладення, кур'єр, електронний документ",
        visible_when(Condition::field_in(Self::F.offset_form, &["UNILATERAL_NOTICE"]))
    )]
    pub sending_method: Option<String>,
    /// The day the counterparty received the notice. The notice is a unilateral transaction
    /// addressed to another person, so it takes effect, and the obligations end, when that person
    /// receives it (ЦКУ ст. 202 ч. 5, ст. 601; КГС ВС № 914/346/20, п. 8.16, № 911/545/25,
    /// п. 6.41). The offset is booked on this day, while the notice itself keeps the date of the
    /// document. If blank, the notice is printed but not posted.
    #[field(
        label = "Дата одержання заяви",
        hint = "Залік проводиться днем одержання; без цієї дати заява не проводиться",
        visible_when(Condition::field_in(Self::F.offset_form, &["UNILATERAL_NOTICE"]))
    )]
    pub notice_received_date: Option<Date>,
    /// What the offset settles: the debts of both parties (blank), or our debt against a future
    /// supply to the counterparty, in which case the part above its debt becomes an advance
    /// received (Дт 631 Кт 681) that is not a first event of VAT (п. 187.1 ПКУ).
    #[field(
        label = "Вид заліку",
        hint = "Порожнє — зустрічні борги. «У рахунок майбутньої поставки» — наш борг стає передоплатою покупця (Дт 631 Кт 681) без ПДВ; ПН — датою відвантаження"
    )]
    pub offset_kind: Option<OffsetKind>,
}

/// What an offset settles.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OffsetKind {
    /// The counter debts of both parties (the default): the amount is limited by both.
    #[value(code = "DEBTS", label = "Зустрічні заборгованості")]
    Debts,
    /// Our debt against a future supply to the counterparty: the amount is limited by our debt, and
    /// the part above the debt of the buyer is an advance received without VAT. The offset is not a
    /// first event (п. 187.1 ПКУ), so the tax invoice is drawn up on the shipment.
    #[value(code = "FUTURE_SUPPLY", label = "У рахунок майбутньої поставки")]
    FutureSupply,
}

/// How an offset of mutual claims is made (ЦКУ ст. 601 ч. 2).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OffsetForm {
    /// The act signed by both parties (the default).
    #[value(code = "BILATERAL_ACT", label = "Акт (двосторонній)")]
    BilateralAct,
    /// The notice of one party (ЦКУ ст. 601 ч. 2).
    #[value(code = "UNILATERAL_NOTICE", label = "Заява однієї сторони")]
    UnilateralNotice,
}

/// The totals of an offset: its amount.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct DebtOffsetTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}
