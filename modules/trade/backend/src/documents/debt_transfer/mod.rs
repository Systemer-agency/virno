//! «Переведення боргу» (`trade.debt_transfer`, ЦКУ ст. 520–523) with its print form «Акт
//! переведення боргу»: with the consent of the creditor, another person replaces the debtor of an
//! obligation (ст. 520 ч. 1); the debt stays the same, with the objections of the original debtor
//! (ст. 522). The scheme:
//!
//! | role | entry | settlements |
//! |---|---|---|
//! | [`DebtTransferRole::Creditor`] | Дт 361 «новий боржник» Кт 361 «первісний боржник» | the debt moves between the contracts with its VAT (`engine::settlements::transfer`) |
//! | [`DebtTransferRole::OriginalDebtor`] | Дт 631 «кредитор» Кт 685 «новий боржник» | our debt to the supplier is settled without money |
//! | [`DebtTransferRole::NewDebtor`] | Дт 377 «первісний боржник» Кт 685 «кредитор» | — (other settlements) |
//!
//! The transfer is not an object of VAT (пп. 196.1.5 ПКУ), so there is no tax document: the tax
//! invoice of the supply stays with its buyer (пп. «д» п. 201.1), the tax credit of our purchase
//! stays ours (п. 198.2), and the next money for the debt is not a first event
//! (`Cap::PartyChange`).

pub mod model;

pub mod print {
    pub mod debt_transfer_act;
}

use engine::caps::ChangeBasis;
use engine::document::Phase;
use engine::field_states::FieldState;
use engine::prelude::*;
use engine::settlements::{Moved, Transfer};
use engine::typed::{Account, TypedRow};
use engine::typed::{DocDraft, FromBasis, Remainder, Taken};
use kernel::Valued;

use super::codes::{DEBT_TRANSFER, PURCHASE_RECEIPT, SALES_INVOICE};
use super::common::party_change::{
    hryvnia_resident, no_advance, other_contract, other_subs, positive, validation_messages,
    within_debt,
};
use super::common::{Deal, SettlementMove, Side, collect, load_deal, settlement_balance};
use super::purchase_receipt::PurchaseReceipt;
use super::sales_invoice::SalesInvoice;
use crate::model::accounts::TradeAccounts;
pub use model::{DebtTransfer, DebtTransferHeader, DebtTransferRole, DebtTransferTotals};

/// The fields of the header.
const F: <DebtTransferHeader as engine::typed::FieldSet>::Ids = DebtTransferHeader::F;

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DebtTransferType)
        .legal_paths(engine::settlements::register::RULES)
        .typed::<DebtTransfer>()
        .based_on::<SalesInvoice>()
        .based_on::<PurchaseReceipt>();
}

/// On the basis of a sale: we are the creditor, the buyer of the sale is the original debtor.
impl FromBasis<SalesInvoice> for DebtTransfer {
    fn from_basis(
        basis: &DocDraft<SalesInvoice>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        doc.header.write(F.role, DebtTransferRole::Creditor);
        if let Some(cp) = b.counterparty {
            doc.header.write(F.counterparty, cp);
        }
        if let Some(c) = b.contract {
            doc.header.write(F.contract, c);
        }
        Ok(taken.whole())
    }
}

/// On the basis of a purchase: we are the original debtor, the supplier is the creditor.
impl FromBasis<PurchaseReceipt> for DebtTransfer {
    fn from_basis(
        basis: &DocDraft<PurchaseReceipt>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        doc.header.write(F.role, DebtTransferRole::OriginalDebtor);
        if let Some(cp) = b.counterparty {
            doc.header.write(F.counterparty, cp);
        }
        if let Some(c) = b.contract {
            doc.header.write(F.contract, c);
        }
        Ok(taken.whole())
    }
}

pub struct DebtTransferType;

/// The role of the document (required, «Ми — кредитор» by default).
fn role(doc: &Document) -> Result<DebtTransferRole> {
    doc.header.read_req(F.role)
}

/// The settlement side of the obligation in our books: the buyer's debt (we are the creditor) or
/// our debt to the supplier (we are the original debtor). `None` if we take over a debt of another
/// person (other settlements, 377 / 685).
fn side_of(role: DebtTransferRole) -> Option<Side> {
    match role {
        DebtTransferRole::Creditor => Some(Side::Customer),
        DebtTransferRole::OriginalDebtor => Some(Side::Supplier),
        DebtTransferRole::NewDebtor => None,
    }
}

/// The party and contract of the obligation (from the header) and of the new debtor (when we are
/// the creditor). Both are checked against the side and must be in hryvnias with residents.
fn deals(ctx: &dyn PostingReads, doc: &Document) -> Result<(Option<Deal>, Option<Deal>)> {
    let role = role(doc)?;
    let mut errors = Vec::new();
    let old = match side_of(role) {
        Some(side) => collect(
            &mut errors,
            load_deal(ctx, doc, side, F.counterparty.name(), F.contract.name()),
        )?,
        None => None,
    };
    let new = match role {
        DebtTransferRole::Creditor => collect(
            &mut errors,
            load_deal(
                ctx,
                doc,
                Side::Customer,
                F.new_counterparty.name(),
                F.new_contract.name(),
            ),
        )?,
        DebtTransferRole::OriginalDebtor | DebtTransferRole::NewDebtor => None,
    };
    for (deal, field) in [(&old, F.contract.name()), (&new, F.new_contract.name())] {
        if let Some(d) = deal {
            hryvnia_resident(d, field, &mut errors);
        }
    }
    Error::check(errors)?;
    Ok((old, new))
}

impl DocumentType for DebtTransferType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(DEBT_TRANSFER, "Переведення боргу", "Переведення боргу")
            .total_labels(&[engine::meta::total_labels::TOTAL])
            .moves(&["settlements"])
            .capability(Cap::PartyChange(ChangeBasis::Agreement))
            .number_prefix("ПБ-")
            .printable()
            .based_on(&[SALES_INVOICE, PURCHASE_RECEIPT])
            // The base document only fills in the parties: the transfer moves the balance on the
            // original party's contract.
            .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
            // The transfer moves the debt that the base document left on its date, so it is not
            // dated before that document.
            .base_date(BaseDate::consumes(
                "переводять борг, що виник за цим документом",
            ))
            // The transfer describes the obligation of its base document, so the original party is
            // the party of that document; the new party is what the transfer is for.
            .base_side(BaseSide::header(F.counterparty.name()).fixed())
            .header_of::<DebtTransferHeader>()
            .totals_of::<DebtTransferTotals>()
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate: a draft without the amount has a zero total
        let amount = doc.header.read(F.amount)?.unwrap_or(Amount::ZERO);
        doc.totals.write(DebtTransferTotals::F.total, amount);
        Ok(())
    }

    /// Sets the hints of the party fields by role (ЦКУ ст. 520: the creditor, the original and the
    /// new debtor).
    fn view(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        let (cp, new) = match role(doc)? {
            DebtTransferRole::Creditor => (
                "Первісний боржник — покупець, чий борг переведено (рахунок 361)",
                "Новий боржник — від нього тепер чекаємо оплати (рахунок 361)",
            ),
            DebtTransferRole::OriginalDebtor => (
                "Кредитор — постачальник, якому ми були винні (рахунок 631)",
                "Новий боржник, що взяв наш борг: розрахунки з ним — рахунок 685",
            ),
            DebtTransferRole::NewDebtor => (
                "Кредитор, перед яким ми взяли борг: розрахунки з ним — рахунок 685",
                "Первісний боржник, чий борг ми взяли: його компенсація нам — рахунок 377",
            ),
        };
        out.state(F.counterparty.name(), FieldState::default().with_hint(cp));
        out.state(
            F.new_counterparty.name(),
            FieldState::default().with_hint(new),
        );
        Ok(())
    }

    /// On posting, checks the amount, the contracts required by the role and the consent of the
    /// creditor (ЦКУ ст. 520 ч. 1), and reports all errors at once (1001).
    fn check(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {}
            Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        let mut errors = Vec::new();
        errors.extend(positive(
            doc.header.read(F.amount)?,
            F.amount.name(),
            "Сума боргу",
        ));
        let role = role(doc)?;
        if role == DebtTransferRole::OriginalDebtor
            && doc
                .header
                .read(F.creditor_consent)?
                .is_none_or(|s| s.trim().is_empty())
        {
            errors.push(F.creditor_consent.error(
                "Боржника замінюють лише за згодою кредитора (ЦКУ ст. 520 ч. 1): зазначте номер і дату письмової згоди або тристороннього договору",
            ));
        }
        if role == DebtTransferRole::Creditor && doc.header.read(F.new_contract)?.is_none() {
            errors.push(F.new_contract.error(
                "Оберіть договір нового боржника: за ним програма вестиме борг, що перейшов",
            ));
        }
        if doc.header.read(F.counterparty)? == doc.header.read(F.new_counterparty)? {
            errors.push(
                F.new_counterparty
                    .error("Новий контрагент має бути іншою особою, ніж контрагент документа"),
            );
        }
        out.errors(errors);
        Ok(())
    }

    /// Checks the contracts of the parties by role ([`deals`]: the deal of each contract). The
    /// errors are raised on posting, after those of [`DocumentType::check`].
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || out.shows_warnings() {
            return Ok(());
        }
        if let Err(e) = deals(ctx, doc) {
            out.errors(validation_messages(e)?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let role = role(doc)?;
        let amount = doc.header.read_req(F.amount)?;
        let content = format!("Переведення боргу, {}", doc.number);
        let mut set = MovementSet::new();
        let (old, new) = deals(ctx, doc)?;
        match (role, old, new) {
            (DebtTransferRole::Creditor, Some(from), Some(to)) => {
                let before = settlement_balance(
                    ctx,
                    engine::typed::Ref::new(from.counterparty),
                    engine::typed::Ref::new(from.contract),
                    Side::Customer,
                )?;
                let taker = settlement_balance(
                    ctx,
                    engine::typed::Ref::new(to.counterparty),
                    engine::typed::Ref::new(to.contract),
                    Side::Customer,
                )?;
                let errors: Vec<FieldError> =
                    within_debt(amount, &before, Side::Customer, F.amount.name())
                        .into_iter()
                        .chain(no_advance(&taker, F.new_contract.name()))
                        .collect();
                Error::check(errors)?;
                let acc = TradeAccounts::from_policy(&ctx.policy()?)?;
                let (entry, movements) = engine::settlements::transfer(
                    &acc.settlements,
                    &Transfer {
                        side: Side::Customer,
                        moved: Moved::Debt,
                        from: &from,
                        to: &to,
                        amount,
                        vat: before.debt_vat_share(amount),
                    },
                    content,
                );
                set.entry(entry);
                for m in movements {
                    set.movement(m);
                }
            }
            (DebtTransferRole::OriginalDebtor, Some(creditor), _) => {
                let before = settlement_balance(
                    ctx,
                    engine::typed::Ref::new(creditor.counterparty),
                    engine::typed::Ref::new(creditor.contract),
                    Side::Supplier,
                )?;
                let mut errors: Vec<FieldError> =
                    within_debt(amount, &before, Side::Supplier, F.amount.name())
                        .into_iter()
                        .collect();
                let new_cp = doc.header.read_req(F.new_counterparty)?;
                let new_contract = other_contract(
                    ctx,
                    new_cp,
                    doc.header.read(F.new_contract)?,
                    F.new_contract.name(),
                    &mut errors,
                )?;
                Error::check(errors)?;
                let acc = TradeAccounts::from_policy(&ctx.policy()?)?;
                // Our debt to the supplier is settled without money: the new debtor pays it, we owe
                // the new debtor instead (Інструкція № 291, 685 «за іншими операціями»).
                let entry = GlEntry::between(
                    Account::parse(
                        acc.settlements
                            .debt(Side::Supplier, creditor.foreign_accounts()),
                        &ctx.chart()?,
                    )?,
                    engine::acc::OTHER_CREDITORS.account(),
                    amount,
                )
                .dr_subs(creditor.parties())
                .cr_subs(other_subs(new_cp, new_contract))
                .content(content);
                SettlementMove::of(&creditor, Side::Supplier)
                    .sign(-1)
                    .valued(Valued::in_uah(amount))
                    .vat(before.debt_vat_share(amount))
                    .entry(entry)
                    .post(&mut set);
            }
            (DebtTransferRole::NewDebtor, _, _) => {
                let mut errors = Vec::new();
                let creditor = doc.header.read_req(F.counterparty)?;
                let creditor_contract = other_contract(
                    ctx,
                    creditor,
                    doc.header.read(F.contract)?,
                    F.contract.name(),
                    &mut errors,
                )?;
                let debtor = doc.header.read_req(F.new_counterparty)?;
                let debtor_contract = other_contract(
                    ctx,
                    debtor,
                    doc.header.read(F.new_contract)?,
                    F.new_contract.name(),
                    &mut errors,
                )?;
                Error::check(errors)?;
                // We owe the creditor the debt we took over, and the original debtor owes us
                // compensation for it (Інструкція № 291: 377, 685 — інші розрахунки).
                set.entry(
                    GlEntry::between(
                        engine::acc::OTHER_DEBTORS.account(),
                        engine::acc::OTHER_CREDITORS.account(),
                        amount,
                    )
                    .dr_subs(other_subs(debtor, debtor_contract))
                    .cr_subs(other_subs(creditor, creditor_contract))
                    .content(content),
                );
            }
            (DebtTransferRole::Creditor | DebtTransferRole::OriginalDebtor, _, _) => {
                return Err(Error::internal("сторони переведення боргу не прочитано"));
            }
        }
        Ok(set)
    }
}
