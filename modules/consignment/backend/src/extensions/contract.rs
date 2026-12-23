//! The fields that the module adds to the card of the core catalog `contract`: the fee of a
//! commission agent and the term of the agent's report, shown only for the module's contract kinds.
//! They are the card structure [`AgentContractData`].

use engine::core_catalogs::ContractData;
use engine::extension::{Checks, Draft, Extension, Of, Phase, Read};
use engine::kinds::Contract;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{CatalogFields, NoTables, TypedRow};
use kernel::{Days, Percent};

use crate::model::{COMMISSION_AGENT, PROCESSOR};

/// The module's section of a contract card: the fee is a term of the contract, and the report term
/// is a time limit (the card's groups «Умови» and «Строки»).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct AgentContractData {
    /// «Винагорода комісіонера, % від суми продажу» (ЦКУ ст. 1013 ч. 1: the contract sets the fee);
    /// the agent's report takes it as the default.
    #[field(protected,
        label = "Винагорода комісіонера, % від суми продажу",
        ctor = decimal,
        min(0),
        max(100),
        hint = "ЦКУ ст. 1013: розмір плати комісіонера встановлює договір. «Звіт комісіонера» бере відсоток як типовий",
        visible_when(Condition::field_in(ContractData::F.kind, &[COMMISSION_AGENT])),
        facet = "Умови"
    )]
    pub commission_fee_percent: Option<Percent>,
    /// «Строк звіту контрагента, днів» (ЦКУ ст. 1022 ч. 1, 840 ч. 2): 0 means it is not checked.
    #[field(closing_input,
        label = "Строк звіту контрагента, днів",
        min(0),
        hint = "За скільки днів після передачі контрагент звітує про продаж (комісія) чи використання сировини (переробка); 0 — не контролюється. Закриття місяця попереджає про прострочені звіти (ЦКУ ст. 1022, 840)",
        visible_when(Condition::field_in(ContractData::F.kind, &[COMMISSION_AGENT, PROCESSOR])),
        facet = "Строки"
    )]
    pub report_term_days: Option<Days>,
}

impl AgentContractData {
    /// Reads the section of a stored contract card: a blank value means none, and a malformed one
    /// is an error of its field.
    pub fn of(card: &CatalogItem) -> Result<AgentContractData> {
        let d = card.data_draft::<AgentContractData>().strict()?;
        Ok(AgentContractData {
            commission_fee_percent: d.commission_fee_percent,
            report_term_days: d.report_term_days,
        })
    }

    /// The agent's fee in % (zero if not set).
    pub fn fee_percent(&self) -> Percent {
        // saturate: a blank fee percent of a contract is none
        self.commission_fee_percent.unwrap_or_default()
    }

    /// The report term in days (zero means it is not checked).
    pub fn report_term(&self) -> Days {
        // saturate: a blank term of the report is none
        self.report_term_days.unwrap_or_default()
    }
}

/// The module's section on a contract card (the core's `contract`, `Of<Contract>`): the fields
/// [`AgentContractData`] at the end of the card and their checks.
pub struct AgentOnContract;

impl Extension for AgentOnContract {
    type On = Of<Contract>;
    type Fields = AgentContractData;
    type Tables = NoTables;

    /// Checks the fields when the card is saved: the percent is 0–100 and the term is not negative.
    fn check(
        _r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        match phase {
            Phase::Commit => check(&on.item, out),
            Phase::Edit | Phase::Withdraw => Ok(()),
        }
    }
}

/// Checks the fields: the percent is 0–100 and the term is not negative.
fn check(item: &CatalogItem, out: &mut Checks<AgentOnContract>) -> Result<()> {
    let f = AgentContractData::F;
    let fee = item
        .data
        .read(f.commission_fee_percent)?
        // saturate: a blank fee percent of a contract card is none
        .unwrap_or_default();
    if fee.value().is_sign_negative() || fee > Percent::HUNDRED {
        out.error(
            f.commission_fee_percent,
            "Винагорода комісіонера — від 0 до 100 % суми продажу",
        );
    }
    // saturate: a blank term of the report is not negative
    if item.data.read(f.report_term_days)?.unwrap_or_default() < Days::ZERO {
        out.error(f.report_term_days, "Строк звіту не може бути від'ємним");
    }
    Ok(())
}
