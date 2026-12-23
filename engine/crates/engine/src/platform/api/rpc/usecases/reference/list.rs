//! `referenceData.list` — the packs in the installation's store (the pack, its version, the date it
//! was checked through, the key that signed it, whether it was accepted and why not) and, for every
//! set the program declares, the version in the database and in the store, whether it is waiting to
//! be applied and how many rows it has (the screen «Довідкові дані»).

use serde::Serialize;

use crate::error::Result;
use crate::platform::reference::apply::base_sets_of;
use crate::platform::reference::{Outcome, SetTarget};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct ReferenceDataListInput {}
}

/// The state of a pack in the server's store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReferencePackState")]
pub enum PackState {
    /// Accepted: its sets are applied to the databases.
    Ready,
    /// For a newer program: its sets are not applied.
    NeedsProgram,
    /// Not taken: a damaged file, a foreign signature, rows against the rules.
    Refused,
}

/// A pack in the store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReferencePack")]
pub struct PackView {
    /// The file it came of.
    pub file: String,
    /// `READY`, `NEEDS_PROGRAM` (made for a newer program), `REFUSED`.
    pub state: PackState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_through: Option<String>,
    /// The key of the valid signature; none for an unsigned (or rejected) pack.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signed_by: Option<String>,
    /// Why it was refused, or the version of the program it needs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A set the program declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReferenceSet")]
pub struct SetView {
    pub code: String,
    pub label: String,
    /// The module that declared it.
    pub module: String,
    /// The catalog it fills; none for the database's reference table.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog: Option<String>,
    /// The version in the database; none if not applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_rows: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub applied_at: Option<String>,
    /// The newest version in the store; none if no pack has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store_rows: Option<u64>,
    /// The store version is newer than the database's and can be applied.
    pub pending: bool,
    /// Why the set of the store is not applied (a newer schema, a fault of its rows).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
}

/// The answer of `referenceData.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReferenceData")]
pub struct ReferenceDataView {
    pub packs: Vec<PackView>,
    pub sets: Vec<SetView>,
}

pub struct ReferenceDataList;

impl Query for ReferenceDataList {
    const NAME: &'static str = "referenceData.list";
    /// Everyone with access to the database can see its reference data.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Довідкові дані: пакети й набори";
    const DETAILS: &'static str = "Пакети довідкових даних інсталяції (версія, перевірено станом на, підпис, стан) і для кожного набору програми — версія в базі й у сховищі, чи потребує застосування, кількість рядків.";
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    type Speed = crate::usecase::Fast;
    type Input = ReferenceDataListInput;
    type Output = ReferenceDataView;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        _input: ReferenceDataListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<ReferenceDataView> {
        let app = ctx.app();
        let state = app.reference_state();
        let packs = state
            .store
            .entries()
            .iter()
            .map(|e| {
                let file = e.origin.clone();
                match &e.outcome {
                    Outcome::Ready(p) | Outcome::NeedsProgram { pack: p, .. } => {
                        let needs = match &e.outcome {
                            Outcome::NeedsProgram { version, .. } => Some(format!(
                                "Ці дані потребують програми версії {version}. Оновіть програму"
                            )),
                            Outcome::Ready(_) | Outcome::Refused(_) => None,
                        };
                        PackView {
                            file,
                            state: if needs.is_some() {
                                PackState::NeedsProgram
                            } else {
                                PackState::Ready
                            },
                            pack: Some(p.manifest.pack.clone()),
                            title: Some(p.manifest.title.clone()),
                            version: Some(p.manifest.version.clone()),
                            checked_through: Some(p.manifest.checked_through.to_string()),
                            signed_by: p.signed_by.clone(),
                            reason: needs,
                        }
                    }
                    Outcome::Refused(why) => PackView {
                        file,
                        state: PackState::Refused,
                        pack: None,
                        title: None,
                        version: None,
                        checked_through: None,
                        signed_by: None,
                        reason: Some(why.clone()),
                    },
                }
            })
            .collect();
        let base = base_sets_of(ctx)?;
        let sets = app
            .reference_sets()
            .iter()
            .map(|(def, module)| {
                let have = base.get(def.code);
                let candidate = state.candidates.get(def.code);
                let pending = candidate.is_some_and(|c| {
                    c.admitted.is_ok()
                        && have.is_none_or(|b| {
                            crate::platform::reference::CalVer::parse(&b.version)
                                .is_none_or(|v| c.version > v)
                        })
                });
                SetView {
                    code: def.code.to_string(),
                    label: def.label.to_string(),
                    module: module.clone(),
                    catalog: match def.target {
                        SetTarget::Catalog { catalog, .. } => Some(catalog.to_string()),
                        SetTarget::Table => None,
                    },
                    base_version: have.map(|b| b.version.clone()),
                    base_rows: have.map(|b| b.rows),
                    applied_at: have.map(|b| b.applied_at.clone()),
                    store_version: candidate.map(|c| c.entry.version.clone()),
                    store_rows: candidate.map(|c| c.entry.rows),
                    pending,
                    refused: candidate.and_then(|c| c.admitted.as_ref().err().cloned()),
                }
            })
            .collect();
        Ok(ReferenceDataView { packs, sets })
    }
}
