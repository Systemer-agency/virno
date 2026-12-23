//! «Відступлення права вимоги» (`trade.claim_assignment`, ЦКУ ст. 512–519, ст. 656 ч. 3) with its
//! print form «Акт приймання-передачі права вимоги»: by an agreement (ст. 512 ч. 1 п. 1, ст. 513)
//! another person replaces the creditor of an obligation, and the new creditor takes the rights «в
//! обсязі і на умовах, що існували на момент переходу» (ст. 514). The scheme:
//!
//! | role | entries | settlements |
//! |---|---|---|
//! | [`AssignmentRole::Assignor`] | Дт 377 «новий кредитор» Кт 712 — ціна; Дт 943 Кт 361 «боржник» — сума вимоги | the buyer's debt leaves the books with its first event |
//! | [`AssignmentRole::Debtor`] | Дт 631 «первісний кредитор» Кт 631 «новий кредитор» | our debt moves between the contracts with its VAT |
//! | [`AssignmentRole::AdvanceDebtor`] | Дт 681 «первісний покупець» Кт 681 «новий покупець»; Дт 643 «новий» Кт 643 «первісний» — ПДВ авансу | the advance received moves between the contracts with its VAT and first event |
//! | [`AssignmentRole::AdvanceAssignor`] | Дт 377 «новий покупець» Кт 712 — ціна; Дт 943 Кт 371 «постачальник» — аванс; Дт 644 «постачальник» Кт 641 — ПЗ за пп. «а» п. 198.5 ПКУ | our advance leaves the books with its first event |
//! | [`AssignmentRole::Assignee`] | Дт 377 «боржник» Кт 685 «первісний кредитор» — ціна | — (other settlements) |
//!
//! The assignor shows the sale of the claim without netting (НП(С)БО 1 розд. IV п. 3 абз. 2:
//! «Згортання статей … доходів і витрат є неприпустимим»; Інструкція № 291, 712 — дохід від
//! реалізації інших оборотних активів; 943 for the face value **(unverified)**; 949 is the
//! alternative, and the amounts do not change). The assignment is not an object of VAT (пп. 196.1.5
//! ПКУ): the tax invoice of the supply stays with the buyer without an adjustment (the price of the
//! goods did not change, п. 192.1), and the money that the debtor pays the new creditor, or we pay
//! the new creditor, is not a first event (`Cap::PartyChange`). The price of the claim that the
//! assignor sells is still declared: the `vat_events` event `NOT_OBJECT` of the new creditor (no
//! first event, no tax invoice) puts it into line 5 of the VAT return and table 1 of Д4
//! «пп. 196.1.5 ПКУ» (Порядок № 21 розд. V п. 3 пп. 6; ЗІР 101.24 № 44696).
//!
//! **The advance of a buyer**: a buyer who paid an advance assigns its claim to the goods to a new
//! buyer (a replacement of the buyer in the contract). The supplier adjusts nothing: the liability
//! arose on the advance (п. 187.1 ПКУ), a replacement of the buyer is none of the grounds of an
//! adjustment (п. 192.1), and the assignment is not an object of VAT (пп. 196.1.5). The advance and
//! its VAT pass to the new buyer as in a succession, and the tax invoice on the advance stays with
//! the original buyer. A shipment to the new buyer within the advance needs no tax invoice; above
//! the advance, one is needed for the difference. The new buyer has no tax credit for the advance
//! (п. 198.6), and the document warns about it.
//!
//! **Our advance to a supplier**: we, the original buyer, assign our right to the goods for the
//! advance we paid to a new buyer, who compensates it. The assignment is a sale of a claim, as for
//! the assignor (the price on 377 / 712, the advance on 943 / 371, line 5 of the VAT return). The
//! tax credit of the supplier's tax invoice on the advance stays (no adjustment, п. 192.1 ПКУ) and
//! is compensated by the liabilities of пп. «а» п. 198.5 ПКУ ([`advance_right`]).

mod advance_right;
pub mod model;

pub mod print {
    pub mod claim_assignment_act;
}

use engine::caps::ChangeBasis;
use engine::document::Phase;
use engine::field_states::FieldState;
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::settlements::{Moved, Transfer};
use engine::typed::{Account, DocDraft, FromBasis, Remainder, Taken};
use engine::typed::{Ref, TypedRow};
use kernel::Valued;

use super::codes::{CLAIM_ASSIGNMENT, PURCHASE_RECEIPT, SALES_INVOICE};
use super::common::party_change::{
    advance_vat, hryvnia_resident, no_advance, no_debt, other_contract, other_subs, positive,
    validation_messages, within_advance, within_debt, within_paid_advance,
};
use super::common::{Deal, SettlementMove, Side, collect, load_deal, settlement_balance};
use super::purchase_receipt::PurchaseReceipt;
use super::sales_invoice::SalesInvoice;
use crate::model::accounts::TradeAccounts;
use crate::rules::TradeNotice;
use engine::notice::Notice;
pub use model::{AssignmentRole, ClaimAssignment, ClaimAssignmentHeader, ClaimAssignmentTotals};

/// The fields of the header.
const F: <ClaimAssignmentHeader as engine::typed::FieldSet>::Ids = ClaimAssignmentHeader::F;

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ClaimAssignmentType)
        .legal_paths(engine::settlements::register::RULES)
        .typed::<ClaimAssignment>()
        .based_on::<SalesInvoice>()
        .based_on::<PurchaseReceipt>();
}

/// On the basis of a sale: we assign the claim to its buyer.
impl FromBasis<SalesInvoice> for ClaimAssignment {
    fn from_basis(
        basis: &DocDraft<SalesInvoice>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        doc.header.write(F.role, AssignmentRole::Assignor);
        if let Some(cp) = b.counterparty {
            doc.header.write(F.counterparty, cp);
        }
        if let Some(c) = b.contract {
            doc.header.write(F.contract, c);
        }
        Ok(taken.whole())
    }
}

/// On the basis of a purchase: the supplier assigned its claim to us.
impl FromBasis<PurchaseReceipt> for ClaimAssignment {
    fn from_basis(
        basis: &DocDraft<PurchaseReceipt>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        doc.header.write(F.role, AssignmentRole::Debtor);
        if let Some(cp) = b.counterparty {
            doc.header.write(F.counterparty, cp);
        }
        if let Some(c) = b.contract {
            doc.header.write(F.contract, c);
        }
        Ok(taken.whole())
    }
}

pub struct ClaimAssignmentType;

/// Returns the liabilities of п. 198.5 ПКУ that the posted assignments of a supplier's advance owe
/// on a later credit of a registration ([`engine::ports::AssignedAdvances`]): the assignments of
/// the right to the goods of the advance (`ADVANCE_ASSIGNOR`) of its contract, dated from the day
/// the supplier drew up the tax invoice to the credit.
pub(crate) fn advance_owed(
    ctx: &dyn PostingReads,
    org: &Id,
    credit: &engine::ports::AdvanceCredit,
    lock: Option<Date>,
) -> Result<Vec<engine::ports::AssignedAdvanceCharge>> {
    let k = ClaimAssignmentHeader::K;
    let keys = vec![
        k.counterparty.is(credit.counterparty),
        k.contract.is(credit.contract),
        k.role.eq(&AssignmentRole::AdvanceAssignor),
    ];
    let mut out = Vec::new();
    for doc in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![CLAIM_ASSIGNMENT.into()]),
        include_deleted: Some(false),
        from: Some(credit.drawn),
        where_: keys,
        ascending: true,
        ..Default::default()
    })? {
        if !doc.is_posted() || doc.date > credit.registered {
            continue;
        }
        // On the day of the credit itself the order decides: an assignment after the tax invoice
        // has seen its credit, an earlier one has not. A draft invoice will stand after it.
        if doc.date == credit.registered
            && ctx
                .document_opt(&credit.invoice)?
                .is_some_and(|i| i.is_posted() && i.moment() < doc.moment())
        {
            continue;
        }
        let Some(supplier) = deals(ctx, &doc)?.0 else {
            continue;
        };
        let amount = doc.header.read_req(F.amount)?;
        let parts = advance_right::owed(ctx, &doc, &supplier, amount, credit)?;
        if parts.is_empty() {
            continue;
        }
        out.push(engine::ports::AssignedAdvanceCharge {
            assignment: doc.id,
            date: doc.date,
            locked: lock.is_some_and(|l| doc.date <= l),
            parts,
        });
    }
    Ok(out)
}

/// The role of the document (required, «Ми — первісний кредитор» by default).
fn role(doc: &Document) -> Result<AssignmentRole> {
    doc.header.read_req(F.role)
}

/// The party and contract of the claim (from the header) and of the new creditor (when we are the
/// debtor). Both are checked against their side and must be in hryvnias with residents.
fn deals(ctx: &dyn PostingReads, doc: &Document) -> Result<(Option<Deal>, Option<Deal>)> {
    let role = role(doc)?;
    let mut errors = Vec::new();
    let old = match role {
        AssignmentRole::Assignor => collect(
            &mut errors,
            load_deal(
                ctx,
                doc,
                Side::Customer,
                F.counterparty.name(),
                F.contract.name(),
            ),
        )?,
        AssignmentRole::Debtor => collect(
            &mut errors,
            load_deal(
                ctx,
                doc,
                Side::Supplier,
                F.counterparty.name(),
                F.contract.name(),
            ),
        )?,
        AssignmentRole::AdvanceDebtor => collect(
            &mut errors,
            load_deal(
                ctx,
                doc,
                Side::Customer,
                F.counterparty.name(),
                F.contract.name(),
            ),
        )?,
        AssignmentRole::AdvanceAssignor => collect(
            &mut errors,
            load_deal(
                ctx,
                doc,
                Side::Supplier,
                F.counterparty.name(),
                F.contract.name(),
            ),
        )?,
        AssignmentRole::Assignee => None,
    };
    let new = match role {
        AssignmentRole::AdvanceDebtor => collect(
            &mut errors,
            load_deal(
                ctx,
                doc,
                Side::Customer,
                F.new_counterparty.name(),
                F.new_contract.name(),
            ),
        )?,
        AssignmentRole::Debtor => collect(
            &mut errors,
            load_deal(
                ctx,
                doc,
                Side::Supplier,
                F.new_counterparty.name(),
                F.new_contract.name(),
            ),
        )?,
        AssignmentRole::Assignor | AssignmentRole::AdvanceAssignor | AssignmentRole::Assignee => {
            None
        }
    };
    for (deal, field) in [(&old, F.contract.name()), (&new, F.new_contract.name())] {
        if let Some(d) = deal {
            hryvnia_resident(d, field, &mut errors);
        }
    }
    Error::check(errors)?;
    Ok((old, new))
}

impl DocumentType for ClaimAssignmentType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            CLAIM_ASSIGNMENT,
            "Відступлення права вимоги",
            "Відступлення права вимоги",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&["settlements", "vat_events"])
        .capability(Cap::PartyChange(ChangeBasis::Agreement))
        .number_prefix("ВВ-")
        .printable()
        .based_on(&[SALES_INVOICE, PURCHASE_RECEIPT])
        // The base document only fills in the parties: the assignment moves the original party's
        // contract balance.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        // The assignment moves the claim that the base document left on its date, so it is not
        // dated before that document.
        .base_date(BaseDate::consumes(
            "відступають вимогу, що виникла за цим документом",
        ))
        // The assignment describes the obligation of its base document, so the original party is
        // the party of that document; the new party is what the assignment is for.
        .base_side(BaseSide::header(F.counterparty.name()).fixed())
        .header_of::<ClaimAssignmentHeader>()
        .totals_of::<ClaimAssignmentTotals>()
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate: a draft without the amount has a zero total
        let amount = doc.header.read(F.amount)?.unwrap_or(Amount::ZERO);
        doc.totals.write(ClaimAssignmentTotals::F.total, amount);
        Ok(())
    }

    /// Sets the hints of the party fields by role (ЦКУ ст. 512: the original creditor, the new
    /// creditor, the debtor).
    fn view(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        let (cp, new) = match role(doc)? {
            AssignmentRole::Assignor => (
                "Боржник — покупець, вимогу до якого ми відступаємо (рахунок 361)",
                "Новий кредитор: його розрахунки з нами за ціну відступлення — рахунок 377",
            ),
            AssignmentRole::Debtor => (
                "Первісний кредитор — постачальник, якому ми винні (рахунок 631)",
                "Новий кредитор: тепер ми винні йому (рахунок 631)",
            ),
            AssignmentRole::AdvanceDebtor => (
                "Первісний покупець, що сплатив аванс (рахунок 681)",
                "Новий покупець: до нього переходить аванс з ПДВ (рахунок 681)",
            ),
            AssignmentRole::AdvanceAssignor => (
                "Постачальник, якому ми сплатили аванс (рахунок 371): право на товар за цим авансом ми відступаємо",
                "Новий покупець: його розрахунки з нами за ціну відступлення — рахунок 377",
            ),
            AssignmentRole::Assignee => (
                "Первісний кредитор: наші розрахунки з ним за ціну вимоги — рахунок 685",
                "Боржник, вимогу до якого ми набуваємо: рахунок 377",
            ),
        };
        out.state(F.counterparty.name(), FieldState::default().with_hint(cp));
        out.state(
            F.new_counterparty.name(),
            FieldState::default().with_hint(new),
        );
        Ok(())
    }

    /// Checks the amount, the price and the contracts required by the role: errors on posting
    /// (1001, all at once). A missing notice to the debtor (ЦКУ ст. 516 ч. 2) is a warning.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        let role = role(doc)?;
        match phase {
            Phase::Edit => {
                if role == AssignmentRole::AdvanceDebtor && ctx.is_vat_payer(&doc.org, doc.date)? {
                    // The consequence for the parties, not a risk of an audit.
                    out.notice(Notice::on(TradeNotice::AdvanceDebtorInvoiceStays, F.new_counterparty.error(
                        "Податкова накладна на аванс лишається складеною на первісного покупця, розрахунок коригування не складається (п. 187.1, 192.1 ПКУ); на нового покупця накладна на суму авансу не складається, тож податкового кредиту з цієї суми він від нас не матиме (п. 198.6 ПКУ). Відвантаження новому покупцю понад аванс — з податковою накладною на різницю",
                    )));
                }
                if matches!(role, AssignmentRole::Debtor | AssignmentRole::AdvanceDebtor)
                    && doc
                        .header
                        .read(F.notice)?
                        .is_none_or(|s| s.trim().is_empty())
                {
                    out.notice(Notice::on(TradeNotice::AssignmentNoticeMissing, F.notice.error(
                        "Поки нас не повідомлено письмово про заміну кредитора, оплата первісному кредиторові — належне виконання (ЦКУ ст. 516 ч. 2), а новому ми вправі не платити до подання доказів (ст. 517 ч. 2): зазначте номер і дату повідомлення",
                    )));
                }
                return Ok(());
            }
            Phase::Commit => {}
            Phase::Withdraw => return Ok(()),
        }
        let mut errors = Vec::new();
        errors.extend(positive(
            doc.header.read(F.amount)?,
            F.amount.name(),
            "Сума вимоги",
        ));
        if doc.header.read(F.price)?.is_some_and(Amount::is_negative) {
            errors.push(F.price.error("Ціна відступлення не може бути від'ємною"));
        }
        if role == AssignmentRole::Debtor && doc.header.read(F.new_contract)?.is_none() {
            errors.push(F.new_contract.error(
                "Оберіть договір нового кредитора: за ним програма вестиме наш борг, що перейшов",
            ));
        }
        if role == AssignmentRole::AdvanceDebtor && doc.header.read(F.new_contract)?.is_none() {
            errors.push(F.new_contract.error(
                "Оберіть договір нового покупця: за ним програма вестиме аванс, що перейшов, і відвантаження",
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
        if phase != Phase::Commit {
            return Ok(());
        }
        if out.shows_warnings() {
            // The VAT of the advance that the tax credit does not hold is not compensated: the
            // accountant is told so, and what a later registration needs.
            if role(doc)? == AssignmentRole::AdvanceAssignor
                && let Some(w) = advance_right::waiting(ctx, doc)?
            {
                out.notice(Notice::on(
                    TradeNotice::AdvanceAssignorCreditWaiting,
                    F.amount.error(w),
                ));
            }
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
        // saturate: without a price the assignment is without compensation (пп. 14.1.255 ПКУ); the
        // check below requires the price from the new creditor
        let price = doc.header.read(F.price)?.unwrap_or(Amount::ZERO);
        let content = format!("Відступлення права вимоги, {}", doc.number);
        let acc = TradeAccounts::from_policy(&ctx.policy()?)?;
        let chart = ctx.chart()?;
        let mut set = MovementSet::new();
        let (old, new) = deals(ctx, doc)?;
        match (role, old, new) {
            (AssignmentRole::Assignor, Some(debtor), _) => {
                let before = settlement_balance(
                    ctx,
                    engine::typed::Ref::new(debtor.counterparty),
                    engine::typed::Ref::new(debtor.contract),
                    Side::Customer,
                )?;
                let mut errors: Vec<FieldError> =
                    within_debt(amount, &before, Side::Customer, F.amount.name())
                        .into_iter()
                        .collect();
                let assignee = doc.header.read_req(F.new_counterparty)?;
                let assignee_contract = other_contract(
                    ctx,
                    assignee,
                    doc.header.read(F.new_contract)?,
                    F.new_contract.name(),
                    &mut errors,
                )?;
                Error::check(errors)?;
                // пп. 196.1.5 ПКУ: the assignment is not an object of VAT, its price is the volume
                // of line 5 of the VAT return and of table 1 of Д4
                if price.is_positive() && ctx.is_vat_payer(&doc.org, doc.date)? {
                    set.movement(not_object_event(
                        ctx,
                        doc,
                        assignee,
                        assignee_contract,
                        price,
                    )?);
                }
                // The price the new creditor owes us is the income from the sale of the claim.
                if price.is_positive() {
                    set.entry(
                        GlEntry::between(
                            engine::acc::OTHER_DEBTORS.account(),
                            engine::acc::OTHER_CURRENT_ASSET_SALES_INCOME.account(),
                            price,
                        )
                        .dr_subs(other_subs(assignee, assignee_contract))
                        .content(content.clone()),
                    );
                }
                // The claim leaves the books at its face value, as the cost of the claim sold.
                let entry = GlEntry::between(
                    engine::acc::COST_OF_MATERIALS_SOLD.account(),
                    Account::parse(
                        acc.settlements
                            .debt(Side::Customer, debtor.foreign_accounts()),
                        &chart,
                    )?,
                    amount,
                )
                .cr_subs(debtor.parties())
                .content(content);
                SettlementMove::of(&debtor, Side::Customer)
                    .sign(-1)
                    .valued(Valued::in_uah(amount))
                    .vat(before.debt_vat_share(amount))
                    .entry(entry)
                    .post(&mut set);
            }
            (AssignmentRole::Debtor, Some(from), Some(to)) => {
                let before = settlement_balance(
                    ctx,
                    engine::typed::Ref::new(from.counterparty),
                    engine::typed::Ref::new(from.contract),
                    Side::Supplier,
                )?;
                let taker = settlement_balance(
                    ctx,
                    engine::typed::Ref::new(to.counterparty),
                    engine::typed::Ref::new(to.contract),
                    Side::Supplier,
                )?;
                let errors: Vec<FieldError> =
                    within_debt(amount, &before, Side::Supplier, F.amount.name())
                        .into_iter()
                        .chain(no_advance(&taker, F.new_contract.name()))
                        .collect();
                Error::check(errors)?;
                let (entry, movements) = engine::settlements::transfer(
                    &acc.settlements,
                    &Transfer {
                        side: Side::Supplier,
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
            (AssignmentRole::AdvanceDebtor, Some(from), Some(to)) => {
                // The advance received with its VAT passes to the new buyer; no tax document
                // (п. 187.1, 192.1, пп. 196.1.5 ПКУ).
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
                let errors: Vec<FieldError> = within_advance(amount, &before, F.amount.name())
                    .into_iter()
                    .chain(no_debt(&taker, F.new_contract.name()))
                    .collect();
                Error::check(errors)?;
                let vat = before.advance_vat_share(amount);
                let (entry, movements) = engine::settlements::transfer(
                    &acc.settlements,
                    &Transfer {
                        side: Side::Customer,
                        moved: Moved::Advance,
                        from: &from,
                        to: &to,
                        amount,
                        vat,
                    },
                    content.clone(),
                );
                set.entry(entry);
                for m in movements {
                    set.movement(m);
                }
                if vat.is_positive() {
                    advance_vat(ctx, Side::Customer, &from, &to, vat, &content, &mut set)?;
                }
            }
            (AssignmentRole::AdvanceAssignor, Some(supplier), _) => {
                // The advance leaves the books, and the tax credit of its VAT is compensated
                // (пп. «а» п. 198.5 ПКУ).
                let before = settlement_balance(
                    ctx,
                    engine::typed::Ref::new(supplier.counterparty),
                    engine::typed::Ref::new(supplier.contract),
                    Side::Supplier,
                )?;
                let mut errors: Vec<FieldError> =
                    within_paid_advance(amount, &before, F.amount.name())
                        .into_iter()
                        .collect();
                let buyer = doc.header.read_req(F.new_counterparty)?;
                let buyer_contract = other_contract(
                    ctx,
                    buyer,
                    doc.header.read(F.new_contract)?,
                    F.new_contract.name(),
                    &mut errors,
                )?;
                Error::check(errors)?;
                let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
                // пп. 196.1.5 ПКУ: the price is the volume of line 5 of the VAT return
                if price.is_positive() && payer {
                    set.movement(not_object_event(ctx, doc, buyer, buyer_contract, price)?);
                }
                if price.is_positive() {
                    set.entry(
                        GlEntry::between(
                            engine::acc::OTHER_DEBTORS.account(),
                            engine::acc::OTHER_CURRENT_ASSET_SALES_INCOME.account(),
                            price,
                        )
                        .dr_subs(other_subs(buyer, buyer_contract))
                        .content(content.clone()),
                    );
                }
                // The assigned advance leaves the books as the cost of the claim sold; for the
                // first event, the advance given away is consumed (`Cover::transfer`).
                let entry = GlEntry::between(
                    engine::acc::COST_OF_MATERIALS_SOLD.account(),
                    Account::parse(acc.settlements.advance(Side::Supplier), &chart)?,
                    amount,
                )
                .cr_subs(supplier.parties())
                .content(content);
                SettlementMove::of(&supplier, Side::Supplier)
                    .valued(Valued::in_uah(amount))
                    .vat(before.advance_vat_share(amount))
                    .entry(entry)
                    .post(&mut set);
                if payer {
                    let advance = before.advance();
                    let now = advance_right::assigned(
                        ctx,
                        doc,
                        &supplier,
                        (advance_right::credit_held(ctx, &supplier)?, amount, advance),
                    )?;
                    advance_right::post(ctx, doc, &supplier, (amount, now), None, &mut set)?;
                    // A tax invoice on the advance registered after the assignment gives
                    // liabilities in the period the credit arises (п. 198.5 ПКУ); all of them
                    // together are no more than the VAT of the part assigned.
                    let mut left = (advance_right::part_vat(ctx, doc, &supplier, amount)? - now)
                        .max_of(Amount::ZERO);
                    for (date, credit) in advance_right::credit_later(ctx, doc, &supplier)? {
                        let later = advance_right::share(credit, amount, advance).min_of(left);
                        left -= later;
                        advance_right::post(
                            ctx,
                            doc,
                            &supplier,
                            (amount, later),
                            Some(date),
                            &mut set,
                        )?;
                    }
                }
            }
            (AssignmentRole::Assignee, _, _) => {
                let mut errors = Vec::new();
                let assignor = doc.header.read_req(F.counterparty)?;
                let assignor_contract = other_contract(
                    ctx,
                    assignor,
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
                if !price.is_positive() {
                    errors.push(F.price.error(
                        "Зазначте ціну, за яку ми набуваємо вимогу: за нею вимогу визнають активом (НП(С)БО 10 п. 5)",
                    ));
                }
                Error::check(errors)?;
                // The acquired claim is an asset at its cost, which is the price (НП(С)БО 13 п. 29,
                // НП(С)БО 10 п. 5 (unverified)); the excess of the face value is income when it is
                // collected (НП(С)БО 15 п. 5).
                set.entry(
                    GlEntry::between(
                        engine::acc::OTHER_DEBTORS.account(),
                        engine::acc::OTHER_CREDITORS.account(),
                        price,
                    )
                    .dr_subs(other_subs(debtor, debtor_contract))
                    .cr_subs(other_subs(assignor, assignor_contract))
                    .content(content),
                );
            }
            (
                AssignmentRole::Assignor
                | AssignmentRole::Debtor
                | AssignmentRole::AdvanceDebtor
                | AssignmentRole::AdvanceAssignor,
                _,
                _,
            ) => {
                return Err(Error::internal(
                    "сторони відступлення права вимоги не прочитано",
                ));
            }
        }
        Ok(set)
    }
}

/// The name of the operation in table 1 of Д4 (графа 2).
const NOT_OBJECT_OPERATION: &str = "Відступлення права вимоги";

/// The norm of the Code in table 1 of Д4 (графа 3): «операції з … відступлення права вимоги»
/// are not an object of VAT (пп. 196.1.5 ПКУ).
const NOT_OBJECT_NORM: &str = "пп. 196.1.5 ПКУ";

/// The `vat_events` event `NOT_OBJECT` for the sale of a claim by its original creditor: the price,
/// without VAT, to the new creditor and its contract.
fn not_object_event(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    assignee: Ref<Counterparty>,
    assignee_contract: Option<Ref<Contract>>,
    price: Amount,
) -> Result<RegMovement> {
    use engine::vat::attrs::VatEventAttrs;
    use engine::vat::{VAT_EVENT_NOT_OBJECT, VAT_NOT_OBJECT, VatEvent, VatRate, VatRates};
    let rates = VatRates::on(ctx, doc.date)?;
    // The operation and its norm go into графи 2 and 3 of table 1 of Д4.
    let attrs = VatEventAttrs {
        vat_rate: Some(VatRate::NotObject),
        doc_type: Some(CLAIM_ASSIGNMENT.to_string()),
        not_object_operation: Some(NOT_OBJECT_OPERATION.to_string()),
        not_object_norm: Some(NOT_OBJECT_NORM.to_string()),
        ..VatEventAttrs::default()
    };
    Ok(VatEvent::out(VAT_EVENT_NOT_OBJECT)
        .party(assignee.id(), assignee_contract.map(|c| c.id()))
        .amounts(price, Amount::ZERO)
        .rate(&rates, VAT_NOT_OBJECT)
        .attrs(attrs)
        .movement())
}
