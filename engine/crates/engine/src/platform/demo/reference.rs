//! What a demo company needs of the reference data ([`crate::platform::reference`]): its templates
//! use codes of the state classifiers (the country of a nonresident, КВЕД) and pay taxes into
//! Treasury accounts. So a database without the packs is rejected **before** seeding, with what to
//! do, rather than failing on the first missing code somewhere in the middle.
//!
//! The sets needed are all the sets declared by the modules of the build ([`App::reference_sets`]):
//! the parts of the templates and of their volume layer read different ones in different months,
//! and a list kept beside the declarations would lag behind them.

use std::collections::BTreeSet;

use crate::app::App;
use crate::error::Result;
use crate::platform::document::posting::BoundedReads;
use crate::platform::reference::{Outcome, apply};

/// What to do when the packs are missing.
const WHAT_TO_DO: &str = "Покладіть пакет довідкових даних (файл .oblikdata з архіву програми) у \
     теку data/packs поруч із програмою й перезапустіть її. Або заведіть нову організацію й \
     завантажте пакет у її базі: «Адміністрування → Довідкові дані»";

impl App {
    /// Why a new demo database cannot be made with the packs of this installation; `None` if it
    /// can. Called before the database file is made: a new database gets its sets from the store.
    pub fn demo_data_refusal(&self) -> Option<String> {
        let state = self.reference_state();
        self.demo_refusal_without(
            &state
                .candidates
                .iter()
                .filter(|(_, c)| c.admitted.is_ok())
                .map(|(code, _)| (*code).to_string())
                .collect(),
        )
    }

    /// [`App::demo_data_refusal`] for an existing database: by the sets applied to it, whatever
    /// packs are next to the program now.
    pub fn demo_data_refusal_in<C: BoundedReads + ?Sized>(
        &self,
        reads: &C,
    ) -> Result<Option<String>> {
        Ok(self.demo_refusal_without(&apply::base_sets_of(reads)?.into_keys().collect()))
    }

    /// The refusal when only the sets `have` are there.
    fn demo_refusal_without(&self, have: &BTreeSet<String>) -> Option<String> {
        let missing: Vec<&str> = self
            .reference_sets()
            .iter()
            .filter(|(def, _)| !have.contains(def.code))
            .map(|(def, _)| def.label)
            .collect();
        if missing.is_empty() {
            return None;
        }
        let what = if missing.len() == self.reference_sets().len() {
            "Для демо-бази потрібні довідкові дані (КВЕД, країни, податкові інспекції, рахунки \
             казначейства), а їх не завантажено"
                .to_string()
        } else {
            format!(
                "Для демо-бази бракує довідкових даних: {}",
                missing.join(", ")
            )
        };
        // A file that is there but was not accepted: the user has already put it there.
        let state = self.reference_state();
        let refused: String = state
            .store
            .entries()
            .iter()
            .filter_map(|e| match &e.outcome {
                Outcome::Ready(_) => None,
                Outcome::NeedsProgram { version, .. } => Some(format!(
                    ". Файл {} потребує програми версії {version}",
                    e.origin
                )),
                Outcome::Refused(why) => Some(format!(". Файл {} не прийнято: {why}", e.origin)),
            })
            .collect();
        Some(format!("{what}{refused}. {WHAT_TO_DO}"))
    }
}
