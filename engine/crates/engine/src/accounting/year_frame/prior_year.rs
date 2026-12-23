//! The figures of the previous year with their source: the state at the beginning of the year (form
//! № 1 «на початок звітного року» = the end of the previous year) and the figures «за аналогічний
//! період попереднього року».
//!
//! The provider is mod-statements (`PriorYear`). It takes a figure from the books when the previous
//! year is wholly in the program (the [`YearFrame`] of that year covers it), otherwise from the
//! comparatives of a filed statement, or the figure is entered by hand; each comes with its source
//! ([`kernel::PriorYearSource`]: `LEDGER | COMPARATIVES | ENTERED`). A figure that the program does
//! not know is `None`, never a silent zero.
//!
//! A consumer (the category of the enterprise, the profit tax, the reports of Дія Сіті) gets a
//! [`PriorYearFigure`] only from [`figure`]: the witness has no public constructor, so a step that
//! «looks the previous year up itself» does not get the type it needs.

use kernel::{Amount, PriorYearSource, Sourced};

use super::YearFrame;
use crate::error::Result;
use crate::posting::PostingReads;

/// Which figure of the previous year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PriorColumn {
    /// The state at the beginning of the frame's year: form № 1 at the end of the previous year
    /// (column 3 «На початок звітного року»).
    YearStart,
    /// The turnovers of the previous year for the same period as the current one (form № 2,
    /// column 4 «За аналогічний період попереднього року»).
    PreviousYear,
}

/// The port for the figures of the previous year (`Optional`; mod-statements provides it).
#[engine_macros::scoped]
pub trait PriorYear: Send + Sync {
    /// The previous year's figure of line `line` of the statement form `form` (`"1"`, `"2"`,
    /// `"1-м"`, …) for `frame`, `column`, up to `to` (the period end of the current form; for
    /// [`PriorColumn::YearStart`], the year of the frame). `None` if the program does not know it:
    /// the previous year is not in the books, and no comparatives were entered.
    fn figure(
        &self,
        ctx: &dyn PostingReads,
        frame: &YearFrame,
        form: &str,
        column: PriorColumn,
        line: &str,
        to: chrono::NaiveDate,
    ) -> Result<Option<Sourced<Amount>>>;
}

mod witness {
    use kernel::{Amount, PriorYearSource, Sourced};

    /// A figure of the previous year as the port [`super::PriorYear`] gave it, with its value and
    /// source. Only [`super::figure`] creates it.
    #[must_use]
    #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
    #[repr(transparent)]
    pub struct PriorYearFigure(Sourced<Amount>);

    impl PriorYearFigure {
        pub(super) fn of_port(figure: Sourced<Amount>) -> PriorYearFigure {
            PriorYearFigure(figure)
        }

        /// A figure for the tests of the consumers.
        #[cfg(any(test, feature = "test-stubs"))]
        pub fn for_test(figure: Sourced<Amount>) -> PriorYearFigure {
            PriorYearFigure(figure)
        }

        pub fn amount(&self) -> Amount {
            *self.0.value()
        }

        pub fn source(&self) -> PriorYearSource {
            self.0.source()
        }
    }
}

pub use witness::PriorYearFigure;

/// The previous year's figure of line `line` of form `form` for `frame` (see
/// [`PriorYear::figure`]); `None` if the program does not know it or no module provides the port.
pub fn figure(
    ctx: &dyn PostingReads,
    frame: &YearFrame,
    form: &str,
    column: PriorColumn,
    line: &str,
    to: chrono::NaiveDate,
) -> Result<Option<PriorYearFigure>> {
    let Some(port) = ctx.port::<dyn PriorYear>() else {
        return Ok(None);
    };
    Ok(port
        .figure(ctx, frame, form, column, line, to)?
        .map(PriorYearFigure::of_port))
}

/// A figure's source, worded for a message to the accountant («з обліку», «з порівняльних
/// показників», «введено вручну»).
pub fn source_label(source: PriorYearSource) -> &'static str {
    match source {
        PriorYearSource::Ledger => "з обліку",
        PriorYearSource::Comparatives => "з порівняльних показників",
        PriorYearSource::Entered => "введено вручну",
    }
}
