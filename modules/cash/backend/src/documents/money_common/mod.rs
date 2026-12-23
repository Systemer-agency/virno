//! The implementation shared by the four money documents: «Надходження на банківський рахунок»
//! (`cash.bank_receipt`), «Списання з банківського рахунку» (`cash.bank_payment`), «Прибутковий
//! касовий ордер» (`cash.receipt`) and «Видатковий касовий ордер» (`cash.expense`). One
//! [`MoneyDocument`] is parameterized by the [`MoneyDocSpec`] of its type: the money holder (a bank
//! account or a cash desk), the operations, the «на підставі» sources of the module, the registers
//! it moves, and its own fields and steps. Other modules see the type through its capabilities
//! ([`MoneyDocSpec::capabilities`]): a money receipt or payment of its holder and the first event
//! of VAT of its side. A receipt pays an invoice or a sale of a customer, and a payment pays a
//! purchase (`Cap::InvoiceForPayment`, `Cap::Supply`, the «на підставі» of other modules). The
//! modules that write on its behalf (FOP income, finance, local taxes) declare their registers
//! themselves (the `MOVES` of their extensions). The spec, the type's own fields and steps and its
//! print forms are in the folder of the type (`documents/<code>/`). This folder holds what is the
//! same for all four, organized by operation, because every document that has an operation (a
//! customer payment, a refund, a transfer, …) posts and checks it the same way.
//!
//! * [`meta`]: the fields and the choice links;
//! * [`draft`]: a new document and «на підставі»;
//! * [`recalc`]: the defaults, the rate, the VAT and the totals of the settlement plan;
//! * [`validate`]: the checks; [`controls`]: the controls that the policy turns into warnings or
//!   errors;
//! * [`posting`]: the plan of the entries and the movements by operation group.
//!
//! Rules from the law implemented here:
//! * a payment with counterparty settlements is split into the debt and the advance by the
//!   `settlements` balance of the contract, an advance from a non-resident or under an export
//!   contract is not the first event of VAT (п. 187.1, пп. 195.1.1 ПКУ), and a payment that settles
//!   a currency debt books the exchange difference on its date (П(С)БО 21 п. 7–8): [`posting`];
//! * cash settlements with one counterparty per day are limited (п. 6 розд. II Положення НБУ № 148,
//!   [`crate::domain::limits`]), and cash is advanced to an accountable person only after the
//!   report on the previous advance (Положення НБУ № 148, розд. II): [`controls`];
//! * «Відшкодування за еквайрингом» (`acquiring_settlement`): the bank reimburses card sales held
//!   on 333 less its commission, Дт 311 Кт 333 (the amount credited) and Дт 92 Кт 333 (the
//!   commission);
//! * «Виплата дивідендів» pays what is left to pay to a participant, which is the credit balance of
//!   671 by participant after the ПДФО and the military levy withheld at accrual (ПКУ пп. 170.5.4),
//!   and not more (Закон № 2275-VIII ст. 26 ч. 1): [`dividends`];
//! * the cash-flow item of every leg follows [`crate::model::ops`], also on the «кошти в дорозі»
//!   side (333/334 carry the item).

mod controls;
pub mod dividends;
mod draft;
mod exempt_advance;
pub mod explain;
mod meta;
pub mod model;
pub(crate) mod paid_vat;
pub mod posting;
mod recalc;
pub(crate) use recalc::{INVOICE_CONTRACT_RULE, derive_invoice_contract};
pub(crate) mod shared;
mod validate;

pub(crate) use draft::based_on_other_modules;
pub(crate) use meta::{contract_choices, corr_account_choices};
pub use posting::ACQUIRING_FEE_ITEM;
pub(crate) use recalc::{
    ISSUED_TO_RULE, PAYMENT_VAT_RATE_RULE, derive_issued_to, derive_payment_vat_rate,
    payment_vat_treatment, vat_in_amount, vat_parts_in_amount,
};

use engine::cash::{Holder, HolderKind};
use engine::document::Phase;
use engine::prelude::*;

use crate::documents::common::clear_statement_line_fields;
use crate::model::ops::{Direction, Op};

/// Static description of a money document type.
#[derive(Debug)]
pub struct MoneyDocSpec {
    pub code: &'static str,
    pub label: &'static str,
    pub plural: &'static str,
    pub prefix: &'static str,
    pub holder: HolderKind,
    pub ops: &'static [Op],
    /// The «на підставі» sources of this module; the sources of other modules follow from the
    /// side the type pays ([`MoneyDocSpec::pays`]).
    pub based_on: &'static [&'static str],
    /// The registers the posting moves. Other modules add movements through their hooks (FOP
    /// income, finance, local taxes); `App::build` drops the registers of modules that are not in
    /// the build.
    pub moves: &'static [&'static str],
    /// The header fields of the type: `FieldSet::field_metas` of its header structure
    /// (`<type>::model`).
    pub header: fn() -> Vec<FieldMeta>,
    /// The operation field of the type's header structure.
    pub op: OpAccess,
    /// Whether the type records the activity that the income of a single tax payer belongs to
    /// ([`KVED_FIELD`]).
    pub kved: bool,
    /// The type's own step in `recalc`, run after the defaults of the operation (the purpose of a
    /// payment instruction).
    pub recalc: Option<RecalcStep>,
    /// The type's own check in `validate`, run after the controls of the policy.
    pub check: Option<CheckStep>,
    /// The state of a document of the type in the books, alongside its status
    /// (`DocumentType::business_state`: for example, an exported payment instruction).
    pub state: Option<StateStep>,
}

/// [`MoneyDocSpec::state`].
pub type StateStep = fn(&dyn engine::BoundedReads, &Document) -> Result<Option<BusinessState>>;

/// The kind of operation in the header structure of a money document (`<Op>Kind`): its header field
/// and the shared operation [`Op`] of each value.
pub trait MoneyOpKind: engine::typed::FieldEnum + engine::typed::FieldValue + 'static {
    /// The operation field of the header.
    const FIELD: engine::typed::FieldId<Self>;
    /// The shared operation (the posting of the four types is by [`Op`]).
    fn op(self) -> Op;
}

/// The access to the operation of a money document type through the kind of its structure
/// ([`MoneyOpKind`]).
#[derive(Debug, Clone, Copy)]
pub struct OpAccess {
    key: &'static str,
    read: fn(&Row) -> Result<Option<Op>>,
    text: fn(&Row) -> Result<String>,
    write: fn(&mut Row, Op) -> bool,
    blank: fn(&Row) -> bool,
}

impl OpAccess {
    /// The access through the kind `K`.
    pub const fn of<K: MoneyOpKind>() -> OpAccess {
        OpAccess {
            key: K::FIELD.name(),
            read: op_read::<K>,
            text: op_text::<K>,
            write: op_write::<K>,
            blank: op_blank::<K>,
        }
    }
}

fn op_read<K: MoneyOpKind>(row: &Row) -> Result<Option<Op>> {
    use engine::typed::TypedRow;
    Ok(row.read(K::FIELD)?.map(K::op))
}

fn op_text<K: MoneyOpKind>(row: &Row) -> Result<String> {
    use engine::typed::TypedRow;
    row.text_at(K::FIELD)
}

fn op_write<K: MoneyOpKind>(row: &mut Row, op: Op) -> bool {
    use engine::typed::TypedRow;
    match K::ALL.iter().copied().find(|k| k.op() == op) {
        Some(k) => {
            row.write(K::FIELD, k);
            true
        }
        None => false,
    }
}

fn op_blank<K: MoneyOpKind>(row: &Row) -> bool {
    use engine::typed::TypedRow;
    row.blank_at(K::FIELD)
}

/// The activity (КВЕД, the core catalog `kved`) that the income of a receipt comes from: row 10 of
/// the single tax return, «Види підприємницької діяльності у звітному періоді» (only the activities
/// actually carried on in the period, п. 7). Shown only for the income operations of a single tax
/// payer (`view` of [`MoneyDocument`]); if blank, the main activity of the tax status applies. A
/// field of the receipts of `mod-cash` (`kved` of their operations), read by `mod-fop` (the book of
/// income).
pub const KVED_FIELD: engine::typed::FieldId<engine::typed::Ref<engine::kinds::Kved>> =
    crate::documents::bank_receipt::model::BankReceiptOp::F.kved;

/// A step of `fill` of a money document type: the document and its operation.
pub type RecalcStep = fn(&dyn engine::BoundedReads, &mut Document, Option<Op>) -> Result<()>;

/// A check of `check(Phase::Commit)` of a money document type: the errors go to the list.
pub type CheckStep = fn(&Document, &mut Vec<FieldError>);

/// The money document type `code`, among the types of `mod-cash` that share [`MoneyDocSpec`];
/// `None` if it is not one of them.
pub(crate) fn spec_of(code: &str) -> Option<&'static MoneyDocSpec> {
    const SPECS: [&MoneyDocSpec; 4] = [
        &crate::documents::bank_receipt::BANK_RECEIPT,
        &crate::documents::bank_payment::BANK_PAYMENT,
        &crate::documents::cash_receipt::CASH_RECEIPT,
        &crate::documents::cash_expense::CASH_EXPENSE,
    ];
    SPECS.into_iter().find(|s| s.code == code)
}

impl MoneyDocSpec {
    /// The operation of `doc` (a document of this type); `None` if blank. A value that is not an
    /// operation of the type is an error on the field.
    pub fn op_of(&self, doc: &Document) -> Result<Option<Op>> {
        (self.op.read)(&doc.header)
    }

    /// The stored text of the operation field of `doc`; `""` if blank.
    pub fn op_text(&self, doc: &Document) -> Result<String> {
        (self.op.text)(&doc.header)
    }

    /// Sets the operation `op` of a document of this type. Returns `false` and leaves the header
    /// unchanged if the type has no such operation.
    pub fn set_op(&self, doc: &mut Document, op: Op) -> bool {
        (self.op.write)(&mut doc.header, op)
    }

    /// The key of the operation field of the type ([`OP_KEY`] of every type).
    pub fn op_key(&self) -> &'static str {
        self.op.key
    }

    /// Whether the operation of `doc` is blank.
    pub fn op_blank(&self, doc: &Document) -> bool {
        (self.op.blank)(&doc.header)
    }

    pub fn direction(&self) -> Direction {
        self.ops[0].direction()
    }

    /// The side whose documents the type pays: a receipt pays a customer's (an invoice for payment,
    /// a sale), a payment a supplier's (a purchase).
    pub fn pays(&self) -> engine::settlements::Side {
        match self.direction() {
            Direction::In => engine::settlements::Side::Customer,
            Direction::Out => engine::settlements::Side::Supplier,
        }
    }

    /// The type names the invoice it pays ([`INVOICE_FIELD`]): a receipt from a customer.
    fn has_invoice(&self) -> bool {
        self.pays() == engine::settlements::Side::Customer
    }

    /// The capabilities of the type (`engine::caps`): a money receipt or payment of its holder,
    /// the first event of VAT of its side (п. 187.1, 198.2 ПКУ).
    pub fn capabilities(&self) -> [Cap; 2] {
        let money = match self.direction() {
            Direction::In => Cap::MoneyReceipt(self.holder),
            Direction::Out => Cap::MoneyPayment(self.holder),
        };
        [money, Cap::VatFirstEvent(self.pays())]
    }
}

/// The key of the operation field of the four types (`<type>::model`; the test of `meta` checks
/// that every type has it), used by errors of the shared checks that do not know the type.
pub(crate) const OP_KEY: &str = crate::documents::bank_payment::model::BankPaymentHeader::F
    .operation
    .name();

/// The prefix of the keys of the corresponding account's subconto (`corrSub1` … `corrSub3`,
/// [`shared::MoneyShared`]): the register sides read all three by it.
pub(crate) const CORR_SUB_PREFIX: &str = "corrSub";

/// The code of the predefined tax «ПДВ» (`engine::core_catalogs` seed).
pub(crate) const VAT_TAX: &str = "vat";

/// The header field of a receipt with the paid invoice of the customer (a document with
/// `Cap::InvoiceForPayment`).
pub const INVOICE_FIELD: &str = "invoice";

/// The registers a money document moves itself (`MoneyDocSpec::moves` of the four types): the
/// registers of the core services. The modules that write on behalf of the money documents
/// declare their own registers (the `MOVES` of their extensions: FOP income and expenses, loans,
/// local taxes).
pub const MONEY_MOVES: &[&str] = &["settlements", "cash", "vat_events", "accountable"];

/// Header key with the purpose generated for a payment instruction
/// ([`crate::documents::bank_payment::purpose`]). While the purpose equals it, the text follows
/// the document (operation, tax, contract, employee, date); once the user edits the purpose, the
/// key is dropped and the text is kept as entered.
pub const PURPOSE_AUTO: &str = "purposeAuto";

/// Header field of «Виплата дивідендів» (read-only): the dividends left to pay to the participant
/// before the document ([`dividends::due`]).
pub const DIVIDENDS_DUE: &str = "dividendsDue";

/// Hidden header flag: the bank account or cash desk of the document is in a foreign currency
/// (the NBU rate and the hryvnia amount are shown only then).
pub const FOREIGN_HOLDER: &str = "foreignHolder";

/// A money document type.
pub struct MoneyDocument(pub &'static MoneyDocSpec);

/// The percent and the code of the money document's single rate, if that rate has a percent (a rate
/// that bears VAT or a zero rate).
pub(crate) fn vat_fields(
    rates: &engine::vat::VatRates,
    doc: &Document,
) -> Result<Option<(kernel::Percent, &'static str)>> {
    let Some(code) = shared::PaymentRate::of_doc(doc)?
        .and_then(shared::PaymentRate::one)
        .map(|r| r.code())
    else {
        return Ok(None);
    };
    Ok(rates.percent_of(code).map(|percent| (percent, code)))
}

fn holder_rate(
    ctx: &dyn engine::BoundedReads,
    holder: &Holder,
    date: Date,
) -> Result<Option<Rate>> {
    ctx.rate_opt(&holder.currency, date)
}

/// The subconto of the corresponding account as the register sides read them.
pub(crate) fn row_subs_of(doc: &Document) -> engine::Result<[Option<String>; 3]> {
    engine::register_side::row_subs(&doc.header, CORR_SUB_PREFIX)
}

/// The subconto of the corresponding account as entered.
pub(crate) fn corr_subs(doc: &Document) -> Result<Vec<String>> {
    let f = shared::MoneyShared::F;
    [f.corr_sub1, f.corr_sub2, f.corr_sub3]
        .into_iter()
        .map(|k| {
            Ok(engine::typed::TypedRow::read(&doc.header, k)?
                .map(|v| v.text())
                // saturate: a blank subconto is an empty string in its position
                .unwrap_or_default())
        })
        .collect()
}

impl DocumentType for MoneyDocument {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta(self.0)
    }

    fn new_draft(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        based_on: Option<&Document>,
    ) -> Result<()> {
        draft::new_draft(ctx, self.0, doc, based_on)
    }

    /// The cash-flow item follows the chosen operation.
    fn fields_changed(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        changed: &[String],
    ) -> Result<()> {
        recalc::follow_operation_item(ctx, self.0, doc, changed)
    }

    fn on_copy(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _source: &Document,
    ) -> Result<()> {
        clear_statement_line_fields(doc);
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        recalc::recalc(ctx, self.0, doc)
    }

    /// At [`Phase::Commit`], runs the checks of the money document, reporting every error at once,
    /// then the controls of Положення НБУ № 148 in the «warning» mode of the policy (default), so
    /// that the daily cash settlement limit and an advance without a report on the previous one
    /// become warnings of the posting; there is nothing to reject on unposting.
    ///
    /// Both read other documents and the settlements (the payments of the day, the customs
    /// declarations, the dividends owed), so they are checks of the posting (`check_books`); the
    /// controls report when a user posts the document, not in its form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        let mut errors = Vec::new();
        validate::check(ctx, self.0, doc, &mut errors)?;
        Error::check(errors)?;
        if out.shows_warnings() {
            out.notices(controls::warnings(ctx, self.0, doc)?);
            out.notices(controls::refund_term_warnings(ctx, doc, self.0)?);
        }
        Ok(())
    }

    /// The VAT rate is read-only while the seller or the contract leaves no choice
    /// (`engine::vat::vat_treatment`).
    fn view(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        out.states(recalc::vat_rate_states(ctx, self.0, doc)?);
        // Tells which items the posting takes when the cash-flow item is blank.
        out.states(recalc::cash_flow_states(ctx, self.0, doc)?);
        // The activity of income applies only to a single tax payer, so the field is hidden for
        // others.
        if self.0.kved
            && !matches!(
                ctx.tax_profile(&doc.org, doc.date).map(|p| p.tax_system),
                Ok(engine::TaxSystem::SingleTax { .. })
            )
        {
            out.state(
                KVED_FIELD.name(),
                engine::field_states::FieldState::hidden(),
            );
        }
        Ok(())
    }

    fn business_state(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
    ) -> Result<Option<BusinessState>> {
        match self.0.state {
            Some(state) => state(ctx, doc),
            None => Ok(None),
        }
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, self.0, doc)
    }
}
