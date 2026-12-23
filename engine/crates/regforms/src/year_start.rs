//! Forms «з початку року» (annual, or cumulative from 1 January: half-year, nine months and the
//! first quarter of such a form) in a year whose books started in the program after 1 January (the
//! frame of the year [`YearFrame`] belongs to the engine).
//!
//! Such a form cannot be registered without deciding how it handles that year. The period kinds of
//! a form within a year are [`InYear`] ([`FormPackage::periods`]); a year or a cumulative period is
//! accepted only with a rule [`FromYearStart`] ([`FormPackage::from_year_start`]), whose
//! [`FromYearStart::pre_start`] has no default. So an annual form that does not say «облік не з 1
//! січня» does not compile:
//!
//! ```compile_fail
//! use regforms::{FormPackage, InYear};
//! let _ = FormPackage::new("J0100130").periods(&[InYear::Year]); // no such kind within a year
//! ```
//!
//! ```compile_fail
//! use regforms::{FormPackage, TaxPeriodKind};
//! // a year only with the rule
//! let _ = FormPackage::new("J0100130").periods(&[TaxPeriodKind::Year]);
//! ```
//!
//! The decision [`PreStart::Include`]: the form takes the whole year (the «до початку обліку» data
//! through the year frame, the introductory documents of its module, or the form does not come from
//! book turnovers at all). [`PreStart::Warn`]: it shows only the months in the program, and the
//! package says so, with the period it covers ([`FromYearStart::notice`],
//! `regforms.months_before_start_missing`).

use std::sync::Arc;

use engine::notice::Notice;
use engine::year_frame::{PreStart, YearFrame};
use engine::{ReadCtx, Result};
use kernel::TaxPeriodKind;

use crate::package::{FillRequest, FormPackage};
use crate::rules::RegformsNotice;

/// A kind of reporting period within a year: a form for a month or for a non-cumulative quarter. A
/// year, a half-year and nine months are given with a rule ([`FormPackage::from_year_start`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InYear {
    Month,
    Quarter,
}

impl From<InYear> for TaxPeriodKind {
    fn from(k: InYear) -> Self {
        match k {
            InYear::Month => TaxPeriodKind::Month,
            InYear::Quarter => TaxPeriodKind::Quarter,
        }
    }
}

/// Whether periods of `kind` are counted from 1 January: such kinds are accepted only with
/// [`FormPackage::from_year_start`].
pub fn from_year_start(kind: TaxPeriodKind) -> bool {
    matches!(
        kind,
        TaxPeriodKind::Year | TaxPeriodKind::HalfYear | TaxPeriodKind::NineMonths
    )
}

/// How an annual form handles a year whose books started after 1 January.
pub trait FromYearStart: Send + Sync + 'static {
    /// The form's decision (there is no default: the author of the form decides).
    fn pre_start(&self, frame: &YearFrame) -> PreStart;

    /// The package notice of [`PreStart::Warn`] for the request `req` in the year `frame`: by
    /// default the program's standard text ([`warning_text`],
    /// `regforms.months_before_start_missing`). `Ok(None)` if the form's fill states it itself, in
    /// the words of its official form (the financial statements name the package's statements of
    /// turnovers, mod-statements `mid_year.rs`).
    fn notice(
        &self,
        _ctx: &ReadCtx<'_>,
        frame: &YearFrame,
        req: &FillRequest,
        title: &str,
    ) -> Result<Option<Notice>> {
        Ok(warning_text(frame, req, title)
            .map(|t| Notice::new(RegformsNotice::MonthsBeforeStartMissing, t)))
    }
}

/// A decision that is the same every year: the form takes the whole year (`Include`) or warns
/// (`Warn`).
impl FromYearStart for PreStart {
    fn pre_start(&self, _frame: &YearFrame) -> PreStart {
        *self
    }
}

/// [`PreStart::Warn`] where the form's fill gives the warning itself.
#[derive(Debug, Clone, Copy)]
pub struct WarnedByFill;

impl FromYearStart for WarnedByFill {
    fn pre_start(&self, _frame: &YearFrame) -> PreStart {
        PreStart::Warn
    }

    fn notice(
        &self,
        _ctx: &ReadCtx<'_>,
        _frame: &YearFrame,
        _req: &FillRequest,
        _title: &str,
    ) -> Result<Option<Notice>> {
        Ok(None)
    }
}

/// A package's year-start rule ([`FormPackage::from_year_start`]).
#[derive(Clone)]
pub struct YearStartRule(pub Arc<dyn FromYearStart>);

impl std::fmt::Debug for YearStartRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("YearStartRule(..)")
    }
}

/// The program's standard warning for an annual form that shows only the months in the program;
/// `None` if the books cover the period from 1 January (or start after it ends).
pub fn warning_text(frame: &YearFrame, req: &FillRequest, title: &str) -> Option<String> {
    let (from, before) = frame.pre_start_range()?;
    let end = req.period.last_day();
    let start = frame.books_from();
    if end < start || frame.year() != req.period.year_of() {
        return None;
    }
    Some(format!(
        "Облік у програмі ведеться з {start}: форма «{title}» за {period} складається з початку року, а показників з {from} до {before} програма не має — форма показує лише {start}–{end}. Якщо підприємство працювало до {start}, перед поданням доповніть показники даними попередньої облікової програми",
        start = kernel::format_date_ua(start),
        end = kernel::format_date_ua(end),
        from = kernel::format_date_ua(from),
        before = kernel::format_date_ua(before),
        period = req.period.label(),
    ))
}

/// The notice of the package `pkg` for `req` if its rule decides [`PreStart::Warn`] for the year of
/// the request. `None` for a form within a year, when the books cover the whole year or the form
/// takes it whole, or when the fill gives the warning itself.
pub fn notice(ctx: &ReadCtx<'_>, pkg: &FormPackage, req: &FillRequest) -> Result<Option<Notice>> {
    let Some(rule) = &pkg.year_start else {
        return Ok(None);
    };
    if !from_year_start(req.period.kind()) && !pkg.cumulative() {
        return Ok(None);
    }
    let frame = YearFrame::of_date(ctx, &req.org, req.period.last_day())?;
    if !frame.mid_year() {
        return Ok(None);
    }
    match rule.0.pre_start(&frame) {
        PreStart::Include => Ok(None),
        PreStart::Warn => rule.0.notice(ctx, &frame, req, &pkg.title),
    }
}
