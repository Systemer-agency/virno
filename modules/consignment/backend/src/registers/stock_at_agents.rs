//! Register `consignment.stock_at_agents` «Запаси в комісіонерів і переробників»: our goods at
//! commission agents (283, `kind = COMMISSION`) and our materials at processors (206,
//! `kind = PROCESSING`), per counterparty, contract, item and batch (the receipt document with
//! which the layer came to the enterprise, НП(С)БО 9 п. 20).
//!
//! * The record is a structure ([`AgentStockRecord`]); the register definition is generated from
//!   it.
//! * A valued register ([`valued`]): the core's costing protocol provider values its issues by the
//!   method of the accounting policy; the module has no FIFO of its own.
//! * Its quantity balance is always controlled: nobody can sell, return or consume more than was
//!   handed over (ЦКУ ст. 1011, 1022, 840 ч. 1); the `allowNegativeStock` policy does not apply.
//! * Its mirror on 283 / 206 ([`mirror`]): the amount and quantity rules, the month end, and the
//!   register side of «Введення залишків» and «Ручна операція» (only a debit with a quantity,
//!   [`AgentSide`]).

use engine::core_catalogs::ContractData;
use engine::core_docs::{ManualOperation, OpeningBalance};
use engine::invariants::mirror::From;
use engine::kinds::{Contract, Counterparty, Item};
use engine::prelude::*;
use engine::stock::ValuedRegister;
use engine::typed::{AnyDocRef, Kind, Ref, RegisterRecord, TypedRow};
use engine::{
    Allow, Basis, Cost, EntryPolicy, Gate, Level, Measure, Mirror, Outcome, Place, RuleDecl,
    RuleMeta, SideInput, SideProblem, SideRules,
};

use crate::documents::codes::{
    AgentStockWriteoff, ConsignmentReport, ConsignmentReturn, ConsignmentTransfer,
    ProcessingReceipt, ProcessingReturn, ProcessingTransfer,
};
use crate::model::{AGENT_ACCOUNTS, AgentKind};

/// Code of the register.
pub const STOCK_AT_AGENTS: &str = AgentStockRecord::CODE;
/// Its label.
pub const LABEL: &str = "Запаси в комісіонерів і переробників";

/// The table of the register's tab in «Введення залишків» (`MirrorOpening`).
pub const OPENING_TAB: &str = "agentStock";

/// A record of `consignment.stock_at_agents`: the location (counterparty, contract, kind), the item and the
/// batch, in this order (a valued register); the quantity and the amount.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "consignment.stock_at_agents",
    label = LABEL,
    balance,
    control_negative(
        &[
            AgentStockRecord::F.counterparty.name(),
            AgentStockRecord::F.contract.name(),
            AgentStockRecord::F.kind.name(),
            AgentStockRecord::F.item.name(),
        ],
        &[AgentStockRecord::F.qty.name()]
    )
)]
pub struct AgentStockRecord {
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[dim(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
    #[dim(label = "Вид")]
    pub kind: Option<AgentKind>,
    #[dim(label = "Номенклатура")]
    pub item: Option<Ref<Item>>,
    #[dim(label = "Партія")]
    pub batch: Option<AnyDocRef>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// Identifiers of the register's dimensions and resources.
pub const F: AgentStockRecordFields = AgentStockRecord::F;

/// The definition of the register (generated from [`AgentStockRecord`]).
pub fn def() -> RegisterDef {
    AgentStockRecord::register_def()
}

/// The location of the valued register: the counterparty, the contract and the kind.
const LOCATION: &[&str] = &[F.counterparty.name(), F.contract.name(), F.kind.name()];

/// The declaration of the valued register.
pub fn valued() -> ValuedRegister {
    ValuedRegister {
        register: STOCK_AT_AGENTS,
        location: LOCATION,
        item: F.item.name(),
        batch: F.batch.name(),
        qty: F.qty.name(),
        amount: F.amount.name(),
        zero_rule: Some(ZERO_RULE),
    }
}

/// The module's documents that move the register (its `legal_paths`).
const DOCUMENTS: &[&str] = &[
    ConsignmentTransfer::CODE,
    ConsignmentReport::CODE,
    ConsignmentReturn::CODE,
    ProcessingTransfer::CODE,
    ProcessingReceipt::CODE,
    ProcessingReturn::CODE,
    AgentStockWriteoff::CODE,
    OpeningBalance::CODE,
    ManualOperation::CODE,
];

/// The rule of the amount: `consignment.stock_at_agents_matches_ledger`.
pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "consignment.stock_at_agents_matches_ledger",
    label: "Запаси в комісіонерів і переробників відповідають рахункам 283 і 206",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291, субрах. 206, 283 (аналітика за переробниками й комісіонерами)",
    meta: amount_meta,
};

/// The rule of the quantity: `consignment.stock_at_agents_qty_matches_ledger`.
pub const QTY_RULE: RuleDecl = RuleDecl {
    code: "consignment.stock_at_agents_qty_matches_ledger",
    label: "Кількість запасів у комісіонерів і переробників відповідає кількості на рахунках 283 і 206",
    norm: "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2, п. 5.3 (облік у грошовому та натуральних вимірниках); Закон № 996-XIV ст. 9 ч. 3 абз. 2",
    meta: qty_meta,
};

/// The rule «quantity 0 ⇒ amount 0»: `consignment.stock_at_agents_zero_qty_zero_amount`.
pub const ZERO_RULE: RuleDecl = RuleDecl {
    code: "consignment.stock_at_agents_zero_qty_zero_amount",
    label: "Запаси в комісіонерів і переробників без кількості не мають вартості",
    norm: "НП(С)БО 9 «Запаси» п. 7, 16 (вартість запасів — собівартість наявних одиниць); МР № 2 п. 5.3",
    meta: zero_meta,
};

/// The register's mirror on 283 (`kind = COMMISSION`) and 206 (`kind = PROCESSING`), per item,
/// counterparty and contract (the module adds the subconto «Договори»).
pub fn mirror() -> Mirror {
    let (commission, processing) = (AgentKind::Commission, AgentKind::Processing);
    Mirror::on(STOCK_AT_AGENTS, &[commission.account().code()])
        .when(F.kind.name(), commission.code())
        .dim(F.item.name(), From::Subconto(Item::CODE))
        .dim(F.counterparty.name(), From::Subconto(Counterparty::CODE))
        .dim(F.contract.name(), From::Subconto(Contract::CODE))
        .dim(F.batch.name(), From::Batch)
        .or_on(&[processing.account().code()])
        .when(F.kind.name(), processing.code())
        .dim(F.item.name(), From::Subconto(Item::CODE))
        .dim(F.counterparty.name(), From::Subconto(Counterparty::CODE))
        .dim(F.contract.name(), From::Subconto(Contract::CODE))
        .dim(F.batch.name(), From::Batch)
        .res(F.amount.name(), Measure::Amount, AMOUNT_RULE)
        .res(F.qty.name(), Measure::Qty, QTY_RULE)
        .entry_policy(EntryPolicy {
            opening: Allow::DebitOnly,
            manual: Allow::DebitOnly,
            money_doc: Allow::None,
            suggest: &[
                ConsignmentTransfer::CODE,
                ConsignmentReport::CODE,
                ConsignmentReturn::CODE,
                ProcessingTransfer::CODE,
                ProcessingReceipt::CODE,
                ProcessingReturn::CODE,
                AgentStockWriteoff::CODE,
            ],
            hint: "",
        })
        .side_rules(&AgentSide)
}

/// The documents that write off the inventories of a kind (the texts of a refusal).
fn issue_documents(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Processing => {
            "«Надходження з переробки», «Повернення матеріалів з переробки», «Списання запасів у комісіонера (переробника)»"
        }
        AgentKind::Commission => {
            "«Звіт комісіонера», «Повернення від комісіонера», «Списання запасів у комісіонера (переробника)»"
        }
    }
}

/// The side rules of `consignment.stock_at_agents`: only a debit with a quantity may be typed, and
/// the contract of the side must be of the account's kind and with the counterparty of the side.
pub struct AgentSide;

impl SideRules for AgentSide {
    fn refusal(&self, input: &SideInput<'_>) -> Option<(String, String)> {
        let (place, fields, side, acc) = (input.place, input.fields, input.side, input.account);
        let code = side.account;
        let credit = side.net.is_negative();
        if place == Place::MoneyDoc {
            return Some((
                fields.account.to_string(),
                format!(
                    "рахунок {code} «{}» в операції «Інше надходження» чи «Інше списання» не проводиться: передача, звіт і повернення запасів оформлюються документами модуля «Комісія і переробка»",
                    acc.name
                ),
            ));
        }
        if place == Place::Opening && credit {
            return Some((
                "cr".to_string(),
                format!(
                    "рахунок {code} «{}» вводиться лише дебетовим залишком: запаси в комісіонера чи переробника — наш актив (Інструкція № 291, субрах. {})",
                    acc.name,
                    AgentKind::of_account(code).account()
                ),
            ));
        }
        if place == Place::Manual && fields.label == "Кт" {
            return Some((
                fields.account.to_string(),
                format!(
                    "кредит рахунку {code} «{}» (вибуття запасів) у ручній операції не проводиться: списуйте запаси документами {} — вони беруть собівартість партій за методом облікової політики (НП(С)БО 9 п. 16)",
                    acc.name,
                    issue_documents(AgentKind::of_account(code))
                ),
            ));
        }
        if credit || side.qty.is_some_and(|q| q.is_negative()) {
            return Some((
                "amount".to_string(),
                format!(
                    "сторно надходження на рахунок {code} у ручній операції не проводиться: зменшення запасів оформлюється документами {}",
                    issue_documents(AgentKind::of_account(code))
                ),
            ));
        }
        None
    }

    fn why(&self, _kind: &str) -> &'static str {
        " (Інструкція № 291, субрах. 206, 283: аналітика за контрагентами)"
    }

    /// A debit needs a quantity (the valuation method applies to units, НП(С)БО 9 п. 16); the
    /// contract must be of the account's kind and belong to the counterparty of the side.
    fn problems(
        &self,
        ctx: &ReadCtx<'_>,
        input: &SideInput<'_>,
        out: &mut Vec<SideProblem>,
    ) -> Result<()> {
        if !input.side.qty.is_some_and(|q| q.is_positive()) {
            out.push(SideProblem::error(
                F.qty.name(),
                format!(
                    "для рахунку {} вкажіть кількість — рахунок кількісний, його рухи записуються в регістр «{LABEL}»",
                    input.side.account
                ),
            ));
        }
        let what = "аналітика «Договір» проводки";
        let Some(contract) = engine::stored_id(input.value(Contract::CODE), what)? else {
            return Ok(());
        };
        let Some(c) = ctx.catalog_item_opt(&contract)? else {
            return Ok(());
        };
        let Some((_, field)) = input.field_of(Contract::CODE) else {
            return Ok(());
        };
        let kind = AgentKind::of_account(input.side.account);
        let card = ContractData::F;
        // saturate: a blank kind of a contract card is none
        let contract_kind = c.data.read(card.kind)?.unwrap_or_default();
        if AgentKind::of_contract_kind(&contract_kind) != Some(kind) {
            out.push(SideProblem::error(
                &field,
                format!(
                    "Договір «{}» має вид «{}», потрібно: {}",
                    c.name,
                    contract_kind_label(ctx, &contract_kind),
                    kind.contract_kind_quoted()
                ),
            ));
        }
        if let Some(cp) = input.value(Counterparty::CODE)
            && c.data
                .read(card.counterparty)?
                .map(|r| r.id().to_string())
                .as_deref()
                != Some(cp)
        {
            out.push(SideProblem::error(
                &field,
                format!("Договір «{}» укладено з іншим контрагентом", c.name),
            ));
        }
        Ok(())
    }
}

/// The label that the registry gives a kind of contract.
fn contract_kind_label(ctx: &dyn PostingReads, code: &str) -> String {
    ctx.settlements()
        .kinds()
        .into_iter()
        .find(|k| k.code == code)
        // saturate: an unknown code shows as itself
        .map_or(code.to_string(), |k| k.label)
}

fn base(m: RuleMeta) -> RuleMeta {
    m.level(Level::L2)
        .gate(Gate::Commit)
        // The outcome is `Bug`, because a document that writes 283 / 206 without the register is a
        // defect of the program.
        .outcome(Outcome::Bug)
        .since("0.6.0")
        .cost(Cost::PerRecorder)
        .registers(&[STOCK_AT_AGENTS])
        .accounts(AGENT_ACCOUNTS)
        .legal_paths(DOCUMENTS)
}

/// The metadata of `consignment.stock_at_agents_matches_ledger`.
fn amount_meta(m: RuleMeta) -> RuleMeta {
    base(
        m.norm(Basis::verified(
            "Закон № 996-XIV",
            "ст. 9 ч. 3 абз. 2",
            2026,
            4,
            1,
        ))
        .also(Basis::verified(
            "Інструкція № 291",
            "субрах. 206, 283",
            2025,
            12,
            23,
        ))
        .area("mirror"),
    )
}

/// The metadata of `consignment.stock_at_agents_qty_matches_ledger`.
fn qty_meta(m: RuleMeta) -> RuleMeta {
    base(
        m.norm(Basis::verified(
            "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
            "п. 5.3",
            2022,
            10,
            18,
        ))
        .also(Basis::verified(
            "Закон № 996-XIV",
            "ст. 9 ч. 3 абз. 2",
            2026,
            4,
            1,
        ))
        .area("mirror"),
    )
}

/// The metadata of `consignment.stock_at_agents_zero_qty_zero_amount`.
fn zero_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "НП(С)БО 9 «Запаси»",
        "п. 7, 16",
        2023,
        1,
        1,
    ))
    .also(Basis::verified(
        "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
        "п. 5.3",
        2022,
        10,
        18,
    ))
    .area("mirror")
    .level(Level::L3)
    .gate(Gate::Integrity)
    // The target after the triage (0 findings): a debit of 283 / 206 without a quantity is refused,
    // so an amount without a quantity is a defect of the program.
    .outcome(Outcome::Bug)
    .since("0.6.0")
    .cost(Cost::PerOrgPeriod)
    .registers(&[STOCK_AT_AGENTS])
    .legal_paths(DOCUMENTS)
}
