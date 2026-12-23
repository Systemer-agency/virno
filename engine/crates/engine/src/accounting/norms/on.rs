//! A norm read on a date as a dated fact, [`NormOn<T>`]: the value in force with the date it was
//! read on and the start of its version ([`kernel::OnDate`]), or the gap «норму на дату не задано»
//! / «норма на дату не діє» as a variant rather than an error.
//!
//! Posting a document needs the value: without it the document is not posted, and the accountant
//! sees «Норму «…» на … не задано» ([`NormOn::required`], the reading of [`Norm::on`]). A rule of
//! the books judges the database as it is, so a gap in the norms is a finding of the rule, not a
//! stop of the check (otherwise one advance of 2010 without the report deadline stops
//! `integrity.start` with −32603). So a rule reads a norm only through the check
//! ([`crate::platform::integrity::CheckCtx::norm`]), gets a `NormOn<T>` and must handle the gap:
//! `NormOn` has no `Deref` and is not a `Result`, so `?` on it does not compile, and the check
//! itself records every gap it handed out as the finding Т11 «норму … на … не задано» of the rule.
//!
//! ```
//! use engine::norms::{NormGap, NormOn};
//! fn days(n: NormOn<u32>) -> Option<u32> {
//!     match n {
//!         NormOn::InForce(v) => Some(v.into_value()),
//!         NormOn::Unset(_) | NormOn::NotInForce(_) => None,
//!     }
//! }
//! # let _ = days;
//! ```
//!
//! What does not compile: passing the gap up with `?` as if it were an error:
//!
//! ```compile_fail,E0277
//! use engine::norms::NormOn;
//! fn days(n: NormOn<u32>) -> engine::Result<u32> {
//!     Ok(n?.into_value())
//! }
//! ```
//!
//! ```compile_fail,E0614
//! use engine::norms::NormOn;
//! fn days(n: NormOn<u32>) -> u32 {
//!     *n
//! }
//! ```
//!
//! A shared reader of several norms (the payroll rates, the VAT deadlines) is written once over a
//! [`NormSource`] with [`gather`]: posting reads it with [`NormOn::required`], a rule reads it
//! through the check, which records the gap.

use kernel::{Date, Id, OnDate, Timeline};

use super::keys::{Norm, NotInForce, Unset};
use crate::error::{Error, Result};
use crate::platform::document::posting::PostingReads;

mod sealed {
    pub trait Sealed {}
    impl Sealed for super::Unset {}
    impl Sealed for super::NotInForce {}
}

/// What it means for a [`Norm`] to have no version on a date: [`Unset`] is «не задано» (a gap in
/// the data), [`NotInForce`] is «не діє» (the norm did not exist then, so the code takes another
/// branch). Sealed: there is no third meaning.
pub trait Absence: sealed::Sealed {
    #[doc(hidden)]
    const NOT_IN_FORCE: bool;
}

impl Absence for Unset {
    const NOT_IN_FORCE: bool = false;
}

impl Absence for NotInForce {
    const NOT_IN_FORCE: bool = true;
}

/// A norm without a version on a date (declared by the platform: the check records the gaps).
pub use crate::platform::ledger::norms::NormGap;

/// A norm read on a date. See the module documentation.
#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NormOn<T> {
    /// The version in force: the value with the date it was read on and the start of the version.
    InForce(OnDate<T>),
    /// A norm of the kind «не задано» has no version on the date: the data are incomplete.
    Unset(NormGap),
    /// A norm of the kind «не діє» has no version on the date: it did not exist then.
    NotInForce(NormGap),
}

impl<T> NormOn<T> {
    /// The value of the version in force since `since` (not after `date`). This is the only place
    /// that creates the dated value of a norm, from a timeline with that one version.
    fn in_force(since: Date, date: Date, value: T) -> Result<Self> {
        Timeline::new([(since, value)])
            .map_err(|e| Error::internal(format!("версія норми з {since}: {e}")))?
            .into_on(date)
            .map(NormOn::InForce)
            .ok_or_else(|| Error::internal(format!("версія норми з {since} не діє на {date}")))
    }

    /// The value for posting a document, which cannot proceed without it: a gap is the business
    /// error «Норму «…» на … не задано» with the name of the norm (the text of
    /// `ReadCtx::norm_str`). Not for the rules of the books (`rule-norm-reads`): a rule records the
    /// gap as a finding.
    pub fn required(self) -> Result<OnDate<T>> {
        match self {
            NormOn::InForce(v) => Ok(v),
            NormOn::Unset(g) | NormOn::NotInForce(g) => Err(
                crate::platform::ledger::norms::not_set_named(g.label, g.code, g.date),
            ),
        }
    }

    /// The value in force, `None` for either gap; a gap read through the check is already its
    /// finding. Use `match` when «не діє» means something else than «не задано».
    #[must_use]
    pub fn in_force_value(self) -> Option<T> {
        match self {
            NormOn::InForce(v) => Some(v.into_value()),
            NormOn::Unset(_) | NormOn::NotInForce(_) => None,
        }
    }

    /// Returns the value, or the gap as a reading of a different value, so a calculation that needs
    /// the norm can return early:
    /// `let v = match n.split() { Ok(v) => v, Err(gap) => return Ok(gap) };`.
    pub fn split<U>(self) -> std::result::Result<OnDate<T>, NormOn<U>> {
        match self {
            NormOn::InForce(v) => Ok(v),
            NormOn::Unset(g) => Err(NormOn::Unset(g)),
            NormOn::NotInForce(g) => Err(NormOn::NotInForce(g)),
        }
    }

    /// The gap of a «не задано» norm.
    #[must_use]
    pub fn unset(&self) -> Option<NormGap> {
        match self {
            NormOn::Unset(g) => Some(*g),
            NormOn::InForce(_) | NormOn::NotInForce(_) => None,
        }
    }

    /// Maps the value to a part of it, keeping the date.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> NormOn<U> {
        match self {
            NormOn::InForce(v) => NormOn::InForce(v.map(f)),
            NormOn::Unset(g) => NormOn::Unset(g),
            NormOn::NotInForce(g) => NormOn::NotInForce(g),
        }
    }
}

impl<T, A: Absence> Norm<T, A> {
    /// The norm on `date` as a dated fact ([`NormOn`]): the value of the version in force, or the
    /// gap. It fails only on a database error (a failed read) or on a version whose type does not
    /// match the key. A rule of the books reads through the check ([`NormSource`] of `CheckCtx`),
    /// which records the gap as its finding.
    pub fn dated<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<NormOn<T>> {
        match self.version(ctx, date)? {
            Some((value, version)) => NormOn::in_force(version.valid_from, date, value),
            None => {
                let def = self.def();
                let gap = NormGap {
                    code: def.code,
                    label: def.label,
                    date,
                };
                Ok(if A::NOT_IN_FORCE {
                    NormOn::NotInForce(gap)
                } else {
                    NormOn::Unset(gap)
                })
            }
        }
    }
}

/// Where a reading gets its norms: from any reads of the posting (the caller handles the gap) or
/// from a rule check over the books (the gap is also recorded as a finding of the running rule). A
/// reader of several norms shared by the posting and the rules is written once over a `NormSource`
/// ([`gather`]).
pub trait NormSource {
    /// The norm `key` on `date`, needed by `document` (`None` means the recorder or the
    /// organization being judged): the check records a gap against that document.
    fn norm_for<T, A: Absence>(
        &self,
        key: Norm<T, A>,
        date: Date,
        document: Option<Id>,
    ) -> Result<NormOn<T>>;

    /// The other reads of the source (a catalog item, a record by its key). They are bounded,
    /// because a norm reader is shared by the posting, the rules and the form.
    fn reads(&self) -> &dyn crate::posting::BoundedReads;

    /// Reports a gap the reader found itself (in a choice or a list of norms, which are not a
    /// [`Norm`]). The check records it as the finding Т11 of the rule; other sources do nothing.
    fn note_gap(&self, _gap: NormGap, _document: Option<Id>) {}

    /// The norm `key` on `date` ([`Norm::dated`]).
    fn norm_on<T, A: Absence>(&self, key: Norm<T, A>, date: Date) -> Result<NormOn<T>> {
        self.norm_for(key, date, None)
    }

    /// The same source, reading for the needs of `document` (an advance judged by a rule of the
    /// organization): a gap the check hits is a finding about that document.
    fn about(&self, document: Id) -> About<'_, Self> {
        About {
            src: self,
            document,
        }
    }
}

impl<C: crate::posting::BoundedReads> NormSource for C {
    fn norm_for<T, A: Absence>(
        &self,
        key: Norm<T, A>,
        date: Date,
        _: Option<Id>,
    ) -> Result<NormOn<T>> {
        key.dated(self, date)
    }

    fn reads(&self) -> &dyn crate::posting::BoundedReads {
        self
    }
}

impl NormSource for dyn PostingReads + '_ {
    fn norm_for<T, A: Absence>(
        &self,
        key: Norm<T, A>,
        date: Date,
        _: Option<Id>,
    ) -> Result<NormOn<T>> {
        key.dated(self, date)
    }

    fn reads(&self) -> &dyn crate::posting::BoundedReads {
        self
    }
}

impl NormSource for dyn crate::posting::BoundedReads + '_ {
    fn norm_for<T, A: Absence>(
        &self,
        key: Norm<T, A>,
        date: Date,
        _: Option<Id>,
    ) -> Result<NormOn<T>> {
        key.dated(self, date)
    }

    fn reads(&self) -> &dyn crate::posting::BoundedReads {
        self
    }
}

/// A norm source for the needs of one document ([`NormSource::about`]).
pub struct About<'s, S: NormSource + ?Sized> {
    src: &'s S,
    document: Id,
}

impl<S: NormSource + ?Sized> NormSource for About<'_, S> {
    fn norm_for<T, A: Absence>(
        &self,
        key: Norm<T, A>,
        date: Date,
        _: Option<Id>,
    ) -> Result<NormOn<T>> {
        self.src.norm_for(key, date, Some(self.document))
    }

    fn reads(&self) -> &dyn crate::posting::BoundedReads {
        self.src.reads()
    }

    fn note_gap(&self, gap: NormGap, _: Option<Id>) {
        self.src.note_gap(gap, Some(self.document));
    }
}

/// Why [`gather`] stopped: a norm gap or a database error.
#[derive(Debug)]
pub enum Halt {
    Unset(NormGap),
    NotInForce(NormGap),
    Failed(Error),
}

impl From<Error> for Halt {
    fn from(e: Error) -> Self {
        Halt::Failed(e)
    }
}

/// The norms read by one [`gather`]: on one date, from one source.
pub struct Gather<'s, S: NormSource + ?Sized> {
    src: &'s S,
    date: Date,
    /// The latest start of the versions read.
    since: Option<Date>,
}

impl<'s, S: NormSource + ?Sized> Gather<'s, S> {
    /// The date of the reading.
    #[must_use]
    pub fn date(&self) -> Date {
        self.date
    }

    /// The other reads of the source (for the whole reading: a reference to them does not hold
    /// the gather).
    pub fn reads(&self) -> &'s dyn crate::posting::BoundedReads {
        self.src.reads()
    }

    /// A version read on the date of the reading means the value starts no earlier than that
    /// version does. A norm read on another date (the start of a regime, the day of a breach) is
    /// only a part of the value, not a version in force on the value's date.
    fn note(&mut self, v: &OnDate<impl Sized>) {
        if v.date() != self.date {
            return;
        }
        // `None` < `Some`: the latest start of the versions read
        self.since = self.since.max(Some(v.in_force_since()));
    }

    /// A norm of the kind «не задано» on the date of the reading; its gap stops the reading.
    pub fn get<T>(&mut self, key: Norm<T, Unset>) -> std::result::Result<T, Halt> {
        self.get_on(key, self.date)
    }

    /// A norm of the kind «не задано» on another date (the minimum wage on 1 January of the year);
    /// its gap stops the reading.
    pub fn get_on<T>(&mut self, key: Norm<T, Unset>, date: Date) -> std::result::Result<T, Halt> {
        match self.src.norm_on(key, date)? {
            NormOn::InForce(v) => {
                self.note(&v);
                Ok(v.into_value())
            }
            NormOn::Unset(g) => Err(Halt::Unset(g)),
            NormOn::NotInForce(g) => Err(Halt::NotInForce(g)),
        }
    }

    /// The gap of a norm the reading found itself (`code`, `label` of its description) on
    /// `date`: noted by the source (the check records the finding Т11) and the end of the reading.
    pub fn unset(&mut self, code: &'static str, label: &'static str, date: Date) -> Halt {
        let gap = NormGap { code, label, date };
        self.src.note_gap(gap, None);
        Halt::Unset(gap)
    }

    /// A «не діє» norm on the date of the reading; `None` means it does not apply.
    pub fn maybe<T>(&mut self, key: Norm<T, NotInForce>) -> std::result::Result<Option<T>, Halt> {
        self.maybe_on(key, self.date)
    }

    /// A «не діє» norm on another date; `None` means it does not apply.
    pub fn maybe_on<T>(
        &mut self,
        key: Norm<T, NotInForce>,
        date: Date,
    ) -> std::result::Result<Option<T>, Halt> {
        match self.src.norm_on(key, date)? {
            NormOn::InForce(v) => {
                self.note(&v);
                Ok(Some(v.into_value()))
            }
            NormOn::Unset(_) | NormOn::NotInForce(_) => Ok(None),
        }
    }
}

/// Builds a value from several norms on `date` (the rates of a payroll, the terms of VAT): `f`
/// reads them with [`Gather::get`] and `?`. The first gap becomes the gap of the value; otherwise
/// the value is in force since the latest start among the versions read.
pub fn gather<S: NormSource + ?Sized, T>(
    src: &S,
    date: Date,
    f: impl FnOnce(&mut Gather<'_, S>) -> std::result::Result<T, Halt>,
) -> Result<NormOn<T>> {
    let mut g = Gather {
        src,
        date,
        since: None,
    };
    match f(&mut g) {
        // saturate: if no version was read on the date itself (only norms of other dates, or none),
        // the value is created on that date and starts there, which is the documented start of a
        // gathered value
        Ok(value) => NormOn::in_force(g.since.unwrap_or(date), date, value),
        Err(Halt::Unset(gap)) => Ok(NormOn::Unset(gap)),
        Err(Halt::NotInForce(gap)) => Ok(NormOn::NotInForce(gap)),
        Err(Halt::Failed(e)) => Err(e),
    }
}

/// The norms that a rule of the books reads through the check. The platform keeps the reads and
/// gaps of the running rule (`CheckCtx::note_norm`) and turns the gaps into the findings Т11 of the
/// rule; the norms themselves belong to accounting.
impl crate::platform::integrity::CheckCtx<'_> {
    /// The norm `key` on `date` for a rule of the books: the value in force, or the gap, which the
    /// check records as the finding Т11 of the rule (about the recorder for a document rule, about
    /// the organization for a state rule). See `platform::integrity::norms`.
    pub fn norm<T, A: Absence>(&self, key: Norm<T, A>, date: Date) -> Result<NormOn<T>> {
        self.read_norm(key, date, None)
    }

    fn read_norm<T, A: Absence>(
        &self,
        key: Norm<T, A>,
        date: Date,
        document: Option<Id>,
    ) -> Result<NormOn<T>> {
        let read = key.dated(&self.read, date)?;
        let gap = match &read {
            NormOn::Unset(gap) => Some((*gap, document)),
            NormOn::InForce(_) | NormOn::NotInForce(_) => None,
        };
        self.note_norm(key.code(), gap);
        Ok(read)
    }
}

impl NormSource for crate::platform::integrity::CheckCtx<'_> {
    fn norm_for<T, A: Absence>(
        &self,
        key: Norm<T, A>,
        date: Date,
        document: Option<Id>,
    ) -> Result<NormOn<T>> {
        self.read_norm(key, date, document)
    }

    fn reads(&self) -> &dyn crate::posting::BoundedReads {
        &self.read
    }

    fn note_gap(&self, gap: NormGap, document: Option<Id>) {
        self.note_norm(gap.code, Some((gap, document)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn the_gap_text_names_the_norm_and_the_date() {
        let g = NormGap {
            code: "cash.accountable_report_banking_days",
            label: "Строк звіту про використання коштів, банківських днів",
            date: d("2010-11-17"),
        };
        assert_eq!(
            g.text(),
            "Норму «Строк звіту про використання коштів, банківських днів» на 17.11.2010 не \
             задано: додайте її версію в «Нормах законодавства»"
        );
        let n: NormOn<u32> = NormOn::Unset(g);
        assert_eq!(n.unset(), Some(g));
        let err = n.clone().required().unwrap_err().to_string();
        assert!(err.starts_with("Норму «Строк звіту"), "{err}");
        assert_eq!(n.map(|x| x + 1).in_force_value(), None);
    }

    #[test]
    fn a_value_in_force_keeps_its_dates() {
        let n = NormOn::in_force(d("2015-01-01"), d("2026-03-05"), 5u32).unwrap();
        let v = n.clone().required().unwrap();
        assert_eq!(
            (v.date(), v.in_force_since(), *v.value()),
            (d("2026-03-05"), d("2015-01-01"), 5)
        );
        assert_eq!(n.in_force_value(), Some(5));
        assert!(NormOn::in_force(d("2026-04-01"), d("2026-03-05"), 1).is_err());
    }
}

#[cfg(test)]
mod check_tests {
    use crate::accounting::norms::keys::MIN_WAGE;
    use crate::platform::integrity::{CheckCtx, InvariantKind, RuleMeta};
    use crate::platform::ledger::norms::GapWatch;
    use crate::testing::{TestApp, date};

    /// Before the first version of the minimum wage (its history starts on 01.01.2011) the norm is
    /// «не задано». Read through the check, this is a variant; read by a calculation of the
    /// posting, it is the error that the watch of the run notes. Both make one finding Т11 of the
    /// rule, and the next run starts without them.
    #[test]
    fn a_gap_through_the_check_or_through_a_calculation_is_one_finding_of_the_rule() {
        let t = TestApp::builder().build();
        t.read(|read| {
            let ctx = CheckCtx::new(*read)?;
            let d = date("2010-06-01");
            let meta = RuleMeta::new("test.gaps", "Тест", InvariantKind::State)
                .reads_norms(&[MIN_WAGE.code()]);
            let watch = GapWatch::open();
            assert!(ctx.norm(MIN_WAGE, d)?.unset().is_some());
            let err = MIN_WAGE.on(&ctx.read, d).unwrap_err().to_string();
            assert!(err.contains("не задано"), "{err}");
            let found = ctx.take_norm_gaps(&meta, watch.take())?;
            assert_eq!(found.len(), 1, "{found:?}");
            assert!(
                found[0].message.contains("на 01.06.2010 не задано"),
                "{}",
                found[0].message
            );
            assert_eq!(found[0].at, Some(d));
            // A calculation alone gives the same finding.
            let _ = MIN_WAGE.on(&ctx.read, d);
            assert_eq!(ctx.take_norm_gaps(&meta, watch.take())?.len(), 1);
            assert!(ctx.take_norm_gaps(&meta, watch.take())?.is_empty());
            // A value in force is no finding.
            assert!(
                ctx.norm(MIN_WAGE, date("2026-06-01"))?
                    .in_force_value()
                    .is_some()
            );
            assert!(ctx.take_norm_gaps(&meta, watch.take())?.is_empty());
            // Reading a norm the rule did not declare is rejected (debug builds).
            let other = RuleMeta::new("test.other", "Тест", InvariantKind::State);
            let _ = ctx.norm(MIN_WAGE, d)?;
            assert!(ctx.take_norm_gaps(&other, watch.take()).is_err());
            Ok(())
        });
    }

    /// A rejection is noted only by the watch that is open when it happens, the innermost one: a
    /// rejection outside a rule run is not noted anywhere, and one inside a nested run belongs to
    /// that run.
    #[test]
    fn a_refusal_is_noted_by_the_watch_of_its_run_only() {
        let t = TestApp::builder().build();
        t.read(|read| {
            let d = date("2010-06-01");
            assert!(MIN_WAGE.on(read, d).is_err());
            let outer = GapWatch::open();
            {
                let inner = GapWatch::open();
                let _ = MIN_WAGE.on(read, d);
                assert_eq!(inner.take().len(), 1);
            }
            assert!(outer.take().is_empty());
            let _ = MIN_WAGE.on(read, d);
            assert_eq!(outer.take().len(), 1);
            Ok(())
        });
    }
}
