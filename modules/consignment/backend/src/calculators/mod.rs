//! The module's calculators. [`CONDITIONAL`] books the VAT liabilities on a shortage of our
//! inventories at a commission agent or a processor (п. 198.5 «г» ПКУ). It is the core's
//! conditional supply (`engine::vat::conditional::ConditionalSupply`) on
//! `consignment.stock_at_agents`: for every posted «Списання запасів у комісіонера (переробника)»
//! with «Нараховувати ПЗ з ПДВ» it reads the cost that the costing protocol provider wrote off for
//! a row and books Dt 947 Кт 641 on the VAT of that cost at the item's rate, plus the event of the
//! consolidated tax invoice of type 13.
//!
//! [`MIN_BASE`] is the minimum base of a transfer on commission (п. 188.1 ПКУ): the core calculator
//! (`engine::vat::min_base::MinBaseSupply`) on the transfers, Дт 949 Кт 643 [комісіонер; договір]
//! on the VAT of the difference between the cost written off and the base of a line, plus the event
//! of the tax invoice of type 15.
//!
//! [`off_balance`] books Dt 072 for a shortage at an agent whose claim is not recognised yet (МР
//! № 2 п. 5.10).

pub mod off_balance;

use engine::ModuleBuilder;
use engine::calc::CalculatorKind;
use engine::typed::Kind;
use engine::vat::conditional::ConditionalSupply;
use engine::vat::min_base::MinBaseSupply;

use crate::documents::codes::ConsignmentTransfer;
use crate::registers::AgentStockRecord;

engine::calculator_kind!(
    /// `consignment.conditional`: the conditional supply of a shortage at an agent.
    pub ConsignmentConditional = "consignment.conditional"
);
engine::calculator_kind!(
    /// `consignment.min_base`: the minimum VAT base of a transfer on commission.
    pub ConsignmentMinBase = "consignment.min_base"
);

/// Source code of its entries and movements.
pub const CONDITIONAL_CODE: &str = ConsignmentConditional::CODE;

/// The core's conditional supply on `consignment.stock_at_agents`.
pub const CONDITIONAL: ConditionalSupply = ConditionalSupply {
    code: CONDITIONAL_CODE,
    registers: &[AgentStockRecord::CODE],
    // The classes its runs read (`Calculator::reads`, checked by the run).
    reads: engine::Reads {
        info: &[
            "accounting_policy",
            engine::rule_start::RULE_START,
            "tax_status",
        ],
        cards: &["counterparty", "organization"],
        posted_cards: &["tax"],
        tables: &[],
        document_tables: &[],
    },
};

/// Source code of the entries and movements of the minimum base.
pub const MIN_BASE_CODE: &str = ConsignmentMinBase::CODE;

/// The core's minimum base on the transfers on commission.
pub const MIN_BASE: MinBaseSupply = MinBaseSupply {
    code: MIN_BASE_CODE,
    doc_types: &[ConsignmentTransfer::CODE],
};

/// Registers the calculators.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(CONDITIONAL)
        .calculator(MIN_BASE)
        .calculator(off_balance::OffBalanceCalculator);
}
