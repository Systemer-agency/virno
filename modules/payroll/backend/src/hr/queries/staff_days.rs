//! The days of a month on which a person is on a list. This is the single rule behind the average
//! numbers in every form: рядок 091 of J0500111 and the category of an enterprise
//! ([`crate::hr::queries::headcount`]), № 1-підприємництво ([`crate::hr::queries::workers`]) and
//! № 1-ПВ ([`crate::payroll::reports::stat::staff`]). `cargo xtask check-deps` (`staff-days`) keeps
//! it the only one: reading a day off from the previous working day, the core of every such count,
//! happens only here.
//!
//! * The staff (п. 3.2): a person counts once a day, by any of their main records (Інструкція зі
//!   статистики кількості працівників, наказ Держкомстату від 28.09.2005 № 286, п. 2.6.1:
//!   «враховується … один раз за місцем основної роботи»). A person dismissed on the 10th and hired
//!   again on the 20th on a new card is on the list from the 20th, whichever card comes first; two
//!   main records on one day are one person.
//! * A day off, a holiday or a non-working day takes the number of the previous working day
//!   (п. 3.2.1; п. 3.3 абз. 3 for people not on the staff).
//! * The rule of the form ([`ListRule`]) says which leaves take a person off the average list: the
//!   maternity and the child care leaves for the forms of Instruction № 286 (п. 3.2.2); the forms
//!   on labour also leave out the mobilized, those whose average earnings are kept for military
//!   service, the suspended and the unpaid leaves of martial law (Роз'яснення до № 1-ПВ, розд. ІІ
//!   п. 3).
//! * People not on the staff (п. 3.3): an external combined job or a civil-law contract is a whole
//!   unit for every day it is in force, a day off at the level of the previous working day; a day
//!   on which the person is on the staff list is not counted again (п. 2.6.2).

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::hr::documents::vacation::{VacationHeader, VacationKind};
use crate::hr::model::calendar::{Calendar, days};
use crate::hr::queries::discipline::posted;
use crate::hr::queries::employment::doc_types;
use crate::hr::queries::employment::{AbsenceKind, Absences, Timeline};

/// Which leaves take a person off the average list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListRule {
    /// Інструкція № 286 п. 3.2.2: J0500111 ряд. 091, the category of an enterprise (ст. 2 Закону
    /// № 996-XIV), № 1-підприємництво гр. 1.
    Instruction286,
    /// № 1-ПВ (Роз'яснення, розд. ІІ п. 3; п. 3.2.2 Інструкції № 286): also leaves out the
    /// mobilized, military service with the average earnings, the suspension and the unpaid leaves
    /// of martial law.
    Form1Pv,
}

impl ListRule {
    /// The absences that take a person off the average list.
    fn excluded(self) -> &'static [AbsenceKind] {
        match self {
            ListRule::Instruction286 => &[AbsenceKind::Maternity, AbsenceKind::ChildCare],
            ListRule::Form1Pv => &[
                AbsenceKind::Maternity,
                AbsenceKind::ChildCare,
                AbsenceKind::Mobilization,
                AbsenceKind::MilitaryAverage,
                AbsenceKind::Suspension,
            ],
        }
    }
}

/// A main record of a person.
#[derive(Clone, Copy)]
pub struct Card<'a> {
    pub employee: &'a Id,
    pub timeline: &'a Timeline,
}

/// A calendar day on which a person is on the average list: the card listed on `listed_on`, which
/// is the day itself or, for a day off, the previous working day (п. 3.2.1).
#[derive(Clone, Copy)]
pub struct StaffDay<'c> {
    pub day: NaiveDate,
    pub listed_on: NaiveDate,
    pub card: &'c Card<'c>,
}

/// What the rule reads from an organization: the absences, the production calendar and the unpaid
/// leaves of martial law (employee, from, to; read only by [`ListRule::Form1Pv`]).
pub struct StaffRules {
    absences: Absences,
    cal: Calendar,
    martial: Vec<(Id, NaiveDate, NaiveDate)>,
}

impl StaffRules {
    /// The rules of `org`: the posted absences, the calendar from the norms and the posted leaves
    /// «без збереження заробітної плати на прохання працівника під час воєнного стану» (ч. 3 ст. 12
    /// Закону № 2136-IX: без обмеження строку ч. 1 ст. 26 Закону «Про відпустки»).
    pub fn load(ctx: &dyn PostingReads, org: &Id) -> Result<Self> {
        let mut martial = Vec::new();
        for d in posted(ctx, org, doc_types::VACATION, None)? {
            if d.header.read(VacationHeader::F.vacation_kind)? != Some(VacationKind::UnpaidMartial)
            {
                continue;
            }
            if let (Some(e), Some(f), Some(t)) = (
                d.header.read(VacationHeader::F.employee)?.map(|e| e.id()),
                d.header.read(VacationHeader::F.start_date)?,
                d.header.read(VacationHeader::F.end_date)?,
            ) {
                martial.push((e, f, t));
            }
        }
        Ok(StaffRules::of(
            Absences::load(ctx, org, None)?,
            Calendar::load(ctx)?,
            martial,
        ))
    }

    /// The rules built from given absences, calendar and unpaid leaves of martial law.
    pub fn of(absences: Absences, cal: Calendar, martial: Vec<(Id, NaiveDate, NaiveDate)>) -> Self {
        StaffRules {
            absences,
            cal,
            martial,
        }
    }

    pub fn calendar(&self) -> &Calendar {
        &self.cal
    }

    pub fn absences(&self) -> &Absences {
        &self.absences
    }

    /// On a leave of `kind` on the day `d`.
    pub fn absent(&self, employee: &Id, d: NaiveDate, kind: AbsenceKind) -> bool {
        self.absences
            .overlapping(employee, d, d)
            .into_iter()
            .any(|a| a.kind == kind)
    }

    /// The first of `cards` (the main records of one person) that is on the average list on day `d`
    /// by `rule`; `None` if the person is not on it.
    pub fn listed_card<'c>(
        &self,
        rule: ListRule,
        cards: &'c [Card<'c>],
        d: NaiveDate,
    ) -> Option<&'c Card<'c>> {
        cards.iter().find(|c| {
            c.timeline.terms_on(d).is_some()
                && !self
                    .absences
                    .overlapping(c.employee, d, d)
                    .into_iter()
                    .any(|a| rule.excluded().contains(&a.kind))
                && (rule != ListRule::Form1Pv
                    || !self
                        .martial
                        .iter()
                        .any(|(e, f, t)| e == c.employee && *f <= d && d <= *t))
        })
    }

    /// The calendar days of `p` on which the person of `cards` is counted in the average number of
    /// staff (п. 3.2), each with the card on the list on its working day. A day counts once,
    /// however many cards there are.
    pub fn staff_days<'c>(
        &self,
        rule: ListRule,
        cards: &'c [Card<'c>],
        p: Period,
    ) -> Vec<StaffDay<'c>> {
        days(p.first_day(), p.last_day())
            .filter_map(|day| {
                let listed_on = previous_working_day(&self.cal, day);
                self.listed_card(rule, cards, listed_on)
                    .map(|card| StaffDay {
                        day,
                        listed_on,
                        card,
                    })
            })
            .collect()
    }

    /// The calendar days of `p` on which a person not on the staff is counted in the average number
    /// of people not on the staff (п. 3.3): the contract or the job is in force (`in_force`) on the
    /// working day of that day, and the person is not on the staff list then (`on_staff`,
    /// п. 2.6.2).
    pub fn non_staff_days(
        &self,
        p: Period,
        in_force: impl Fn(NaiveDate) -> bool,
        on_staff: impl Fn(NaiveDate) -> bool,
    ) -> Vec<NaiveDate> {
        days(p.first_day(), p.last_day())
            .filter(|d| {
                let w = previous_working_day(&self.cal, *d);
                in_force(w) && !on_staff(w)
            })
            .collect()
    }

    /// The first day that the lists of `p` read: the working day of the first day of the month,
    /// which may fall in the previous month (a contract until Friday is counted on the weekend
    /// after it).
    pub fn first_read_day(&self, p: Period) -> NaiveDate {
        previous_working_day(&self.cal, p.first_day()).min(p.first_day())
    }
}

/// The day itself when it is a working day, otherwise the last working day before it
/// (Інструкція № 286, п. 3.2.1). A run of non-working days is never longer than a few weeks;
/// the search stops after 31 days.
fn previous_working_day(cal: &Calendar, d: NaiveDate) -> NaiveDate {
    let mut r = d;
    for _ in 0..31 {
        if cal.is_working_day(r) {
            return r;
        }
        match r.pred_opt() {
            Some(prev) => r = prev,
            None => break,
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hr::queries::employment::{Segment, Terms};
    use proptest::prelude::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
    }

    fn timeline(spans: &[(u32, Option<u32>)]) -> Timeline {
        Timeline {
            segments: spans
                .iter()
                .map(|(f, t)| Segment {
                    from: d(*f),
                    to: t.map(d),
                    terms: Terms {
                        salary: Amount::from_int(10_000),
                        rate: crate::hr::model::work_rate::WorkRate::FULL,
                        position: None,
                        division: None,
                        schedule: None,
                        expense_account: None,
                        hourly: false,
                        expense_item: None,
                        dims: engine::analytics::Analytics::new(),
                    },
                    source: None,
                })
                .collect(),
        }
    }

    fn rules() -> StaffRules {
        StaffRules::of(Absences::default(), Calendar::martial(), Vec::new())
    }

    fn november() -> Period {
        Period::new(2026, 11).unwrap()
    }

    #[test]
    fn a_day_off_takes_the_previous_working_day() {
        // Friday 13.11.2026 the last day: Saturday 14 and Sunday 15 are on the list too
        let r = rules();
        let ids = [Id::new()];
        let tls = [timeline(&[(1, Some(13))])];
        let cards = [Card {
            employee: &ids[0],
            timeline: &tls[0],
        }];
        let days = r.staff_days(ListRule::Instruction286, &cards, november());
        let last = days.last().unwrap();
        assert_eq!((last.day, last.listed_on), (d(15), d(13)));
    }

    #[test]
    fn a_rehire_on_a_new_card_counts_the_person_once() {
        // Dismissed on 10.11 and hired again on 20.11 on a new card: 2–10.11 and 20–30.11, 9 + 11
        // days (Sunday 1.11 takes Friday 30.10, which is before the first card).
        let r = rules();
        let ids = [Id::new(), Id::new()];
        let tls = [timeline(&[(1, Some(10))]), timeline(&[(20, None)])];
        let cards = [
            Card {
                employee: &ids[1],
                timeline: &tls[1],
            },
            Card {
                employee: &ids[0],
                timeline: &tls[0],
            },
        ];
        assert_eq!(
            r.staff_days(ListRule::Instruction286, &cards, november())
                .len(),
            20
        );
    }

    proptest! {
        /// A person is on the list at most once per calendar day, whatever the cards and their
        /// overlaps (п. 2.6.1), and every listed day is a day of a card.
        #[test]
        fn a_person_is_one_day_a_day(
            spans in prop::collection::vec((1u32..=30, prop::option::of(0u32..=30)), 1..5),
        ) {
            let r = rules();
            let tls: Vec<Timeline> = spans
                .iter()
                .map(|(f, len)| timeline(&[(*f, len.map(|l| (f + l).min(30)))]))
                .collect();
            let ids: Vec<Id> = tls.iter().map(|_| Id::new()).collect();
            let cards: Vec<Card<'_>> = ids
                .iter()
                .zip(&tls)
                .map(|(employee, timeline)| Card { employee, timeline })
                .collect();
            let days = r.staff_days(ListRule::Form1Pv, &cards, november());
            prop_assert!(days.windows(2).all(|w| w[0].day < w[1].day));
            prop_assert!(days.len() <= 30);
            for s in &days {
                prop_assert!(s.listed_on <= s.day);
                prop_assert!(s.card.timeline.terms_on(s.listed_on).is_some());
            }
            // The union of the cards: a day of any card is a day of the person.
            let any = |w: NaiveDate| tls.iter().any(|t| t.terms_on(w).is_some());
            let expected = days_of(&r, november(), any);
            prop_assert_eq!(days.len(), expected);
        }
    }

    /// The days of `p` whose working day satisfies `on`, by the rule for people not on the staff.
    fn days_of(r: &StaffRules, p: Period, on: impl Fn(NaiveDate) -> bool) -> usize {
        r.non_staff_days(p, on, |_| false).len()
    }
}
