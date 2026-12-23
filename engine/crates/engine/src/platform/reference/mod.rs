//! Reference data kept outside the code: the state classifiers and details (КВЕД, countries, КЗЕП,
//! the tax offices, the accounts of the Treasury, the banks, ПКВ, КВЕД → NACE …) come in a signed
//! `.oblikdata` pack next to the program, not in the binary. The program works without one and says
//! so.
//!
//! * [`pack`]: the file, a ZIP with the manifest, its Ed25519 signature ([`keys`]) and the rows of
//!   every set in JSON Lines; [`PackFile::open`] checks all of it.
//! * [`store`]: the packs of an installation ([`PackStore`]); the server reads its locations and
//!   gives the store to the application ([`crate::App::set_reference_packs`]).
//! * [`set`]: what a module declares with `m.reference_sets(&[…])` ([`ReferenceSetDef`]): the code,
//!   the schema, the type of the rows and where the set is stored, as the cards of a catalog or in
//!   the reference table of the database.
//! * [`apply`]: applying to a database. The sets in the store that are newer than the database are
//!   merged into the catalogs and the table under the database writer, with one journal entry.
//!   Opening a database applies them before the seeders, and [`crate::App::is_current`] is false
//!   while one is pending. A seeder that reads a set ([`crate::app::Seed::reading`]) runs again
//!   when the set first reaches a database created without the pack.
//! * [`read`]: the typed reading of a table set ([`RefSet`]) from any context. There is no copy in
//!   process memory: the data is in the database, so a copy of the database prints the same.

pub mod apply;
pub mod guard;
pub mod keys;
pub mod manifest;
pub mod pack;
pub mod read;
pub mod set;
pub mod signal;
pub mod store;
#[cfg(test)]
mod testpack;

use std::collections::BTreeMap;
use std::sync::Arc;

pub use apply::{ApplyReport, SetReport};
pub use keys::{TRUSTED_KEYS, TrustedKeys};
pub use manifest::{CalVer, PackManifest, SetEntry};
pub use pack::{PackError, PackFile, SetRow, Unsigned, write_pack};
pub use read::{RefRow, RefSet, is_applied};
pub use set::{CatalogRow, ReferenceSetDef, RowType, SetTarget};
pub use store::{Outcome, PackStore};

use crate::app::App;

/// The newest version of a declared set in the application's store, with what the module said about
/// it ([`ReferenceSetDef::admit`]).
#[derive(Debug, Clone)]
pub struct Candidate {
    pub pack: Arc<PackFile>,
    pub entry: SetEntry,
    pub version: CalVer,
    /// The cards of a catalog set (none for a table) or why the set is not applied.
    pub admitted: Result<Arc<Vec<CatalogRow>>, String>,
}

/// The packs an application applies: the store and, for every declared set that the store has, the
/// newest version, checked once.
#[derive(Debug, Clone, Default)]
pub struct ReferenceState {
    pub store: Arc<PackStore>,
    pub candidates: BTreeMap<&'static str, Candidate>,
}

impl ReferenceState {
    /// The state of `store` for the sets of `app`.
    pub fn of(app_sets: &[(ReferenceSetDef, String)], store: Arc<PackStore>) -> Self {
        let mut candidates = BTreeMap::new();
        for (code, latest) in store.latest() {
            // A set no module of this build declares is skipped (`trade.pkv` in a build without the
            // trade).
            let Some((def, _)) = app_sets.iter().find(|(d, _)| d.code == code) else {
                continue;
            };
            let admitted = def.admit(latest.entry, latest.rows).map(Arc::new);
            if let Err(why) = &admitted {
                tracing::warn!(
                    set = code,
                    "набір довідкових даних не застосовується: {why}"
                );
            }
            candidates.insert(
                def.code,
                Candidate {
                    pack: Arc::clone(latest.pack),
                    entry: latest.entry.clone(),
                    version: latest.version,
                    admitted,
                },
            );
        }
        ReferenceState { store, candidates }
    }
}

impl App {
    /// The reference data sets that modules declared, each with its module.
    pub fn reference_sets(&self) -> &[(ReferenceSetDef, String)] {
        &self.hooks.reference_sets
    }

    /// The declaration of the set `code`.
    pub fn reference_set(&self, code: &str) -> Option<&ReferenceSetDef> {
        self.hooks
            .reference_sets
            .iter()
            .map(|(d, _)| d)
            .find(|d| d.code == code)
    }

    /// The set that fills the catalog `catalog`: its cards made by the program are not edited by
    /// the accountant.
    pub fn reference_set_of_catalog(&self, catalog: &str) -> Option<&ReferenceSetDef> {
        self.hooks
            .reference_sets
            .iter()
            .map(|(d, _)| d)
            .find(|d| d.catalog() == Some(catalog))
    }

    /// The packs of the application and their checked sets.
    pub fn reference_state(&self) -> Arc<ReferenceState> {
        match self.reference.read() {
            Ok(state) => Arc::clone(&state),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    /// Gives the application the pack store (at the start of the server and on «Завантажити з
    /// файлу»): every set it declares is checked here, once.
    pub fn set_reference_packs(&self, store: Arc<PackStore>) {
        let state = Arc::new(ReferenceState::of(&self.hooks.reference_sets, store));
        match self.reference.write() {
            Ok(mut slot) => *slot = state,
            Err(poisoned) => *poisoned.into_inner() = state,
        }
    }
}
