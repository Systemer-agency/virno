//! Typed keys of the norms of the legislation: a parameter is a constant [`Norm<T>`] that knows its
//! code, its description and the type of its value, so the value is read as that type (the minimum
//! wage as an [`Amount`], the rate of ЄСВ as a [`Percent`], the limit of a deduction as a [`Share`]
//! of the wages, the maximum base of ЄСВ as a [`Multiple`] of the minimum wage, a term in
//! [`Days`]), and no code is typed as a string:
//!
//! ```
//! # fn f(ctx: &engine::ReadCtx<'_>, date: kernel::Date) -> engine::Result<()> {
//! use engine::norms::keys as norms;
//! let mw: kernel::Amount = norms::MIN_WAGE.on(ctx, date)?;
//! // a norm the law did not know before some date is read as `Option` («не діє»)
//! let esv: Option<kernel::Percent> = norms::ESV_RATE.on(ctx, date)?;
//! let base = norms::ESV_MAX_BASE_MULT.on(ctx, date)?.map(|m| m.of(mw, kernel::Rounding::Kopeck));
//! # let _ = (esv, base); Ok(()) }
//! ```
//!
//! The values remain data with a date of effect (`pri_core_norm_versions`): only the key and the
//! type of the value are typed. The error texts are those of `ReadCtx::norm` / `norm_str`: «Норму
//! «…» на … не задано» for a value not set on the date, and an internal error naming the code and
//! the value for a value that is not of the type. A constructor checks the kind of the description
//! against the type of the value in a `const` (an `Amount` of a parameter of the kind `DECIMAL`
//! does not compile).

use std::marker::PhantomData;

use kernel::{Amount, CurAmount, Currency, Date, Days, Exact, FxRate, Hours, Percent};
use kernel::{PerDay, PerHour, Period, Rounding, Share};

use crate::error::{Error, Result};
use crate::platform::document::posting::reads_of;
use crate::platform::ledger::norms::{
    NormColumn, NormDef, NormForm, NormGroup, NormKind, NormUnit, NormVariant, NormVersion,
    SeriesPoint, parse_decimal,
};

/// A multiple of a base amount: «кількість мінімальних зарплат» (the maximum ЄСВ base is 15 minimum
/// wages, the income limit of single tax group 2 is 834). Not a percent and not a share:
/// `Amount × Multiple` is an amount only with a named rounding ([`Multiple::of`]).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[repr(transparent)]
pub struct Multiple(Exact);

impl Multiple {
    /// The multiple as an exact number (`15`, `2.5`).
    pub fn exact(self) -> Exact {
        self.0
    }

    /// `base × self`, rounded by `rule`.
    pub fn of(self, base: Amount, rule: Rounding) -> Amount {
        (base.exact() * self.0).round(rule)
    }
}

/// What a date without a version of a [`Norm`] means when the norm is read: «не задано», so reading
/// is an error that names the norm and the date.
pub enum Unset {}

/// What a date without a version of a [`Norm`] means when the norm is read: «норма не діє», so
/// reading gives `None`, a branch the code handles ([`Norm::or_not_in_force`]).
pub enum NotInForce {}

/// A norm of the legislation of the form «значення» with the type of its value: its description
/// ([`NormDef`] of `norms.list`) and how its text is read. `A` says what a date without a version
/// means: [`Unset`] (the default: reading is an error) or [`NotInForce`] (reading gives an
/// `Option`, and the code handles both branches).
///
/// A module declares its own norms the same way the engine declares those of Ukrainian law: a
/// `const` built by the constructor of the type of the value ([`Norm::days`], [`Norm::amount`],
/// [`Norm::percent`], …) over a [`def`], which gives the unit, with its description registered
/// through [`crate::ModuleBuilder::norms`] (`m.norms(&[ANNUAL_LEAVE_DAYS.def()])`). A code declared
/// twice (by the engine and a module, or by two modules) is D02, an error of `App::build`. The
/// constructor checks the kind of the description against the type of the value; in a `const` the
/// check runs at compile time, so declare a key as a `const`:
///
/// ```
/// use engine::norms::{NormGroup, NormKind};
/// use engine::norms::keys::{Norm, def};
///
/// /// Щорічна основна відпустка, календарних днів (ч. 1 ст. 6 Закону «Про відпустки»).
/// const ANNUAL_LEAVE_DAYS: Norm<kernel::Days> = Norm::days(
///     def("hr.annual_leave_days", "Щорічна основна відпустка, календарних днів", NormKind::Integer, None)
///         .group(NormGroup::Payroll),
/// );
/// # fn f(ctx: &engine::ReadCtx<'_>, date: kernel::Date) -> engine::Result<kernel::Days> {
/// ANNUAL_LEAVE_DAYS.on(ctx, date)
/// # }
/// ```
///
/// ```compile_fail
/// use engine::norms::NormKind;
/// use engine::norms::keys::{Norm, def};
///
/// // an amount of a parameter of the kind INTEGER: the evaluation of the key fails in `kind_is`
/// const FEE: Norm<kernel::Amount> = Norm::amount(def("fee", "Збір", NormKind::Integer, None));
/// # fn main() { let _ = FEE.code(); }
/// ```
///
/// A norm that did not exist before a certain law is read as `Option`: the code cannot take its
/// value without the «не діє» branch.
///
/// ```compile_fail
/// use engine::norms::NormKind;
/// use engine::norms::keys::{Norm, def};
///
/// const VOD_HOURS: engine::norms::keys::Norm<kernel::Hours, engine::norms::keys::NotInForce> =
///     Norm::hours(def("vod_hours", "Давність е-ВОД, годин", NormKind::Integer, None)).or_not_in_force();
/// fn f(ctx: &engine::ReadCtx<'_>, date: kernel::Date) -> engine::Result<kernel::Hours> {
///     VOD_HOURS.on(ctx, date) // Option<Hours>, not Hours
/// }
/// # fn main() {}
/// ```
pub struct Norm<T, A = Unset> {
    def: NormDef,
    read: fn(&str) -> Option<T>,
    kind: PhantomData<fn() -> (T, A)>,
}

impl<T, A> Clone for Norm<T, A> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T, A> Copy for Norm<T, A> {}
impl<T, A> std::fmt::Debug for Norm<T, A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Norm({})", self.def.code)
    }
}

/// The description of a norm (`norms.list`): its code, its label, the kind of the text of its
/// versions and the maximum number of their decimal places. The group and what a date without a
/// version means are added to it ([`NormDef::group`], [`NormDef::not_in_force_without_version`]);
/// the constructor of its key ([`Norm`]) adds the form and the unit.
pub const fn def(
    code: &'static str,
    label: &'static str,
    kind: NormKind,
    scale: Option<u32>,
) -> NormDef {
    NormDef::new(code, label, kind, scale)
}

/// A value as `ReadCtx::norm` reads it: trimmed and parsed as its type (`None` if it is not a value
/// of the type, which is the internal error of the key).
fn parsed<T: std::str::FromStr>(text: &str) -> Option<T> {
    // saturate: a norm text that does not parse is no value (the norm names its error)
    text.trim().parse().ok()
}

/// A number as `ReadCtx::norm` reads it: trimmed, with a dot.
fn number(text: &str) -> Option<Exact> {
    parsed(text).map(Exact::new)
}

/// A number of the monthly series as `ReadCtx::norm_month` reads it (a dot or a comma).
fn series_number(text: &str) -> Option<Exact> {
    parse_decimal(text).map(Exact::new)
}

/// Stops the evaluation of a `const` key whose description does not match the kind of its value
/// (`_what` is the text that the error snippet shows). It indexes past a one-element table, so the
/// compiler reports the failure here and in the key, never inside the sources of `core`, and the
/// `.stderr` of `tests/typed_ui` is the same with and without `rust-src` (`assert!` would show
/// `core/src/panic.rs` only where the sources are installed).
const fn kind_is(matches: bool, _what: &'static str) {
    const THE_KIND_OF_THE_PARAMETER: [(); 1] = [()];
    THE_KIND_OF_THE_PARAMETER[if matches { 0 } else { 1 }]
}

/// The error for a version text that is not of the type of its key: an internal error naming the
/// code and the value.
fn not_of_type(code: &str, text: &str) -> Error {
    Error::internal(format!("норма «{code}» має нечислове значення «{text}»"))
}

/// The versions of the norm `code` (both bases), with the effective end of a superseded one
/// (`ReadCtx::norm_versions`): the typed read of the history of a key.
fn versions_of<C: crate::posting::BoundedReads + ?Sized>(
    ctx: &C,
    code: &str,
) -> Result<Vec<NormVersion>> {
    reads_of(ctx).norm_versions(Some(code))
}

impl<T, A> Norm<T, A> {
    /// The code of the norm (`min_wage`).
    pub const fn code(&self) -> &'static str {
        self.def.code
    }

    pub const fn def(&self) -> NormDef {
        self.def
    }

    fn parse(&self, text: &str) -> Result<T> {
        (self.read)(text).ok_or_else(|| not_of_type(self.def.code, text))
    }

    /// The version history of the norm, oldest first (for the screen of the norm and timeline
    /// checks): a typed read to use instead of `pri_core_norm_versions(Some("code"))`.
    pub fn versions<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
    ) -> Result<Vec<NormVersion>> {
        versions_of(ctx, self.def.code)
    }

    /// The version in force on `date` with its value, `None` without one: the start of the
    /// version and its basis are what the trace of a calculation names
    /// ([`kernel::trace::Source::norm_with`]).
    pub fn version<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<Option<(T, NormVersion)>> {
        reads_of(ctx)
            .norm_version(self.def.code, date)?
            .map(|v| Ok((self.parse(&v.value)?, v)))
            .transpose()
    }

    /// Reads the key on `date` as its type: `Ok(true)` for a value, `Ok(false)` if there is no
    /// version (used by `read_all`, the test of every key).
    #[cfg(test)]
    fn read_on(&self, ctx: &crate::ReadCtx<'_>, date: Date) -> Result<bool> {
        self.version(ctx, date).map(|v| v.is_some())
    }
}

impl<T> Norm<T, Unset> {
    const fn of(def: NormDef, unit: NormUnit, read: fn(&str) -> Option<T>) -> Self {
        Norm {
            def: def.with_unit(unit),
            read,
            kind: PhantomData,
        }
    }

    /// The same norm, but a date without a version means «норма не діє»: the reading is `None`, and
    /// the code handles both branches (the veteran leave before 06.06.2015, е-ВОД 72 hours before
    /// 27.06.2026).
    pub const fn or_not_in_force(self) -> Norm<T, NotInForce> {
        Norm {
            def: self.def.not_in_force_without_version(),
            read: self.read,
            kind: PhantomData,
        }
    }

    /// The enacted value on `date`; if there is no version on that date, it is the business error
    /// of `ReadCtx::norm_str` («Норму «…» на … не задано»).
    pub fn on<C: crate::posting::BoundedReads + ?Sized>(&self, ctx: &C, date: Date) -> Result<T> {
        self.parse(&reads_of(ctx).norm_str(self.def.code, date)?)
    }

    /// The enacted value on `date` and the operand source of a trace: the code, the start of the
    /// version and its basis.
    pub fn sourced<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<(T, kernel::trace::Source)> {
        let value = self.on(ctx, date)?;
        let source = match reads_of(ctx).norm_version(self.def.code, date)? {
            Some(v) => kernel::trace::Source::norm_with(self.def.code, v.valid_from, v.basis()),
            None => return Err(not_of_type(self.def.code, "")),
        };
        Ok((value, source))
    }
}

impl<T> Norm<T, NotInForce> {
    /// The enacted value on `date`, or `None` if the norm is not in force on that date.
    pub fn on<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<Option<T>> {
        reads_of(ctx)
            .norm_version(self.def.code, date)?
            .map(|p| self.parse(&p.value))
            .transpose()
    }
}

impl Norm<Amount> {
    /// An amount in hryvnias (`NormKind::Amount`).
    pub const fn amount(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Amount),
            "the kind of the parameter is not AMOUNT",
        );
        Norm::of(def, NormUnit::Uah, |t| {
            number(t).map(|x| x.round(Rounding::Kopeck))
        })
    }
}

impl Norm<PerDay> {
    /// An amount in hryvnias per calendar day (`NormKind::Amount`): the per diem.
    pub const fn per_day(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Amount),
            "the kind of the parameter is not AMOUNT",
        );
        Norm::of(def, NormUnit::UahPerDay, |t| {
            number(t).and_then(|x| x / Days::new(1))
        })
    }
}

impl Norm<PerHour> {
    /// An amount in hryvnias per hour (`NormKind::Amount`): the hourly minimum wage.
    pub const fn per_hour(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Amount),
            "the kind of the parameter is not AMOUNT",
        );
        Norm::of(def, NormUnit::UahPerHour, |t| {
            number(t).and_then(|x| x / Hours::from_int(1))
        })
    }
}

impl Norm<Percent> {
    /// A rate stored as a fraction (`0.22` is 22 %; `DECIMAL`), from 0 to 1.
    pub const fn rate(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, KD),
            "the kind of the parameter is not DECIMAL",
        );
        Norm::of(def, NormUnit::Rate, |t| {
            parsed(t).map(Percent::from_fraction)
        })
    }

    /// A rate stored in percent (`103` is 103 %; `DECIMAL`).
    pub const fn percent(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, KD),
            "the kind of the parameter is not DECIMAL",
        );
        Norm::of(def, NormUnit::Percent, |t| parsed(t).map(Percent::new))
    }
}

impl Norm<Share> {
    /// A share of a whole kept as a fraction 0–1 (`0.20`; `DECIMAL`): a value
    /// outside 0–1 is not a value of the parameter.
    pub const fn share(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, KD),
            "the kind of the parameter is not DECIMAL",
        );
        Norm::of(def, NormUnit::Share, |t| {
            // saturate: a share out of 0–1 is no value (the norm names its error)
            parsed(t).and_then(|f| Share::new(f).ok())
        })
    }
}

impl Norm<Multiple> {
    /// A multiple of a base amount (`15`; `DECIMAL`).
    pub const fn multiple(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, KD),
            "the kind of the parameter is not DECIMAL",
        );
        Norm::of(def, NormUnit::Multiple, |t| number(t).map(Multiple))
    }
}

impl Norm<Days> {
    /// A number of calendar days (`NormKind::Integer`).
    pub const fn days(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer),
            "the kind of the parameter is not INTEGER",
        );
        Norm::of(def, NormUnit::Days, |t| parsed(t).map(Days::new))
    }
}

impl Norm<Hours> {
    /// A number of hours (`NormKind::Integer`).
    pub const fn hours(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer),
            "the kind of the parameter is not INTEGER",
        );
        Norm::of(def, NormUnit::Hours, |t| parsed(t).map(Hours::from_int))
    }
}

impl Norm<u32> {
    /// A count of persons (`NormKind::Integer`).
    pub const fn count(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer),
            "the kind of the parameter is not INTEGER",
        );
        Norm::of(def, NormUnit::Count, parsed)
    }
}

impl Norm<bool> {
    /// A flag stored as `1` / `0` (`NormKind::Integer`). A norm for which a date without a version
    /// means «ні» is a switch ([`NormSwitch`]).
    pub const fn flag(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer),
            "the kind of the parameter is not INTEGER",
        );
        Norm::of(def, NormUnit::Flag, |t| match t.trim() {
            "1" => Some(true),
            "0" => Some(false),
            _ => None,
        })
    }
}

impl Norm<CurAmount> {
    /// An amount in euros (`INTEGER` or `DECIMAL`): a threshold of the law in a foreign currency,
    /// never added to hryvnias without a rate.
    pub const fn eur(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer | KD),
            "the kind of the parameter is not INTEGER or DECIMAL",
        );
        Norm::of(def, NormUnit::Eur, |t| {
            number(t).map(|x| CurAmount::new(x.round(Rounding::Kopeck), Currency::EUR))
        })
    }
}

impl Norm<FxRate> {
    /// The exchange rate of the euro in hryvnias (`DECIMAL`), above zero.
    pub const fn eur_rate(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, KD),
            "the kind of the parameter is not DECIMAL",
        );
        Norm::of(def, NormUnit::UahPerEur, |t| {
            t.trim()
                .parse()
                // saturate: a norm text that is not a number is no value (the norm names its error)
                .ok()
                // saturate: a rate outside the limits of a rate is no value (the norm names its
                // error)
                .and_then(|r| FxRate::of_decimal(Currency::EUR, r, None).ok())
        })
    }
}

impl Norm<String> {
    /// A code (`NormKind::Code`), such as the regime of the registration deadlines (`martial`) or
    /// the indexation of a Дія Сіті resident (`EXCEPT_STARTUP`). The module that reads it owns its
    /// values; a new norm with variants is a [`NormChoice`].
    pub const fn code_value(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Code),
            "the kind of the parameter is not CODE",
        );
        Norm::of(def, NormUnit::Code, |t| Some(t.to_string()))
    }

    /// Limits the code to one of `choices` (the form [`NormForm::Choice`]): a version with another
    /// code is rejected. The reading stays text until the reader takes a [`NormChoice`].
    pub const fn with_choices(self, choices: &'static [NormVariant]) -> Self {
        Norm {
            def: self.def.with_choices(choices),
            read: self.read,
            kind: PhantomData,
        }
    }
}

impl Norm<Period> {
    /// A month kept as a code (`2026-01`; `NormKind::Code`).
    pub const fn month(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Code),
            "the kind of the parameter is not CODE",
        );
        Norm::of(def, NormUnit::Month, parsed)
    }
}

impl<T> Norm<T, Unset> {
    /// A key whose description keeps the unit it was given ([`NormDef::with_unit`], none if no unit
    /// of [`NormUnit`] names the quantity); used by the constructors below.
    const fn bare(def: NormDef, read: fn(&str) -> Option<T>) -> Self {
        Norm {
            def,
            read,
            kind: PhantomData,
        }
    }
}

impl Norm<Exact> {
    /// A number of a quantity that no unit of [`NormUnit`] names (`AMOUNT`, `DECIMAL` or `INTEGER`;
    /// a dot or a comma): an average fixed by law (30,44 calendar days of a month, Порядок № 1266),
    /// the fuel limit in litres per 100 t·km, or a coefficient or an area of local taxes, which the
    /// module reads into its own type. The description keeps the unit it was given (none, as for
    /// the description of every such norm).
    pub const fn number(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Amount | NormKind::Integer | KD),
            "the kind of the parameter is not AMOUNT, DECIMAL or INTEGER",
        );
        Norm::bare(def, |t| parse_decimal(t).map(Exact::new))
    }
}

impl Norm<u32> {
    /// A whole number of months (`NormKind::Integer`).
    pub const fn months(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer),
            "the kind of the parameter is not INTEGER",
        );
        Norm::of(def, NormUnit::Months, parsed)
    }

    /// A whole number of working or banking days counted by the module's own calendar
    /// (`NormKind::Integer`; calendar days are [`Norm::days`]).
    pub const fn day_count(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer),
            "the kind of the parameter is not INTEGER",
        );
        Norm::of(def, NormUnit::Days, parsed)
    }

    /// A whole number no unit of [`NormUnit`] names (`NormKind::Integer`): the day of the next
    /// month a term ends on.
    pub const fn whole(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer),
            "the kind of the parameter is not INTEGER",
        );
        Norm::bare(def, parsed)
    }
}

impl Norm<Date> {
    /// A date kept as a code (`2025-01-01`; `NormKind::Code`): the last day of a transitional
    /// right.
    pub const fn date(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Code),
            "the kind of the parameter is not CODE",
        );
        Norm::bare(def, parsed)
    }
}

/// A norm of the form «перемикач»: «чи діє на дату». A version holds `1` or `0`; a date without a
/// version means «ні» (the right did not exist, or its end has come). A law that switches a rule on
/// or off from a date is a version, never a date in the code.
///
/// ```
/// use engine::norms::{NormGroup, NormKind};
/// use engine::norms::keys::{NormSwitch, def};
///
/// /// Строк, що закінчується у вихідний, переноситься на робочий день (абз. 13 п. 57.1 ПКУ).
/// const TERM_MOVES: NormSwitch = NormSwitch::new(def(
///     "term_moves_to_working_day",
///     "Строк сплати, що закінчується у вихідний, переноситься на робочий день",
///     NormKind::Integer,
///     None,
/// ));
/// # fn f(ctx: &engine::ReadCtx<'_>, date: kernel::Date) -> engine::Result<bool> {
/// TERM_MOVES.in_force(ctx, date)
/// # }
/// ```
#[derive(Clone, Copy, Debug)]
pub struct NormSwitch {
    def: NormDef,
}

impl NormSwitch {
    /// A switch over a description of the kind `INTEGER`.
    pub const fn new(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Integer),
            "the kind of the parameter is not INTEGER",
        );
        NormSwitch {
            def: def
                .with_form(NormForm::Switch)
                .with_unit(NormUnit::Flag)
                .not_in_force_without_version(),
        }
    }

    pub const fn code(&self) -> &'static str {
        self.def.code
    }

    pub const fn def(&self) -> NormDef {
        self.def
    }

    #[cfg(test)]
    fn read_on(&self, ctx: &crate::ReadCtx<'_>, date: Date) -> Result<bool> {
        self.in_force(ctx, date)?;
        Ok(reads_of(ctx).norm_version(self.def.code, date)?.is_some())
    }

    /// Whether the rule is in force on `date`: yes if the enacted version on that date says `1`, no
    /// if there is no version.
    pub fn in_force<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<bool> {
        match reads_of(ctx).norm_version(self.def.code, date)? {
            None => Ok(false),
            Some(v) => match v.value.trim() {
                "1" => Ok(true),
                "0" => Ok(false),
                other => Err(not_of_type(self.def.code, other)),
            },
        }
    }

    /// The version history of the switch, oldest first.
    pub fn versions<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
    ) -> Result<Vec<NormVersion>> {
        versions_of(ctx, self.def.code)
    }
}

/// The variants of a norm of the form «варіант»: a Rust enum whose variants are the values of the
/// versions. The reader takes the variant and matches it exhaustively (`match` without `_ =>`); a
/// new variant needs a release, while the day it takes effect is a version.
pub trait NormVariants: Sized + Copy + 'static {
    /// The codes and the labels of the variants (the values of the versions, `norms.list`).
    const VARIANTS: &'static [NormVariant];

    /// The variant for a code from [`NormVariants::VARIANTS`].
    fn of_code(code: &str) -> Option<Self>;
}

/// A norm of the form «варіант» over the variants `E`: «який варіант на дату». A version with a
/// code outside the variants is rejected (`norms.versions.set`).
///
/// `A` says what a date without a version means, as for [`Norm`]: [`Unset`] (reading is an error)
/// or [`NotInForce`] (reading gives an `Option`, [`NormChoice::or_not_in_force`]).
pub struct NormChoice<E, A = Unset> {
    def: NormDef,
    kind: PhantomData<fn() -> (E, A)>,
}

impl<E, A> Clone for NormChoice<E, A> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<E, A> Copy for NormChoice<E, A> {}

impl<E: NormVariants> NormChoice<E> {
    /// A choice over a description of the kind `CODE`: its variants are those of `E`.
    pub const fn new(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::Code),
            "the kind of the parameter is not CODE",
        );
        NormChoice {
            def: def.with_unit(NormUnit::Code).with_choices(E::VARIANTS),
            kind: PhantomData,
        }
    }

    /// The same choice, but a date without a version means «норма не діє»: the reading is `None`,
    /// and the code handles both branches.
    pub const fn or_not_in_force(self) -> NormChoice<E, NotInForce> {
        NormChoice {
            def: self.def.not_in_force_without_version(),
            kind: PhantomData,
        }
    }

    /// The variant in force on `date`; the error «Норму «…» на … не задано» if there is no version.
    pub fn on<C: crate::posting::BoundedReads + ?Sized>(&self, ctx: &C, date: Date) -> Result<E> {
        let text = reads_of(ctx).norm_str(self.def.code, date)?;
        E::of_code(text.trim()).ok_or_else(|| not_of_type(self.def.code, &text))
    }
}

impl<E: NormVariants> NormChoice<E, NotInForce> {
    /// The variant in force on `date`, or `None` if the norm is not in force on that date.
    pub fn on<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<Option<E>> {
        Ok(self.version(ctx, date)?.map(|(e, _)| e))
    }
}

impl<E: NormVariants, A> NormChoice<E, A> {
    #[cfg(test)]
    fn read_on(&self, ctx: &crate::ReadCtx<'_>, date: Date) -> Result<bool> {
        Ok(self.version(ctx, date)?.is_some())
    }

    pub const fn code(&self) -> &'static str {
        self.def.code
    }

    pub const fn def(&self) -> NormDef {
        self.def
    }

    /// The variant in force on `date` with its version, `None` without one (a rule that did not
    /// exist before its law: the code handles the branch).
    pub fn version<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<Option<(E, NormVersion)>> {
        reads_of(ctx)
            .norm_version(self.def.code, date)?
            .map(|v| {
                E::of_code(v.value.trim())
                    .map(|e| (e, v.clone()))
                    .ok_or_else(|| not_of_type(self.def.code, &v.value))
            })
            .transpose()
    }

    /// The version history of the choice, oldest first.
    pub fn versions<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
    ) -> Result<Vec<NormVersion>> {
        versions_of(ctx, self.def.code)
    }
}

/// A row of a norm of the form «перелік»: a struct read from one object of a version's JSON, with
/// the keys [`NormRow::COLUMNS`] (camelCase). When a version is written, the row values are checked
/// against the units of the columns.
pub trait NormRow: serde::de::DeserializeOwned + 'static {
    /// The columns of the row, in order.
    const COLUMNS: &'static [NormColumn];
}

/// A norm of the form «перелік» with rows `R`: «який перелік на дату». A version is an edition of
/// the whole list, and its value is the JSON of the rows (parsed by Rust, not by SQL).
///
/// `A` says what a date without a version means, as for [`Norm`]: [`Unset`] (reading is an error)
/// or [`NotInForce`] (reading gives an `Option`, [`NormList::or_not_in_force`]).
pub struct NormList<R, A = Unset> {
    def: NormDef,
    kind: PhantomData<fn() -> (R, A)>,
}

impl<R, A> Clone for NormList<R, A> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<R, A> Copy for NormList<R, A> {}
impl<R, A> std::fmt::Debug for NormList<R, A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NormList({})", self.def.code)
    }
}

impl<R: NormRow> NormList<R> {
    /// A list over a description of the kind `LIST`: its columns are those of `R`.
    pub const fn new(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::List),
            "the kind of the parameter is not LIST",
        );
        NormList {
            def: def.with_columns(R::COLUMNS),
            kind: PhantomData,
        }
    }

    /// The same list, but a date without a version means «норма не діє»: the reading is `None`, and
    /// the code handles both branches.
    pub const fn or_not_in_force(self) -> NormList<R, NotInForce> {
        NormList {
            def: self.def.not_in_force_without_version(),
            kind: PhantomData,
        }
    }

    /// The rows of the edition in force on `date`; the error «Норму «…» на … не задано» if there is
    /// no version.
    pub fn on<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<Vec<R>> {
        self.rows(&reads_of(ctx).norm_str(self.def.code, date)?)
    }
}

impl<R: NormRow> NormList<R, NotInForce> {
    /// The rows of the edition in force on `date`, or `None` if the list is not in force on that
    /// date.
    pub fn on<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<Option<Vec<R>>> {
        Ok(self.version(ctx, date)?.map(|(rows, _)| rows))
    }
}

impl<R: NormRow, A> NormList<R, A> {
    pub const fn code(&self) -> &'static str {
        self.def.code
    }

    pub const fn def(&self) -> NormDef {
        self.def
    }

    /// Parses the rows of a version of the list from its JSON.
    pub fn rows(&self, text: &str) -> Result<Vec<R>> {
        serde_json::from_str(text).map_err(|e| {
            Error::internal(format!(
                "норма «{}»: рядки переліку не читаються ({e})",
                self.def.code
            ))
        })
    }

    #[cfg(test)]
    fn read_on(&self, ctx: &crate::ReadCtx<'_>, date: Date) -> Result<bool> {
        self.version(ctx, date).map(|v| v.is_some())
    }

    /// The rows of the edition in force on `date` with its version; `None` if there is none (a list
    /// that did not exist before its law: the code handles that branch).
    pub fn version<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        date: Date,
    ) -> Result<Option<(Vec<R>, NormVersion)>> {
        reads_of(ctx)
            .norm_version(self.def.code, date)?
            .map(|v| Ok((self.rows(&v.value)?, v)))
            .transpose()
    }

    /// The history of the editions of the list, oldest first.
    pub fn versions<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
    ) -> Result<Vec<NormVersion>> {
        versions_of(ctx, self.def.code)
    }
}

/// A family of norms whose codes follow a pattern (`statements.eur_avg_rate_<рік>`): the prefix and
/// the typed key that describes and reads every member. The code of a member is composed here, in
/// one place, instead of with a `format!` in every reader.
pub struct NormFamilyKey<T> {
    prefix: &'static str,
    key: Norm<T>,
}

impl<T> Clone for NormFamilyKey<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for NormFamilyKey<T> {}

impl<T> NormFamilyKey<T> {
    /// The family of the codes under `prefix`, each described and read by `key` (its code is the
    /// pattern of the family).
    pub const fn of(prefix: &'static str, key: Norm<T>) -> Self {
        NormFamilyKey { prefix, key }
    }

    /// The prefix of the codes of the family.
    pub const fn prefix(&self) -> &'static str {
        self.prefix
    }

    /// The description of every member.
    pub const fn def(&self) -> NormDef {
        self.key.def
    }

    /// The contribution of the family to the point `NormFamilies`: the codes under the prefix
    /// that `member` accepts.
    pub const fn family(&self, member: fn(&str) -> bool) -> crate::platform::app::NormFamily {
        crate::platform::app::NormFamily::new(self.prefix, self.key.def, member)
    }

    /// The code of the member `member` (`statements.eur_avg_rate_2025`).
    pub fn code(&self, member: &str) -> String {
        format!("{}{member}", self.prefix)
    }

    /// The enacted value of the member on `date`; the error «Норму «…» на … не задано» if there is
    /// no version.
    pub fn on<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        member: &str,
        date: Date,
    ) -> Result<T> {
        self.key
            .parse(&reads_of(ctx).norm_str(&self.code(member), date)?)
    }

    /// The version of the member in force on `date` with its value, or `None` if there is none.
    pub fn version<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        member: &str,
        date: Date,
    ) -> Result<Option<(T, NormVersion)>> {
        reads_of(ctx)
            .norm_version(&self.code(member), date)?
            .map(|v| Ok((self.key.parse(&v.value)?, v)))
            .transpose()
    }

    /// The version history of the member, oldest first.
    pub fn versions<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        member: &str,
    ) -> Result<Vec<NormVersion>> {
        versions_of(ctx, &self.code(member))
    }
}

/// A monthly series (`NormKind::MonthlySeries`): one value per month, valid exactly within it.
pub struct NormSeries<T> {
    def: NormDef,
    read: fn(&str) -> Option<T>,
}

impl<T> Clone for NormSeries<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for NormSeries<T> {}

impl NormSeries<Percent> {
    /// A series of indices in percent (`101.7`).
    pub const fn percent(def: NormDef) -> Self {
        kind_is(
            matches!(def.kind, NormKind::MonthlySeries),
            "the kind of the parameter is not MONTHLY_SERIES",
        );
        NormSeries {
            def: def.with_form(NormForm::Series).with_unit(NormUnit::Percent),
            read: |t| series_number(t).map(|x| Percent::new(x.decimal())),
        }
    }
}

impl<T> NormSeries<T> {
    pub const fn code(&self) -> &'static str {
        self.def.code
    }

    pub const fn def(&self) -> NormDef {
        self.def
    }

    fn parse_month(&self, x: impl std::fmt::Display, period: Period) -> Result<T> {
        let text = x.to_string();
        (self.read)(&text).ok_or_else(|| {
            Error::internal(format!(
                "норма «{}» за {} має нечислове значення «{text}»",
                self.def.code,
                period.label_ua()
            ))
        })
    }

    /// The enacted value of a month, `None` when the month has none (`ReadCtx::norm_month`).
    pub fn month<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        period: Period,
    ) -> Result<Option<T>> {
        reads_of(ctx)
            .norm_month(self.def.code, period)?
            .map(|x| self.parse_month(x, period))
            .transpose()
    }

    /// The enacted values of the months `from..=to` that have one, in order: a typed read of a span
    /// instead of reading the series by its code.
    pub fn between<C: crate::posting::BoundedReads + ?Sized>(
        &self,
        ctx: &C,
        from: Period,
        to: Period,
    ) -> Result<Vec<(Period, T)>> {
        reads_of(ctx)
            .norm_series(self.def.code, from, to, false)?
            .into_iter()
            .map(|p: SeriesPoint| Ok((p.period, self.parse_month(p.value, p.period)?)))
            .collect()
    }
}

use crate::accounting::norms::calendar::HolidayRow;
use crate::accounting::vat::benefits::BenefitExclusionRow;
use crate::accounting::vat::rates::{ReducedServiceRow, VatRateRow};
use crate::accounting::vat::unit_codes::{ImeiRule, UnitCodeGoodsRow};
use NormKind::{Amount as KA, Code as KC, Integer as KI, List as KL};
const KD: NormKind = crate::accounting::norms::defs::NUMBER;

/// The norms known to the engine, each a typed key in its group, and their list [`NORM_DEFS`] in
/// declaration order (`norms.list`). A line is `NAME: Type = constructor("code", "label", KIND[,
/// scale]) [with VARIANTS] [then MODIFIER] in Group [for single_tax];`, where
/// `then or_not_in_force` means that a date without a version is «норма не діє», and
/// `for single_tax` marks a norm of the single tax, whose history starts from the floor of the
/// single tax (`HistoryFloor::SingleTax`).
macro_rules! norms {
    ($($(#[$m:meta])* $name:ident: $ty:ty = $ctor:ident($code:literal, $label:expr, $kind:ident $(, $scale:literal)?) $(with $choices:ident)? $(then $after:ident)? in $group:ident $(for $floor:ident)?;)*) => {
        $(
            $(#[$m])*
            pub const $name: $ty = <<$ty as Keyed>::Base>::$ctor(
                def($code, $label, $kind, scale!($($scale)?)).group(NormGroup::$group)$(.$floor())?
            )$(.with_choices($choices))?$(.$after())?;
        )*

        /// Norms known to the engine.
        pub const NORM_DEFS: &[NormDef] = &[$($name.def()),*];

        /// Reads every key on `date` as its type and returns `(code, read)`: `Ok(true)` is a value
        /// of the type, `Ok(false)` means not set on that date (used by `tests`).
        #[cfg(test)]
        fn read_all(ctx: &crate::ReadCtx<'_>, date: Date) -> Vec<(&'static str, Result<bool>)> {
            vec![$(($name.code(), $name.read_on(ctx, date))),*]
        }
    };
}

/// The key type without what a date without a version means: the constructors of a key are
/// those of the kind «не задано» (`norms!` builds a key «не діє» as `…then or_not_in_force`).
trait Keyed {
    type Base;
}
impl<T, A> Keyed for Norm<T, A> {
    type Base = Norm<T>;
}
impl<R, A> Keyed for NormList<R, A> {
    type Base = NormList<R>;
}
impl<E, A> Keyed for NormChoice<E, A> {
    type Base = NormChoice<E>;
}
impl Keyed for NormSwitch {
    type Base = NormSwitch;
}

macro_rules! scale {
    () => {
        None
    };
    ($s:literal) => {
        Some($s)
    };
}

norms! {
    /// Мінімальна заробітна плата (місячна).
    MIN_WAGE: Norm<Amount> = amount("min_wage", "Мінімальна заробітна плата (місячна)", KA, 2) in Payroll;
    SUBSISTENCE_MIN_ABLE: Norm<Amount> = amount("subsistence_min_able", "Прожитковий мінімум для працездатних осіб", KA, 2) in Payroll;
    /// ЄСВ rate: 22 % from 01.01.2016 (ч. 5 ст. 8 Закону № 2464-VI у ред. Закону № 909-VIII).
    /// Before 01.01.2016 it is «не діє»: rates by classes of occupational risk and a withholding
    /// from the employee are another form of the norm, which the program does not model (for the
    /// rejection texts, see [`PAYROLL_BEFORE_2016`] and, in `mod-fop`, `ESV_SELF_BEFORE_2016`).
    ESV_RATE: Norm<Percent, NotInForce> = rate("esv_rate", "Ставка ЄСВ", KD) then or_not_in_force in Payroll;
    /// The maximum ЄСВ base in minimum wages: from 01.01.2018 (п. 4 ч. 1 ст. 1 Закону № 2464-VI у
    /// ред. Закону № 2148-VIII). Before 01.01.2018 it is «не діє»: the base was set in subsistence
    /// minimums ([`ESV_MAX_BASE_BEFORE_2018`]).
    ESV_MAX_BASE_MULT: Norm<Multiple, NotInForce> = multiple("esv_max_base_mult", "Максимальна база ЄСВ, кількість мінімальних зарплат", KD) then or_not_in_force in Payroll;
    /// ПДФО rate: 18 % from 01.01.2016 (п. 167.1 ПКУ у ред. Закону № 909-VIII). Before 01.01.2016
    /// it is «не діє»: there were two rates with a threshold of ten minimum wages
    /// ([`PDFO_RATE_BEFORE_2016`]; for payroll, [`PAYROLL_BEFORE_2016`]).
    PDFO_RATE: Norm<Percent, NotInForce> = rate("pdfo_rate", "Ставка ПДФО", KD) then or_not_in_force in Payroll;
    /// Military levy rate: from 03.08.2014 (п. 16¹ підрозд. 10 розд. XX ПКУ, added by Закон
    /// № 1621-VII). Before 03.08.2014 it is «не діє»: there is no levy, so the levy amount is zero
    /// and there is no row (B).
    MILITARY_LEVY_RATE: Norm<Percent, NotInForce> = rate("military_levy_rate", "Ставка військового збору", KD) then or_not_in_force in Payroll;
    /// The VAT rates in force (п. 193.1 ПКУ): the rows of the list hold the code of the tax invoice
    /// column, the percentage and the flag of the standard rate
    /// (`crate::accounting::vat::rates::VatRates`).
    VAT_RATES: NormList<VatRateRow> = new("vat_rates", "Ставки ПДВ, що діють: код графи податкової накладної, відсоток, основна ставка (п. 193.1 ПКУ)", KL) in Vat;
    /// VAT of the recipient of a nonresident's services at the rate of 7 % (п. 208.2 ПКУ): a switch
    /// that sets the date from which the reduced rate applies. The list
    /// `VAT_NONRESIDENT_REDUCED_SERVICES` names the services.
    VAT_NONRESIDENT_REDUCED_RATE: NormSwitch = new("vat_nonresident_reduced_rate", "ПДВ отримувача послуг нерезидента за ставкою 7 % (п. 208.2 ПКУ)", KI) in Vat;
    /// The quarterly VAT reporting period that a ФОП who is a VAT payer may choose (п. 202.3 ПКУ,
    /// Закон № 5064-IX, from 01.01.2027).
    VAT_FOP_QUARTER_PERIOD: NormSwitch = new("vat_fop_quarter_period", "Квартальний звітний період з ПДВ на вибір ФОП — платника ПДВ (п. 202.3 ПКУ)", KI) in Vat;
    /// The deadline for applying to choose the VAT reporting period (п. 202.3 ПКУ): for a change,
    /// this many calendar days before the quarter; for a new payer, within this many days of
    /// registration.
    VAT_PERIOD_APPLICATION_DAYS: Norm<Days, NotInForce> = days("vat_period_application_days", "Строк заяви про обрання звітного періоду з ПДВ ФОП (п. 202.3 ПКУ), календарних днів", KI) then or_not_in_force in Vat;
    /// Види послуг нерезидента за ставкою 7 % (п. 208.2, абз. 4–6 пп. «в» п. 193.1 ПКУ).
    VAT_NONRESIDENT_REDUCED_SERVICES: NormList<ReducedServiceRow, NotInForce> = new("vat_nonresident_reduced_services", "Види послуг нерезидента, на які отримувач нараховує ПДВ за ставкою 7 % (п. 208.2, пп. «в» п. 193.1 ПКУ)", KL) then or_not_in_force in Vat;
    /// VAT benefits to whose operations the law does not apply п. 198.5 and (or) ст. 199 ПКУ: the
    /// code from «Довідник податкових пільг» and the rule that is switched off (пп. «б» п. 198.5,
    /// п. 199.6 ПКУ, п. 26, 32, 99 підрозд. 2 розд. XX ПКУ; `crate::accounting::vat::benefits`).
    VAT_BENEFIT_EXCLUSIONS: NormList<BenefitExclusionRow> = new("vat_benefit_exclusions", "Пільги з ПДВ, для операцій яких не застосовуються п. 198.5 і (або) ст. 199 ПКУ: код Довідника податкових пільг, норма", KL) in Vat;
    /// Goods whose every unit the tax invoice identifies: the VIN code of a vehicle under headings
    /// 8702–8705 and the IMEI of a phone under codes 8517 13 00 00, 8517 14 00 00 of УКТ ЗЕД
    /// (пп. «е» п. 201.1 ПКУ в ред. Закону № 5064-IX, from 01.01.2027;
    /// `crate::accounting::vat::unit_codes`). Before the first version the norm is not in force,
    /// and nothing is required.
    VAT_UNIT_CODE_GOODS: NormList<UnitCodeGoodsRow, NotInForce> = new("vat_unit_code_goods", "Товари, для яких податкова накладна містить ідентифікаційний номер транспортного засобу або ідентифікатор мобільного обладнання кожної одиниці: код УКТ ЗЕД, вид коду (пп. «е» п. 201.1 ПКУ)", KL) then or_not_in_force in Vat;
    /// How many IMEI of one phone a tax invoice needs: «щонайменше один» with a warning on a count
    /// other than that of the item card, or all of them. The law says «IMEI кожної одиниці» and does
    /// not name the count (пп. «е» п. 201.1 ПКУ; `crate::accounting::vat::unit_codes`).
    VAT_IMEI_PER_UNIT_RULE: NormChoice<ImeiRule, NotInForce> = new("vat_imei_per_unit_rule", "Скільки міжнародних ідентифікаторів мобільного обладнання одного телефона зазначає податкова накладна (пп. «е» п. 201.1 ПКУ)", KC) then or_not_in_force in Vat;
    AUDIT_RETENTION_DAYS: Norm<Days> = days("audit_retention_days", "Мінімальний строк зберігання журналу змін, днів", KI) in Service;
    // Shared by every tax (read by vat, fop and localtax): the limitation period of п. 102.1 ПКУ,
    // the fine for a self-correction under п. 50.1 ПКУ and its relief under martial law.
    /// Строк давності (п. 102.1 ПКУ), календарних днів.
    TAX_LIMITATION_DAYS: Norm<Days> = days("tax_limitation_days", "Строк давності (п. 102.1 ПКУ), календарних днів", KI) in General;
    /// Штраф при самостійному виправленні (п. 50.1 абз. 4 пп. «а» ПКУ), частка суми недоплати.
    TAX_SELF_CORRECTION_PENALTY_RATE: Norm<Share> = share("tax_self_correction_penalty_rate", "Штраф при поданні уточнюючого розрахунку, частка суми недоплати", KD, 4) in General;
    /// Штраф при виправленні помилки в податковій декларації наступного звітного періоду
    /// (п. 50.1 абз. 4 пп. «б» ПКУ), частка суми недоплати.
    TAX_NEXT_RETURN_CORRECTION_PENALTY_RATE: Norm<Share> = share("tax_next_return_correction_penalty_rate", "Штраф при виправленні помилки в декларації наступного періоду, частка суми недоплати", KD, 4) in General;
    /// Martial law (the value 1 means in force): the condition «у період дії воєнного стану» of
    /// every norm that a law switches on for martial law. The production calendar of the core reads
    /// it with `holidays_suspended`. Before 24.02.2022 it is «не діє»: there is no martial law
    /// (Указ № 64/2022, ст. 1; B), the same as with the value `0`.
    MARTIAL_LAW: Norm<bool, NotInForce> = flag("martial_law", "Воєнний стан: умова норм, що діють у період воєнного стану", KI) then or_not_in_force in General;
    // The production calendar and the terms of a declaration:
    // read by `calendar::NormCalendar` and the helpers of the terms.
    /// Public holidays and non-working days (ст. 73 КЗпП): a version is an edition of the article;
    /// a row is a day and a month or a movable feast (`EASTER`, `TRINITY`), with its name.
    HOLIDAYS: NormList<HolidayRow> = new("holidays", "Святкові й неробочі дні (ст. 73 КЗпП): день (ММ-ДД) або рухоме свято, назва", KL) in General;
    /// Святкові й неробочі дні та перенесення вихідного не застосовуються в період воєнного
    /// стану (ч. 6 ст. 6 Закону № 2136-IX): читається разом з `martial_law`.
    HOLIDAYS_SUSPENDED: NormSwitch = new("holidays_suspended", "Святкові й неробочі дні (ст. 73 КЗпП) і перенесення вихідного (ч. 3 ст. 67) не застосовуються в період воєнного стану (ч. 6 ст. 6 Закону № 2136-IX)", KI) in General;
    /// Граничний строк сплати, що припадає на вихідний або святковий день, переноситься на
    /// наступний операційний день (абз. 13 п. 57.1 ПКУ).
    TAX_PAYMENT_WEEKEND_SHIFT: NormSwitch = new("tax_payment_weekend_shift", "Граничний строк сплати, що припадає на вихідний або святковий день, переноситься на наступний операційний день (абз. 13 п. 57.1 ПКУ)", KI) in General;
    /// Строк подання декларації за календарний місяць (пп. 49.18.1 ПКУ), календарних днів.
    TAX_FILING_DAYS_MONTH: Norm<Days> = days("tax_filing_days_month", "Строк подання податкової декларації за календарний місяць (пп. 49.18.1 ПКУ), календарних днів", KI) in General;
    /// Строк подання декларації за квартал або півріччя (пп. 49.18.2 ПКУ), календарних днів.
    TAX_FILING_DAYS_QUARTER: Norm<Days> = days("tax_filing_days_quarter", "Строк подання податкової декларації за календарний квартал або півріччя (пп. 49.18.2 ПКУ), календарних днів", KI) in General;
    /// Строк подання декларації за календарний рік (пп. 49.18.3 ПКУ), календарних днів.
    TAX_FILING_DAYS_YEAR: Norm<Days> = days("tax_filing_days_year", "Строк подання податкової декларації за календарний рік (пп. 49.18.3 ПКУ), календарних днів", KI) in General;
    /// Строк сплати зобов'язання, зазначеного в декларації, після граничного строку її подання
    /// (абз. 1 п. 57.1 ПКУ), календарних днів.
    TAX_PAYMENT_DAYS: Norm<Days> = days("tax_payment_days", "Строк сплати податкового зобов'язання після граничного строку подання декларації (абз. 1 п. 57.1 ПКУ), календарних днів", KI) in General;
    /// The single tax advance of groups 1–2 is due no later than this day of the current month,
    /// inclusive (п. 295.1 ПКУ). Read by fop (the calendar) and cash (the kind of a payment).
    SINGLE_TAX_ADVANCE_DAY: Norm<u32> = whole("single_tax_advance_day", "Авансовий внесок єдиного податку 1–2 груп — не пізніше цього числа поточного місяця, включно (п. 295.1 ПКУ)", KI) in Fop for single_tax;
    /// A ФОП pays the single contribution for himself for a quarter «до» this day of the month that
    /// follows the quarter (ч. 8 ст. 9 Закону № 2464-VI), so the last day is the day before. Read
    /// by fop and cash. Before 13.10.2012 it is «не діє»: the contribution was paid for the year,
    /// and the law had no quarterly deadline ([`ESV_SELF_QUARTER_BEFORE`]).
    ESV_SELF_QUARTER_DAY: Norm<u32, NotInForce> = whole("esv_self_quarter_day", "Єдиний внесок ФОП за себе за квартал — до цього числа місяця, що настає за кварталом; останній день — попереднє число (ч. 8 ст. 9 Закону № 2464-VI)", KI) then or_not_in_force in Fop;
    /// The single contribution that an employer accrues for a calendar month is due no later than
    /// this day of the following month, inclusive (ч. 8 ст. 9 Закону № 2464-VI). Read by regforms
    /// (the reporting calendar and the payment of J0500111).
    ESV_PAYMENT_DAY: Norm<u32> = whole("esv_payment_day", "Єдиний внесок, нарахований за календарний місяць, — не пізніше цього числа наступного місяця, включно (ч. 8 ст. 9 Закону № 2464-VI)", KI) in Payroll;
    /// Самостійне виправлення без штрафу п. 50.1 і пені під час воєнного стану (пп. 69.38
    /// підрозд. 10 розд. XX ПКУ).
    TAX_SELF_CORRECTION_RELIEF: NormSwitch = new("tax_self_correction_relief", "Самостійне виправлення без штрафу п. 50.1 і пені під час воєнного стану (пп. 69.38 підрозд. 10 розд. XX ПКУ)", KI) in General;
    // The two «дванадцять місяців з дати балансу» periods of the «поточне / довгострокове»
    // classification (a norm per article). Finance (the term of a contract, the current portions of
    // the port) and closing (the reclassification, the schedule of a loan, the reserve of doubtful
    // debts) read them, so the engine owns them.
    /// Current liabilities are those to be settled within this period from the balance sheet date
    /// (НП(С)БО 11 п. 4 абз. 2), in months.
    CURRENT_LIABILITY_MONTHS: Norm<u32> = months("current_liability_months", "Поточні зобов'язання: погашення протягом цього строку з дати балансу (НП(С)БО 11 п. 4), місяців", KI) in Finance;
    /// A currency operation is measured at the exchange rate at the start of the day of the
    /// operation (НП(С)БО 21 п. 5): the switch of the integrity rule
    /// `engine.rate_for_currency_operation` (from 19.08.2014, not from 05.11.2024).
    FX_RATE_ON_OPERATION_DATE: NormSwitch = new("fx_rate_on_operation_date", "Валютна операція — за курсом на початок дня дати операції (НП(С)БО 21 п. 5)", KI) in Money;
    /// The program keeps the accounting from the day the Податковий кодекс came into force. This is
    /// the lower bound of the start of the accounting, a bound of the program with its basis
    /// (`tax_profile::rules::AccountingFloors`).
    ACCOUNTING_FLOOR: NormSwitch = new("accounting_floor", "Облік у програмі — з набрання чинності Податковим кодексом України (нижня межа початку обліку)", KI) in General;
    /// The accounting of a single tax payer starts from the day глава 1 розд. XIV ПКУ came into
    /// force (the simplified system of Указ № 727/98 before it is not modelled).
    SINGLE_TAX_ACCOUNTING_FLOOR: NormSwitch = new("single_tax_accounting_floor", "Облік платника єдиного податку в програмі — з набрання чинності главою 1 розд. XIV ПКУ (нижня межа початку обліку)", KI) in General;
    /// After the VAT registration is cancelled, a single tax payer applies for the 5 % rate or to
    /// leave the simplified system «не пізніше ніж за 15 календарних днів до початку наступного
    /// календарного кварталу» (пп. 5 п. 293.8 ПКУ): this gives the 3 % window after the
    /// cancellation (`tax_profile::rules::VatCancelWindow`). Before the norm's first version there
    /// is no window.
    VAT_CANCEL_APPLICATION_DAYS: Norm<Days, NotInForce> = days("single_tax_vat_cancel_application_days", "Строк заяви платника єдиного податку після анулювання реєстрації платника ПДВ — календарних днів до початку наступного кварталу (пп. 5 п. 293.8 ПКУ)", KI) then or_not_in_force in General;
    /// The legal regime of Дефенс Сіті is in force: the status of a Дефенс Сіті resident exists
    /// from the day Закон № 4577-IX came into force (розд. V¹ Закону «Про національну безпеку
    /// України»). The core keeps the tax status of an organization (`org.diiaCityStatus.set`), so
    /// it owns the norm; the payroll reads its own `payroll.diia_defence_city_exclusion`.
    DEFENCE_CITY_REGIME: NormSwitch = new("defence_city_regime", "Правовий режим Дефенс Сіті (розд. V¹ Закону «Про національну безпеку України», Закон № 4577-IX)", KI) in General;
    /// A receivable is current if it will be settled within this many months after the balance
    /// sheet date (НП(С)БО 10 п. 4).
    CURRENT_RECEIVABLE_MONTHS: Norm<u32> = months("current_receivable_months", "Поточна дебіторська заборгованість: погашення протягом цього строку з дати балансу (НП(С)БО 10 п. 4), місяців", KI) in Finance;
}

// What the program says about a date before a payroll or ЄСВ norm, when the key is «не діє» and the
// law of that date had another form of the norm (a limitation of the program; `engine/docs/help`).

/// The payroll before 01.01.2016 ([`ESV_RATE`], [`PDFO_RATE`] not in force): the text of the
/// refusal.
pub const PAYROLL_BEFORE_2016: &str = "Нарахування зарплати за періоди до 01.01.2016 програма не виконує: до цієї дати єдиний внесок нараховувався за класами професійного ризику виробництва й утримувався із зарплати працівника (ч. 5, 7 ст. 8 Закону № 2464-VI), а податок на доходи фізичних осіб мав дві ставки (п. 167.1 ПКУ). Розрахунки з оплати праці на початок обліку введіть вступними залишками.";

/// The general ПДФО rate outside the payroll before 01.01.2016 ([`PDFO_RATE`] not in force: the
/// sale of movable property, the income of a FOP on the general system): п. 167.1 ПКУ in its
/// versions of 01.01.2011–01.01.2015.
pub const PDFO_RATE_BEFORE_2016: &str = "Податок на доходи фізичних осіб за загальною ставкою за періоди до 01.01.2016 програма не рахує: до цієї дати п. 167.1 ПКУ встановлював дві ставки — 15 відсотків і 17 відсотків (з 01.01.2015 — 20 відсотків) суми перевищення десятикратного розміру мінімальної заробітної плати.";

/// The ЄСВ of a FOP for himself before 01.01.2016 ([`ESV_RATE`] not in force): the rate was that
/// of ч. 5 ст. 8 Закону № 2464-VI before Закон № 909-VIII.
pub const ESV_SELF_BEFORE_2016: &str = "Єдиний внесок підприємця за себе за періоди до 01.01.2016 програма не рахує: до цієї дати ставку внеску підприємця встановлювала ч. 11 ст. 8 Закону № 2464-VI в редакції до Закону № 909-VIII (34,7 відсотка), а не 22 відсотки. Нарахуйте внесок ручною операцією.";

/// Before 01.01.2018 ([`ESV_MAX_BASE_MULT`] not in force), the maximum ЄСВ base was a multiple of
/// the subsistence minimum, not of the minimum wage (п. 4 ч. 1 ст. 1 Закону № 2464-VI in its
/// versions of 01.01.2011, 01.10.2011, 01.01.2016).
pub const ESV_MAX_BASE_BEFORE_2018: &str = "Максимальну величину бази нарахування єдиного внеску за періоди до 01.01.2018 програма не визначає: до цієї дати її встановлювали в прожиткових мінімумах для працездатних осіб — п'ятнадцять, з 01.10.2011 — сімнадцять, з 01.01.2016 — двадцять п'ять (п. 4 ч. 1 ст. 1 Закону № 2464-VI в редакції до Закону № 2148-VIII).";

/// The error text (`esv_self_quarter_day`) for the quarterly ЄСВ deadline of a FOP for himself
/// before 13.10.2012 ([`ESV_SELF_QUARTER_DAY`] not in force; for a FOP on the general system,
/// before 01.01.2018).
pub const ESV_SELF_QUARTER_BEFORE: &str = "Строки сплати єдиного внеску ФОП за себе до 13.10.2012 (ФОП на загальній системі — до 01.01.2018) програма не веде: внесок сплачувався за рік, а не за квартал (ч. 8 ст. 9 Закону № 2464-VI, Інструкція № 21-5)";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::testing::TestApp;

    fn date(s: &str) -> Date {
        s.parse().unwrap()
    }

    /// Every built-in value of a new database reads as the type of its key on every date a value
    /// starts, and the list of descriptions is the list of keys.
    #[test]
    fn every_built_in_value_reads_as_its_type() {
        let t = TestApp::new();
        let starts: Vec<Date> = t
            .read(|ctx| Ok(ctx.app().builtin_norm_versions().to_vec()))
            .iter()
            .map(|b| b.version.valid_from)
            .collect();
        let mut read = std::collections::BTreeSet::new();
        for d in starts {
            for (code, r) in t.read(|ctx| Ok(read_all(ctx, d))) {
                match r {
                    Ok(true) => {
                        read.insert(code);
                    }
                    Ok(false) => {}
                    Err(e) => panic!("{code} on {d}: {e}"),
                }
            }
        }
        // Every norm of the core has a built-in version: its data file holds them all.
        let unseeded: Vec<&str> = NORM_DEFS
            .iter()
            .map(|d| d.code)
            .filter(|c| !read.contains(c))
            .collect();
        assert_eq!(unseeded, Vec::<&str>::new());
    }

    /// The values are those `ReadCtx::norm` reads, as their types: a rate kept as a fraction is
    /// that percent, a multiple times the minimum wage is the amount the decimals gave.
    #[test]
    fn the_typed_values_are_the_numbers_of_the_parameters() {
        let t = TestApp::new();
        let d = date("2026-03-01");
        t.read(|ctx| {
            let mw = MIN_WAGE.on(ctx, d)?;
            assert_eq!(mw.decimal(), ctx.norm(MIN_WAGE.code(), d)?);
            assert_eq!(ESV_RATE.on(ctx, d)?, Some(Percent::from_int(22)));
            assert_eq!(
                ESV_RATE.on(ctx, d)?.map(Percent::fraction),
                Some(ctx.norm(ESV_RATE.code(), d)?)
            );
            let base = ESV_MAX_BASE_MULT
                .on(ctx, d)?
                .map(|m| m.of(mw, Rounding::Kopeck));
            assert_eq!(
                base.map(Amount::decimal),
                Some(ctx.norm(MIN_WAGE.code(), d)? * ctx.norm(ESV_MAX_BASE_MULT.code(), d)?)
            );
            Ok(())
        });
    }

    /// The errors are those of `ReadCtx::norm`: a value not set on the date is the business
    /// error with the code and the date.
    #[test]
    fn a_value_not_set_on_the_date_is_the_error_of_the_parameters() {
        let t = TestApp::new();
        let d = date("1990-01-01");
        let typed = t.read(|ctx| Ok(MIN_WAGE.on(ctx, d).unwrap_err().to_string()));
        let by_code = t.read(|ctx| Ok(ctx.norm(MIN_WAGE.code(), d).unwrap_err().to_string()));
        assert_eq!(typed, by_code);
    }
}
