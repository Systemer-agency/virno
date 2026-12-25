//! «Надходження від платіжного агента» (`retail.agent_settlement`): a payment agent (an aggregator,
//! a delivery service) credits to the seller's bank account the buyers' money it received, less the
//! fee it withholds.
//!
//! | Dt | Ct | amount |
//! |---|---|---|
//! | 311 [рахунок, «Надходження від реалізації»] | 377 [агент, договір] | the money credited = payments − fee |
//! | 93 [Комісія платіжних агентів] (the account of the expense item) | 377 [агент, договір] | the fee withheld, netted against the agent's counterclaim (ЦКУ ст. 601); «комісійні винагороди … торговим агентам» (П(С)БО 16 п. 19) |
//! | 643 [покупець, договір] | 641 [ПДВ] | the VAT on the part of the payments that is a new first event (an advance) |
//!
//! VAT (п. 187.1 «а» ПКУ: «дата зарахування коштів від покупця … на рахунок платника податку», ЗІР
//! 101.06 № 40960): the crediting is the first event of the buyers' money that no shipment has
//! settled yet, on the date of the crediting and **of the whole contract value the buyer paid**.
//! The fee withheld does not lower the base (п. 188.1), it is a netting of the agent's claim. The
//! document writes the event `AGENT_CREDIT` per buyer's contract
//! (`engine::vat::cover::Cover::credit`); «Сформувати ПН» makes the tax invoice on the advance. A
//! shipment that came before the crediting was itself the first event, so there is nothing new
//! then.
//!
//! A payment that the shop confirmed by a fiscal receipt on its day (п. 187.5 ПКУ) was the first
//! event on the date of the payment and is not money held: the crediting writes `AGENT_CREDIT` only
//! for money held and not credited yet ([`held_not_credited`]), so the money of such a payment is
//! counted once (the VAT control counts a credit as money received).

/// Print forms of the document.
pub mod print {
    pub mod retail_agent_settlement_note;
}

use std::collections::BTreeMap;

use engine::accounting::registers::vat_events::{VatDirection, VatEventKind, VatEventRecord};
use engine::cash::{Holder, HolderKind};
use engine::document::Phase;
use engine::kinds::{BankAccount, CashFlowItem, Contract, Counterparty, ExpenseItem};
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, FromBasis, Kind, Ref,
    RegisterRecord, Remainder, TableSet, Taken, TypedRow,
};
use engine::vat::VatEvent;
use kernel::GrossAmount;

use super::retail_agent_payment::{
    AGENT_CONTRACTS, AgentPaymentLine, PAYMENTS_LABEL, RetailAgentPayment, agent_side,
    check_payments,
};
use crate::model::items::{CUSTOMER_RECEIPTS, PAYMENT_AGENT_FEE_ITEM};
use crate::model::policy::RetailPolicy;
use crate::rules::notices::RetailNotice;
use engine::notice::Notice;

engine::document_kind!(
    /// «Надходження від платіжного агента».
    pub RetailAgentSettlement = "retail.agent_settlement"
);
engine::typed_document!(
    RetailAgentSettlement => header = AgentSettlementHeader, tables = AgentSettlementTables, totals = AgentSettlementTotals
);

/// Code of the document type.
pub const RETAIL_AGENT_SETTLEMENT: &str = RetailAgentSettlement::CODE;

/// The header: the bank account credited, the agent, its contract, the fee withheld.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AgentSettlementHeader {
    #[field(label = "Банківський рахунок")]
    pub bank_account: Ref<BankAccount>,
    #[field(
        label = "Платіжний агент",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.agent_contract.name()),
        hint = "Агрегатор платежів або служба доставки, що перерахувала кошти покупців",
        party(role = crate::model::roles::PAYMENT_AGENT, extra)
    )]
    pub agent: Ref<Counterparty>,
    #[field(
        label = "Договір з агентом",
        ctor = engine::core_catalogs::contract_ref(Self::F.agent.name(), AGENT_CONTRACTS)
    )]
    pub agent_contract: Ref<Contract>,
    #[field(
        label = "Утримана комісія",
        hint = "Винагорода, яку агент утримав з переказу: база ПДВ покупця не зменшується (п. 188.1 ПКУ)",
        default
    )]
    pub withheld_fee: Amount,
    #[field(
        label = "Стаття витрат (комісія)",
        hint = "Типово — «Комісія платіжних агентів і служб доставки» (93)"
    )]
    pub fee_expense_item: Option<Ref<ExpenseItem>>,
}

/// The tables: the buyers' payments that the transfer covers (the rows of the agent's register,
/// filled «на підставі» «Оплати через платіжного агента»).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AgentSettlementTables {
    #[table(label = PAYMENTS_LABEL)]
    pub buyer_payments: Vec<AgentPaymentLine>,
}

/// The totals (`fill`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct AgentSettlementTotals {
    #[field(no_meta)]
    pub gross: Option<Amount>,
    #[field(no_meta)]
    pub fee: Option<Amount>,
    #[field(no_meta)]
    pub net: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The total of the payments in the rows, for `fill` and the form's warnings.
fn gross_of(doc: &Document) -> Amount {
    doc.table_draft(AgentSettlementTables::F.buyer_payments)
        // saturate(input): `fill` and the form's warnings read the document while it is being
        // typed; the generic check on save reports a malformed row amount
        .value
        .iter()
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        .map(|r| r.amount.unwrap_or_default())
        .sum()
}

/// The expense item of the fee and its account (93 by default).
fn fee_expense(
    ctx: &dyn PostingReads,
    item: Option<Ref<ExpenseItem>>,
) -> Result<(Option<Ref<ExpenseItem>>, String)> {
    let item = match item {
        Some(r) => Some(r),
        None => ctx
            .catalog_by_code(ExpenseItem::CODE, PAYMENT_AGENT_FEE_ITEM)?
            .map(|c| Ref::new(c.id)),
    };
    let account = match item {
        Some(r) => ctx
            .catalog_item_opt(&r.id())?
            .map(|it| {
                it.data
                    .read(engine::core_catalogs::ExpenseItemData::F.account)
            })
            .transpose()?
            .flatten()
            .map(|a| a.code().to_string())
            .filter(|a| !a.is_empty()),
        None => None,
    };
    Ok((
        item,
        account.unwrap_or_else(|| engine::acc::SELLING_EXPENSES.code().to_string()),
    ))
}

pub struct RetailAgentSettlementType;

impl DocumentType for RetailAgentSettlementType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_AGENT_SETTLEMENT,
            "Надходження від платіжного агента",
            "Надходження від платіжних агентів",
        )
        .total_labels(&[
            ("gross", "Оплати покупців"),
            ("fee", "Утримана комісія"),
            ("net", "Зараховано на рахунок"),
            engine::meta::total_labels::TOTAL,
        ])
        .moves(&[engine::cash::REGISTER, engine::vat::VAT_EVENTS])
        .number_prefix("НПА-")
        .printable()
        .based_on_type::<RetailAgentPayment>()
        // The crediting may come on the day of the payments or later, never before: there is
        // nothing to transfer until the buyers have paid the agent.
        .base_date(BaseDate::consumes(
            "агент перераховує кошти, які покупці заплатили за цим реєстром",
        ))
        .base_side_none("the register only fills the agent, its contract and the rows; the agent of the transfer is what the accounting reads")
        // The register only fills the agent and its contract: the money settles the balance of the
        // contract.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        .header_of::<AgentSettlementHeader>()
        .tables_of::<AgentSettlementTables>()
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let gross = gross_of(doc);
        let fee = AgentSettlementHeader::read_draft(&doc.header)
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .withheld_fee
            // saturate: a blank value reads as its default; the document invariants reject fields that
            // must not be blank
            .unwrap_or_default();
        let t = AgentSettlementTotals::F;
        doc.totals.write(t.gross, gross);
        doc.totals.write(t.fee, fee);
        doc.totals.write(t.net, gross - fee);
        doc.totals.write(t.total, gross - fee);
        Ok(())
    }

    /// A transfer larger than what the buyers paid the agent by the registers: a warning.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = AgentSettlementHeader::read_draft(&doc.header).value;
        let (Some(agent), Some(contract)) = (h.agent, h.agent_contract) else {
            return Ok(());
        };
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let account = policy.payment_agent_account();
        let subs = agent_side(ctx, account, agent, contract)?;
        // The agent (the first subconto of the account) as one key: a bounded read.
        let Some(first) = &subs[0] else {
            return Ok(());
        };
        let mut key = SubcontoKey::new(account, first);
        if let Some(s) = &subs[1] {
            key = key.sub2(s);
        }
        if let Some(s) = &subs[2] {
            key = key.sub3(s);
        }
        let held: Amount = ctx.account_net_of(&doc.org, &key, MomentBound::Before(doc.moment()))?;
        let gross = gross_of(doc);
        if gross > held {
            out.notice(Notice::on(RetailNotice::AgentPaymentsExceedHeld, FieldError::new(
                AgentSettlementTables::F.buyer_payments.name(),
                format!(
                    "Оплат у переказі {} більше, ніж обліковано за агентом на рахунку {} ({}): спершу введіть «Оплату через платіжного агента» за реєстром агента",
                    kernel::format_amount_ua(gross),
                    account,
                    kernel::format_amount_ua(held)
                ),
            )));
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = AgentSettlementHeader::read(&doc.header)?;
        let rows = AgentSettlementTables::read(&doc.tables)?.buyer_payments;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let account = policy.payment_agent_account();
        let agent = agent_side(ctx, account, h.agent, h.agent_contract)?;
        let holder = Holder::load(
            ctx,
            HolderKind::Bank,
            &doc.org,
            engine::cash::HolderRef::new(h.bank_account.id()),
        )?;
        let chart = ctx.chart()?;
        let receipts = ctx.require_catalog_by_code(CashFlowItem::CODE, CUSTOMER_RECEIPTS)?;
        let gross: Amount = rows.iter().map(|r| r.amount).sum();
        let net = gross - h.withheld_fee;
        let mut set = MovementSet::new();
        let content = |what: &str| format!("{what}, {}", doc.number);
        if !net.is_zero() {
            let mut e = GlEntry::between(
                engine::typed::Account::parse(&holder.gl, &chart)?,
                engine::typed::Account::parse(account, &chart)?,
                net,
            )
            .content(content("Зарахування коштів покупців від платіжного агента"));
            e.dr_sub = engine::analytics::resolve::slots_of(
                &chart,
                &holder.gl,
                &[
                    (BankAccount::CODE, holder.id.to_string()),
                    (CashFlowItem::CODE, receipts.id.to_string()),
                ],
            );
            e.cr_sub = agent.clone();
            set.entry(e);
            // The buyers' money that the agent credits: the income is the whole sale on the date of
            // the crediting, including the fee withheld (ЗІР № 42841). The VAT is the one the whole
            // sale contains for a VAT payer, at the basic rate (as in the first event below): a
            // single tax payer's income is without VAT (п. 292.1 ПКУ).
            let vat = if ctx.is_vat_payer(&doc.org, doc.date)? {
                let rates = engine::vat::VatRates::on(ctx, doc.date)?;
                rates
                    .in_gross(rates.standard()?, GrossAmount::from_amount(gross))
                    .vat()
            } else {
                Amount::ZERO
            };
            set.regs.extend(
                holder.cash_movement(
                    1,
                    kernel::Valued::in_uah(net),
                    engine::cash::MoneyNature::AgentCredit
                        .facts()
                        .gross(Some(gross))
                        .vat(vat),
                )?,
            );
        }
        if h.withheld_fee.is_positive() {
            let (item, fee_account) = fee_expense(ctx, h.fee_expense_item)?;
            let mut e = GlEntry::between(
                engine::typed::Account::parse(&fee_account, &chart)?,
                engine::typed::Account::parse(account, &chart)?,
                h.withheld_fee,
            )
            .content(content(
                "Комісія, утримана платіжним агентом з переказу (ЦКУ ст. 601)",
            ));
            if let Some(item) = item {
                e = e.dr_by_kind(&chart, [(ExpenseItem::CODE, item.id())]);
            }
            e.cr_sub = agent.clone();
            set.entry(e);
        }
        // The first event of the money credited (п. 187.1 «а» ПКУ): by the buyer's contract, of the
        // whole contract value paid.
        if ctx.is_vat_payer(&doc.org, doc.date)? {
            let rates = engine::vat::VatRates::on(ctx, doc.date)?;
            let rate = rates.standard()?;
            let tax = engine::vat::liability::vat_tax_id(ctx)?;
            let mut by_contract: BTreeMap<(Id, Id), Amount> = BTreeMap::new();
            for r in &rows {
                *by_contract
                    .entry((r.counterparty.id(), r.contract.id()))
                    .or_default() += r.amount;
            }
            for ((cp, contract), transferred) in by_contract {
                // A payment confirmed by a fiscal receipt on its day is no money held.
                let held = held_not_credited(
                    ctx,
                    &doc.org,
                    &Ref::new(cp),
                    &Ref::new(contract),
                    MomentBound::Before(doc.moment()),
                )?;
                let paid = transferred.min_of(held);
                if !paid.is_positive()
                    || engine::vat::payment::payment_direction(
                        ctx,
                        &doc.org,
                        doc.date,
                        Side::Customer,
                        engine::typed::Ref::new(cp),
                        engine::typed::Ref::new(contract),
                    )?
                    .is_none()
                {
                    continue;
                }
                let vat = rates.in_gross(rate, GrossAmount::from_amount(paid)).vat();
                // The part that no shipment settled earlier is an advance; its VAT becomes a
                // liability on the date of the crediting (Дт 643 Кт 641).
                let new_part = engine::vat::liability::first_event_of_credit(
                    ctx,
                    &doc.org,
                    (
                        &cp,
                        &contract,
                        engine::settlements::invoice_key(ctx, doc, engine::typed::Ref::new(cp))?,
                    ),
                    MomentBound::Before(doc.moment()),
                    paid,
                )?;
                // рядок 1 of the declaration: «ПДВ авансу»
                if let Some(e) = engine::vat::liability::advance(
                    engine::vat::balance_kind::subs(
                        cp,
                        contract,
                        &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::Advance)?,
                    ),
                    engine::vat::liability::share(vat, new_part, paid),
                    tax.as_deref(),
                    content(
                        "Податкові зобов'язання з ПДВ з авансу, зарахованого платіжним агентом",
                    ),
                ) {
                    set.entry(e);
                }
                set.movement(
                    VatEvent::new(engine::vat::OUT, "AGENT_CREDIT")
                        .party(cp, contract)
                        .amounts(paid, vat)
                        .rate(&rates, rate.code())
                        .movement(),
                );
            }
        }
        Ok(set)
    }
}

/// The money of a buyer's contract that a payment agent received for the seller and has not
/// credited yet: the contract's events `AGENT_HELD` less its events `AGENT_CREDIT` before `before`,
/// not below zero. A payment confirmed by a fiscal receipt on its day writes `PAYMENT`, not
/// `AGENT_HELD`, so its crediting is not an event of VAT.
fn held_not_credited(
    ctx: &dyn PostingReads,
    org: &Id,
    counterparty: &Ref<Counterparty>,
    contract: &Ref<Contract>,
    before: MomentBound,
) -> Result<Amount> {
    let f = VatEventRecord::F;
    let movements = ctx.movements(
        &MovementQuery::new(VatEventRecord::CODE, *org)
            .filter(
                DimFilter::new()
                    .dim(f.counterparty, counterparty)
                    .dim(f.contract, contract)
                    .dim(f.direction, &VatDirection::Out)
                    .is_in(
                        f.event.name(),
                        [
                            VatEventKind::AgentHeld.code(),
                            VatEventKind::AgentCredit.code(),
                        ],
                    ),
            )
            .through(before),
    )?;
    let mut held = Amount::ZERO;
    for m in movements {
        let e = VatEventRecord::from_movement(&m)?;
        let signed = if m.sign < 0 {
            -e.amount_with_vat
        } else {
            e.amount_with_vat
        };
        match e.event {
            VatEventKind::AgentHeld => held += signed,
            VatEventKind::AgentCredit => held -= signed,
            // The filter reads only the two events of an agent.
            VatEventKind::Shipment
            | VatEventKind::Payment
            | VatEventKind::Return
            | VatEventKind::MinBase
            | VatEventKind::Conditional
            | VatEventKind::NotObject
            | VatEventKind::NotObjectUse
            | VatEventKind::PartialUse
            | VatEventKind::ExemptUse
            | VatEventKind::PriceIncrease
            | VatEventKind::AssetLiquidation
            | VatEventKind::PayableWriteOff
            | VatEventKind::DocumentCredit => {}
        }
    }
    Ok(held.max_of(Amount::ZERO))
}

/// The invariants: the payments of the buyers, a fee within them.
impl DocInvariants for RetailAgentSettlement {
    type Reading = DocDraft<RetailAgentSettlement>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        // The agent credits hryvnias, so the buyers' money is on a hryvnia account.
        if let Some(bank) = draft.header.bank_account {
            let holder = Holder::load(
                ctx,
                HolderKind::Bank,
                &draft.doc.org,
                engine::cash::HolderRef::new(bank.id()),
            )?;
            if holder.currency != kernel::Currency::UAH.as_str() {
                errors.push(FieldError::new(
                    AgentSettlementHeader::F.bank_account.name(),
                    format!(
                        "Рахунок «{}» ведеться у валюті {}: платіжний агент зараховує кошти покупців у гривні — оберіть гривневий рахунок",
                        holder.name, holder.currency
                    ),
                ));
            }
        }
        let rows = &draft.tables.buyer_payments;
        check_payments(rows, AgentSettlementTables::F.buyer_payments.name(), errors);
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        let gross: Amount = rows.iter().map(|r| r.amount.unwrap_or_default()).sum();
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        let fee = draft.header.withheld_fee.unwrap_or_default();
        let f = AgentSettlementHeader::F.withheld_fee.name();
        if fee.is_negative() {
            errors.push(FieldError::new(f, "Комісія не може бути від'ємною"));
        } else if !rows.is_empty() && fee > gross {
            errors.push(FieldError::new(
                f,
                format!(
                    "Комісія {} не може перевищувати суму оплат покупців у переказі {}",
                    kernel::format_amount_ua(fee),
                    kernel::format_amount_ua(gross)
                ),
            ));
        }
        Ok(())
    }
}

/// «Надходження від платіжного агента» на підставі «Оплати через платіжного агента»: the agent,
/// its contract and the payments of the register.
impl FromBasis<RetailAgentPayment> for RetailAgentSettlement {
    fn from_basis(
        basis: &DocDraft<RetailAgentPayment>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let h = AgentSettlementHeader::F;
        doc.header.write_opt(h.agent, basis.header.agent);
        doc.header
            .write_opt(h.agent_contract, basis.header.agent_contract);
        let f = AgentPaymentLine::F;
        let rows: Vec<Row> = basis
            .tables
            .buyer_payments
            .iter()
            .map(|r| {
                let mut row = Row::new();
                row.write_opt(f.counterparty, r.counterparty);
                row.write_opt(f.contract, r.contract);
                row.write_opt(f.order, r.order.clone());
                row.write_opt(f.amount, r.amount);
                row
            })
            .collect();
        *doc.rows_mut(AgentSettlementTables::F.buyer_payments.name()) = rows;
        Ok(taken.whole())
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(RetailAgentSettlementType)
        .place(crate::model::MODULE, 81)
        // The money credited to the bank account.
        .legal_paths(engine::cash::register::RULES)
        .typed::<RetailAgentSettlement>()
        .invariants()
        .based_on::<RetailAgentPayment>();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_agent_settlement_note::AgentSettlementNote);
}
