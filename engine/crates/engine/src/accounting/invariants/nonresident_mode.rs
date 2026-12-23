//! `engine.nonresident_contract_mode_confirmed`: the one-time list of contracts with a nonresident
//! buyer whose «Експорт» mode the program set itself (in the transfer from BAS or the opening
//! balances of the wizard) and the accountant has not confirmed yet
//! (`contract.vatModeConfirmed = false`).
//!
//! Earlier versions treated every sale to a nonresident and every payment of a nonresident buyer as
//! an export (the zero rate, no first event), whatever the contract mode. The law goes by the kind
//! of supply, not by the residence of the buyer: an advance for exported goods changes no tax
//! liabilities (п. 187.11 ПКУ), while an advance for goods handed over in Ukraine or for services
//! supplied in Ukraine is a first event (пп. «а» п. 187.1). The update keeps the old treatment of
//! such contracts («Експорт»), and the rule asks the accountant to confirm it or to choose an
//! ordinary mode: a contract left on «Експорт» by mistake would keep the tax liabilities of its
//! advances out of the month in which they arise (п. 120-1.1 ПКУ for a tax invoice not registered
//! in time). The list empties as the accountant ticks «Режим «Експорт» перевірено» or changes the
//! mode.

use kernel::Id;
use serde::Serialize;

use crate::accounting::catalogs::{ContractData, ContractVatMode};
use crate::error::Result;
use crate::kinds::Contract;
use crate::platform::closing::Link;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::typed::{FieldSet, Kind};

/// The code of `engine.nonresident_contract_mode_confirmed`.
pub const NONRESIDENT_CONTRACT_MODE_CONFIRMED: &str = "engine.nonresident_contract_mode_confirmed";

/// The version of the ПКУ that the rule was checked against.
const PKU_REDACTION: kernel::trace::Redaction = (2026, 11, 28);

/// `engine.nonresident_contract_mode_confirmed`.
pub struct NonresidentContractModeConfirmed;

impl Invariant for NonresidentContractModeConfirmed {
    fn code(&self) -> &str {
        NONRESIDENT_CONTRACT_MODE_CONFIRMED
    }

    fn label(&self) -> &str {
        "Режим «Експорт» договору з покупцем-нерезидентом, який програма встановила під час перенесення даних чи введення залишків, перевірено бухгалтером"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. «а» п. 187.1 (аванс — перша подія), п. 187.11 (виняток лише для товарів, що вивозяться чи ввозяться)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = PKU_REDACTION;
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Податковий кодекс України",
                "пп. «а» п. 187.1, п. 187.11",
                y,
                m,
                d,
            ))
            .area("vat")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.22.0")
            .cost(Cost::PerOrgPeriod)
    }

    /// Finds the contracts of `org` with the flag unset, once per check run (not per month of the
    /// area: a card has no date of its own).
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let f = <ContractData as FieldSet>::F;
        for c in ctx.read.catalog_items(<Contract as Kind>::CODE, None)? {
            // saturate(body_rule): a damaged document is the finding of `engine.body_matches_structure` with its field
            let card = c.data_draft::<ContractData>().value;
            // Choosing another mode is the accountant's decision (saving clears the flag).
            if c.is_group
                || card.vat_mode_confirmed != Some(false)
                || card.vat_mode != Some(ContractVatMode::Export)
                || card.org.map(|o| o.id()) != Some(*org)
            {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "Договір «{}»: режим «Експорт» встановила програма під час перенесення даних чи введення залишків — перевірте, чи товар за договором вивозиться за митною декларацією",
                    c.name
                ))
                .org(*org)
                .field(format!("data.{}", f.vat_mode_confirmed.name()))
                .key(super::links::value(&ContractKey { contract: c.id }))
                .link(Link::Catalog {
                    catalog_type: <Contract as Kind>::CODE.to_string(),
                    id: c.id,
                })
                .cause("До оновлення програма вела кожен договір продажу з нерезидентом як експорт: ставка 0 %, аванс не є першою подією. За законом аванс за товар, переданий в Україні, і за послуги з місцем постачання в Україні — перша подія (пп. «а» п. 187.1 ПКУ); виняток — лише товари, що вивозяться (п. 187.11 ПКУ)")
                .fix("Відкрийте договір: товар вивозиться за митною декларацією — залиште «Експорт» і поставте позначку «Режим «Експорт» перевірено»; інакше оберіть звичайний режим «Ціни». У договорі з проведеними документами режим не змінюється: для нових умов заведіть новий договір, режим, обраний помилково від початку, змініть після скасування проведення документів договору"),
            );
        }
        Ok(())
    }
}

/// The key of a finding of `engine.nonresident_contract_mode_confirmed`: the contract.
#[derive(Serialize)]
struct ContractKey {
    contract: Id,
}
