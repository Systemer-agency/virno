//! «Оплата через платіжного агента» (`retail.agent_payment`): a payment agent's (payment
//! aggregator's) register for one day, listing the buyers who paid the agent for their orders. The
//! buyer's obligation is settled (the agent receives the money for the seller), but the money is
//! not on the seller's account yet:
//!
//! | Dt | Ct | amount |
//! |---|---|---|
//! | 377 [агент, договір] (`policy.retail.paymentAgentAccount`) | 361 [покупець, договір] | the part up to the buyer's debt |
//! | 377 [агент, договір] | 681 [покупець, договір] | the rest, an advance received |
//!
//! * The money held by the agent is a claim on the agent, not cash in transit (Інструкція № 291,
//!   рах. 33 — «грошові суми, внесені в каси банків, ощадні каси або поштові відділення»;
//!   субрахунок 377 — «розрахунки з іншими дебіторами»): the balance of 377 at the end of a month
//!   is the agent's debt (баланс, р. 1155).
//! * The payment to the agent is not a first event of VAT (п. 187.1 «а» ПКУ — «дата зарахування
//!   коштів … на рахунок платника податку»). The document writes the event `AGENT_HELD`
//!   (`engine::vat::cover::Cover::hold`): a shipment settled with this money is the first event for
//!   its whole amount (its VAT goes to 641, not against 643). For money not settled by a shipment,
//!   the first event is the agent's crediting («Надходження від платіжного агента»,
//!   `retail.agent_settlement`).
//!
//! **A fiscal receipt on the day of the payment** (the header flag `fiscalReceiptOnPayment`): a
//! supply «з використанням кредитних або дебетових карток» has its own events, the tax invoice or
//! «дата виписування відповідного рахунка (товарного чека), залежно від того, яка подія відбулася
//! раніше» (п. 187.5 ПКУ, a special norm); the crediting of the money is not one of them. With the
//! flag, the payment to the agent is the first event on its date, as the money of a bank receipt
//! is: the event `PAYMENT`, with the VAT of its advance part on Дт 643 Кт 641; the agent's
//! crediting then finds nothing held and makes no new event. The tax invoice on such an advance
//! keeps the same kind as without the flag (type 02 for a non-payer; ЗІР 101.16 № 43050: no tax
//! invoice of the daily totals on an advance); only its date changes. The ДПС (ЗІР 101.06 № 40960)
//! names the day of the crediting instead, so the document warns the accountant
//! ([`RetailAgentPaymentType::check`]).
//!
//! A delivery service's collection (cash on delivery, «Звіт служби доставки») posts the same way as
//! a payment without the flag ([`post_held`]).

/// Print forms of the document.
pub mod print {
    pub mod retail_agent_payment_register;
}

use std::collections::BTreeMap;

use engine::document::Phase;
use engine::kinds::{Contract, Counterparty};
use engine::meta::PartyRole;
use engine::prelude::*;
use engine::settlements::{SettlementAccounts, SettlementMove, Side};
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, Kind, Ref, TableSet,
    TypedRow,
};
use engine::vat::VatEvent;
use kernel::{GrossAmount, MomentBound};

use super::common::{path, row_msg};
use crate::model::policy::RetailPolicy;
use crate::rules::notices::RetailNotice;
use engine::notice::Notice;

engine::document_kind!(
    /// «Оплата через платіжного агента».
    pub RetailAgentPayment = "retail.agent_payment"
);
engine::typed_document!(
    RetailAgentPayment => header = AgentPaymentHeader, tables = AgentPaymentTables, totals = AgentPaymentTotals
);

/// Code of the document type.
pub const RETAIL_AGENT_PAYMENT: &str = RetailAgentPayment::CODE;

/// The kinds of the contract with a payment agent: a service the organization buys, or another
/// contract.
pub const AGENT_CONTRACTS: &[&str] = &[
    engine::core_catalogs::CONTRACT_KIND_OTHER,
    engine::core_catalogs::CONTRACT_KIND_PURCHASE,
];

pub(super) const PAYMENTS_LABEL: &str = "Оплати покупців";

/// The header: the payment agent and the contract with it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AgentPaymentHeader {
    #[field(
        label = "Платіжний агент",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.agent_contract.name()),
        hint = "Агрегатор платежів (LiqPay, Portmone, маркетплейс), який приймає оплати покупців для організації",
        party(role = crate::model::roles::PAYMENT_AGENT, extra)
    )]
    pub agent: Ref<Counterparty>,
    #[field(
        label = "Договір з агентом",
        ctor = engine::core_catalogs::contract_ref(Self::F.agent.name(), AGENT_CONTRACTS)
    )]
    pub agent_contract: Ref<Contract>,
    /// The shop issued the fiscal receipt on the day of the payment, so the payment is the VAT
    /// first event (п. 187.5 ПКУ).
    #[field(
        label = "Фіскальний чек видано в день оплати",
        hint = FISCAL_RECEIPT_HINT
    )]
    pub fiscal_receipt_on_payment: bool,
}

/// The hint of the «Фіскальний чек видано в день оплати» flag.
const FISCAL_RECEIPT_HINT: &str =
    "ПЗ з ПДВ — датою оплати (п. 187.5 ПКУ), не за ЗІР 101.06 № 40960";

/// The warning on a document with the flag: the program does not follow ЗІР 101.06 № 40960.
pub(crate) const FISCAL_RECEIPT_WARNING: &str = "Податкові зобов'язання з ПДВ визначено датою оплати з фіскальним чеком (п. 187.5 ПКУ: дата товарного чека, якщо вона раніша). ДПС у ЗІР 101.06 № 40960 для платіжних систем називає дату зарахування коштів на рахунок продавця — програма діє за п. 187.5 ПКУ";

/// A buyer's payment of an order to the agent.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AgentPaymentLine {
    #[field(
        label = "Покупець",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = PartyRole::BUYER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = engine::core_catalogs::contract_ref(Self::F.counterparty.name(), engine::core_catalogs::SALE_CONTRACTS)
    )]
    pub contract: Ref<Contract>,
    #[field(label = "Замовлення", hint = "Номер замовлення в реєстрі агента")]
    pub order: Option<String>,
    #[field(
        label = "Сума",
        hint = "Сума, яку покупець заплатив агентові (повна ціна замовлення)"
    )]
    pub amount: Amount,
}

/// The tables: the payments.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AgentPaymentTables {
    #[table(label = PAYMENTS_LABEL)]
    pub buyer_payments: Vec<AgentPaymentLine>,
}

/// The totals (`fill`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct AgentPaymentTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The side of the settlements with a payment agent: the account of the policy
/// (`retail.paymentAgentAccount`, 377) with the subconto «агент, договір».
pub(crate) fn agent_side(
    ctx: &dyn engine::BoundedReads,
    account: &str,
    agent: Ref<Counterparty>,
    contract: Ref<Contract>,
) -> Result<[Option<String>; 3]> {
    let chart = ctx.chart()?;
    Ok(engine::analytics::resolve::slots_of(
        &chart,
        account,
        &[
            (Counterparty::CODE, agent.to_string()),
            (Contract::CODE, contract.to_string()),
        ],
    ))
}

/// What a buyer paid to an agent of the seller, as [`post_held`] books it.
pub(crate) struct HeldPayment {
    pub counterparty: Ref<Counterparty>,
    pub contract: Ref<Contract>,
    pub amount: Amount,
    pub content: String,
}

/// Posts buyers' money that a payment agent (or a delivery service) received for the seller: the
/// buyer's settlement (Ct 361 up to the debt, the rest Ct 681) against the claim on the agent (Dt
/// `account` [agent, contract]), the `settlements` movement and the `AGENT_HELD` event of
/// `vat_events` (not a first event, `engine::vat::cover::Cover::hold`). The rows of one buyer's
/// contract settle its debt one after another. `accrued` holds the debts `(amount, VAT)` that the
/// same document accrued before (the revenue of the parcels a delivery service handed over).
/// `receipt` means that the payment was confirmed by a fiscal receipt on its day (п. 187.5 ПКУ): it
/// writes the event `PAYMENT`, the first event, with the VAT of the advance part on Дт 643 Кт 641,
/// instead of `AGENT_HELD`.
pub(crate) fn post_held(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    (account, agent): (&str, [Option<String>; 3]),
    rows: &[HeldPayment],
    accrued: &BTreeMap<(Id, Id), (Amount, Amount)>,
    receipt: bool,
    set: &mut MovementSet,
) -> Result<()> {
    let accounts = SettlementAccounts::for_org(ctx, &doc.org, doc.date)?;
    let chart = ctx.chart()?;
    let agent_account = engine::typed::Account::parse(account, &chart)?;
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    // Tracks how much of each contract's debt the earlier rows of the document have settled.
    let mut settled: BTreeMap<(Id, Id), Amount> = BTreeMap::new();
    // The VAT in a contract's money comes from the same core function that the bank, the cash desk
    // and the agent use (`engine::vat::payment::resolve`: the contract's regime, the debt at its
    // rates, the debt that the first event never saw, and the rest as an advance at the basic
    // rate). It is read once per contract against the state before the document.
    let standard = rates.standard()?;
    let mut paid: BTreeMap<(Id, Id), Option<engine::vat::payment::PaidVat>> = BTreeMap::new();
    for r in rows {
        if !r.amount.is_positive() {
            continue;
        }
        let (cp, contract) = (r.counterparty.id(), r.contract.id());
        let stored = engine::settlements::balance(
            ctx,
            engine::typed::Ref::new(cp),
            engine::typed::Ref::new(contract),
            Side::Customer,
        )?;
        let (ledger_debt, _) = stored.ledger_split_uah();
        // saturate: a contract the document accrued nothing on adds nothing
        let (acc_amount, acc_vat) = accrued.get(&(cp, contract)).copied().unwrap_or_default();
        let debt = ledger_debt + acc_amount;
        let used = settled.entry((cp, contract)).or_insert(Amount::ZERO);
        let before = *used;
        let covered = (debt - *used).max_of(Amount::ZERO).min_of(r.amount);
        *used += covered;
        let rest = r.amount - covered;
        let party = engine::settlements::foreign_accounts(ctx, &cp)?;
        let subs = [Some(cp.to_string()), Some(contract.to_string()), None];
        for (amount, cr, what) in [
            (
                covered,
                accounts.debt(Side::Customer, party),
                "Оплата покупця через платіжного агента",
            ),
            (
                rest,
                accounts.advance(Side::Customer),
                "Аванс покупця через платіжного агента",
            ),
        ] {
            if amount.is_zero() {
                continue;
            }
            let mut e = GlEntry::between(
                agent_account.clone(),
                engine::typed::Account::parse(cr, &chart)?,
                amount,
            )
            .content(format!("{what}, {}", r.content));
            e.dr_sub = agent.clone();
            e.cr_sub = subs.clone();
            set.entry(e);
        }
        // `resolve` takes the VAT inside the money (the settlements) in this order: first the debt
        // that the settlements held before the document, then the debt this document accrued (with
        // its own VAT), then the advance. A row's slice is the difference between the VAT of the
        // amounts paid before and after the row, so the rows of one contract split the debt's VAT
        // without a remainder.
        let resolved = match paid.get(&(cp, contract)) {
            Some(p) => p.clone(),
            None => {
                let p = engine::vat::payment::resolve(
                    ctx,
                    &engine::vat::payment::PaymentQuery {
                        payment: doc,
                        side: Side::Customer,
                        counterparty: cp,
                        contract: Some(contract),
                        refund: false,
                        before: MomentBound::Before(doc.moment()),
                        rate: standard.code(),
                        foreign_holder: false,
                    },
                )?;
                paid.insert((cp, contract), p.clone());
                p
            }
        };
        // The advance above the debt, by `resolve` (the regime of the contract: no VAT in the money
        // of a contract «без ПДВ», an export one, a non-payer).
        let vat_of = |x: Amount| match &resolved {
            Some(p) => p.vat(x),
            // With no answer, the payment takes the basic rate of its date.
            None => rates.in_gross(standard, GrossAmount::from_amount(x)).vat(),
        };
        let held = ledger_debt.max_of(Amount::ZERO);
        let (from, to) = (before, before + covered);
        // The debt the settlements held before the document: the VAT inside it is settled the way
        // the bank and the cash desk settle it (`posting/settlement.rs`,
        // `Balance::debt_vat_share`), regardless of the money's regime (a service supplied with VAT
        // under an export contract, a debt from the time the organization was a VAT payer, a debt
        // without VAT events).
        let stored_debt = engine::settlements::Balance::of_register(stored.amount, stored.cur)
            .with_vat(stored.vat);
        let held_vat = stored_debt.debt_vat_share(to.min_of(held))
            - stored_debt.debt_vat_share(from.min_of(held));
        let own = (to.min_of(debt) - from.max_of(held)).max_of(Amount::ZERO);
        let own_vat = engine::settlements::Balance::uah(acc_amount)
            .with_vat(acc_vat)
            .debt_vat_share(own);
        let advance_vat = vat_of(held + rest) - vat_of(held);
        let vat = held_vat + own_vat + advance_vat;
        set.movement(
            SettlementMove::new(Side::Customer, cp, contract)
                .sign(-1)
                .valued(kernel::Valued::in_uah(r.amount))
                .vat(vat)
                .movement(),
        );
        if payer
            && engine::vat::payment::payment_direction(
                ctx,
                &doc.org,
                doc.date,
                Side::Customer,
                engine::typed::Ref::new(cp),
                engine::typed::Ref::new(contract),
            )?
            .is_some()
        {
            let gross_vat = rates
                .in_gross(standard, GrossAmount::from_amount(r.amount))
                .vat();
            // Under п. 187.5 ПКУ the fiscal receipt on the day of the payment makes it the first
            // event: the advance part bears its VAT (Дт 643 Кт 641), and the part that settles a
            // debt bears none (the shipment booked it). Otherwise (п. 187.1 «а» ПКУ) the money at
            // the agent is not a first event yet and is held in the cover.
            if receipt
                && let Some(e) = engine::vat::liability::advance(
                    // рядок 1 of the declaration: «ПДВ авансу»
                    engine::vat::balance_kind::subs(
                        cp,
                        contract,
                        &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::Advance)?,
                    ),
                    advance_vat,
                    engine::vat::liability::vat_tax_id(ctx)?.as_deref(),
                    format!(
                        "Податкові зобов'язання з ПДВ з авансу, оплаченого через платіжного агента з фіскальним чеком (п. 187.5 ПКУ), {}",
                        r.content
                    ),
                )
            {
                set.entry(e);
            }
            let event = if receipt { "PAYMENT" } else { "AGENT_HELD" };
            set.movement(
                VatEvent::new(engine::vat::OUT, event)
                    .party(cp, contract)
                    .amounts(r.amount, gross_vat)
                    .rate(&rates, standard.code())
                    .movement(),
            );
        }
    }
    Ok(())
}

pub struct RetailAgentPaymentType;

impl DocumentType for RetailAgentPaymentType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_AGENT_PAYMENT,
            "Оплата через платіжного агента",
            "Оплати через платіжних агентів",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&[engine::settlements::REGISTER, engine::vat::VAT_EVENTS])
        .number_prefix("ОПА-")
        .printable()
        .header_of::<AgentPaymentHeader>()
        .tables_of::<AgentPaymentTables>()
    }

    /// With the «Фіскальний чек видано в день оплати» flag, warns that the program does not follow
    /// ЗІР 101.06 № 40960 (a secondary source).
    fn check(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        if AgentPaymentHeader::read_draft(&doc.header)
            // saturate(input): `check` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .fiscal_receipt_on_payment
            // saturate: a blank flag is not set, as a new document shows it
            .unwrap_or_default()
        {
            out.notice(Notice::on(
                RetailNotice::AgentReceiptDate,
                FieldError::new(
                    AgentPaymentHeader::F.fiscal_receipt_on_payment.name(),
                    FISCAL_RECEIPT_WARNING,
                ),
            ));
        }
        Ok(())
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let total: Amount = doc
            .table_draft(AgentPaymentTables::F.buyer_payments)
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .iter()
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            .map(|r| r.amount.unwrap_or_default())
            .sum();
        doc.totals.write(AgentPaymentTotals::F.total, total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = AgentPaymentHeader::read(&doc.header)?;
        let rows = AgentPaymentTables::read(&doc.tables)?.buyer_payments;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let account = policy.payment_agent_account();
        let agent = agent_side(ctx, account, h.agent, h.agent_contract)?;
        let held: Vec<HeldPayment> = rows
            .into_iter()
            .map(|r| HeldPayment {
                counterparty: r.counterparty,
                contract: r.contract,
                amount: r.amount,
                content: match r.order.as_deref().map(str::trim) {
                    Some(o) if !o.is_empty() => format!("замовлення {o}, {}", doc.number),
                    Some(_) | None => doc.number.clone(),
                },
            })
            .collect();
        let mut set = MovementSet::new();
        post_held(
            ctx,
            doc,
            (account, agent),
            &held,
            &BTreeMap::new(),
            h.fiscal_receipt_on_payment,
            &mut set,
        )?;
        Ok(set)
    }
}

/// The invariants: at least one payment, positive amounts.
impl DocInvariants for RetailAgentPayment {
    type Reading = DocDraft<RetailAgentPayment>;

    fn check_reads(
        draft: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        check_payments(
            &draft.tables.buyer_payments,
            AgentPaymentTables::F.buyer_payments.name(),
            errors,
        );
        Ok(())
    }
}

/// Checks the payment rows of buyers: at least one, and every amount positive (the error texts of
/// both documents of a payment agent).
pub(crate) fn check_payments(
    rows: &[<AgentPaymentLine as FieldSet>::Draft],
    table: &str,
    errors: &mut Vec<FieldError>,
) {
    if rows.is_empty() {
        errors.push(FieldError::new(
            table,
            "Додайте оплати покупців, прийняті агентом",
        ));
    }
    for (i, r) in rows.iter().enumerate() {
        // saturate: a blank value reads as its default; the document invariants reject fields
        // that must not be blank
        if !r.amount.unwrap_or_default().is_positive() {
            errors.push(FieldError::new(
                path(table, i, AgentPaymentLine::F.amount),
                row_msg(PAYMENTS_LABEL, i, "сума має бути більшою за нуль"),
            ));
        }
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(RetailAgentPaymentType)
        .place(crate::model::MODULE, 80)
        // The buyers' payments settle their debts and advances.
        .legal_paths(engine::settlements::register::RULES)
        .typed::<RetailAgentPayment>()
        .invariants();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_agent_payment_register::AgentPaymentRegister);
}
