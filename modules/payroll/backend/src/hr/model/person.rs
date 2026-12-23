//! Data of the natural person behind an employee record (tenant-level card `person`): the name in
//! parts, citizenship, sex, children, dated social tax benefits and disability. Every employee has
//! this card. Without its dated benefits, the PSP comes from `psp` / `pspKind` / `pspChildren` of
//! the employee card, and the disability also from `disabled`. The sex is read in one place,
//! [`person_sex`].

use chrono::{Datelike, NaiveDate};
use engine::core_catalogs::{
    CHILDREN, ChildRow, Citizenship, DISABILITIES, DisabilityRow, PSP_BENEFITS, PersonData,
    PspBenefitRow, PspKind, Sex,
};
use engine::prelude::*;
use engine::typed::{DocFields, TypedRow};
use kernel::PersonName;

use crate::domain::count::Tally;
use crate::hr::model::catalogs::employee::Employee;
use crate::payroll::Rates;
use crate::payroll::{PspCoefs, PspSize, psp_right};

/// A child of the person (for the PSP per child and the age checks).
#[derive(Debug, Clone, PartialEq)]
pub struct Child {
    pub birth: NaiveDate,
    pub disabled: bool,
}

/// A dated social tax benefit of the person card.
#[derive(Debug, Clone, PartialEq)]
pub struct PspBenefit {
    pub kind: String,
    pub from: NaiveDate,
    pub to: Option<NaiveDate>,
}

/// A dated disability of the person card.
#[derive(Debug, Clone, PartialEq)]
pub struct Disability {
    pub from: NaiveDate,
    pub to: Option<NaiveDate>,
    /// Group `1`, `2` or `3` (ч. 7 ст. 6 Закону «Про відпустки»).
    pub group: String,
}

/// What payroll needs to know about a person.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PersonInfo {
    pub last_name: String,
    pub first_name: String,
    pub middle_name: String,
    pub rnokpp: String,
    /// Citizen of Ukraine (Д1 графа 05, J3001005 графа 9).
    pub citizen_ua: bool,
    /// The sex ([`person_sex`]).
    pub sex: PersonSex,
    pub birth_date: Option<NaiveDate>,
    pub children: Vec<Child>,
    pub psp_benefits: Vec<PspBenefit>,
    pub disabilities: Vec<Disability>,
    /// The versions of the age of the social tax benefit for children (`payroll.psp_child_age`,
    /// пп. 169.1.2, 169.3.3 ПКУ), read with the card: the benefit of a month takes the version on
    /// its last day ([`Self::psp_children`]).
    pub psp_child_age: Vec<engine::NormVersion>,
    /// The ages of [`Self::psp_child_age`], parsed when read (a version is a whole number of
    /// years, `norms.versions.set` checks it).
    pub psp_child_ages: Vec<(engine::NormVersion, i32)>,
}

/// The codes in a row of a person card table that are kept as text (`PspBenefit::kind`,
/// `Disability::group`): they are read as the stored text, including a code the enum does not know.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct RowCodes {
    #[field(label = "Вид пільги")]
    kind: Option<String>,
    #[field(label = "Група")]
    group: Option<String>,
}

fn rows_of(data: &Row, key: &str) -> Vec<Row> {
    data.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_object().cloned())
                .collect::<Vec<Row>>()
        })
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        .unwrap_or_default()
}

/// A person's sex as the program knows it, read in one place, [`person_sex`]. When a card is
/// written, it takes «Стать» from its valid РНОКПП as the default value
/// (`engine::people::person::rnokpp_facts`). So a card without «Стать» has no valid РНОКПП to
/// suggest one: the sex is a fact of the card, never a guess by the reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PersonSex {
    /// «Стать» of the person card.
    Card(Sex),
    /// Not on the card (there is no valid РНОКПП, or the person refused one): the reports cannot be
    /// filed without it (`payroll.person_sex_unknown`).
    #[default]
    Unknown,
}

impl PersonSex {
    /// The sex of the card.
    pub fn card(self) -> Option<Sex> {
        match self {
            PersonSex::Card(s) => Some(s),
            PersonSex::Unknown => None,
        }
    }

    /// The card says «Жіноча».
    pub fn is_female(self) -> bool {
        self.card() == Some(Sex::Female)
    }

    /// The sex is set on the card.
    pub fn is_known(self) -> bool {
        self.card().is_some()
    }
}

/// `hr::person_sex()`: the sex on a person card ([`PersonSex`]). The reports and the checks read
/// the sex only through it.
pub fn person_sex(person: &CatalogItem) -> Result<PersonSex> {
    Ok(person
        .data_draft::<PersonData>()
        .strict()?
        .sex
        // saturate: a blank sex is the explicit state `Unknown`: the reports reject it
        // (`payroll.person_sex_unknown`), and nothing is guessed
        .map_or(PersonSex::Unknown, PersonSex::Card))
}

impl PersonInfo {
    /// The name in parts as a value object (`PersonName::full`, `short`).
    pub fn name(&self) -> PersonName {
        PersonName::new(&self.last_name, &self.first_name, &self.middle_name)
    }

    /// The card says «Жіноча» ([`PersonSex::is_female`]).
    pub fn female(&self) -> bool {
        self.sex.is_female()
    }

    /// The sex is set on the card.
    pub fn sex_known(&self) -> bool {
        self.sex.is_known()
    }

    /// Sex for the reports (Д1 графа 06, J0500110 рядки 106 / 107): the card; unknown counts as
    /// male, and the reports refuse the export (`payroll.person_sex_unknown`).
    pub fn female_for_reports(&self) -> bool {
        self.sex.is_female()
    }
}

impl PersonInfo {
    /// Person data of an employee record: its person card.
    pub fn of(ctx: &dyn engine::BoundedReads, emp: &Employee) -> Result<Self> {
        let card = emp.person_card(ctx)?;
        let (d, p) = (&card.data, PersonData::F);
        // The card keeps the parts of the name (the last and first names are required). A card
        // without a РНОКПП takes the one of the employee record, which is filled from the card and
        // checked against it when both are given.
        let rnokpp = d.read(p.rnokpp)?.unwrap_or_else(|| emp.rnokpp.clone());
        let mut info = PersonInfo {
            last_name: d.read_req(p.last_name)?,
            first_name: d.read_req(p.first_name)?,
            // saturate: «По батькові» is optional in the card (a person may have none)
            middle_name: d.read(p.middle_name)?.unwrap_or_default(),
            rnokpp,
            citizen_ua: d.read(p.citizenship)? != Some(Citizenship::Foreign),
            sex: person_sex(&card)?,
            birth_date: d.read(p.birth_date)?,
            ..Default::default()
        };
        info.set_psp_child_age(crate::hr::model::norms::keys::PSP_CHILD_AGE.versions(ctx)?)?;
        let (c, b, g, codes) = (ChildRow::F, PspBenefitRow::F, DisabilityRow::F, RowCodes::F);
        for r in rows_of(d, CHILDREN) {
            if let Some(birth) = r.read(c.birth_date)? {
                info.children.push(Child {
                    birth,
                    disabled: r.read(c.disabled)? == Some(true),
                });
            }
        }
        for r in rows_of(d, PSP_BENEFITS) {
            if let Some(from) = r.read(b.from)? {
                info.psp_benefits.push(PspBenefit {
                    kind: r.read_req(codes.kind)?,
                    from,
                    to: r.read(b.to)?,
                });
            }
        }
        for r in rows_of(d, DISABILITIES) {
            if let Some(from) = r.read(g.from)? {
                info.disabilities.push(Disability {
                    from,
                    to: r.read(g.to)?,
                    group: r.read_req(codes.group)?,
                });
            }
        }
        Ok(info)
    }

    /// Keeps the versions of `payroll.psp_child_age` and their ages: a version that is not a whole
    /// number of years is an internal error, not a silent zero.
    pub fn set_psp_child_age(&mut self, versions: Vec<engine::NormVersion>) -> Result<()> {
        let code = crate::hr::model::norms::keys::PSP_CHILD_AGE.code();
        self.psp_child_ages = versions
            .iter()
            .map(|v| {
                v.value
                    .trim()
                    .parse::<i32>()
                    .map(|a| (v.clone(), a))
                    .map_err(|_| {
                        Error::internal(format!(
                            "норма «{code}» має нечислове значення «{}»",
                            v.value
                        ))
                    })
            })
            .collect::<Result<_>>()?;
        self.psp_child_age = versions;
        Ok(())
    }

    /// The number of children who give the right to the social tax benefit for a month ending on
    /// `on` (all of them, or only those with a disability). The benefit for children (пп. 169.1.2,
    /// «а», «б» пп. 169.1.3 ПКУ) is granted until the end of the year in which the child turns 18
    /// (пп. 169.3.3 ПКУ), so a child counts while `on` is not later than that year. The age is the
    /// norm `payroll.psp_child_age` on `on`; with no version (before the ПКУ, «не діє»), no child
    /// gives the benefit.
    pub fn psp_children(&self, on: NaiveDate, disabled_only: bool) -> i64 {
        let Some(v) = engine::norms::in_force_on(&self.psp_child_age, on) else {
            return 0;
        };
        let Some(&(_, age)) = self.psp_child_ages.iter().find(|(x, _)| {
            (x.valid_from, x.origin, x.status) == (v.valid_from, v.origin, v.status)
        }) else {
            return 0;
        };
        self.children
            .iter()
            .filter(|c| !disabled_only || c.disabled)
            .filter(|c| c.birth <= on && on.year() <= c.birth.year().saturating_add(age))
            .tally()
    }

    /// The children the program knows of for the benefit of the record `emp` in a month ending on
    /// `on`, whatever the ground: those on the person card, or else the number on the employee card
    /// (the same source a granted benefit uses, [`Self::psp_decision`]). It is used for the highest
    /// limit when no ground is applied for (`rules::taxes::psp_highest_limit_t`).
    pub fn psp_children_known(&self, emp: &Employee, on: NaiveDate) -> (i64, bool) {
        if !self.children.is_empty() {
            (self.psp_children(on, false), true)
        } else {
            (emp.psp_children.max(0), false)
        }
    }

    /// Whether the person has a disability on a date (from the card data or the employee flag).
    pub fn disabled_on(&self, emp: &Employee, on: NaiveDate) -> bool {
        emp.disabled
            || self
                .disabilities
                .iter()
                .any(|d| d.from <= on && d.to.is_none_or(|t| on <= t))
    }

    /// The right to the social tax benefit in a month: `(benefit, income limit, kind)`, or `None`
    /// when no benefit applies. The dated benefits on the person card take precedence; without
    /// them, the application on the employee card applies. Benefits are not summed: the largest one
    /// is taken (пп. 169.2.3).
    pub fn psp_right(
        &self,
        emp: &Employee,
        p: Period,
        rates: &Rates,
    ) -> Option<(Amount, Amount, String)> {
        match self.psp_decision(emp, p, &rates.psp_coefs) {
            PspDecision::Granted(g) => {
                let (benefit, limit) = psp_right(
                    g.size,
                    g.children,
                    rates.psp_amount,
                    rates.psp_limit,
                    &rates.psp_coefs,
                );
                Some((benefit, limit, g.kind))
            }
            PspDecision::Refused(_) => None,
        }
    }

    /// Whether the social tax benefit applies to the record `emp` in month `p`, and which kind, or
    /// why not (the reason of the trace, `rules::taxes::reasons`). ПКУ (ред. 01.11.2026): the
    /// benefit reduces the wage income «від одного роботодавця» (п. 169.1), «тільки за одним місцем
    /// його нарахування» (пп. 169.2.1), and the payer chooses that place by an application to the
    /// employer (пп. 169.2.2). The exceptions of пп. 169.2.3 are exhaustive and do not name a
    /// part-time job. So:
    ///
    /// * at the main place of work, the application is that of the person card (dated benefits) or
    ///   of the employee card;
    /// * at an external part-time job, it is the application on this very record (`emp.psp`): the
    ///   person card is shared by all organizations of the database and names no place, so its
    ///   benefits would give the benefit at two places (пп. 169.2.1);
    /// * at an internal part-time job, the benefit from the same employer goes through the main
    ///   record ([`crate::payroll::PSP_OTHER_RECORD`]);
    /// * income under a civil-law or gig contract is not a wage (абз. 2 пп. 169.2.3).
    ///
    /// If no application is in force in the month, the reason is
    /// [`crate::payroll::PSP_NO_APPLICATION`] (пп. 169.2.2). Of several grounds, the one with the
    /// largest benefit is taken (пп. 169.3.1); [`psp_right`] gives the sizes.
    pub fn psp_decision(&self, emp: &Employee, p: Period, coefs: &PspCoefs) -> PspDecision {
        use crate::hr::model::catalogs::employee::EmploymentType;
        use crate::payroll::{PSP_NO_APPLICATION, PSP_NOT_WAGE, PSP_OTHER_RECORD};
        match emp.employment {
            EmploymentType::Main | EmploymentType::ExternalCombo => {}
            EmploymentType::InternalCombo => {
                return PspDecision::Refused(PSP_OTHER_RECORD);
            }
            EmploymentType::Gph | EmploymentType::Gig => {
                return PspDecision::Refused(PSP_NOT_WAGE);
            }
        }
        let on = p.last_day();
        // The dated benefits of the person card apply at the main place only (see above).
        let kinds: Vec<String> = if self.psp_benefits.is_empty() || !emp.is_main() {
            if !emp.psp {
                return PspDecision::Refused(PSP_NO_APPLICATION);
            }
            vec![if emp.psp_kind.is_empty() {
                PspKind::Basic.code().to_string()
            } else {
                emp.psp_kind.clone()
            }]
        } else {
            self.psp_benefits
                .iter()
                .filter(|b| b.from <= on && b.to.is_none_or(|t| p.first_day() <= t))
                .map(|b| b.kind.clone())
                .collect()
        };
        // Picks the largest benefit by comparing the sizes for a unit basic amount: the sizes are
        // monotone in the basic amount, so the choice is the same as comparing the amounts.
        let unit = Amount::from_int(100);
        kinds
            .into_iter()
            .map(|kind| {
                let size = PspSize::of_code(&kind);
                let from_card = !self.children.is_empty();
                let children = if from_card {
                    self.psp_children(on, kind == PspKind::DisabledChild.code())
                } else {
                    emp.psp_children
                };
                PspGrant {
                    kind,
                    size,
                    children,
                    children_from_card: from_card,
                }
            })
            .max_by_key(|g| psp_right(g.size, g.children, unit, unit, coefs).0)
            // saturate: no application for the benefit: the decision is a refusal with its reason,
            // which is a value of the decision, not a fallback
            .map_or(
                PspDecision::Refused(PSP_NO_APPLICATION),
                PspDecision::Granted,
            )
    }
}

/// A ground of the social tax benefit in a month: the kind (`engine::core_catalogs::PSP_KINDS`),
/// its size and the children it counts.
#[derive(Debug, Clone, PartialEq)]
pub struct PspGrant {
    pub kind: String,
    pub size: PspSize,
    pub children: i64,
    /// Whether the children are those on the person card (otherwise it is the number on the
    /// employee card).
    pub children_from_card: bool,
}

/// [`PersonInfo::psp_decision`]: the benefit applies by a ground, or the code of the reason why
/// it does not.
#[derive(Debug, Clone, PartialEq)]
pub enum PspDecision {
    Granted(PspGrant),
    Refused(&'static str),
}

/// Full years of age on a date.
pub fn age_on(birth: NaiveDate, on: NaiveDate) -> i32 {
    let mut age = on.year() - birth.year();
    if (on.month(), on.day()) < (birth.month(), birth.day()) {
        age -= 1;
    }
    age
}

/// Whether the person born on `birth` has not reached `years` full years on `on` (an age set by a
/// norm of the law: «до 18 років», «не досягли 14 років»).
pub fn younger_than(birth: NaiveDate, on: NaiveDate, years: u32) -> bool {
    i64::from(age_on(birth, on)) < i64::from(years)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn d(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    #[test]
    fn ages_and_children() {
        assert_eq!(age_on(d("2008-10-31"), d("2026-10-30")), 17);
        assert_eq!(age_on(d("2008-10-31"), d("2026-10-31")), 18);
        let p = PersonInfo {
            children: vec![
                Child {
                    birth: d("2016-05-01"),
                    disabled: false,
                },
                Child {
                    birth: d("2012-01-01"),
                    disabled: true,
                },
                Child {
                    birth: d("2000-01-01"),
                    disabled: false,
                },
            ],
            ..Default::default()
        };
        let _ = p;
        // пп. 169.3.3 ПКУ: a child who turns 18 in 2026 counts for the benefit until 31.12.2026.
        let q = PersonInfo {
            children: vec![Child {
                birth: d("2008-05-10"),
                disabled: false,
            }],
            ..Default::default()
        };
        let mut q = q;
        q.set_psp_child_age(vec![engine::NormVersion::new(
            "payroll.psp_child_age",
            d("2011-01-01"),
            None,
            "18",
            engine::BasisKind::Enacted,
            "пп. 169.3.3 ПКУ",
        )])
        .unwrap();
        assert_eq!(q.psp_children(d("2026-10-31"), false), 1);
        assert_eq!(q.psp_children(d("2027-01-31"), false), 0);
    }
}
