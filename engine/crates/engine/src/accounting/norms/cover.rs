//! The built-in versions of the norms cover history from the lower bound of accounting: the program
//! keeps books from the day the core norm `accounting_floor` is in force (01.01.2011), and for a
//! single tax payer from the day of `single_tax_accounting_floor` (01.01.2012)
//! ([`AccountingFloors`]; the bounds are data with their basis, read here from the built-in
//! versions, as `AccountingFloors::load` reads them from a database). So every date the program
//! accepts has an answer for every norm:
//!
//! * a norm of the kind «не задано» ([`WithoutVersion::Unset`]: the norm always exists, its history
//!   only has to be entered) has a version on every day of `[floor, ∞)`: it starts no later than
//!   the floor of the norm ([`HistoryFloor`]), its versions leave no gap, and the last one does not
//!   end;
//! * a norm that the law did not know before some date (or no longer knows after it) is of the kind
//!   «не діє» ([`WithoutVersion::NotInForce`], `Norm::or_not_in_force`): reading it gives an
//!   `Option`, and code without the «не діє» branch does not compile;
//! * a monthly series (an index for a month) has a value for every month from the floor to its last
//!   month, without a gap: later months are not published yet.
//!
//! There is no third way: «the history is not entered» on a date the program accepts is an error in
//! the catalog, not a state a database can be in. The check runs, in a debug build, as a step of
//! `App::build` of the full application ([`build_check`]).

use std::collections::HashMap;

use chrono::NaiveDate;

use crate::accounting::norms::keys::{ACCOUNTING_FLOOR, SINGLE_TAX_ACCOUNTING_FLOOR};
use crate::accounting::tax_profile::AccountingFloors;
use crate::platform::ledger::norm_data::BuiltinVersion;
use crate::platform::ledger::norms::{BasisKind, HistoryFloor, NormDef, NormKind, WithoutVersion};

/// The accounting bounds of the built-in versions: the first day on which each of the switches
/// `accounting_floor` and `single_tax_accounting_floor` is in force (read the same way as
/// `AccountingFloors::load` reads a database). `None` for a catalog without them (an application
/// without the norms of the core): there is nothing to check from.
pub fn floors(builtin: &[BuiltinVersion]) -> Option<AccountingFloors> {
    let since = |code: &str| {
        builtin
            .iter()
            .filter(|b| {
                b.version.code == code
                    && b.version.status.applies()
                    && b.version.value.trim() == "1"
            })
            .map(|b| b.version.valid_from)
            .min()
    };
    Some(AccountingFloors {
        general: since(ACCOUNTING_FLOOR.code())?,
        single: since(SINGLE_TAX_ACCOUNTING_FLOOR.code())?,
    })
}

/// The first day of a norm's history: the single tax bound for a single tax norm
/// ([`HistoryFloor::SingleTax`]), the general bound otherwise.
pub fn floor(def: &NormDef, floors: &AccountingFloors) -> NaiveDate {
    match def.history {
        HistoryFloor::Accounting => floors.general,
        HistoryFloor::SingleTax => floors.single,
    }
}

/// What is wrong with the cover of one norm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverGap {
    /// The first version starts after the floor: the days `[floor, first)` have no answer.
    StartsLate { floor: NaiveDate, first: NaiveDate },
    /// The days `[from, to]` between two versions have no answer.
    Hole { from: NaiveDate, to: NaiveDate },
    /// The last version ends on `last`: the days after it have no answer.
    Ends { last: NaiveDate },
}

impl CoverGap {
    /// The gap in words, as a message of the check shows it.
    pub fn text(&self) -> String {
        let d = |d: &NaiveDate| kernel::format_date_ua(*d);
        match self {
            CoverGap::StartsLate { floor, first } => {
                format!("починається з {}, а межа обліку — {}", d(first), d(floor))
            }
            CoverGap::Hole { from, to } => format!("дірка {} — {}", d(from), d(to)),
            CoverGap::Ends { last } => format!("закінчується {} без наступника", d(last)),
        }
    }
}

/// The `[from, to]` date spans of the versions that a reading uses, in the order of their start:
/// the applicable versions (an act or a clarification); an open version lasts until the next one
/// starts.
fn spans(versions: &[&BuiltinVersion]) -> Vec<(NaiveDate, Option<NaiveDate>)> {
    let mut applying: Vec<&BuiltinVersion> = versions
        .iter()
        .copied()
        .filter(|b| b.version.status.applies())
        .collect();
    applying.sort_by_key(|b| b.version.valid_from);
    applying
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let next = applying
                .get(i + 1)
                .and_then(|n| n.version.valid_from.pred_opt());
            let end = match (b.version.valid_to, next) {
                (Some(to), Some(n)) => Some(to.min(n)),
                (Some(to), None) => Some(to),
                (None, n) => n,
            };
            (b.version.valid_from, end)
        })
        .collect()
}

/// The gaps in the coverage of `[floor, ∞)` by the built-in versions of one norm (for a monthly
/// series, `[floor, its last month]`). A norm of the kind «не діє» has none: a day without its
/// version is «не діє», a branch of the code. `known` is the day up to which the data are known
/// ([`known_until`]): a last version that ends on or after it (the value for a year set by the act
/// of that year) is waiting for the act of the next period and is not a gap yet.
pub fn gaps(
    def: &NormDef,
    versions: &[&BuiltinVersion],
    floors: &AccountingFloors,
    known: NaiveDate,
) -> Vec<CoverGap> {
    if def.without_version != WithoutVersion::Unset {
        return Vec::new();
    }
    let floor = floor(def, floors);
    let spans = spans(versions);
    let mut out = Vec::new();
    let Some(&(first, _)) = spans.first() else {
        // No version at all: `App::build` refuses the norm itself (`norm_data::settle`).
        return out;
    };
    if first > floor {
        out.push(CoverGap::StartsLate { floor, first });
    }
    for pair in spans.windows(2) {
        let [(_, end), (next, _)] = pair else {
            continue;
        };
        if let Some(end) = end
            && let Some(after) = end.succ_opt()
            && let Some(before) = next.pred_opt()
            && *next > after
            && before >= floor
        {
            out.push(CoverGap::Hole {
                from: after.max(floor),
                to: before,
            });
        }
    }
    if def.kind != NormKind::MonthlySeries
        && let Some(&(_, Some(last))) = spans.last()
        && last < known
    {
        out.push(CoverGap::Ends { last });
    }
    out
}

/// The day up to which the built-in versions are known: the latest day on which a version was
/// checked against the primary source. A period that ends before it has had time to get its
/// successor.
pub fn known_until(builtin: &[BuiltinVersion]) -> Option<NaiveDate> {
    builtin.iter().filter_map(|b| b.version.verified_on).max()
}

/// The «не задано» norms whose built-in versions leave some day of their history without an answer,
/// with the gaps, in the order of the codes.
pub fn uncovered<'a>(
    defs: &'a [NormDef],
    builtin: &[BuiltinVersion],
) -> Vec<(&'a NormDef, Vec<CoverGap>)> {
    let (Some(floors), Some(known)) = (floors(builtin), known_until(builtin)) else {
        return Vec::new();
    };
    let by_code = by_code(builtin);
    let mut out: Vec<(&NormDef, Vec<CoverGap>)> = defs
        .iter()
        .filter_map(|d| {
            // A norm without any built-in version is refused by `App::build` itself
            // (`norm_data::settle`).
            let versions = by_code.get(d.code)?;
            let g = gaps(d, versions, &floors, known);
            (!g.is_empty()).then_some((d, g))
        })
        .collect();
    out.sort_by_key(|(d, _)| d.code);
    out
}

/// The built-in versions by the code of their norm.
fn by_code(builtin: &[BuiltinVersion]) -> HashMap<&str, Vec<&BuiltinVersion>> {
    let mut out: HashMap<&str, Vec<&BuiltinVersion>> = HashMap::new();
    for b in builtin {
        out.entry(b.version.code.as_str()).or_default().push(b);
    }
    out
}

/// The structural problems of the norm cards (a card must not contradict itself), one line each:
///
/// * a version starts no earlier than the date of its act (`from` ≥ `actDate`): an act does not set
///   a value before it was adopted, unless the version says why (`retroactive`: the act applies
///   from an earlier day, or the value for a period is published after the period starts). A
///   monthly series (its value is published after the month) and a clarification (it explains an
///   older norm) are not judged; a `retroactive` on a version that does not start before its act is
///   an error too, so no stale reason is left;
/// * a version that ends (`to`) without a successor on the next day names the end: the day it ends
///   or the day the new rule starts is written in its article or its note.
pub fn card_problems(defs: &[NormDef], builtin: &[BuiltinVersion]) -> Vec<String> {
    let kind: HashMap<&str, NormKind> = defs.iter().map(|d| (d.code, d.kind)).collect();
    let by_code = by_code(builtin);
    let at = |b: &BuiltinVersion| {
        format!(
            "{} з {} ({})",
            b.version.code,
            kernel::format_date_ua(b.version.valid_from),
            b.file
        )
    };
    let mut out = Vec::new();
    for b in builtin {
        let v = &b.version;
        if kind.get(v.code.as_str()) == Some(&NormKind::MonthlySeries) {
            continue;
        }
        let judged = v.status != BasisKind::Clarification;
        let before_act = v.act_date.filter(|a| judged && v.valid_from < *a);
        match (&b.retroactive, before_act) {
            (None, Some(act_date)) => out.push(format!(
                "{}: «діє з» раніше за дату акта {} — виправте дату або назвіть підставу \
                 зворотної дії (`retroactive`)",
                at(b),
                kernel::format_date_ua(act_date)
            )),
            (Some(_), None) => out.push(format!(
                "{}: `retroactive` зайве — версія не починається раніше за дату свого акта",
                at(b)
            )),
            _ => {}
        }
        if let Some(to) = v.valid_to
            && v.status.applies()
        {
            let next = to.succ_opt();
            let succeeded = by_code.get(v.code.as_str()).is_some_and(|vs| {
                vs.iter()
                    .any(|o| o.version.status.applies() && Some(o.version.valid_from) == next)
            });
            let text = format!("{} {}", v.legal_ref, v.note);
            let named = text.contains(&kernel::format_date_ua(to))
                || next.is_some_and(|n| text.contains(&kernel::format_date_ua(n)));
            // An earlier version that still holds after `to` (open, or ending later) is in force
            // again from the next day, because a reading takes the latest started version that
            // holds the date. This is allowed only for a declared temporary version over a
            // permanent norm (`suspends`), never silently.
            let revives = next.and_then(|next| {
                by_code.get(v.code.as_str()).and_then(|vs| {
                    vs.iter().find(|o| {
                        o.version.status.applies()
                            && o.version.valid_from < v.valid_from
                            && o.version.valid_to.is_none_or(|t| t >= next)
                    })
                })
            });
            match (revives, &b.suspends, succeeded) {
                (Some(old), None, false) => out.push(format!(
                    "{}: після {} знову діяла б давніша версія з {} — закінчіть її, додайте \
                     наступника або назвіть зупинення давнішої норми (`suspends`)",
                    at(b),
                    kernel::format_date_ua(to),
                    kernel::format_date_ua(old.version.valid_from)
                )),
                (None, Some(_), _) | (Some(_), Some(_), true) => out.push(format!(
                    "{}: `suspends` зайве — після кінця версії давніша не діє знову",
                    at(b)
                )),
                _ => {}
            }
            if !succeeded && !named {
                out.push(format!(
                    "{}: діє по {} без наступника — назвіть у статті чи примітці, чим закінчилась \
                     норма (дата закінчення або дата нового правила)",
                    at(b),
                    kernel::format_date_ua(to)
                ));
            }
        }
    }
    out.sort();
    out
}

/// One line of the check's message about a norm.
pub fn line(def: &NormDef, gaps: &[CoverGap]) -> String {
    let texts: Vec<String> = gaps.iter().map(CoverGap::text).collect();
    format!("{} ({}): {}", def.code, def.label, texts.join("; "))
}

/// A step of `App::build` of the full application in a debug build: a norm of the kind «не задано»
/// whose history is not covered from its floor, and a card that contradicts itself
/// ([`card_problems`]), are build errors, so a dev server does not start on a catalog that the test
/// `norms_cover_history` would reject.
pub fn build_check(view: &crate::app::BuildView<'_>, errors: &mut Vec<String>) {
    for (def, g) in uncovered(view.norm_defs(), view.builtin_norm_versions()) {
        errors.push(format!(
            "норма виду «не задано» не покриває історію від нижньої межі обліку: {} — \
             допишіть версії з підставою у файл даних норм або оголосіть норму такою, що без \
             версії вона не діє, з гілкою «не діє» в коді",
            line(def, &g)
        ));
    }
    for problem in card_problems(view.norm_defs(), view.builtin_norm_versions()) {
        errors.push(format!("картка норми суперечить собі: {problem}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::ledger::norms::{NormVersion, Origin};

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn v(from: &str, to: Option<&str>) -> BuiltinVersion {
        BuiltinVersion {
            version: NormVersion {
                code: "x".into(),
                valid_from: d(from),
                valid_to: to.map(d),
                value: "1".into(),
                status: BasisKind::Enacted,
                legal_ref: "ст. 1".into(),
                act: String::new(),
                act_date: None,
                redaction: None,
                note: String::new(),
                verified_on: None,
                origin: Origin::Builtin,
                withdrawn: false,
            },
            file: "f.yaml",
            module: "m".into(),
            pending: None,
            retroactive: None,
            suspends: None,
        }
    }

    const DEF: NormDef = NormDef::new(
        "x",
        "Норма",
        crate::platform::ledger::norms::NormKind::Integer,
        None,
    );

    fn of(versions: &[BuiltinVersion], def: &NormDef) -> Vec<CoverGap> {
        let refs: Vec<&BuiltinVersion> = versions.iter().collect();
        let floors = AccountingFloors {
            general: d("2011-01-01"),
            single: d("2012-01-01"),
        };
        gaps(def, &refs, &floors, d("2026-12-09"))
    }

    #[test]
    fn a_norm_from_the_floor_without_a_hole_and_open_is_covered() {
        let versions = [v("2005-02-15", None), v("2018-01-05", None)];
        assert!(of(&versions, &DEF).is_empty());
    }

    #[test]
    fn a_late_start_a_hole_and_an_end_are_gaps() {
        let versions = [
            v("2015-01-01", Some("2016-12-31")),
            v("2018-01-01", Some("2023-03-31")),
        ];
        assert_eq!(
            of(&versions, &DEF),
            [
                CoverGap::StartsLate {
                    floor: d("2011-01-01"),
                    first: d("2015-01-01")
                },
                CoverGap::Hole {
                    from: d("2017-01-01"),
                    to: d("2017-12-31")
                },
                CoverGap::Ends {
                    last: d("2023-03-31")
                },
            ]
        );
    }

    #[test]
    fn a_value_of_the_year_known_to_its_end_waits_for_the_next_act() {
        let versions = [v("2005-01-01", None), v("2026-01-01", Some("2026-12-31"))];
        assert!(of(&versions, &DEF).is_empty());
    }

    #[test]
    fn a_version_before_its_act_needs_its_reason_and_an_end_is_named() {
        let mut early = v("2022-02-24", Some("2023-01-15"));
        early.version.act_date = Some(d("2022-03-15"));
        let defs = [DEF];
        let found = card_problems(&defs, std::slice::from_ref(&early));
        assert_eq!(found.len(), 2, "{found:?}");
        early.retroactive = Some("закон застосовується з 24.02.2022".into());
        early.version.note = "діє по 15.01.2023".into();
        assert!(card_problems(&defs, std::slice::from_ref(&early)).is_empty());
        let mut late = v("2023-01-01", None);
        late.version.act_date = Some(d("2022-12-01"));
        late.retroactive = Some("зайве".into());
        assert_eq!(card_problems(&defs, &[late]).len(), 1);
    }

    #[test]
    fn an_older_open_version_does_not_revive_after_a_later_one_ends() {
        let mut later = v("2016-01-01", Some("2016-12-31"));
        later.version.note = "діє по 31.12.2016".into();
        let defs = [DEF.not_in_force_without_version()];
        let found = card_problems(&defs, &[v("2011-01-01", None), later.clone()]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].contains("давніша версія з 01.01.2011"),
            "{found:?}"
        );
        let mut suspended = later.clone();
        suspended.suspends = Some("закон про бюджет зупинив норму на 2016 рік".into());
        assert!(card_problems(&defs, &[v("2011-01-01", None), suspended]).is_empty());
        let mut old = v("2011-01-01", Some("2015-12-31"));
        old.version.note = "діє по 31.12.2015".into();
        assert!(card_problems(&defs, &[old.clone(), later.clone()]).is_empty());
        let mut stale = later;
        stale.suspends = Some("зайве".into());
        assert_eq!(card_problems(&defs, &[old, stale]).len(), 1);
    }

    #[test]
    fn a_norm_of_the_single_tax_starts_at_its_own_floor() {
        let versions = [v("2012-01-01", None)];
        assert_eq!(
            of(&versions, &DEF),
            [CoverGap::StartsLate {
                floor: d("2011-01-01"),
                first: d("2012-01-01")
            }]
        );
        assert!(of(&versions, &DEF.single_tax()).is_empty());
    }

    #[test]
    fn a_norm_not_in_force_without_a_version_has_no_gap() {
        let versions = [v("2022-02-24", Some("2023-01-15"))];
        assert!(of(&versions, &DEF.not_in_force_without_version()).is_empty());
    }
}
