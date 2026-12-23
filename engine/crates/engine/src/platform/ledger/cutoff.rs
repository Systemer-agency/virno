//! Early cutoff of a repost's propagation through the calculators.
//!
//! A calculator replays a dirty key from the moment of the change to the end of the history
//! (`settlement_split` replays the documents of a contract, every later one against the balance
//! before it), because a change to a document at some moment may move everything after it. A repost
//! of a document that produces exactly the rows it had before moves nothing after it. Without a
//! cutoff the key would still be dirty from that moment and every later document of the key would
//! be replayed: a repost of an early document would cost the rest of the year, and `doc.repost` of
//! a year would be quadratic (≈ 0,2 с per document on a synthetic year of 4 959 documents, 0,43 с
//! for a January one).
//!
//! **The rule.** Before a posted document is posted again (`WriteCtx::transition`), the engine
//! saves its rows ([`Before`]): the digests of its GL entries and register movements by source
//! ([`super::digest`]) and its costing requests, inputs of the valuation that the digest does not
//! cover. Its information records make no key dirty, so they are not saved. The keys that the
//! rewrite makes dirty carry the recorder ([`crate::ctx::DirtyEntry::recorder`]), and so do the
//! keys that calculators make dirty by writing its rows. A calculator that replays spans
//! ([`super::calc::Calculator::replays_spans`]) gets such a key bounded by the moments of those
//! recorders ([`super::calc::Span::through`]): it replays the recorder itself and stops. When no
//! key is dirty any more, every such recorder is compared with its saved state
//! ([`WriteCtx::verify_cutoffs`]):
//!
//! * the same rows: the books after its moment are what they were before the call, so nothing later
//!   needs a replay and the propagation stops there;
//! * different rows: the keys it bounded become dirty again, without a bound, for the calculators
//!   that replayed them bounded, so they replay to the end of the history, as without the cutoff.
//!
//! The later documents of the key read the books before them, which hold the earlier documents'
//! rows: calculators keep no state outside the books between calls. **The precondition** is that
//! anything else a later step reads makes the key dirty itself when it changes, without a recorder
//! and therefore never bounded:
//!
//! * the information register records, catalog cards and module tables the calculator declares
//!   ([`super::calc::Reads`]: the exchange rates, the accounting policy, the counterparty and the
//!   contract of a settlement, the receipt overrides of a ФОП). Their writers make its keys dirty
//!   ([`super::calc_reads`]; for a module table, `WriteCtx::write_own`, the only way to write it),
//!   and a read it does not declare fails the run in a test build;
//! * the dependents of a sealed document.
//!
//! A card read as a posting reads it ([`super::calc::Reads::posted_cards`]: the item on a line of a
//! posting that `settlement_split` rebuilds) makes dirty the keys of the documents that name it.
//! Otherwise a change of an item's kind would leave the rebuilt revenue entry of a sale against an
//! advance as it was, while a full replay would rebuild it with the new account (an accounting
//! scenario). Norm versions are data of the release. So the result equals a full replay whenever
//! the books before the call were a full replay of their documents, which is what every
//! calculator's `<code>.incremental_equals_full` rule checks. A back-dated rate must likewise make
//! keys dirty: the cutoff would stop a repost of an earlier document of the key from replaying the
//! later ones, so the books would keep differing from a full replay.

use std::collections::BTreeMap;

use kernel::{Id, Moment};

use crate::ctx::{DirtyEntry, WriteCtx};
use crate::error::Result;
use crate::platform::document::CostingRequest;

use super::calc::DimKey;

/// The recorders whose propagation is cut off as long as their rows come out unchanged.
#[derive(Debug, Clone, Default)]
pub(crate) struct Cutoffs(BTreeMap<Id, Before>);

/// What the rows of a recorder were before its repost, and the keys the calculators replayed
/// bounded by it.
#[derive(Debug, Clone)]
struct Before {
    /// [`super::digest::recorder_digests`]: by source.
    digests: BTreeMap<String, String>,
    /// The costing requests (organization, moment, request), in their order.
    requests: Vec<(Id, Moment, CostingRequest)>,
    /// The keys replayed bounded by the recorder: what becomes dirty again when its rows differ.
    bounded: Vec<Bounded>,
}

/// A key a calculator replayed through the moment of a recorder under the cutoff.
#[derive(Debug, Clone)]
struct Bounded {
    calculator: String,
    org: Id,
    key: DimKey,
    moment: Moment,
}

impl Cutoffs {
    /// Whether the propagation of `recorder` is cut off (its keys may be replayed bounded).
    pub(crate) fn holds(&self, recorder: &Id) -> bool {
        self.0.contains_key(recorder)
    }

    /// Notes that `calculator` replayed `key` of `org` bounded by the recorder of `entry`.
    pub(crate) fn note_bounded(&mut self, calculator: &str, entry: &DirtyEntry) {
        if let Some(before) = entry.recorder.and_then(|r| self.0.get_mut(&r)) {
            before.bounded.push(Bounded {
                calculator: calculator.to_string(),
                org: entry.org,
                key: DimKey {
                    register: entry.register.clone(),
                    dims: entry.dims.clone(),
                },
                moment: entry.moment,
            });
        }
    }
}

impl WriteCtx<'_> {
    /// Saves the rows of the posted `recorder` before its repost rewrites them: the keys that the
    /// rewrite makes dirty are first replayed only through its moment. A recorder already under the
    /// cutoff keeps its first saved state (the state with which the books after it were replayed).
    pub(crate) fn begin_cutoff(&mut self, recorder: &Id) -> Result<()> {
        if self.cutoff.holds(recorder) {
            return Ok(());
        }
        let before = self.rows_before(recorder)?;
        self.cutoff.0.insert(*recorder, before);
        Ok(())
    }

    fn rows_before(&self, recorder: &Id) -> Result<Before> {
        Ok(Before {
            digests: self.movement_digests(recorder)?,
            requests: self.costing_requests_of(recorder)?,
            bounded: Vec::new(),
        })
    }

    /// Digests of the rows of `recorder` that calculator replays depend on: its GL entries and
    /// register movements, by source. Its information records are left out: writing them makes no
    /// key dirty (they do not trigger calculators), and the `after` hook of its type rewrites them
    /// only after the calculators have run.
    fn movement_digests(&self, recorder: &Id) -> Result<BTreeMap<String, String>> {
        let mut digests = super::digest::recorder_digests(self.conn(), recorder)?;
        digests.remove(super::digest::INFO_SOURCE);
        Ok(digests)
    }

    fn costing_requests_of(&self, recorder: &Id) -> Result<Vec<(Id, Moment, CostingRequest)>> {
        Ok(self
            .recorder_costing_requests(recorder)?
            .into_iter()
            .map(|r| (r.org, r.moment, r.request))
            .collect())
    }

    /// Once the calculators are done and no key is dirty, compares every recorder under the cutoff
    /// with its saved rows and forgets it. If a recorder's rows differ, the keys it bounded become
    /// dirty again, without a bound, for the calculators that replayed them bounded. Returns `true`
    /// if some key is dirty again (the calculators run once more).
    pub(crate) fn verify_cutoffs(&mut self) -> Result<bool> {
        let cutoffs = std::mem::take(&mut self.cutoff);
        let mut again = false;
        for (recorder, before) in cutoffs.0 {
            if before.bounded.is_empty() {
                continue;
            }
            let same = self.movement_digests(&recorder)? == before.digests
                && self.costing_requests_of(&recorder)? == before.requests;
            if same {
                continue;
            }
            for b in before.bounded {
                again = true;
                self.mark_dirty(DirtyEntry {
                    register: b.key.register,
                    org: b.org,
                    dims: b.key.dims,
                    moment: b.moment,
                    part: super::source::MovementSource::PRIMARY.to_string(),
                    // Delivered to the calculator regardless of what wrote the rows.
                    by_engine: true,
                    for_calculator: Some(b.calculator),
                    recorder: None,
                });
            }
        }
        Ok(again)
    }
}
