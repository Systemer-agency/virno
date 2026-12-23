//! The plan of a seeding: where the calendar starts, where it stops, how much the volume layer
//! generates, and how far a resumable seeding has come.

use std::fmt;

use chrono::{Datelike, NaiveDate};
use kernel::Period;
use serde::{Deserialize, Serialize};

/// How much the volume layer generates (`demo.seed {volume}`).
#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "DemoVolume")]
pub enum Volume {
    /// The story only, byte-identical to the seeding before the volume layer (the default).
    #[default]
    #[value(code = "OFF")]
    Off,
    /// The volume generators at 1/10 scale (100 ‰, at least one of every active kind), for the
    /// gate.
    #[value(code = "SMOKE")]
    Smoke,
    /// The volume generators at full scale, for a tester's database.
    #[value(code = "FULL")]
    Full,
}

impl Volume {
    /// The volume layer runs (`SMOKE` or `FULL`).
    pub fn is_on(self) -> bool {
        self != Volume::Off
    }

    /// The scale of the profiles in per mille: 0, 100, 1000.
    pub fn scale_per_mille(self) -> u32 {
        match self {
            Volume::Off => 0,
            Volume::Smoke => 100,
            Volume::Full => 1000,
        }
    }

    /// `per_month` at the scale of the mode, rounded half up, at least 1 when `per_month` is
    /// not zero; 0 with the volume off.
    pub fn scaled(self, per_month: u32) -> u32 {
        if per_month == 0 || !self.is_on() {
            return 0;
        }
        let scaled = (u64::from(per_month) * u64::from(self.scale_per_mille()) + 500) / 1000;
        // saturate: the demo: a count above u32 is capped
        u32::try_from(scaled).unwrap_or(u32::MAX).max(1)
    }
}

impl fmt::Display for Volume {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Where a seeding stops (`through`). Two cutoffs compare by [`Cutoff::last_date`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cutoff {
    /// The whole month: its parts run and it is closed (December together with the year).
    Month(Period),
    /// Months before the date are seeded whole. In the month of the date only the days up to the
    /// date run (the Day parts and the Month parts anchored to those days), and the month stays
    /// open. The last day of a month counts as the whole month ([`Cutoff::day`]).
    Day(NaiveDate),
}

impl Cutoff {
    /// The cutoff at the end of `date`: [`Cutoff::Month`] when it is the last day of its month.
    pub fn day(date: NaiveDate) -> Cutoff {
        let period = Period::of(date);
        if date == period.last_day() {
            Cutoff::Month(period)
        } else {
            Cutoff::Day(date)
        }
    }

    /// The default cutoff: the end of yesterday.
    pub fn yesterday(today: NaiveDate) -> Cutoff {
        // saturate: the day before a date in range exists
        Cutoff::day(today.pred_opt().unwrap_or(today))
    }

    /// `YYYY-MM` or `YYYY-MM-DD`.
    pub fn parse(text: &str) -> Option<Cutoff> {
        let text = text.trim();
        match text.len() {
            // saturate: a cutoff that is not a period is not one (the caller reports it)
            7 => text.parse::<Period>().ok().map(Cutoff::Month),
            10 => NaiveDate::parse_from_str(text, "%Y-%m-%d")
                // saturate: a cutoff that is not a date is not one (the caller reports it)
                .ok()
                .map(Cutoff::day),
            _ => None,
        }
    }

    /// The month the cutoff falls in.
    pub fn period(self) -> Period {
        match self {
            Cutoff::Month(p) => p,
            Cutoff::Day(d) => Period::of(d),
        }
    }

    /// The last seeded date.
    pub fn last_date(self) -> NaiveDate {
        match self {
            Cutoff::Month(p) => p.last_day(),
            Cutoff::Day(d) => d,
        }
    }

    /// The whole month `period` is inside the cutoff: its month-end parts run and it is closed.
    pub fn completes(self, period: Period) -> bool {
        match self {
            Cutoff::Month(p) => period <= p,
            Cutoff::Day(d) => period < Period::of(d),
        }
    }
}

impl fmt::Display for Cutoff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Cutoff::Month(p) => write!(f, "{p}"),
            Cutoff::Day(d) => write!(f, "{}", d.format("%Y-%m-%d")),
        }
    }
}

impl Serialize for Cutoff {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Cutoff {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Cutoff::parse(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("некоректна межа «{text}»")))
    }
}

/// How far the calendar has come: the days of `period` up to `day` are done (0 means none), the
/// month end of `period` is not. After the month end the cursor moves to the next month, day 0. Of
/// the next day (`day + 1`), `part` of its parts are done (a step of `demo.extend` also stops
/// between the parts of a day, because a day of a full database takes seconds and the budget of a
/// step is one). With every day of the month done, `end` of its un-anchored Month parts are done
/// too (a call may stop between them); once all of them are done, the closing is next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Cursor {
    pub period: Period,
    pub day: u32,
    /// The number of parts of day `day + 1` done. Omitted when zero, so a session saved before days
    /// could be split reads the same.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub part: u32,
    /// Omitted when zero, so a session saved before the month end could be split reads the same.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub end: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Cursor {
    /// Nothing of `period` is done yet.
    pub fn at(period: Period) -> Cursor {
        Cursor {
            period,
            day: 0,
            part: 0,
            end: 0,
        }
    }

    /// The days of `period` up to `day` are done, nothing of its month end.
    pub fn on(period: Period, day: u32) -> Cursor {
        Cursor {
            period,
            day,
            part: 0,
            end: 0,
        }
    }

    /// The days of `period` before `day` are done, and `part` of the parts of `day`.
    pub fn within(period: Period, day: u32, part: u32) -> Cursor {
        Cursor {
            part,
            ..Cursor::on(period, day.saturating_sub(1))
        }
    }

    /// The last date whose parts have run (the day before the start for a new seeding).
    pub fn done_through(self) -> NaiveDate {
        match self.period.first_day().with_day(self.day.max(1)) {
            Some(d) if self.day > 0 => d,
            // saturate: the day before the first of a month in range exists
            _ => self.period.first_day().pred_opt().unwrap_or(NaiveDate::MIN),
        }
    }

    /// Whether the days of the month are done and its end (the un-anchored Month parts, the
    /// closing) is next, that is, a call of the calendar stopped between the two. The cursor moves
    /// to the next month once the end has run.
    pub fn month_end_pending(self) -> bool {
        self.day > 0 && self.day == self.period.last_day().day()
    }
}

/// The plan of a seeding of a volume mode: the calendar from `start` to `through`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedPlan {
    /// The first month of the calendar (January of the template's first year in volume modes).
    pub start: Period,
    pub through: Cutoff,
    pub volume: Volume,
    /// Whether the parts that write the labels of management accounting run
    /// ([`super::DemoPart::labels`]); `false` gives the same database without them
    /// (`demo.seed {analytics: false}`: the run B of the gate A/B on a demo database). A session
    /// saved before this field has the labels.
    #[serde(default = "labels_on")]
    pub labels: bool,
}

/// The default of [`SeedPlan::labels`].
fn labels_on() -> bool {
    true
}

impl SeedPlan {
    /// The number of months in the calendar, including the month of the cutoff.
    pub fn months(&self) -> u32 {
        // saturate: the demo: a calendar that ends before it starts has no months
        u32::try_from(self.start.months_until(self.through.period()) + 1).unwrap_or(0)
    }
}

/// The months of the story within the calendar: `first..=through` of `year`. The story year is the
/// first year of the calendar; a template with a span tells its story in the last months.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryMonths {
    pub year: i32,
    pub first: u32,
    pub through: u32,
}

impl StoryMonths {
    /// `period` is a month of the story (its month parts run there without
    /// [`DemoPart::multi_year`](super::DemoPart::multi_year)).
    pub fn contains(&self, period: Period) -> bool {
        period.year() == self.year && (self.first..=12).contains(&period.month())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn p(y: i32, m: u32) -> Period {
        Period::new(y, m).unwrap()
    }

    #[test]
    fn volumes_and_their_scale() {
        assert_eq!(Volume::default(), Volume::Off);
        assert_eq!(Volume::parse("SMOKE"), Some(Volume::Smoke));
        assert_eq!(Volume::parse("big"), None);
        assert_eq!(Volume::Full.scaled(130), 130);
        // 1/10 rounded half up, at least one
        assert_eq!(Volume::Smoke.scaled(130), 13);
        assert_eq!(Volume::Smoke.scaled(125), 13);
        assert_eq!(Volume::Smoke.scaled(3), 1);
        assert_eq!(Volume::Smoke.scaled(0), 0);
        assert_eq!(Volume::Off.scaled(130), 0);
        assert_eq!(serde_json::to_value(Volume::Full).unwrap(), "FULL");
    }

    #[test]
    fn cutoffs() {
        let c = Cutoff::parse("2026-02").unwrap();
        assert_eq!(c, Cutoff::Month(p(2026, 2)));
        assert_eq!(c.last_date(), d("2026-02-28"));
        assert!(c.completes(p(2026, 2)) && !c.completes(p(2026, 3)));
        let c = Cutoff::parse("2026-11-16").unwrap();
        assert_eq!(c, Cutoff::Day(d("2026-11-16")));
        assert!(c.completes(p(2026, 10)) && !c.completes(p(2026, 11)));
        assert_eq!(c.to_string(), "2026-11-16");
        // The last day of a month is the whole month.
        assert_eq!(
            Cutoff::parse("2026-10-31"),
            Some(Cutoff::Month(p(2026, 10)))
        );
        assert_eq!(
            Cutoff::yesterday(d("2026-11-01")),
            Cutoff::Month(p(2026, 10))
        );
        assert_eq!(
            Cutoff::yesterday(d("2026-11-17")),
            Cutoff::Day(d("2026-11-16"))
        );
        assert_eq!(Cutoff::parse("2026-13"), None);
        assert_eq!(Cutoff::parse("2026-02-30"), None);
        let json = serde_json::to_value(Cutoff::Day(d("2026-11-16"))).unwrap();
        assert_eq!(json, "2026-11-16");
        assert_eq!(
            serde_json::from_value::<Cutoff>(json).unwrap(),
            Cutoff::Day(d("2026-11-16"))
        );
    }

    #[test]
    fn cursors_and_plans() {
        assert_eq!(Cursor::at(p(2025, 1)).done_through(), d("2024-12-31"));
        let c = Cursor::on(p(2026, 11), 16);
        assert_eq!(c.done_through(), d("2026-11-16"));
        assert!(!c.month_end_pending());
        assert!(!Cursor::at(p(2026, 11)).month_end_pending());
        let end = Cursor::on(p(2026, 2), 28);
        assert!(end.month_end_pending());
        assert_eq!(end.done_through(), d("2026-02-28"));
        // A session saved before `end` existed reads the same from its serde form.
        let json = serde_json::to_value(end).unwrap();
        assert_eq!(json, serde_json::json!({"period": "2026-02", "day": 28}));
        let parts = Cursor { end: 2, ..end };
        assert_eq!(serde_json::from_value::<Cursor>(json).unwrap(), end);
        let json = serde_json::to_value(parts).unwrap();
        assert_eq!(json["end"], 2);
        assert_eq!(serde_json::from_value::<Cursor>(json).unwrap(), parts);
        assert!(parts.month_end_pending());
        // A day split between steps: the days before it done, the parts of it counted.
        let within = Cursor::within(p(2026, 11), 17, 3);
        assert_eq!(within.done_through(), d("2026-11-16"));
        assert!(!within.month_end_pending());
        let json = serde_json::to_value(within).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"period": "2026-11", "day": 16, "part": 3})
        );
        assert_eq!(serde_json::from_value::<Cursor>(json).unwrap(), within);
        let plan = SeedPlan {
            start: p(2025, 1),
            through: Cutoff::Day(d("2026-11-16")),
            volume: Volume::Full,
            labels: true,
        };
        assert_eq!(plan.months(), 23);
        let story = StoryMonths {
            year: 2026,
            first: 10,
            through: 12,
        };
        assert!(story.contains(p(2026, 10)) && story.contains(p(2026, 12)));
        assert!(!story.contains(p(2026, 9)) && !story.contains(p(2027, 10)));
    }
}
