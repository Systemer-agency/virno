//! «Розподіл у часі»: the object of a deferred expense or deferred income, the subconto of 39
//! «Витрати майбутніх періодів» and of 69 «Доходи майбутніх періодів».
//!
//! This module holds the part that belongs to the format of epoch 9: the subconto kind and its
//! catalog. An account with entries keeps its subconto kinds (`engine.chart_attributes_frozen`): a
//! kind added after the launch would not reach the databases where 39 and 69 already have entries.
//! So the kind is in the chart of e9, and every entry on these accounts can name its object from
//! the first day. The card holds the schedule by months: the month of the first share and the
//! number of months ([`DeferralData`]). The amount, the method by days, «Адреса витрати» and the
//! closing step «Списання ВМП і визнання ДМП» come later: new fields of the card are additive (its
//! data is JSON).
//!
//! The balance sheet reads the schedule: the part of 39 to be written off later than twelve months
//! after the balance date is a non-current asset, line 1090; the rest stays in the current assets,
//! line 1170 (1190 of form № 1-мс). No entry is made for it ([`WriteOffSchedule::non_current`]).
//!
//! Norms: НП(С)БО 16 п. 6, 7: an expense is recognized in the period of the income it serves, and
//! an expense paid ahead is kept as a deferred expense (unverified: the wording of п. 7); НП(С)БО
//! 15 п. 5, 6: income received ahead is deferred income (unverified); НП(С)БО 1 розд. I п. 3: a
//! current asset is to be used within the operating cycle or twelve months of the balance date,
//! every other asset is non-current; 69 is in line 1665.

use kernel::{Amount, Date, Exact, Period, Rounding, dates};

use crate::app::CoreBuilder;
use crate::core_catalogs::data_error;
use crate::error::{FieldError, Result};
use crate::meta::CatalogTypeMeta;
use crate::platform::meta::sections::Visibility;
use crate::posting::PostingReads;
use crate::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldSet};

/// The code of the catalog of deferral objects (also the subconto kind of 39 and 69).
pub const DEFERRAL: &str = "deferral";

crate::catalog_kind!(
    /// «Об'єкт розподілу в часі»: a deferred expense (39) or a deferred income (69) with its
    /// schedule.
    pub Deferral = DEFERRAL
);

/// The longest schedule of a card, in months (50 years): a longer one is a slip of the keyboard.
const MAX_MONTHS: i64 = 600;

/// The card of a deferral object (`deferral.data`): its schedule by months.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct DeferralData {
    /// Any day of the month of the first share.
    #[field(
        label = "Списання з",
        hint = "Місяць, за який списують (визнають) першу частку",
        summary
    )]
    pub write_off_start: Option<Date>,
    #[field(
        label = "Строк списання, міс.",
        hint = "Кількість місяців, на які рівними частками розподілено суму. За ним баланс відносить до необоротних активів частину, яку спишуть пізніше ніж через 12 місяців після дати балансу",
        summary
    )]
    pub write_off_months: Option<i64>,
}
crate::typed_catalog!(Deferral => DeferralData);

/// An even schedule by months: a share for every month from `first`, written off on its last day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteOffSchedule {
    first: Period,
    months: i32,
}

impl WriteOffSchedule {
    /// The schedule of a card (`writeOffStart`, `writeOffMonths`); `None` while the card does not give both.
    pub fn of(start: Option<Date>, months: Option<i64>) -> Option<Self> {
        // saturate: more months than an `i32` holds is no schedule (the card takes up to `MAX_MONTHS`)
        let months = i32::try_from(months?).ok().filter(|m| *m > 0)?;
        Some(WriteOffSchedule {
            first: Period::of(start?),
            months,
        })
    }

    /// The months of the schedule that end after `date`.
    fn months_after(self, date: Date) -> i32 {
        let of_date = Period::of(date);
        let next = if of_date.last_day() > date {
            of_date
        } else {
            of_date.next()
        };
        let passed = self.first.months_until(next).max(0);
        (self.months - passed).max(0)
    }

    /// The part of `balance` to be written off later than twelve months after the balance date
    /// `date` (НП(С)БО 1 розд. I п. 3): the balance is spread evenly over the months still ahead. A
    /// schedule that is over leaves nothing to a later year.
    pub fn non_current(self, balance: Amount, date: Date) -> Amount {
        let ahead = self.months_after(date);
        // The last day of a month stays the last day of the month a year later (28.02 → 29.02).
        let year_later = dates::add_years(date, 1);
        let year_later = if Period::of(date).last_day() == date {
            Period::of(year_later).last_day()
        } else {
            year_later
        };
        let later = self.months_after(year_later);
        if later == 0 {
            return Amount::ZERO;
        }
        (Exact::from(balance) * Exact::new(later.into()))
            .checked_div(Exact::new(ahead.into()))
            // saturate: `ahead` is not less than `later`, which is positive here
            .unwrap_or(Exact::ZERO)
            .round(Rounding::Kopeck)
    }
}

/// The schedule of a card: both parts or none, a whole number of months.
impl CatalogInvariants for Deferral {
    type Reading = CardDraft<Deferral>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = <DeferralData as FieldSet>::F;
        let d = &card.data;
        if d.write_off_months
            .is_some_and(|m| !(1..=MAX_MONTHS).contains(&m))
        {
            errors.push(data_error(
                f.write_off_months,
                format!("Строк списання — від 1 до {MAX_MONTHS} місяців"),
            ));
        }
        match (d.write_off_start, d.write_off_months) {
            (Some(_), None) => errors.push(data_error(
                f.write_off_months,
                "Вкажіть строк списання: без нього графіка немає",
            )),
            (None, Some(_)) => errors.push(data_error(
                f.write_off_start,
                "Вкажіть місяць, з якого починається списання",
            )),
            (Some(_), Some(_)) | (None, None) => {}
        }
        Ok(())
    }
}

/// Registers the catalog and the subconto kind (after the subconto kinds of the core catalogs,
/// `catalogs::register`).
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.catalog(
        CatalogTypeMeta::of(
            DEFERRAL,
            "Об'єкт розподілу в часі",
            "Об'єкти розподілу в часі",
        )
        // An object in the books of one organization, like a non-current asset: the schedule writes
        // the entries of that organization.
        .org_scoped()
        .data_of::<DeferralData>()
        // 39 and 69 are articles of the balance sheet of a legal entity (НП(С)БО 1)
        .applies(Visibility::legal_entity()),
    )
    .typed::<Deferral>()
    .invariants();
    // A balance per object: the amount not yet written off or recognized. The mirror «balance of 39
    // / 69 per object = amount − the shares of the schedule» (Т1) is checked against it.
    app.subconto_kind(
        DEFERRAL,
        "Об'єкти розподілу в часі",
        Some(DEFERRAL),
        crate::app::SubcontoMode::BalanceAndTurnover,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::chart::subconto::Analytics;
    use crate::accounting::chart::{ChartAccount, acc};

    /// НП(С)БО 1 розд. I п. 3: 36 000 for 36 months from December 2026 leave 35 000 on 31.12.2026;
    /// 12 of the 35 months ahead end by 31.12.2027, the other 23 are non-current.
    #[test]
    fn the_part_beyond_twelve_months_is_non_current() {
        let uah = |v: i64| Amount::from_int(v);
        let s = WriteOffSchedule::of(Some(kernel::date!(2026, 12, 1)), Some(36)).unwrap();
        let at = |balance, date| s.non_current(balance, date);
        assert_eq!(at(uah(35_000), kernel::date!(2026, 12, 31)), uah(23_000));
        // A balance date inside a month: December 2026 is still ahead, 12 months of 36 end by
        // 15.12.2027.
        assert_eq!(at(uah(36_000), kernel::date!(2026, 12, 15)), uah(24_000));
        assert_eq!(at(uah(23_000), kernel::date!(2027, 12, 31)), uah(11_000));
        // 11 months ahead: all of the balance is current
        assert_eq!(at(uah(11_000), kernel::date!(2028, 12, 31)), Amount::ZERO);
        // the schedule is over
        assert_eq!(at(uah(500), kernel::date!(2030, 1, 31)), Amount::ZERO);
        // Before the start of the schedule: March 2027 – February 2029, 10 months of 24 by
        // 31.12.2027.
        let later = WriteOffSchedule {
            first: kernel::period!(2027, 3),
            months: 24,
        };
        assert_eq!(
            later.non_current(uah(24_000), kernel::date!(2026, 12, 31)),
            uah(14_000)
        );
        // The last day of February of a common year and of a leap year.
        let leap = WriteOffSchedule {
            first: kernel::period!(2027, 3),
            months: 13,
        };
        assert_eq!(
            leap.non_current(uah(13_000), kernel::date!(2027, 2, 28)),
            uah(1_000)
        );
    }

    /// The kind is on 39 after its expense item and alone on 69, optional on both: entries in older
    /// databases name no object, and a kind can only be appended to an account with entries
    /// (`engine.chart_attributes_frozen`).
    #[test]
    fn the_deferral_is_the_subconto_of_39_and_69() {
        fn kinds<A: Analytics>(_: &ChartAccount<A>) -> &'static [&'static str] {
            A::KINDS
        }
        assert_eq!(kinds(&acc::PREPAID_EXPENSES), ["expense_item", DEFERRAL]);
        assert_eq!(kinds(&acc::DEFERRED_INCOME), [DEFERRAL]);
    }
}
