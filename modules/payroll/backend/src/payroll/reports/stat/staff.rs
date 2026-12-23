//! The staff list of the statistical forms (Інструкція зі статистики кількості працівників, наказ
//! Держкомстату від 28.09.2005 № 286, z1442-05, ред. від 04.12.2023; Роз'яснення щодо показників
//! форми № 1-ПВ (місячна) від 28.11.2024 № 19.1.2-12/24-24, розд. ІІ п. 3):
//!
//! * облікова кількість на день (розд. 2): the main records employed on the day, including women on
//!   maternity or child care leave, the mobilized and the suspended (п. 2.5);
//! * середньооблікова кількість (п. 3.2): the list of every calendar day (a day off takes the
//!   previous working day, п. 3.2.1) without maternity and child care leave (п. 3.2.2) and, by the
//!   Роз'яснення to 1-ПВ, without the mobilized, the employees with a suspended contract and those
//!   on leave without pay «без обмеження строку» under martial law (ч. 3 ст. 12 Закону № 2136-IX,
//!   the vacation kind `UNPAID_MARTIAL`). The tax form J0500111 (ряд. 091) keeps the narrower rule
//!   of Інструкція № 286 ([`crate::hr::queries::headcount`]);
//! * a part-time employee is a whole unit (п. 2.4.3); an internal combined job counts once, by the
//!   main record (п. 2.6.1);
//! * середня кількість позаштатних (п. 3.3): external combined jobs and civil-law contractors, a
//!   whole unit for every day of the contract; a contractor who is on the staff of the same
//!   employer is counted once, on the staff (п. 2.6.2). A gig contract is a civil-law contract
//!   (ст. 1 ч. 1 п. 1 Закону № 1667-IX).
//!
//! Averages are rounded by the even-digit rule (додаток, п. 3).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::prelude::*;

use crate::hr::PersonInfo;
use crate::hr::days;
use crate::hr::{AbsenceKind, Timeline};
use crate::hr::{Card, ListRule, StaffRules};
use crate::hr::{Employee, EmploymentType};
use crate::payroll::model::catalogs::gph_contract::GPH_CONTRACT;
use crate::payroll::reports::stat::hours::MonthHours;

/// One employee record with what the forms need.
#[derive(Debug, Clone)]
pub struct Record {
    pub emp: Employee,
    pub tl: Timeline,
    pub person: String,
    pub female: bool,
    /// The person card has no sex (`hr::person_sex`): the individual is counted as a man, and the
    /// quarterly form warns (as J0500111 does).
    pub sex_unset: bool,
    pub name: String,
    /// Contracts of a civil-law contractor, `(from, to)`; if empty, the card applies.
    pub contracts: Vec<(NaiveDate, NaiveDate)>,
}

/// The staff list of an organization for the forms of Держстат.
pub struct StatList {
    pub records: Vec<Record>,
    /// The shared rule for days on the lists ([`crate::hr::queries::staff_days`]).
    rules: StaffRules,
}

/// What the forms on labour read of «Зарплата» for a month (`crate::payroll::labour_facts`).
pub struct LabourFacts {
    /// Staff hours by person and code (№ 1-ПВ ряд. 1060).
    pub hours: MonthHours,
    /// The civil-law contracts in force by employee: `(from, to)`.
    pub contracts: BTreeMap<Id, Vec<(NaiveDate, NaiveDate)>>,
}

/// Rounds an average to a whole number by the even-digit rule (Інструкція № 286, додаток, п. 3).
pub fn round_even(x: Decimal) -> i64 {
    // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
    // nothing to the books
    kernel::Rounding::even_digit(x, 0).try_into().unwrap_or(0)
}

impl StatList {
    pub fn load(ctx: &dyn PostingReads, org: &Id) -> Result<Self> {
        let contracts_on = ctx.app().catalog_meta(GPH_CONTRACT).is_some();
        let mut records = Vec::new();
        for emp in Employee::list(ctx, org)? {
            let tl = Timeline::load(ctx, org, &emp)?;
            let info = PersonInfo::of(ctx, &emp)?;
            let mut contracts = Vec::new();
            if emp.employment.is_contractor() && contracts_on {
                for c in ctx.catalog_items(GPH_CONTRACT, Some(org))? {
                    if c.deletion_mark || c.data.get_id("employee")? != Some(emp.id) {
                        continue;
                    }
                    if let (Some(f), Some(t)) = (c.data.get_date("from")?, c.data.get_date("to")?) {
                        contracts.push((f, t));
                    }
                }
            }
            records.push(Record {
                person: emp.person_key(),
                female: info.female_for_reports(),
                sex_unset: !info.sex_known(),
                name: emp.name.clone(),
                emp,
                tl,
                contracts,
            });
        }
        Ok(StatList {
            records,
            rules: StaffRules::load(ctx, org)?,
        })
    }

    /// The records' civil-law contracts, keyed by employee.
    pub fn contracts(&self) -> BTreeMap<Id, Vec<(NaiveDate, NaiveDate)>> {
        self.records
            .iter()
            .filter(|r| !r.contracts.is_empty())
            .map(|r| (r.emp.id, r.contracts.clone()))
            .collect()
    }

    /// On the list of the day (облікова кількість, розд. 2): a main record employed on the day.
    pub fn on_list(&self, r: &Record, d: NaiveDate) -> bool {
        r.emp.employment == EmploymentType::Main && r.tl.terms_on(d).is_some()
    }

    /// Whether the record counts in the average number on the day (п. 3.2.2 and the Роз'яснення to
    /// 1-ПВ розд. ІІ п. 3): the rule [`ListRule::Form1Pv`] of the shared function for days on the
    /// list.
    pub fn in_average(&self, r: &Record, d: NaiveDate) -> bool {
        r.emp.employment == EmploymentType::Main
            && self
                .rules
                .listed_card(
                    ListRule::Form1Pv,
                    &[Card {
                        employee: &r.emp.id,
                        timeline: &r.tl,
                    }],
                    d,
                )
                .is_some()
    }

    /// On maternity leave on the day (1-ПВ (кв.) ряд. 3090).
    pub fn on_maternity(&self, r: &Record, d: NaiveDate) -> bool {
        self.rules.absent(&r.emp.id, d, AbsenceKind::Maternity)
    }

    /// On leave to care for a child on the day (ряд. 3100).
    pub fn on_child_care(&self, r: &Record, d: NaiveDate) -> bool {
        self.rules.absent(&r.emp.id, d, AbsenceKind::ChildCare)
    }

    /// Whether the individual counts as staff in the average list on the day (by the main record):
    /// if so, the day's accruals go to the staff fund (Інструкція № 5 п. 1.5 абз. 3; ряд. 1070).
    pub fn person_in_average(&self, person: &str, d: NaiveDate) -> bool {
        self.records
            .iter()
            .any(|r| r.person == person && self.in_average(r, d))
    }

    /// Whether the individual counts as staff in the average list on any day of the month: if so,
    /// the month's accruals go to the staff fund
    /// ([`crate::payroll::reports::stat::fund::FundLine::staff`]).
    pub fn person_in_average_in(&self, person: &str, p: Period) -> bool {
        days(p.first_day(), p.last_day()).any(|d| self.person_in_average(person, d))
    }

    /// Whether the individual is on the staff list on the day (employed by any main record).
    pub fn person_on_list(&self, person: &str, d: NaiveDate) -> bool {
        self.records
            .iter()
            .any(|r| r.person == person && self.on_list(r, d))
    }

    /// The unrounded average number of staff in a month, optionally of women only.
    pub fn average(&self, p: Period, women: bool) -> Decimal {
        // Groups the main records by person, who counts once a day through any of them.
        let mut persons: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
        for r in &self.records {
            if r.emp.employment == EmploymentType::Main {
                persons.entry(r.person.as_str()).or_default().push(r);
            }
        }
        let mut total = 0usize;
        for records in persons.values() {
            if women && !records.iter().any(|r| r.female) {
                continue;
            }
            let cards: Vec<Card<'_>> = records
                .iter()
                .map(|r| Card {
                    employee: &r.emp.id,
                    timeline: &r.tl,
                })
                .collect();
            total += self.rules.staff_days(ListRule::Form1Pv, &cards, p).len();
        }
        Decimal::from(total) / Decimal::from(p.days())
    }

    /// A non-staff record is in force on the day: the contract of a contractor, else the card.
    fn non_staff_in_force(&self, r: &Record, d: NaiveDate) -> bool {
        if r.emp.employment.is_contractor() && !r.contracts.is_empty() {
            r.contracts.iter().any(|(f, t)| *f <= d && d <= *t)
        } else {
            r.tl.terms_on(d).is_some()
        }
    }

    /// The average number of non-staff individuals in a month (п. 3.3): external combined jobs
    /// (`external`) or civil-law contractors, including gig specialists. An individual who is on
    /// the staff that day is not counted (п. 2.6.2).
    pub fn non_staff_average(&self, p: Period, external: bool) -> Decimal {
        let mut by_person: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
        for r in &self.records {
            let fits = if external {
                r.emp.employment == EmploymentType::ExternalCombo
            } else {
                r.emp.employment.is_contractor()
            };
            if fits {
                by_person.entry(&r.person).or_default().push(r);
            }
        }
        let mut total = 0usize;
        for (person, recs) in by_person {
            total += self
                .rules
                .non_staff_days(
                    p,
                    |w| recs.iter().any(|r| self.non_staff_in_force(r, w)),
                    |w| self.person_on_list(person, w),
                )
                .len();
        }
        Decimal::from(total) / Decimal::from(p.days())
    }

    /// Employment spans of a main record: `(first day, last day)` of continuous employment
    /// (a transfer does not break a span).
    pub fn spans(r: &Record) -> Vec<(NaiveDate, Option<NaiveDate>)> {
        let mut out: Vec<(NaiveDate, Option<NaiveDate>)> = Vec::new();
        for s in &r.tl.segments {
            match out.last_mut() {
                Some(last) if last.1.and_then(|e| e.succ_opt()) == Some(s.from) => last.1 = s.to,
                _ => out.push((s.from, s.to)),
            }
        }
        out
    }

    /// The day an employee whose last day of work is `last` leaves the list: the first working day
    /// after it (Інструкція № 286 п. 5.5; a dismissal on 31.12 falls in the next quarter).
    pub fn leaves_list_on(&self, last: NaiveDate) -> NaiveDate {
        // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
        // cannot fail; the fallback is never taken
        let mut d = last.succ_opt().unwrap_or(last);
        for _ in 0..31 {
            if self.rules.calendar().is_working_day(d) {
                return d;
            }
            // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
            // cannot fail; the fallback is never taken
            d = d.succ_opt().unwrap_or(d);
        }
        d
    }
}

fn posted(ctx: &dyn PostingReads, org: &Id, doc_type: &str) -> Result<Vec<Document>> {
    if ctx.app().document_meta(doc_type).is_none() {
        return Ok(Vec::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    Ok(docs)
}

/// Posted documents of a type of an organization (all dates).
pub fn posted_of(ctx: &dyn PostingReads, org: &Id, doc_type: &str) -> Result<Vec<Document>> {
    posted(ctx, org, doc_type)
}
