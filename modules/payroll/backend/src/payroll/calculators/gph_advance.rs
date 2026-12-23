//! Calculator `payroll.gph_advance` «Зарахування авансу ЦПХ»: an act does not withhold again the
//! taxes that an advance of a civil-law or gig fee already withheld before the act.
//!
//! The act withholds the PDFO and the military levy of its whole fee on its date (Дт 663 / 685 Кт
//! 641 / 642, ПКУ пп. 168.1.1, 168.1.5). An advance paid before it already withheld its part on the
//! payment (пп. 168.1.2). On behalf of every act that takes an advance
//! ([`crate::payroll::documents::gph_act::advance`]) the calculator books that part back on the
//! date of the act: Дт 641 «ПДФО» / 642 «Військовий збір» Кт 663 (685) of the performer. So 641 /
//! 642 hold the tax of the income once, and 663 holds the net still due. The calculator watches the
//! settlements of the performers (`payroll.settlements`: a payment or an act on 663) and their
//! taxes (`payroll.taxes`: an act on 685 by the policy). So an advance entered back-dated, or an
//! act posted after it or unposted, moves the entries at once without reposting the act. An advance
//! on 685 entered after the act moves nothing the calculator watches: the rule
//! `payroll.gph_advance.incremental_equals_full` of the engine reports the act until it is
//! reposted.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::typed::Ref;

use crate::model::policy::PayrollPolicy;
use crate::payroll::documents::gph_act::advance::{Taken, allocate_in_books};
use crate::payroll::documents::gph_act::{GPH_ACT, contract_of};
use crate::payroll::documents::posting::{SubValues, entry};
use crate::payroll::registers::payroll_settlements::{SETTLEMENTS, push};
use crate::payroll::registers::payroll_taxes::{TAXES, tax};

/// Source code of the calculator's entries.
pub const CODE: &str = "payroll.gph_advance";

/// The accounts of the entries of the offset: the taxes (64 / 65 of their cards) and the
/// settlements of the fee (663, or 685 by the policy).
const WRITES_ACCOUNTS: &[&str] = &[
    engine::core_catalogs::TAX_GROUP,
    engine::core_catalogs::INSURANCE_GROUP,
    engine::acc::OTHER_EMPLOYEE_PAYMENTS.code(),
    engine::acc::OTHER_CREDITORS.code(),
];

/// See the module documentation.
pub struct AdvanceOffset;

impl Calculator for AdvanceOffset {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &["accounting_policy"],
            cards: &["employee"],
            posted_cards: &["payroll.gph_contract", "tax"],
            tables: &[],
            document_tables: &[],
        }
    }

    fn label(&self) -> Option<&str> {
        Some("Зарахування авансу за договором ЦПХ")
    }

    fn watches(&self) -> &[&str] {
        &[SETTLEMENTS, TAXES]
    }

    /// Дт the settlement accounts of ПДФО and the military levy (the cards of the taxes: 641 / 642
    /// as seeded, or any sub-account of 64 / 65 the enterprise chose, see
    /// `engine::core_catalogs::TAX_ACCOUNT_GROUPS`) Кт 663 (685), plus the movements of
    /// `payroll.settlements` on 663.
    fn writes(&self) -> Writes {
        Writes {
            registers: &[SETTLEMENTS],
            accounts: WRITES_ACCOUNTS,
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        _from: Moment,
    ) -> Result<()> {
        let mut employees: BTreeSet<Id> = BTreeSet::new();
        for k in keys {
            if let Some(e) = engine::stored_id(k.dim(0), "вимір «Працівник» регістра")?
            {
                employees.insert(e);
            }
        }
        if employees.is_empty() {
            return Ok(());
        }
        // The acts of the organization are read once for all performers of the keys, not once per
        // performer: an accrual or a payment of the month moves the settlements of the whole staff,
        // and most of them have no act.
        let mut acts: BTreeMap<Id, Vec<Document>> = BTreeMap::new();
        for act in tx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![GPH_ACT.into()]),
            include_deleted: Some(true),
            ..Default::default()
        })? {
            if let Some(emp) = act.header.get_id("employee")?
                && employees.contains(&emp)
            {
                acts.entry(emp).or_default().push(act);
            }
        }
        // A performer without an act has no offset to book or to remove.
        for (emp, acts) in acts {
            rebuild(tx, org, Ref::new(emp), acts)?;
        }
        Ok(())
    }
}

/// Rebuilds the entries of `acts`, which holds every act of one performer, including the unposted
/// ones and those marked for deletion. This removes the offsets of an unposted act.
fn rebuild(
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
    employee: Ref<engine::kinds::Employee>,
    acts: Vec<Document>,
) -> Result<()> {
    let allocation = allocate_in_books(&tx.read(), org, employee, None)?;
    for act in acts {
        let set = offsets(tx, &act, &allocation.of(&act.id))?;
        tx.delete_gl_entries(&act.id, None)?;
        tx.delete_movements(&act.id, None)?;
        if set.gl.is_empty() {
            continue;
        }
        let recorder = Recorder::of(&act);
        tx.write_movements(&recorder, set)?;
    }
    Ok(())
}

/// The entries of one act: the PDFO and the military levy it takes from the advances.
fn offsets(tx: &DerivedTx<'_, '_>, act: &Document, taken: &Taken) -> Result<MovementSet> {
    let mut set = MovementSet::new();
    if taken.pdfo().is_zero() && taken.military_levy().is_zero() {
        return Ok(set);
    }
    let read = tx.read();
    let chart = read.chart()?;
    let Some(contract) = contract_of(&read, act)? else {
        return Ok(set);
    };
    let employee = act.header.req_id("employee", "Виконавець")?;
    let account = PayrollPolicy::for_org(&read, &act.org, act.date)?
        .gph_settlement_account
        .code();
    let side = SubValues {
        employee: Some(employee),
        counterparty: contract.data.get_id("counterparty")?,
        ..Default::default()
    };
    let name = read
        .catalog_item_opt(&employee)?
        .map(|c| c.name)
        // saturate: text for the user: a missing value shows as empty text
        .unwrap_or_default();
    let payments: Vec<String> = taken
        .from
        .iter()
        .map(|(p, _, _)| format!("{} від {}", p.number, kernel::format_date_ua(p.date)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for (amount, code, label) in [
        (taken.pdfo(), tax::PDFO_ITEM, "ПДФО"),
        (
            taken.military_levy(),
            tax::MILITARY_LEVY_ITEM,
            "Військовий збір",
        ),
    ] {
        if !amount.is_positive() {
            continue;
        }
        // The settlement account comes from the card of the tax.
        let settlement = engine::core_catalogs::require_tax_settlement(&read, code)?;
        push(
            &mut set,
            &chart,
            entry(
                &chart,
                settlement.account(),
                &SubValues {
                    tax: Some(settlement.id()),
                    ..Default::default()
                },
                account,
                &side,
                amount,
                format!(
                    "{label}, утриманий з авансу ({}), зараховано в акт {}: {name}",
                    payments.join(", "),
                    act.number
                ),
            )?,
        );
    }
    Ok(set)
}
