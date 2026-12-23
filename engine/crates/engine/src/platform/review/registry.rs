//! The registry of the checks of «Перевірка обліку»: a `pub(crate)` slot of the application. The
//! commit, the closing, the approval and `integrity.start` iterate the rules of the books and have
//! no path to it. The verbs `m.review`, `m.thresholds`, `m.deadlines`, `m.signals` and
//! `m.deadline_signal` fill it in registration order; `build` checks it (D02, D03, D05, D06, D13,
//! D15, D16, `declare/d15_reviews.rs`, `declare/d16_workspace.rs`) and settles the versions of the
//! thresholds.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::NaiveDate;

use super::deadline::{DeadlineMeta, DeadlineSource};
use super::threshold::{ThresholdData, ThresholdDef, ThresholdVersion};
use super::{Review, ReviewMeta};
use crate::app::App;

/// A registered review with its declaration (the owner set).
#[derive(Clone)]
pub(crate) struct Entry {
    pub review: Arc<dyn Review>,
    pub meta: ReviewMeta,
}

/// A registered source of deadlines.
#[derive(Clone)]
pub(crate) struct DeadlineEntry {
    pub source: Arc<dyn DeadlineSource>,
    pub meta: DeadlineMeta,
}

/// The versions of a threshold, with the file and the module that gave them.
#[derive(Debug, Clone)]
pub(crate) struct Versions {
    pub def: Option<ThresholdDef>,
    pub module: String,
    pub file: &'static str,
    pub versions: Vec<ThresholdVersion>,
}

/// The entry of a review the verb `m.review` registers.
pub(crate) fn registry_entry(review: Arc<dyn Review>, meta: ReviewMeta) -> Entry {
    Entry { review, meta }
}

/// The entry of a source the verb `m.deadlines` registers.
pub(crate) fn deadline_entry(source: Arc<dyn DeadlineSource>, meta: DeadlineMeta) -> DeadlineEntry {
    DeadlineEntry { source, meta }
}

#[derive(Default, Clone)]
pub(crate) struct ReviewRegistry {
    pub reviews: Vec<Entry>,
    pub deadlines: Vec<DeadlineEntry>,
    /// The signals of the panels «Потребує уваги» of the sections (`signal.rs`).
    pub signals: Vec<super::signal::SignalEntry>,
    /// The data files of the thresholds as the modules gave them (settled by `build`).
    pub files: Vec<(ThresholdData, String)>,
    /// The versions by the code of the threshold.
    pub thresholds: BTreeMap<String, Versions>,
    /// The first day of an organization's books in this database (the accounting registers it:
    /// `accounting_start`); the panel shows no deadline for a period that ended before it.
    pub start_of_books: Option<StartOfBooks>,
    /// The rules of the books that the light review does not evaluate live, as decided by the core
    /// (`sources::rules::light`: every closed month and its inputs).
    pub heavy_rules: Vec<&'static str>,
}

/// The first day of an organization's books; `None` if unknown.
pub(crate) type StartOfBooks =
    fn(&crate::ctx::ReadCtx<'_>, &kernel::Id) -> crate::error::Result<Option<NaiveDate>>;

impl ReviewRegistry {
    /// The application's registry (empty if there are no checks).
    pub(crate) fn of(app: &App) -> &ReviewRegistry {
        static EMPTY: std::sync::LazyLock<ReviewRegistry> =
            std::sync::LazyLock::new(ReviewRegistry::default);
        match app.slot::<ReviewRegistry>() {
            Some(r) => r,
            None => &EMPTY,
        }
    }

    pub(crate) fn position(&self, code: &str) -> Option<usize> {
        self.reviews.iter().position(|e| e.meta.code == code)
    }

    pub(crate) fn get(&self, code: &str) -> Option<&Entry> {
        self.reviews.iter().find(|e| e.meta.code == code)
    }

    /// The version of the threshold `code` in force on `date`.
    pub(crate) fn threshold_on(&self, code: &str, date: NaiveDate) -> Option<&ThresholdVersion> {
        let v = self.thresholds.get(code)?;
        super::threshold::in_force(&v.versions, date)
    }

    /// Reads the data files of the thresholds into [`ReviewRegistry::thresholds`] (a step of
    /// `build`); a problem in a file is a `build` error. A deadline group used as a signal takes
    /// the rights of its source (`signal.rs`; a missing source is D05 of
    /// `declare/d16_workspace.rs`).
    pub(crate) fn settle(&mut self, errors: &mut Vec<String>) {
        for e in &mut self.signals {
            if let super::signal::Counter::Deadlines { source, .. } = &e.counter
                && let Some(d) = self.deadlines.iter().find(|d| &d.meta.code == source)
            {
                e.meta.subjects = d.meta.subjects;
            }
        }
        let mut declared: BTreeMap<&'static str, ThresholdDef> = BTreeMap::new();
        for e in &self.reviews {
            for d in e.meta.thresholds {
                declared.insert(d.code, *d);
            }
        }
        for (data, module) in &self.files {
            let parsed = match super::threshold::parse(data) {
                Ok(p) => p,
                Err(e) => {
                    errors.push(e);
                    continue;
                }
            };
            for (code, versions) in parsed {
                if self.thresholds.contains_key(&code) {
                    errors.push(format!(
                        "D02 [{module}] поріг перевірки «{code}»: версії вже дав інший файл порогів"
                    ));
                    continue;
                }
                self.thresholds.insert(
                    code.clone(),
                    Versions {
                        def: declared.get(code.as_str()).copied(),
                        module: module.clone(),
                        file: data.file,
                        versions,
                    },
                );
            }
        }
    }
}
