//! `inventory.nrv_restoration_within_writedown`: restorations of an item's value never exceed its
//! earlier write-downs to net realisable value.
//!
//! **Basis.** НП(С)БО 9 «Запаси» п. 28: if the net realisable value of inventories written down
//! earlier rises, the value is restored «але не більше суми попереднього зменшення». So the
//! restoration (Дт 28 Кт 719) is limited by the earlier write-down (Дт 946 Кт 28, п. 26). The
//! calculator `inventory.costing` keeps the write-down that every layer carries and restores within
//! it; the rule checks the result over the whole history of the item.
//!
//! **What is checked.** For every item whose revaluation movements a recorder writes (the movements
//! of a valued register marked `revalue`: a write-down is an expense of the amount, a restoration
//! is a receipt), the running sum of write-downs minus restorations, over all revaluations of the
//! item in the organization in the order of their moments, is never negative. The write-down
//! travels with the goods between warehouses (п. 28 belongs to the goods, not to the place), so the
//! sum is taken per item.

use std::collections::{BTreeMap, BTreeSet};

use engine::prelude::*;
use engine::stock::valued_registers;
use engine::{
    Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RecorderData,
    RuleMeta,
};
use serde::Serialize;

use crate::domain::costing::{REVALUE_LABEL, REVALUE_MARK};

/// Code of the rule.
pub const CODE: &str = "inventory.nrv_restoration_within_writedown";

/// See the module documentation.
pub struct NrvRestorationWithinWritedown;

/// Whether a movement belongs to a revaluation (blank means no; a value that is not a valid mark is
/// reported as that mark's error).
fn is_revaluation(m: &StoredMovement) -> Result<bool> {
    Ok(engine::fields::value::boolean(
        REVALUE_MARK,
        REVALUE_LABEL,
        m.attrs.as_ref().and_then(|a| a.get(REVALUE_MARK)),
    )? == Some(true))
}

impl Invariant for NrvRestorationWithinWritedown {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Відновлення вартості запасів не перевищує попередньої уцінки"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 9 «Запаси» п. 28 (відновлення — не більше суми попереднього зменшення), п. 26"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2 of the module.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("НП(С)БО 9 «Запаси»", "п. 28", 2023, 1, 1))
            .also(Basis::verified("НП(С)БО 9 «Запаси»", "п. 26", 2023, 1, 1))
            .area(crate::model::MODULE)
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerRecorder)
            .registers(&[engine::stock::register::StockRecord::CODE])
            .legal_paths(&[<crate::documents::InventoryWritedown as engine::typed::Kind>::CODE])
            .violation_test(
                "modules/inventory/backend/tests/it/rules.rs::a_restoration_beyond_the_write_down_is_rolled_back",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let app = ctx.read.app();
        let mut items: BTreeSet<(String, String)> = BTreeSet::new();
        for m in &doc.movements {
            if !is_revaluation(m)? {
                continue;
            }
            if let Some(v) = valued_registers(app)
                .into_iter()
                .find(|v| v.register == m.register)
                && let Some(item) = m.row.dim(v.item)
            {
                items.insert((m.register.clone(), item.to_string()));
            }
        }
        for (register, item) in items {
            let Some(v) = engine::stock::valued_register(app, &register) else {
                continue;
            };
            let others = ctx.read.movements(
                &MovementQuery::new(&register, doc.org)
                    .filter(DimFilter::new().eq(v.item, &item))
                    .exclude_recorder(doc.id),
            )?;
            let mut by_moment: BTreeMap<Moment, Amount> = BTreeMap::new();
            for m in others.iter().chain(
                doc.movements
                    .iter()
                    .filter(|m| m.register == register && m.row.dim(v.item) == Some(&item)),
            ) {
                if !is_revaluation(m)? {
                    continue;
                }
                // The write-down still carried: + a write-down (expense), − a restoration.
                let a = m.row.amount(v.amount)?;
                *by_moment.entry(m.moment).or_insert(Amount::ZERO) +=
                    if m.sign < 0 { a } else { -a };
            }
            let mut carried = Amount::ZERO;
            let (mut written, mut restored) = (Amount::ZERO, Amount::ZERO);
            for (moment, delta) in by_moment {
                carried += delta;
                if delta.is_positive() {
                    written += delta;
                } else {
                    restored -= delta;
                }
                if carried.is_negative() {
                    out.push(
                        Finding::new(format!(
                            "Номенклатура «{}»: відновлено вартість {} на {} — більше за попередню уцінку {} (перевищення {})",
                            ctx.name(&item),
                            kernel::format_amount_ua(restored),
                            kernel::format_date_ua(moment.date),
                            kernel::format_amount_ua(written),
                            kernel::format_amount_ua(-carried),
                        ))
                        .key(serde_json::to_value(ItemKey { item: &item })?)
                        .magnitude((-carried).decimal())
                        .at(moment.date)
                        .details(serde_json::to_value(RestorationDetails {
                            item: &item,
                            written_down: written,
                            restored,
                            difference: carried,
                            at: moment.date,
                        })?),
                    );
                    break;
                }
            }
        }
        Ok(())
    }
}

/// The key of a finding: the item.
#[derive(Serialize)]
struct ItemKey<'a> {
    item: &'a str,
}

/// Details of a restoration that exceeds the earlier write-down.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RestorationDetails<'a> {
    item: &'a str,
    written_down: Amount,
    restored: Amount,
    difference: Amount,
    at: chrono::NaiveDate,
}
