//! `assets.single_state` (L2, `Cm·Bus`): an asset is in one state, either in use (`assets.in_use` ∈
//! {0, 1}) or held for sale (`assets.held_for_sale` ∈ {0, 1}), never both (НП(С)БО 7 п. 33, НП(С)БО
//! 27). The check runs before the commit of every document that changes the state of an asset, on
//! its balances after all the movements in the database. The documents of the module reject such an
//! operation themselves (commissioning an asset in use, a second reclassification): the rule
//! guarantees the registers whatever writes them.

use std::collections::BTreeSet;

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::Ref;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{RecorderData, RuleMeta};
use serde::Serialize;

use super::{SINCE, np7};
use crate::documents::{COMMISSIONING, DISPOSAL, HELD_FOR_SALE, OPENING};
use crate::registers::{HeldRecord, InUseRecord, REG_HELD, REG_IN_USE};

/// The key of a finding on an asset.
#[derive(Serialize)]
struct AssetKey {
    asset: Ref<FixedAsset>,
}

/// The details of an impossible state.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateDetails {
    asset: Ref<FixedAsset>,
    in_use: i64,
    held: i64,
}

/// Code of the rule.
pub const SINGLE_STATE: &str = "assets.single_state";

pub struct SingleState;

impl Invariant for SingleState {
    fn code(&self) -> &str {
        SINGLE_STATE
    }

    fn label(&self) -> &str {
        "Необоротний актив перебуває в одному стані: в експлуатації або утримується для продажу, не двічі"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 7 «Основні засоби», п. 33 (припинення визнання); НП(С)БО 27 (необоротні активи, утримувані для продажу) (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(np7("п. 33"))
            .also(Basis::new("НП(С)БО 27", "п. 4"))
            .area("assets")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerRecorder)
            .registers(&[REG_IN_USE, REG_HELD])
            .legal_paths(&[COMMISSIONING, HELD_FOR_SALE, DISPOSAL, OPENING])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // Both registers have the asset and the count of objects (`InUseRecord`, `HeldRecord`).
        let f = InUseRecord::F;
        let assets: BTreeSet<Ref<FixedAsset>> = doc
            .movements
            .iter()
            .filter(|m| m.register == InUseRecord::CODE || m.register == HeldRecord::CODE)
            .map(|m| m.row.ref_id(f.asset))
            .filter_map(Result::transpose)
            .map(|r| r.map(Ref::new))
            .collect::<Result<_>>()?;
        let at = crate::queries::state::far_future();
        for asset in assets {
            let filter = DimFilter::new().dim(f.asset, &asset);
            let count = |register: &str| -> Result<i64> {
                ctx.read
                    .balance_total(register, &doc.org, at, &filter)?
                    .int(f.count.name())
            };
            let (in_use, held) = (count(REG_IN_USE)?, count(REG_HELD)?);
            if (0..=1).contains(&in_use) && (0..=1).contains(&held) && in_use + held <= 1 {
                continue;
            }
            let name = ctx.name(&asset.to_string());
            out.push(
                Finding::new(format!(
                    "«{name}» має неможливий стан: в експлуатації {in_use}, утримується для продажу {held} (допустимо 0 або 1, разом не більше 1)"
                ))
                // saturate: a key of a breakdown of a check: a structure of ids always serializes
                .key(serde_json::to_value(AssetKey { asset }).unwrap_or_default())
                .magnitude(Decimal::from((in_use - 1).max(0) + (held - 1).max(0) + (in_use + held - 1).max(0)))
                .field("assets")
                .details(
                    serde_json::to_value(StateDetails {
                        asset,
                        in_use,
                        held,
                    })
                    // saturate: a key of a breakdown of a check: a structure of ids always serializes
                    .unwrap_or_default(),
                ),
            );
        }
        Ok(())
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(SingleState);
}
