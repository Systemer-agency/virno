//! «Взаємозалік заборгованостей» (`trade.debt_offset`) with its print form «Акт взаємозаліку».

mod fx_warning;
mod invariants;
pub mod model;

pub mod print {
    pub mod offset_act;
    pub mod offset_notice;
}

use engine::document::{BookedOn, Phase};
use engine::format;
use engine::prelude::*;

use super::codes::{DEBT_OFFSET, PURCHASE_RECEIPT, SALES_INVOICE};
use super::common::{Balance, Deal, Side, collect, load_deal, settlement_balance};
use super::purchase_receipt::PurchaseReceipt;
use super::sales_invoice::SalesInvoice;
use crate::model::accounts::TradeAccounts;
use engine::typed::{DocDraft, FromBasis, Remainder, Taken, TypedRow};
use kernel::{Moment, MomentBound};
pub use model::{DebtOffset, DebtOffsetHeader, DebtOffsetTotals, OffsetForm, OffsetKind};

/// The fields of the header.
const F: <DebtOffsetHeader as engine::typed::FieldSet>::Ids = DebtOffsetHeader::F;

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DebtOffsetType)
        .legal_paths(engine::settlements::register::RULES)
        .typed::<DebtOffset>()
        .invariants()
        .based_on::<SalesInvoice>()
        .based_on::<PurchaseReceipt>();
}

/// «Взаємозалік» entered на підставі «Реалізації» takes the counterparty and the contract of the
/// sale, the contract with the customer.
impl FromBasis<SalesInvoice> for DebtOffset {
    fn from_basis(
        basis: &DocDraft<SalesInvoice>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        fill_deal(doc, b.counterparty, b.contract, F.customer_contract);
        Ok(taken.whole())
    }
}

/// «Взаємозалік» entered на підставі «Надходження» takes the counterparty and the contract of the
/// receipt, the contract with the supplier.
impl FromBasis<PurchaseReceipt> for DebtOffset {
    fn from_basis(
        basis: &DocDraft<PurchaseReceipt>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        fill_deal(doc, b.counterparty, b.contract, F.supplier_contract);
        Ok(taken.whole())
    }
}

/// Takes the counterparty from the base document and puts its contract into the offset's field
/// `contract`.
fn fill_deal(
    doc: &mut Document,
    counterparty: Option<engine::typed::Ref<engine::kinds::Counterparty>>,
    contract: Option<engine::typed::Ref<engine::kinds::Contract>>,
    field: engine::typed::FieldId<engine::typed::Ref<engine::kinds::Contract>, impl Sized>,
) {
    if let Some(cp) = counterparty {
        doc.header.write(F.counterparty, cp);
    }
    if let Some(c) = contract {
        doc.header.write(field, c);
    }
}

/// Offsets our debt to a counterparty (as a supplier) against its debt to us (as a customer): Dt
/// 631 Ct 361, `settlements` (−) on both sides. The amount may not exceed either debt at the moment
/// of the offset: the moment of the document for a bilateral act, and the day the counterparty
/// received it for a notice of one party. Both contracts must be in hryvnias.
pub struct DebtOffsetType;

pub(super) fn deals(ctx: &dyn PostingReads, doc: &Document) -> Result<(Deal, Deal)> {
    let mut errors = Vec::new();
    let customer = collect(
        &mut errors,
        load_deal(
            ctx,
            doc,
            Side::Customer,
            F.counterparty.name(),
            F.customer_contract.name(),
        ),
    )?;
    let supplier = collect(
        &mut errors,
        load_deal(
            ctx,
            doc,
            Side::Supplier,
            F.counterparty.name(),
            F.supplier_contract.name(),
        ),
    )?;
    Error::check(errors)?;
    match (customer, supplier) {
        (Some(c), Some(s)) => Ok((c, s)),
        _ => Err(Error::internal("договори взаємозаліку не прочитано")),
    }
}

impl DocumentType for DebtOffsetType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            DEBT_OFFSET,
            "Взаємозалік заборгованостей",
            "Взаємозаліки заборгованостей"
        )
.total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&["settlements"])
        .capability(Cap::DebtOffset)
        .number_prefix("ВЗЛ-")
        .printable()
        .based_on(&[SALES_INVOICE, PURCHASE_RECEIPT])
        // The base document only fills in the counterparty and the contracts: the offset settles
        // the balances of the contracts, not the deal of its base document (ЦКУ ст. 601).
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        // The base document only fills in the counterparty and the contracts: the offset settles
        // the balances of the contracts on its own date, whatever documents created them.
        .base_date(BaseDate::may_precede("the sale or the receipt only fills the counterparty and the contracts: the offset settles the balances of the contracts on its own date (the settlements are kept by dates), not the debt of its base"))
        // The base document only fills in the counterparty and its contract. The offset is booked
        // by its own counterparty, contracts and amount (the settlements of 361 / 631 by contract),
        // and nothing reads the base document.
        .base_side_none("the sale or the receipt only fills the counterparty and the contract; the settlements are booked by the counterparty, the contracts and the amount of the offset itself")
        .header_of::<DebtOffsetHeader>()
        .totals_of::<DebtOffsetTotals>()
    }

    /// A notice of one party is an operation of the day the counterparty received it, and the
    /// period lock judges that day: a notice dated in a closed month and received in an open one is
    /// posted, and the closed month keeps every row (the movements are at the moment of the
    /// receipt, [`booked_at`]). Without the day of the receipt the notice is not an operation yet:
    /// it is saved and printed, not posted. A bilateral act is booked on the date of the document.
    fn booked_on(&self, doc: &Document) -> Result<BookedOn> {
        if doc.header.read(F.offset_form)? != Some(OffsetForm::UnilateralNotice) {
            return Ok(BookedOn::DocumentDate);
        }
        Ok(match doc.header.read(F.notice_received_date)? {
            Some(day) => BookedOn::Day(day),
            None => BookedOn::NotYet,
        })
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate: a blank amount of a draft is zero for the totals, as the form shows it
        let amount = doc.header.read(F.amount)?.unwrap_or(Amount::ZERO);
        doc.totals.write(DebtOffsetTotals::F.total, amount);
        Ok(())
    }

    /// On posting, warns that an offset with a nonresident of a debt for an export of goods does
    /// not end the currency supervision of the limit term ([`fx_warning::warnings`], п. 14-6
    /// Постанови НБУ № 18). It reads the settlements of other documents, so it is a warning of the
    /// posting, not of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Commit && out.shows_warnings() {
            out.notices(fx_warning::warnings(ctx, doc)?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let (customer, supplier) = deals(ctx, doc)?;
        let acc = TradeAccounts::from_policy(&ctx.policy()?)?;
        let amount = doc.header.read_req(F.amount)?;
        // Against a future supply the amount is limited by our debt only.
        let future_supply = doc.header.read(F.offset_kind)? == Some(OffsetKind::FutureSupply);
        // A notice of one party is booked on the day it was received, and the debts are those of
        // that day (КГС ВС № 911/545/25: a debt recovered before the notice was received is not
        // offset).
        let at = booked_at(doc)?;
        let (receivable, payable) = match at {
            Some(m) => (
                balance_at(ctx, &customer, Side::Customer, m)?,
                balance_at(ctx, &supplier, Side::Supplier, m)?,
            ),
            None => (
                settlement_balance(
                    ctx,
                    engine::typed::Ref::new(customer.counterparty),
                    engine::typed::Ref::new(customer.contract),
                    Side::Customer,
                )?,
                settlement_balance(
                    ctx,
                    engine::typed::Ref::new(supplier.counterparty),
                    engine::typed::Ref::new(supplier.contract),
                    Side::Supplier,
                )?,
            ),
        };
        let on = if at.is_some() {
            "на дату одержання заяви"
        } else {
            "на дату документа"
        };
        let mut errors = Vec::new();
        if !future_supply && amount > receivable.debt() {
            errors.push(FieldError::new(
                F.amount.name(),
                format!(
                    "Сума заліку {} більша за борг покупця за договором {on} ({})",
                    format::amount(amount),
                    format::amount(receivable.debt())
                ),
            ));
        }
        if amount > payable.debt() {
            errors.push(FieldError::new(
                F.amount.name(),
                format!(
                    "Сума заліку {} більша за нашу заборгованість постачальнику за договором {on} ({})",
                    format::amount(amount),
                    format::amount(payable.debt())
                ),
            ));
        }
        Error::check(errors)?;
        let content = format!("Взаємозалік заборгованостей, {}", doc.number);
        let mut set = MovementSet::new();
        if future_supply {
            // The buyer's debt is offset first (Дт 631 Кт 361), and the rest becomes an advance
            // received without VAT (Дт 631 Кт 681): a netting is not a first event (п. 187.1 ПКУ),
            // and the tax invoice follows the shipment.
            let settled = receivable.debt().min_of(amount);
            let (entries, movements) = engine::settlements::net_into_advance(
                &acc.settlements,
                &customer,
                &supplier,
                amount,
                receivable.debt(),
                [
                    receivable.debt_vat_share(settled),
                    payable.debt_vat_share(amount),
                ],
                format!("Взаємозалік у рахунок майбутньої поставки, {}", doc.number),
            );
            for e in entries {
                set.entry(e);
            }
            for m in movements {
                set.movement(m);
            }
            return Ok(set);
        }
        // The netting of the two debts (ЦКУ ст. 601): Дт 631 Кт 361 and both movements.
        let (entry, movements) = engine::settlements::net(
            &acc.settlements,
            &customer,
            &supplier,
            amount,
            [
                receivable.debt_vat_share(amount),
                payable.debt_vat_share(amount),
            ],
            content,
        );
        set.entry(entry);
        for m in movements {
            set.movement(m);
        }
        if let Some(m) = at {
            for e in &mut set.gl {
                e.moment = Some(m);
            }
            for mv in &mut set.regs {
                mv.moment = Some(m);
            }
        }
        Ok(set)
    }
}

/// The moment at which a notice of one party is booked when it was received after its date: the day
/// of the receipt, in the order of the document among the documents of that day (as a Z-report
/// books its days). `None` means the date of the document: a bilateral act, or a notice received on
/// the day it was made.
fn booked_at(doc: &Document) -> Result<Option<Moment>> {
    if doc.header.read(F.offset_form)? != Some(OffsetForm::UnilateralNotice) {
        return Ok(None);
    }
    Ok(doc
        .header
        .read(F.notice_received_date)?
        .filter(|d| *d != doc.date)
        .map(|d| Moment::new(d, doc.seq)))
}

/// The settlements of `deal` just before `at` with their parts in the ledger (as
/// [`settlement_balance`] reads them before the document).
fn balance_at(ctx: &PostingCtx<'_>, deal: &Deal, side: Side, at: Moment) -> Result<Balance> {
    let reads: &dyn PostingReads = ctx;
    let bound = MomentBound::Before(at);
    let row = reads.balance_total(
        engine::settlements::REGISTER,
        &ctx.org(),
        bound,
        &engine::settlements::filter(deal.counterparty, deal.contract, side),
    )?;
    let f = engine::settlements::SettlementRecord::F;
    let register = Balance::of_register(
        row.amount(f.amount.name())?,
        kernel::CurAmount::new(
            row.amount(f.cur_amount.name())?,
            engine::fx::contract_currency_strict(reads, engine::typed::Ref::new(deal.contract))?,
        ),
    )
    .with_vat(row.amount(f.vat_amount.name())?);
    engine::settlements::with_ledger(
        reads,
        &ctx.org(),
        at.date,
        side,
        engine::typed::Ref::new(deal.counterparty),
        engine::typed::Ref::new(deal.contract),
        register,
        bound,
    )
}
