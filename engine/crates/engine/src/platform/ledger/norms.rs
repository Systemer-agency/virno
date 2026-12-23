//! Legal norms with validity dates (`pri_core_norm_versions`): the model of a norm, that is, its
//! description ([`NormDef`]: form, kind and unit, group, what a date without a version means,
//! variants and columns) and the single check of a value against it ([`NormDef::value_problem`]);
//! the storage of versions in two layers (the program's and the accountant's, [`Origin`]); the only
//! function for the version in force on a date ([`in_force_on`]); reading by date; and the monthly
//! series used for consumer price indices. The built-in versions come from the data files of the
//! modules ([`super::norm_data`]); the typed keys are in [`crate::norms::keys`]; the norms of the
//! core and the production calendar are in [`crate::accounting::norms`].

use chrono::NaiveDate;
use kernel::{Decimal, Period};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::codes::CodeEnum;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, FieldError, Result};

/// Legal basis of a parameter value (`status` in the API), not whether it applies today (that is
/// [`NormEffect`]). The label is the kind as shown to the accountant, in lower case («нормативний
/// акт»).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BasisKind {
    /// From an adopted normative act (a law, a resolution of the Cabinet, an order): used by
    /// calculations on the dates of its interval.
    #[default]
    #[value(code = "ENACTED", label = "нормативний акт")]
    Enacted,
    /// From a draft act not adopted yet (shown for planning, never used by calculations).
    #[value(code = "PROPOSED", label = "проєкт акта")]
    Proposed,
    /// From a clarification (a letter from Держстат or ДПС, a consultation): an auxiliary source,
    /// not a norm. Used where no act gives the value; an act with the same start wins.
    #[value(code = "CLARIFICATION", label = "роз'яснення")]
    Clarification,
}

impl BasisKind {
    /// Whether calculations take a version of this basis: an act or a clarification, never a
    /// draft.
    pub fn applies(self) -> bool {
        match self {
            BasisKind::Enacted | BasisKind::Clarification => true,
            BasisKind::Proposed => false,
        }
    }
}

/// The layer of a version.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Origin {
    /// The release: the data files `norms/*.yaml`, written only by `engine.norms_sync`.
    #[value(code = "BUILTIN")]
    Builtin,
    /// The accountant's layer (`norms.versions.set`): the sync never touches it, and it overrides a
    /// built-in version with the same start.
    #[default]
    #[value(code = "USER")]
    User,
}

/// One version of a norm: its dates, value, kind and fields of its basis, layer, and the flag of a
/// version the accountant withdrew.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NormVersion {
    pub code: String,
    pub valid_from: NaiveDate,
    /// Explicit end of validity; when absent the value is valid until the next enacted value.
    #[serde(default)]
    pub valid_to: Option<NaiveDate>,
    /// Text value (decimal fractions as `"0.18"`, amounts as `"8647.00"`, or codes).
    pub value: String,
    #[serde(default)]
    pub status: BasisKind,
    /// The article of the basis («ПКУ, абз. 7 п. 120-1.1») or, not decomposed yet, the whole
    /// reference.
    #[serde(default)]
    pub legal_ref: String,
    /// The act that set this version («Закон № 466-IX»).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub act: String,
    /// The date the act was adopted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub act_date: Option<NaiveDate>,
    /// The edition of the act that the version was checked against.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redaction: Option<NaiveDate>,
    /// How the value was obtained, or the event its end is tied to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// When a built-in version was checked against the primary source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified_on: Option<NaiveDate>,
    // The layer (the schema `Origin` describes it).
    #[serde(default)]
    pub origin: Origin,
    /// Withdrawn by the accountant: kept in the history, not used by calculations.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub withdrawn: bool,
}

impl NormVersion {
    /// An accountant's version with the reference `legal_ref` as its article.
    pub fn new(
        code: &str,
        valid_from: NaiveDate,
        valid_to: Option<NaiveDate>,
        value: &str,
        status: BasisKind,
        legal_ref: &str,
    ) -> Self {
        NormVersion {
            code: code.to_string(),
            valid_from,
            valid_to,
            value: value.to_string(),
            status,
            legal_ref: legal_ref.to_string(),
            act: String::new(),
            act_date: None,
            redaction: None,
            note: String::new(),
            verified_on: None,
            origin: Origin::User,
            withdrawn: false,
        }
    }

    /// Whether its basis is decomposed: an act, the date of the act, the redaction or an
    /// explanation besides the article.
    pub fn basis_decomposed(&self) -> bool {
        !self.act.is_empty()
            || self.act_date.is_some()
            || self.redaction.is_some()
            || !self.note.is_empty()
    }

    /// The basis of the version: its fields if it is decomposed, otherwise its reference as one
    /// line of text ([`kernel::trace::Basis::text`]), so the traces of a version that is not
    /// decomposed stay byte for byte.
    pub fn basis(&self) -> kernel::trace::Basis {
        if !self.basis_decomposed() {
            return kernel::trace::Basis::text(self.legal_ref.as_str());
        }
        kernel::trace::Basis {
            act: self.act.clone(),
            act_date: self.act_date,
            article: self.legal_ref.clone(),
            redaction: self.redaction,
            note: self.note.clone(),
            verified: self.verified_on.is_some(),
        }
    }

    /// A version's rank among the versions with the same start date: the accountant's layer first,
    /// then an act before a clarification.
    fn rank(&self) -> (u8, u8) {
        let layer = match self.origin {
            Origin::User => 0,
            Origin::Builtin => 1,
        };
        let basis = match self.status {
            BasisKind::Enacted => 0,
            BasisKind::Clarification => 1,
            BasisKind::Proposed => 2,
        };
        (layer, basis)
    }
}

/// The versions calculations see (steps 1–2): those from an act or a clarification that are not
/// withdrawn; for each code and start date, the accountant's version (an act before a
/// clarification). Sorted by code and start date.
pub fn layered(versions: &[NormVersion]) -> Vec<NormVersion> {
    let mut applying: Vec<&NormVersion> = versions
        .iter()
        .filter(|v| v.status.applies() && !v.withdrawn)
        .collect();
    applying.sort_by(|a, b| {
        (a.code.as_str(), a.valid_from, a.rank()).cmp(&(b.code.as_str(), b.valid_from, b.rank()))
    });
    let mut out: Vec<NormVersion> = Vec::with_capacity(applying.len());
    for v in applying {
        if out
            .last()
            .is_some_and(|w| w.code == v.code && w.valid_from == v.valid_from)
        {
            continue;
        }
        out.push(v.clone());
    }
    out
}

/// The version of a norm in force on `date`: of the [`layered`] versions of one code whose interval
/// holds the date (started on or before it, «діє по» absent or not before it), the latest started.
/// This is the only function that knows about the layers and the withdrawn versions; every read of
/// a norm and `norms.effective.get` go through it. `None` if the date has no version.
pub fn in_force_on(versions: &[NormVersion], date: NaiveDate) -> Option<NormVersion> {
    in_force_among(&layered(versions), date).cloned()
}

/// [`in_force_on`] over versions already [`layered`]: the latest started of those whose interval
/// holds the date. A reader that asks about many dates (the production calendar of the core) layers
/// the versions once and calls this.
pub fn in_force_among(layered: &[NormVersion], date: NaiveDate) -> Option<&NormVersion> {
    layered
        .iter()
        .filter(|v| v.valid_from <= date && v.valid_to.is_none_or(|to| to >= date))
        .max_by_key(|v| v.valid_from)
}

thread_local! {
    /// This thread's open gap watches ([`GapWatch`]), the innermost last.
    static GAP_WATCHES: std::cell::RefCell<Vec<Vec<(String, NaiveDate)>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A watch for «не задано» gaps on this thread, open while alive: every [`not_set`] (a read that
/// refuses for a date without a version, however deep in a calculation) is noted in the innermost
/// watch. The rules check of the books keeps one open, so a rule that reads a norm through a
/// posting calculation gets the gap as finding Т11, naming the norm and the date, not only «правило
/// не виконано».
pub(crate) struct GapWatch {
    /// The number of open watches, including this one.
    depth: usize,
}

impl GapWatch {
    pub(crate) fn open() -> Self {
        GAP_WATCHES.with(|w| {
            let mut w = w.borrow_mut();
            w.push(Vec::new());
            GapWatch { depth: w.len() }
        })
    }

    /// The gaps noted since the last call, each once.
    pub(crate) fn take(&self) -> Vec<(String, NaiveDate)> {
        GAP_WATCHES.with(|w| {
            w.borrow_mut()
                .get_mut(self.depth.saturating_sub(1))
                .map(std::mem::take)
                .unwrap_or_default()
        })
    }
}

impl Drop for GapWatch {
    fn drop(&mut self) {
        GAP_WATCHES.with(|w| w.borrow_mut().truncate(self.depth.saturating_sub(1)));
    }
}

/// A norm without a version on a date: which norm and which date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NormGap {
    /// The code of the norm (`cash.accountable_report_banking_days`).
    pub code: &'static str,
    /// Its name as «Норми законодавства» show it.
    pub label: &'static str,
    /// The date the norm was needed on.
    pub date: NaiveDate,
}

impl NormGap {
    /// The text of finding Т11, the same for every rule: «Норму «…» на … не задано: додайте її
    /// версію в «Нормах законодавства»».
    #[must_use]
    pub fn text(&self) -> String {
        format!(
            "Норму «{}» на {} не задано: додайте її версію в «Нормах законодавства»",
            self.label,
            kernel::format_date_ua(self.date)
        )
    }
}

/// [`not_set`] naming the norm by its `label` as «Норми законодавства» show it (the text the
/// accountant reads; the gap noted is of `code`).
pub fn not_set_named(label: &str, code: &str, date: NaiveDate) -> Error {
    let _ = not_set(code, date);
    Error::business(format!(
        "Норму «{label}» на {} не задано: додайте її версію в «Нормах законодавства»",
        kernel::format_date_ua(date)
    ))
}

/// The error of a norm of the kind «не задано» without a version on `date`, noted in the innermost
/// [`GapWatch`] of the thread.
pub fn not_set(code: &str, date: NaiveDate) -> Error {
    GAP_WATCHES.with(|w| {
        if let Some(top) = w.borrow_mut().last_mut()
            && !top.iter().any(|(c, d)| c == code && *d == date)
        {
            top.push((code.to_string(), date));
        }
    });
    Error::business(format!(
        "Норму «{code}» на {} не задано: додайте її версію в «Нормах законодавства»",
        kernel::format_date_ua(date)
    ))
}

/// An interval in which calculations take a version ([`in_force_intervals`]): from `from` to `to`
/// inclusive; without `to` it has no end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NormInterval {
    pub from: NaiveDate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<NaiveDate>,
}

impl NormInterval {
    /// «з 01.01.2018 по 31.12.2024» / «з 01.01.2027».
    pub fn text(&self) -> String {
        let date = kernel::format_date_ua;
        match self.to {
            Some(to) => format!("з {} по {}", date(self.from), date(to)),
            None => format!("з {}", date(self.from)),
        }
    }

    /// Whether the interval holds `date`.
    pub fn holds(&self, date: NaiveDate) -> bool {
        self.from <= date && self.to.is_none_or(|to| to >= date)
    }
}

/// The intervals of `intervals` as one line: «з 01.01.2018 по 31.12.2024, з 01.01.2027».
pub fn intervals_text(intervals: &[NormInterval]) -> String {
    intervals
        .iter()
        .map(NormInterval::text)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether `a` and `b` are the same row of `pri_core_norm_versions` (code, start, layer, kind of basis).
fn same_version(a: &NormVersion, b: &NormVersion) -> bool {
    a.code == b.code && a.valid_from == b.valid_from && a.origin == b.origin && a.status == b.status
}

/// The intervals in which calculations take each of `versions` (of one or many codes; the result is
/// parallel to them), determined by the single version-in-force function ([`in_force_on`]): between
/// two neighbouring dates on which a version of the code starts or ends, the version in force does
/// not change. A version without its own end under a temporary one (the maximum base of ЄСВ 15
/// under 20 for 2025–2026) gets two intervals, before the temporary one and after its end. A
/// version that calculations never take (a draft, a withdrawn one, a built-in one overridden by the
/// accountant's) gets none.
pub fn in_force_intervals(versions: &[NormVersion]) -> Vec<Vec<NormInterval>> {
    let mut out: Vec<Vec<NormInterval>> = vec![Vec::new(); versions.len()];
    let mut codes: Vec<&str> = versions.iter().map(|v| v.code.as_str()).collect();
    codes.sort_unstable();
    codes.dedup();
    for code in codes {
        let of_code: Vec<NormVersion> = versions
            .iter()
            .filter(|v| v.code == code)
            .cloned()
            .collect();
        let mut points: Vec<NaiveDate> = Vec::new();
        for v in layered(&of_code) {
            points.push(v.valid_from);
            if let Some(next) = v.valid_to.and_then(|to| to.succ_opt()) {
                points.push(next);
            }
        }
        points.sort_unstable();
        points.dedup();
        for (i, start) in points.iter().enumerate() {
            let Some(taken) = in_force_on(&of_code, *start) else {
                continue;
            };
            let end = points.get(i + 1).and_then(|next| next.pred_opt());
            let Some(at) = versions
                .iter()
                .position(|v| !v.withdrawn && same_version(v, &taken))
            else {
                continue;
            };
            let list = &mut out[at];
            match list.last_mut() {
                // The version continues the previous interval.
                Some(last) if last.to.and_then(|to| to.succ_opt()) == Some(*start) => {
                    last.to = end;
                }
                _ => list.push(NormInterval {
                    from: *start,
                    to: end,
                }),
            }
        }
    }
    out
}

/// The versions per code, start date and kind of basis as the accountant sees them in the list: the
/// accountant's over a built-in one with the same key, without the withdrawn ones.
fn visible(versions: Vec<NormVersion>) -> Vec<NormVersion> {
    let mut sorted = versions;
    sorted.retain(|v| !v.withdrawn);
    sorted.sort_by(|a, b| {
        (a.code.as_str(), a.valid_from, a.status.code(), a.rank()).cmp(&(
            b.code.as_str(),
            b.valid_from,
            b.status.code(),
            b.rank(),
        ))
    });
    let mut out: Vec<NormVersion> = Vec::with_capacity(sorted.len());
    for v in sorted {
        if out.last().is_some_and(|w| {
            w.code == v.code && w.valid_from == v.valid_from && w.status == v.status
        }) {
            continue;
        }
        out.push(v);
    }
    out
}

/// Whether a value of a parameter applies on the business date (`norms.versions.list`: `effect.code`).
/// Separate from its legal basis ([`BasisKind`]): «з нормативного акта» is not «діє зараз».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NormEffect {
    /// An enacted value whose interval holds the date: today's calculations take it.
    Current,
    /// An enacted value that ended before the date.
    Past,
    /// A value (enacted or proposed) that starts after the date.
    Future,
    /// A proposed value whose start date has arrived without an enacted one: calculations take the
    /// enacted value instead, and the accountant compares it with the adopted act.
    NotApplied,
    /// A proposed value replaced by an enacted value of the same start date.
    Superseded,
    /// A built-in version the accountant overrode with a version of the same start date.
    Overridden,
    /// A version the accountant withdrew: kept only in the history.
    Withdrawn,
    /// An enacted value interrupted by a temporary one; it will be in force again from the day
    /// after the temporary one ends (the maximum base of ЄСВ 15 under 20 for 2025–2026).
    Resumes(NaiveDate),
}

impl NormEffect {
    pub fn code(self) -> &'static str {
        match self {
            NormEffect::Current => "CURRENT",
            NormEffect::Past => "PAST",
            NormEffect::Future => "FUTURE",
            NormEffect::NotApplied => "NOT_APPLIED",
            NormEffect::Superseded => "SUPERSEDED",
            NormEffect::Overridden => "OVERRIDDEN",
            NormEffect::Withdrawn => "WITHDRAWN",
            NormEffect::Resumes(_) => "RESUMES",
        }
    }

    /// The effect of `p` on `today`. `all` are the versions of the list (an enacted value with the
    /// same code and start supersedes a proposed one; an accountant's version overrides a built-in
    /// one with the same start), and `intervals` are those in which calculations take `p`
    /// ([`in_force_intervals`]): a version in force by them on `today` is current, one whose
    /// intervals are all past is past, and one interrupted by a temporary version resumes.
    pub fn of(
        p: &NormVersion,
        all: &[NormVersion],
        intervals: &[NormInterval],
        today: NaiveDate,
    ) -> Self {
        if p.withdrawn {
            return NormEffect::Withdrawn;
        }
        if p.origin == Origin::Builtin
            && p.status.applies()
            && all.iter().any(|o| {
                o.code == p.code
                    && o.origin == Origin::User
                    && !o.withdrawn
                    && o.status.applies()
                    && o.valid_from == p.valid_from
            })
        {
            return NormEffect::Overridden;
        }
        if p.status.applies() && !intervals.is_empty() {
            if intervals.iter().any(|i| i.holds(today)) {
                return NormEffect::Current;
            }
            let later = intervals.iter().filter(|i| i.from > today).count();
            return match intervals.iter().find(|i| i.from > today) {
                None => NormEffect::Past,
                Some(_) if later == intervals.len() => NormEffect::Future,
                Some(next) => NormEffect::Resumes(next.from),
            };
        }
        match p.status {
            BasisKind::Enacted | BasisKind::Clarification if p.valid_from > today => {
                NormEffect::Future
            }
            BasisKind::Enacted | BasisKind::Clarification
                if p.valid_to.is_some_and(|to| to < today) =>
            {
                NormEffect::Past
            }
            BasisKind::Enacted | BasisKind::Clarification => NormEffect::Current,
            BasisKind::Proposed
                if all.iter().any(|o| {
                    o.code == p.code && o.status.applies() && o.valid_from == p.valid_from
                }) =>
            {
                NormEffect::Superseded
            }
            BasisKind::Proposed if p.valid_from > today => NormEffect::Future,
            BasisKind::Proposed => NormEffect::NotApplied,
        }
    }
}

/// A value of `norms.versions.list`: whether it applies on the business date (`effect`) and its
/// basis (`basis`), states with an `outcome` like the `businessState` of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NormVersionRow {
    #[serde(flatten)]
    pub value: NormVersion,
    /// `CURRENT` «Діє зараз», `PAST` «Діяло до …», `FUTURE` «Діятиме з …», `NOT_APPLIED`
    /// «Не застосовується», `SUPERSEDED` «Замінено актом», `OVERRIDDEN` «Перекрита вашою»,
    /// `WITHDRAWN` «Вилучена».
    pub effect: crate::BusinessState,
    /// `ENACTED` «Нормативний акт», `PROPOSED` «Проєкт акта», `CLARIFICATION` «Роз'яснення».
    pub basis: crate::BusinessState,
    /// The value for the accountant ([`NormDef::format_value`]).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub value_label: String,
    /// The «діє по» stored with the version (`validTo` is the computed one: the stored end or
    /// the day before the next version).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_valid_to: Option<NaiveDate>,
    /// Calculations take this version on the date of the states (`asOf`, else the business date).
    pub in_force: bool,
    /// The intervals in which calculations take the version ([`in_force_intervals`]): more than one
    /// if a temporary version interrupts it, none if calculations never take it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub intervals: Vec<NormInterval>,
    /// What the caller may do with the version: `withdraw` (a version of the accountant),
    /// `acceptBuiltin` (a built-in version overridden by the accountant's), disabled with the
    /// reason without the permission of the write.
    #[serde(rename = "availableActions", skip_serializing_if = "Vec::is_empty")]
    pub available_actions: Vec<crate::actions::AvailableAction>,
}

impl NormVersionRow {
    /// The row for `p` on `today` among `all` (the values of `pri_core_norm_versions`); `intervals`
    /// are those in which calculations take `p` ([`in_force_intervals`]).
    pub fn of(
        p: NormVersion,
        all: &[NormVersion],
        intervals: Vec<NormInterval>,
        today: NaiveDate,
    ) -> Self {
        use crate::meta::ValueOutcome;
        let date = kernel::format_date_ua;
        let state = |code: &str, label: String, outcome, hint: String| crate::BusinessState {
            code: code.to_string(),
            label,
            outcome,
            hint: Some(hint),
        };
        let effect = NormEffect::of(&p, all, &intervals, today);
        let interval = if intervals.len() > 1 {
            intervals_text(&intervals)
        } else {
            match p.valid_to {
                Some(to) => format!("з {} по {}", date(p.valid_from), date(to)),
                None => format!("з {}", date(p.valid_from)),
            }
        };
        let effect = match effect {
            NormEffect::Current => state(
                effect.code(),
                "Діє зараз".into(),
                ValueOutcome::Done,
                format!(
                    "Діє на {} ({interval}): розрахунки операцій цих дат беруть це значення",
                    date(today)
                ),
            ),
            NormEffect::Past => state(
                effect.code(),
                format!("Діяло до {}", p.valid_to.map(date).unwrap_or_default()),
                ValueOutcome::Neutral,
                format!("Діяло {interval}: розрахунки операцій цих дат беруть це значення"),
            ),
            NormEffect::Future => state(
                effect.code(),
                format!("Діятиме з {}", date(p.valid_from)),
                ValueOutcome::Pending,
                match p.status {
                    BasisKind::Enacted | BasisKind::Clarification => format!(
                        "Набуде дії {}: розрахунки операцій з цієї дати візьмуть це значення",
                        date(p.valid_from)
                    ),
                    BasisKind::Proposed => format!(
                        "Може діяти з {}, якщо проєкт приймуть: поки значення з проєкту акта, \
                         розрахунки його не беруть",
                        date(p.valid_from)
                    ),
                },
            ),
            NormEffect::NotApplied => state(
                effect.code(),
                "Не застосовується".into(),
                ValueOutcome::Attention,
                format!(
                    "Дата {} настала, але значення — з проєкту акта: розрахунки беруть значення \
                     нормативного акта. Звірте з прийнятим актом і внесіть значення з підставою \
                     «Нормативний акт»",
                    date(p.valid_from)
                ),
            ),
            NormEffect::Superseded => state(
                effect.code(),
                "Замінено актом".into(),
                ValueOutcome::Neutral,
                format!(
                    "З {} внесено значення нормативного акта: розрахунки беруть його, а не проєкт",
                    date(p.valid_from)
                ),
            ),
            NormEffect::Overridden => state(
                effect.code(),
                "Перекрита вашою".into(),
                ValueOutcome::Neutral,
                format!(
                    "Вбудована версія з {}: на цю дату діє ваша версія, вбудована лишається в \
                     історії",
                    date(p.valid_from)
                ),
            ),
            NormEffect::Withdrawn => state(
                effect.code(),
                "Вилучена".into(),
                ValueOutcome::Neutral,
                "Вашу версію вилучено: вона лишається в історії, розрахунки її не беруть".into(),
            ),
            NormEffect::Resumes(next) => {
                let next = date(next);
                state(
                    effect.code(),
                    format!("Діятиме знову з {next}"),
                    ValueOutcome::Pending,
                    format!(
                        "Діє {interval}: на {} діє інша версія, після її кінця, з {next}, \
                         розрахунки знову беруть це значення",
                        date(today)
                    ),
                )
            }
        };
        let basis = match p.status {
            BasisKind::Enacted => state(
                p.status.code(),
                "Нормативний акт".into(),
                ValueOutcome::Neutral,
                "Значення з прийнятого нормативного акта (закон, постанова КМУ, наказ): \
                 розрахунки беруть його на дати його дії"
                    .into(),
            ),
            BasisKind::Clarification => state(
                p.status.code(),
                "Роз'яснення".into(),
                ValueOutcome::Attention,
                "Значення з роз'яснення (консультація, календар чи лист Держстату або ДПС) — \
                 допоміжне джерело, не норма: розрахунки беруть його, доки немає значення \
                 нормативного акта"
                    .into(),
            ),
            BasisKind::Proposed => state(
                p.status.code(),
                "Проєкт акта".into(),
                ValueOutcome::Attention,
                "Значення з проєкту акта, який ще не прийнято: розрахунки його не беруть. Після \
                 прийняття звірте значення з актом і внесіть його з підставою «Нормативний акт»"
                    .into(),
            ),
        };
        NormVersionRow {
            value: p,
            effect,
            basis,
            value_label: String::new(),
            own_valid_to: None,
            in_force: false,
            intervals,
            available_actions: Vec::new(),
        }
    }
}

/// The type of a version's text.
//
//
// How a norm's text value is interpreted (`kind` in the API): the type of a version's text. What
// the code asks of the norm is its [`NormForm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NormKind {
    /// A decimal number: a rate (`"0.18"`), a multiplier (`"20"`), a share or a currency rate.
    Decimal,
    /// An amount in hryvnias with kopecks (`"8647.00"`).
    Amount,
    /// A whole number: days, hours, a number of people, a 0/1 flag.
    Integer,
    /// A code or a month (`"martial"`, `"2026-01"`).
    Code,
    /// A monthly series: one decimal value per calendar month. Every value is valid exactly
    /// from the first to the last day of its month (consumer price indices, Держстат).
    MonthlySeries,
    /// The rows of a list as a JSON array of objects ([`NormDef::columns`]).
    List,
}

/// What the code asks of a norm.
//
//
// A norm's form (`form`): what the code asks of it. Its typed key gives it
// ([`crate::norms::keys`]): `Norm<T>` is a value, `NormSwitch` a switch, `NormChoice<E>` a choice,
// `NormList<R>` a list, `NormSeries<T>` a series.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NormForm {
    // A number with its unit: «скільки на дату» (the minimum wage, a term of 40 days).
    #[default]
    Value,
    // Yes or no (`1` / `0`): «чи діє на дату»; no version means no.
    Switch,
    // One of the variants the code declares ([`NormDef::choices`]): «який варіант на дату».
    Choice,
    // Rows of a declared type ([`NormDef::columns`]): «який перелік на дату».
    List,
    // A number for every month: «скільки за місяць».
    Series,
}

/// What a date without a version means.
//
// What a date without a version of the norm means (`withoutVersion`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WithoutVersion {
    // The norm always exists, its history is just not entered: the reading is the error with
    // the name of the norm and the date. No fallback number in the code.
    #[default]
    Unset,
    // The right or the duty did not exist on the date: the reading is «не діє», a branch the
    // code handles (`Option`), and a switch is «ні».
    NotInForce,
}

/// The day from which a norm's history must be entered: the lower bound for the books of the
/// organizations the norm applies to.
///
/// A norm of the kind «не задано» has a version on every day from its floor
/// (`engine::norms::cover`, the test `norms_cover_history` and the `App::build` step in debug).
/// Before the floor the program keeps no books, so no read needs a version there. The list is
/// closed: a norm cannot declare its own later start to escape the check. A norm that the law did
/// not have before some date is of the kind «не діє» ([`WithoutVersion::NotInForce`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HistoryFloor {
    /// Every organization: the floor of the accounting (01.01.2011, when the Податковий кодекс came
    /// into force).
    #[default]
    Accounting,
    /// A single tax payer only (глава 1 розд. XIV ПКУ, from 01.01.2012; the simplified system of
    /// Указ № 727/98 before it is not modelled).
    SingleTax,
}

/// The unit of the value.
//
//
// The unit of a norm's value (`unit`), given by the constructor of its typed key (the minimum wage
// in hryvnias, the ЄСВ rate as a fraction, a term in days). A norm declared without a typed key has
// none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NormUnit {
    // Hryvnias with kopecks.
    Uah,
    // Hryvnias per calendar day (the per diem).
    UahPerDay,
    // Hryvnias per hour (the hourly minimum wage).
    UahPerHour,
    // A rate stored as a fraction from 0 to 1 (`0.22` is 22 %).
    Rate,
    // A rate stored in percent (`103` is 103 %).
    Percent,
    // A share of a whole from 0 to 1 (`0.5`).
    Share,
    // A multiple of a base amount («кількість мінімальних зарплат»).
    Multiple,
    // Calendar or working days, a whole number.
    Days,
    // Months, a whole number.
    Months,
    // Hours, a whole number.
    Hours,
    // A count (persons), a whole number.
    Count,
    // An amount in euro.
    Eur,
    // The euro rate in hryvnias, above zero.
    UahPerEur,
    // A code.
    Code,
    // A month (`2026-01`).
    Month,
    // Yes or no: `1` / `0`.
    Flag,
}

impl NormUnit {
    /// The unit for the accountant.
    pub fn label(self) -> &'static str {
        match self {
            NormUnit::Uah => "грн",
            NormUnit::UahPerDay => "грн на добу",
            NormUnit::UahPerHour => "грн за годину",
            NormUnit::Rate => "ставка (частка від 0 до 1)",
            NormUnit::Percent => "%",
            NormUnit::Share => "частка від 0 до 1",
            NormUnit::Multiple => "кратність",
            NormUnit::Days => "днів",
            NormUnit::Months => "місяців",
            NormUnit::Hours => "годин",
            NormUnit::Count => "кількість",
            NormUnit::Eur => "євро",
            NormUnit::UahPerEur => "грн за євро",
            NormUnit::Code => "код",
            NormUnit::Month => "місяць",
            NormUnit::Flag => "так (1) або ні (0)",
        }
    }

    /// The problem with a text value in this unit (`None` if it is valid): the unit check, applied
    /// on top of the kind check ([`NormDef::value_problem`]) and to a cell of a list row.
    pub fn problem(self, value: &str) -> Option<String> {
        let v = value.trim();
        let whole = || {
            (v.is_empty() || !v.chars().all(|c| c.is_ascii_digit()))
                .then(|| "значення має бути цілим невід'ємним числом".to_string())
        };
        let number = || match parse_decimal(v) {
            None => Err("значення має бути числом".to_string()),
            Some(d) if d.is_sign_negative() => Err("значення не може бути від'ємним".to_string()),
            Some(d) => Ok(d),
        };
        match self {
            NormUnit::Uah
            | NormUnit::UahPerDay
            | NormUnit::UahPerHour
            | NormUnit::Percent
            | NormUnit::Multiple
            | NormUnit::Eur => number().err(),
            NormUnit::Rate | NormUnit::Share => match number() {
                Err(e) => Some(e),
                Ok(d) if d > Decimal::ONE => Some(
                    "значення — частка від 0 до 1: 22 % записують як 0.22, половину — як 0.5"
                        .to_string(),
                ),
                Ok(_) => None,
            },
            NormUnit::UahPerEur => match number() {
                Err(e) => Some(e),
                Ok(d) if d.is_zero() => Some("курс має бути більшим за нуль".to_string()),
                Ok(_) => None,
            },
            NormUnit::Days | NormUnit::Months | NormUnit::Hours | NormUnit::Count => whole(),
            NormUnit::Flag => {
                (!matches!(v, "1" | "0")).then(|| "значення — 1 (діє) або 0 (не діє)".to_string())
            }
            NormUnit::Code => v.is_empty().then(|| "не заповнено код".to_string()),
            NormUnit::Month => v
                .parse::<Period>()
                .is_err()
                .then(|| "значення — місяць у вигляді 2026-01".to_string()),
        }
    }
}

/// The accounting area of a norm.
//
//
// A norm's group (`group`): the accounting area where the accountant finds it («Норми
// законодавства» filtered by area) and its area in the book of accounting rules
// (`docs/accounting/`). The norms of the core name their group; a norm declared without one is
// «Загальні».
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NormGroup {
    #[default]
    General,
    Money,
    Trade,
    Inventory,
    Assets,
    Payroll,
    Vat,
    ProfitTax,
    Fop,
    LocalTaxes,
    Finance,
    Statements,
    DiiaCity,
    Service,
}

impl NormGroup {
    /// The code on the wire (`PAYROLL`).
    pub fn code(self) -> &'static str {
        match self {
            NormGroup::General => "GENERAL",
            NormGroup::Money => "MONEY",
            NormGroup::Trade => "TRADE",
            NormGroup::Inventory => "INVENTORY",
            NormGroup::Assets => "ASSETS",
            NormGroup::Payroll => "PAYROLL",
            NormGroup::Vat => "VAT",
            NormGroup::ProfitTax => "PROFIT_TAX",
            NormGroup::Fop => "FOP",
            NormGroup::LocalTaxes => "LOCAL_TAXES",
            NormGroup::Finance => "FINANCE",
            NormGroup::Statements => "STATEMENTS",
            NormGroup::DiiaCity => "DIIA_CITY",
            NormGroup::Service => "SERVICE",
        }
    }

    /// The group for the accountant.
    pub fn label(self) -> &'static str {
        match self {
            NormGroup::General => "Загальні",
            NormGroup::Money => "Гроші: банк, каса, підзвітні особи",
            NormGroup::Trade => "Розрахунки з контрагентами",
            NormGroup::Inventory => "Запаси і паливо",
            NormGroup::Assets => "Необоротні активи",
            NormGroup::Payroll => "Зарплата і кадри",
            NormGroup::Vat => "Податок на додану вартість",
            NormGroup::ProfitTax => "Податок на прибуток",
            NormGroup::Fop => "ФОП і єдиний податок",
            NormGroup::LocalTaxes => "Місцеві податки, екологічний податок і рентна плата",
            NormGroup::Finance => "Фінансова діяльність",
            NormGroup::Statements => "Фінансова звітність",
            NormGroup::DiiaCity => "Дія Сіті",
            NormGroup::Service => "Службові",
        }
    }
}

/// A variant of a choice.
//
// A variant of a norm of the form [`NormForm::Choice`]: its code (the value of a version) and its
// label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
pub struct NormVariant {
    pub code: &'static str,
    pub label: &'static str,
}

/// A column of a row of a list.
//
// A column of a row of a norm of the form [`NormForm::List`]: its key in the JSON of a row, its
// label and the unit of its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
pub struct NormColumn {
    pub name: &'static str,
    pub label: &'static str,
    pub unit: NormUnit,
}

/// Description of a norm of the legislation.
//
//
// The description of a legal norm: code, label, group, form, the kind of a version's text and its
// unit, what a date without a version means, the variants of a choice and the columns of a list.
// The registry records which module declares it ([`crate::App::norm_owner`]). Built by
// [`NormDef::new`] and the constructor of its typed key ([`crate::norms::keys`]), which gives the
// form and unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NormDef {
    pub code: &'static str,
    pub label: &'static str,
    pub kind: NormKind,
    /// Maximum number of decimal places in the value (`None`: unlimited).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<u32>,
    pub form: NormForm,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<NormUnit>,
    pub group: NormGroup,
    /// Whether [`NormDef::group`] was named (a list of a module puts the rest in its group,
    /// [`in_group`]).
    #[serde(skip)]
    #[schemars(skip)]
    pub group_named: bool,
    pub without_version: WithoutVersion,
    /// From which day the history of the norm is entered ([`HistoryFloor`]).
    #[serde(skip)]
    #[schemars(skip)]
    pub history: HistoryFloor,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub choices: &'static [NormVariant],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub columns: &'static [NormColumn],
}

impl NormDef {
    /// A norm of the form «значення», «не задано» without a version, in the group «Загальні»,
    /// without a unit: the constructor of its typed key adds the unit.
    pub const fn new(
        code: &'static str,
        label: &'static str,
        kind: NormKind,
        scale: Option<u32>,
    ) -> Self {
        NormDef {
            code,
            label,
            kind,
            scale,
            form: NormForm::Value,
            unit: None,
            group: NormGroup::General,
            group_named: false,
            without_version: WithoutVersion::Unset,
            history: HistoryFloor::Accounting,
            choices: &[],
            columns: &[],
        }
    }

    /// The norm in the group `group`.
    pub const fn group(mut self, group: NormGroup) -> Self {
        self.group = group;
        self.group_named = true;
        self
    }

    /// The norm with the unit `unit` (the constructors of the typed keys).
    pub const fn with_unit(mut self, unit: NormUnit) -> Self {
        self.unit = Some(unit);
        self
    }

    /// The norm with form `form` (for the constructors of the typed keys).
    pub const fn with_form(mut self, form: NormForm) -> Self {
        self.form = form;
        self
    }

    /// A norm of the single tax only: its history is entered from the floor of the single tax
    /// ([`HistoryFloor::SingleTax`]).
    pub const fn single_tax(mut self) -> Self {
        self.history = HistoryFloor::SingleTax;
        self
    }

    /// A date without a version means «норма не діє» ([`WithoutVersion::NotInForce`]).
    pub const fn not_in_force_without_version(mut self) -> Self {
        self.without_version = WithoutVersion::NotInForce;
        self
    }

    /// A choice among `choices`: a version holds the code of one of them.
    pub const fn with_choices(mut self, choices: &'static [NormVariant]) -> Self {
        self.form = NormForm::Choice;
        self.choices = choices;
        self
    }

    /// A list with rows of `columns`: a version holds the rows as JSON.
    pub const fn with_columns(mut self, columns: &'static [NormColumn]) -> Self {
        self.form = NormForm::List;
        self.kind = NormKind::List;
        self.columns = columns;
        self
    }

    /// The problem with a text value of a version of the norm (`None` if it is valid): checks the
    /// kind and scale, the unit, the variants of a choice and the rows of a list by their columns.
    /// `norms.versions.set` and the built-in versions share this one check.
    pub fn value_problem(&self, value: &str) -> Option<String> {
        let v = value.trim();
        // A switch or a flag accepts only `1` / `0`, even if its kind allows any whole number.
        if self.form == NormForm::Switch || self.unit == Some(NormUnit::Flag) {
            return NormUnit::Flag.problem(v);
        }
        let by_kind = match self.kind {
            NormKind::Code | NormKind::List => None,
            NormKind::Integer => (!(v.chars().all(|c| c.is_ascii_digit()) && !v.is_empty()))
                .then(|| "значення має бути цілим невід'ємним числом".to_string()),
            NormKind::Decimal | NormKind::Amount | NormKind::MonthlySeries => {
                match parse_decimal(v) {
                    None => Some("значення має бути числом".to_string()),
                    Some(d) if d.is_sign_negative() => {
                        Some("значення не може бути від'ємним".to_string())
                    }
                    Some(d) if self.kind == NormKind::MonthlySeries && d.is_zero() => {
                        Some("значення ряду має бути більшим за нуль".to_string())
                    }
                    Some(d) => match self.scale {
                        Some(scale) if d.normalize().scale() > scale => Some(format!(
                            "допускається не більше {} після коми",
                            kernel::words::counted(u64::from(scale), ["знака", "знаків", "знаків"])
                        )),
                        _ => None,
                    },
                }
            }
        };
        if by_kind.is_some() {
            return by_kind;
        }
        match self.form {
            NormForm::Switch => NormUnit::Flag.problem(v),
            NormForm::Choice => (!self.choices.iter().any(|c| c.code == v)).then(|| {
                let list: Vec<String> = self
                    .choices
                    .iter()
                    .map(|c| format!("{} ({})", c.code, c.label))
                    .collect();
                format!(
                    "«{v}» не є варіантом норми; допустимі варіанти: {}",
                    list.join(", ")
                )
            }),
            NormForm::List => self.rows_problem(v),
            NormForm::Value | NormForm::Series => self.unit.and_then(|u| u.problem(v)),
        }
    }

    /// A version's value as the accountant sees it (`valueLabel`, the «звідки значення» line of
    /// `norms.effective.get`): an amount with digit groups and a decimal comma (`8 647,00`), a rate
    /// stored as a fraction shown in percent (`0.22` → `22 %`), a percent with its sign, a switch
    /// or a flag as «так» / «ні», a choice by the label of its variant, a list by its number of
    /// rows, any other number with a decimal comma. A text that the kind cannot read (a value
    /// stored before its check) stays as it is.
    pub fn format_value(&self, value: &str) -> String {
        let v = value.trim();
        if self.form == NormForm::Switch || self.unit == Some(NormUnit::Flag) {
            return match v {
                "1" => "так".to_string(),
                "0" => "ні".to_string(),
                _ => v.to_string(),
            };
        }
        match self.form {
            NormForm::Choice => {
                return match self.choices.iter().find(|c| c.code == v) {
                    Some(c) => c.label.to_string(),
                    None => v.to_string(),
                };
            }
            NormForm::List => {
                return match serde_json::from_str::<serde_json::Value>(v) {
                    Ok(serde_json::Value::Array(rows)) => format!(
                        "перелік: {}",
                        kernel::words::counted(
                            u64::try_from(rows.len()).unwrap_or(u64::MAX), // saturate: a list of a version is short
                            ["рядок", "рядки", "рядків"]
                        )
                    ),
                    Ok(_) | Err(_) => v.to_string(),
                };
            }
            NormForm::Value | NormForm::Series | NormForm::Switch => {}
        }
        if matches!(self.kind, NormKind::Code) {
            return v.to_string();
        }
        let Some(d) = parse_decimal(v) else {
            return v.to_string();
        };
        // The number's own digits: the whole part grouped, a decimal comma, no trailing zeros.
        let number = |d: Decimal| {
            let d = d.normalize();
            let whole = kernel::format_amount_ua(kernel::Amount::new(d.trunc()));
            let whole = whole.strip_suffix(",00").map(str::to_string);
            let text = d.to_string();
            match (whole, text.split_once('.')) {
                (Some(whole), Some((_, frac))) => format!("{whole},{frac}"),
                (Some(whole), None) => whole,
                (None, _) => text,
            }
        };
        match self.unit {
            Some(NormUnit::Uah | NormUnit::UahPerDay | NormUnit::UahPerHour | NormUnit::Eur) => {
                kernel::format_amount_exact_ua(d)
            }
            Some(NormUnit::Rate) => format!("{} %", number(d * Decimal::ONE_HUNDRED)),
            Some(NormUnit::Percent) => format!("{} %", number(d)),
            _ if self.kind == NormKind::Amount => kernel::format_amount_exact_ua(d),
            _ => number(d),
        }
    }

    /// The problems with the rows of a list: it must be a JSON array of objects whose keys are the
    /// columns, with every cell valid in the unit of its column (all problems at once, by the
    /// number of the row).
    fn rows_problem(&self, text: &str) -> Option<String> {
        let rows = match serde_json::from_str::<serde_json::Value>(text) {
            Ok(serde_json::Value::Array(rows)) => rows,
            Ok(_) | Err(_) => {
                return Some(
                    "значення переліку — масив рядків JSON: [{\"стовпець\": \"значення\"}, …]"
                        .to_string(),
                );
            }
        };
        let mut problems = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let n = i + 1;
            let Some(row) = row.as_object() else {
                problems.push(format!("рядок {n} — не об'єкт"));
                continue;
            };
            for key in row.keys() {
                if !self.columns.iter().any(|c| c.name == key) {
                    problems.push(format!("рядок {n}: стовпця «{key}» у переліку немає"));
                }
            }
            for c in self.columns {
                let cell = match row.get(c.name) {
                    Some(serde_json::Value::String(s)) => s.clone(),
                    Some(serde_json::Value::Number(x)) => x.to_string(),
                    Some(serde_json::Value::Bool(b)) => if *b { "1" } else { "0" }.to_string(),
                    Some(_) | None => {
                        problems.push(format!("рядок {n}: не заповнено «{}»", c.label));
                        continue;
                    }
                };
                if let Some(p) = c.unit.problem(&cell) {
                    problems.push(format!("рядок {n}, «{}»: {p}", c.label));
                }
            }
        }
        (!problems.is_empty()).then(|| problems.join("; "))
    }
}

/// Puts the descriptions of a module's list in the group `group`, except those that name their own
/// ([`NormDef::group`]): `pub const NORM_DEFS: &[NormDef] = &in_group(NormGroup::Vat, [..])`.
pub const fn in_group<const N: usize>(group: NormGroup, mut defs: [NormDef; N]) -> [NormDef; N] {
    let mut i = 0;
    while i < N {
        if !defs[i].group_named {
            defs[i] = defs[i].group(group);
        }
        i += 1;
    }
    defs
}

/// A family of norm codes built by a pattern (`statements.eur_avg_rate_<year>`): the shared description of a
/// code of the family, `None` for other codes (a [`crate::app::NormFamily`] contributed to the
/// point `NormFamilies`).
pub type NormDefFamily = fn(&str) -> Option<NormDef>;

impl super::norm_data::Declared for crate::platform::app::PlatformHooks {
    fn def(&self, code: &str) -> Option<NormDef> {
        if let Some(d) = self.norm_defs.iter().find(|d| d.code == code) {
            return Some(*d);
        }
        self.norm_def_families
            .iter()
            .find_map(|family| family.describe(code))
    }

    fn owner(&self, code: &str) -> Option<&str> {
        if let Some(i) = self.norm_defs.iter().position(|d| d.code == code) {
            return self.norm_owners.get(i).map(String::as_str);
        }
        let i = self
            .norm_def_families
            .iter()
            .position(|family| family.describe(code).is_some())?;
        self.norm_family_owners.get(i).map(String::as_str)
    }
}

impl crate::app::App {
    /// The built-in versions from the modules' data files, checked by `build`
    /// ([`crate::ModuleBuilder::norm_data`]): the program layer that the synchronization
    /// `engine.norms_sync` maintains in every database.
    pub fn builtin_norm_versions(&self) -> &[super::norm_data::BuiltinVersion] {
        &self.hooks.norm_builtin
    }

    /// The declared norms of the legislation ([`crate::ModuleBuilder::norms`]), in declaration
    /// order (`norms.list`).
    pub fn norm_defs(&self) -> &[NormDef] {
        &self.hooks.norm_defs
    }

    /// The description of a norm code: a declared norm, or the shared description of a family of
    /// codes (the point `NormFamilies`).
    pub fn norm_def(&self, code: &str) -> Option<NormDef> {
        if let Some(d) = self.hooks.norm_defs.iter().find(|d| d.code == code) {
            return Some(*d);
        }
        self.hooks
            .norm_def_families
            .iter()
            .find_map(|family| family.describe(code))
    }

    /// The module that declared the norm `code` (`norms.list`: `owner`): the registration of
    /// its description, or the contribution of its family.
    pub fn norm_owner(&self, code: &str) -> Option<&str> {
        if let Some(i) = self.hooks.norm_defs.iter().position(|d| d.code == code) {
            return self.hooks.norm_owners.get(i).map(String::as_str);
        }
        let i = self
            .hooks
            .norm_def_families
            .iter()
            .position(|family| family.describe(code).is_some())?;
        self.hooks.norm_family_owners.get(i).map(String::as_str)
    }

    /// The families of norm codes with the module that contributed each (`norms.list`).
    pub fn norm_families(&self) -> impl Iterator<Item = (&crate::app::NormFamily, &str)> {
        self.hooks
            .norm_def_families
            .iter()
            .zip(self.hooks.norm_family_owners.iter().map(String::as_str))
    }
}

/// Parses a decimal written with a dot or a comma (`"101,7"`), ignoring spaces.
pub fn parse_decimal(text: &str) -> Option<Decimal> {
    let s: String = text
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))
    {
        return None;
    }
    Decimal::from_str_exact(&s).ok()
}

/// The refusal of a new version of a norm no module of the application declares (D11):
/// «Норму законодавства «…» не оголошує жоден модуль програми: версію не записано».
pub fn undeclared_norm_text(code: &str) -> String {
    format!("Норму законодавства «{code}» не оголошує жоден модуль програми: версію не записано")
}

/// One value of a monthly series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeriesPoint {
    pub period: Period,
    pub value: Decimal,
    pub status: BasisKind,
    pub legal_ref: String,
}

crate::receipt! {
    /// Result of importing a monthly series: also the receipt of `norms.series.import`.
    #[derive(PartialEq, Eq, schemars::JsonSchema)]
    pub struct SeriesImport {
        #[schemars(with = "String")]
        pub code: crate::usecase::Code,
        /// Months that had no value before.
        pub added: Vec<Period>,
        /// Months whose value was replaced.
        pub replaced: Vec<Period>,
        /// Months with the same value as before.
        pub unchanged: Vec<Period>,
    }
}

/// Parses a month written as `2026-02`, `02.2026` or `2026.02`.
fn parse_month(text: &str) -> Option<Period> {
    let s = text.trim().trim_matches('"');
    if let Ok(p) = s.parse::<Period>() {
        return Some(p);
    }
    let (a, b) = s.split_once('.')?;
    let (y, m) = if a.len() == 4 { (a, b) } else { (b, a) };
    if y.len() != 4 || m.is_empty() || m.len() > 2 {
        return None;
    }
    Period::new(y.parse().ok()?, m.parse().ok()?).ok()
}

/// Parses a monthly series from CSV text: one line per month, `month;value` (a semicolon, a tab
/// or a comma separates the columns; the value may use a decimal comma when the separator is a
/// semicolon or a tab). Months: `2026-02`, `02.2026`. Empty lines and lines starting with `#`
/// are skipped; a first line that is not a month (a header) is skipped too. All problems are
/// reported at once with the line number (`csv[<line>]`, 1-based).
pub fn parse_series_csv(text: &str) -> Result<Vec<(Period, Decimal)>> {
    let mut out: Vec<(Period, Decimal)> = Vec::new();
    let mut errors = Vec::new();
    let mut first_data_line = true;
    for (i, raw) in text.lines().enumerate() {
        let line_no = i + 1;
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (month, value) = if let Some((a, b)) = line.split_once(';') {
            (a, b)
        } else if let Some((a, b)) = line.split_once('\t') {
            (a, b)
        } else if let Some((a, b)) = line.split_once(',') {
            (a, b)
        } else {
            (line, "")
        };
        let is_first = std::mem::replace(&mut first_data_line, false);
        let Some(period) = parse_month(month) else {
            if is_first && month.chars().any(char::is_alphabetic) {
                continue; // header line
            }
            errors.push(FieldError::new(
                format!("csv[{line_no}]"),
                format!(
                    "Рядок {line_no}: «{}» не є місяцем (очікується 2026-02 або 02.2026)",
                    month.trim()
                ),
            ));
            continue;
        };
        let value = value.trim().trim_matches('"');
        match parse_decimal(value) {
            None => errors.push(FieldError::new(
                format!("csv[{line_no}]"),
                format!("Рядок {line_no}: значення «{value}» не є числом"),
            )),
            Some(v) => {
                if out.iter().any(|(p, _)| *p == period) {
                    errors.push(FieldError::new(
                        format!("csv[{line_no}]"),
                        format!("Рядок {line_no}: місяць {} повторюється", period.label_ua()),
                    ));
                } else {
                    out.push((period, v));
                }
            }
        }
    }
    Error::check(errors)?;
    if out.is_empty() {
        return Err(Error::field("csv", "Файл не містить жодного значення"));
    }
    out.sort_by_key(|(p, _)| *p);
    Ok(out)
}

/// Text form of a series value: the decimal with its own scale (`101.0`).
fn series_text(value: Decimal) -> String {
    value.to_string()
}

/// The columns of a version in the order of [`row_to_norm_version`].
const COLUMNS: &str = "code, valid_from, valid_to, value, status, article, act, act_date, redaction, \
                       note, verified_on, origin, withdrawn";

fn row_to_norm_version(r: &rusqlite::Row<'_>) -> rusqlite::Result<NormVersion> {
    Ok(NormVersion {
        code: r.get(0)?,
        valid_from: r.get(1)?,
        valid_to: r.get(2)?,
        value: r.get(3)?,
        status: store::codes::read(r, 4)?,
        legal_ref: r.get(5)?,
        act: r.get(6)?,
        act_date: r.get(7)?,
        redaction: r.get(8)?,
        note: r.get(9)?,
        verified_on: r.get(10)?,
        origin: store::codes::read(r, 11)?,
        withdrawn: r.get::<_, i64>(12)? != 0,
    })
}

/// The effective `validTo` of the versions in the list: the end of the last interval in which
/// calculations take the version ([`in_force_intervals`]; absent if the last one has no end), so a
/// version without its own end under a temporary one does not get a «діє по» on the day before the
/// temporary one. A version that calculations do not take keeps its own end; without one, an
/// applying version (a built-in one overridden by the accountant's) is valid until the day before
/// the next applying version of the same code.
pub fn with_effective_ends(mut list: Vec<NormVersion>) -> Vec<NormVersion> {
    let starts: Vec<(String, NaiveDate)> = layered(&list)
        .into_iter()
        .map(|v| (v.code, v.valid_from))
        .collect();
    let intervals = in_force_intervals(&list);
    for (p, of_p) in list.iter_mut().zip(&intervals) {
        if let Some(last) = of_p.last() {
            p.valid_to = last.to;
        } else if p.valid_to.is_none() && p.status.applies() && !p.withdrawn {
            p.valid_to = starts
                .iter()
                .filter(|(code, from)| *code == p.code && *from > p.valid_from)
                .map(|(_, from)| *from)
                .min()
                .and_then(|next| next.pred_opt());
        }
    }
    list
}

/// The versions of the norms read by one read-only pass ([`NormMemo::enter`]): code → its
/// [`layered`] versions, of the connection the pass reads.
struct Memo {
    conn: usize,
    layered: std::collections::HashMap<String, std::rc::Rc<Vec<NormVersion>>>,
}

thread_local! {
    static MEMO: std::cell::RefCell<Option<Memo>> = const { std::cell::RefCell::new(None) };
}

/// A memo of norm versions for one read-only pass (a call of «Потребує уваги»,
/// `review.signal.list`, or of the panel) that cannot write (the review window rejects a write,
/// `review::run::read_only`). Every version of a code is read once instead of one statement per
/// read (VAT read 109 549 versions for 3 000 tax invoices). It is not a cache of results: the
/// versions are what the database holds in this snapshot, the scope ends with the pass, and nothing
/// outlives the call. The first scope of a thread owns the memo; a nested one changes nothing.
pub(crate) struct NormMemo {
    owner: bool,
}

impl NormMemo {
    /// Remembers the versions read through `conn` until the scope ends.
    pub(crate) fn enter(conn: &rusqlite::Connection) -> NormMemo {
        let key = std::ptr::from_ref(conn).addr();
        let owner = MEMO.with(|m| {
            let mut m = m.borrow_mut();
            if m.is_some() {
                return false;
            }
            *m = Some(Memo {
                conn: key,
                layered: std::collections::HashMap::new(),
            });
            true
        });
        NormMemo { owner }
    }
}

impl Drop for NormMemo {
    fn drop(&mut self) {
        if self.owner {
            MEMO.with(|m| *m.borrow_mut() = None);
        }
    }
}

impl ReadCtx<'_> {
    /// The version of the norm `code` in force on `date` ([`in_force_on`]), if any.
    pub(crate) fn norm_version(&self, code: &str, date: NaiveDate) -> Result<Option<NormVersion>> {
        // The class of the read for a judgement (`platform::verdict::capture`).
        let _class = crate::platform::verdict::capture::norms(self.capture_key());
        // A norm used by the month of a posting or a closing that reads it, on this date.
        super::norm_usage::note(code, super::norm_usage::Read::On(date));
        if let Some(found) = self.memo_norm_version(code, date)? {
            return Ok(found);
        }
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {COLUMNS} FROM pri_core_norm_versions
             WHERE code = ?1 AND valid_from <= ?2 AND status <> ?3 AND withdrawn = 0
             ORDER BY valid_from DESC"
        ))?;
        // Versions newest first, one start date at a time: the first start whose layered version
        // holds the date is the one in force ([`in_force_on`] over all of them would pick the
        // latest started that holds it), so older history is not read (otherwise every read would
        // walk the history from 01.01.2011, 10–190 versions of a code).
        let mut rows = stmt.query(params![code, date, BasisKind::Proposed.sql()])?;
        let mut same_start: Vec<NormVersion> = Vec::new();
        while let Some(row) = rows.next()? {
            let v = row_to_norm_version(row)?;
            if same_start
                .first()
                .is_some_and(|w| w.valid_from != v.valid_from)
            {
                if let Some(found) = in_force_on(&same_start, date) {
                    return Ok(Some(found));
                }
                same_start.clear();
            }
            same_start.push(v);
        }
        Ok(in_force_on(&same_start, date))
    }

    /// [`Self::norm_version`] from the memo of the pass ([`NormMemo`]); `None` if there is no memo
    /// for this connection. Every version of the code that may apply is read once and [`layered`].
    /// The version in force is the same, because [`in_force_among`] filters by the start just as
    /// the single-date statement does (the layers are formed per code and start).
    fn memo_norm_version(
        &self,
        code: &str,
        date: NaiveDate,
    ) -> Result<Option<Option<NormVersion>>> {
        let key = std::ptr::from_ref(self.conn()).addr();
        let known = MEMO.with(|m| match m.borrow().as_ref() {
            Some(memo) if memo.conn == key => Some(memo.layered.get(code).cloned()),
            Some(_) | None => None,
        });
        let list = match known {
            None => return Ok(None),
            Some(Some(list)) => list,
            Some(None) => {
                let mut stmt = self.conn().prepare_cached(&format!(
                    "SELECT {COLUMNS} FROM pri_core_norm_versions
                     WHERE code = ?1 AND status <> ?2 AND withdrawn = 0"
                ))?;
                let all: Vec<NormVersion> = stmt
                    .query_map(
                        params![code, BasisKind::Proposed.sql()],
                        row_to_norm_version,
                    )?
                    .collect::<rusqlite::Result<_>>()?;
                let list = std::rc::Rc::new(layered(&all));
                MEMO.with(|m| {
                    if let Some(memo) = m.borrow_mut().as_mut() {
                        memo.layered.insert(code.to_string(), list.clone());
                    }
                });
                list
            }
        };
        Ok(Some(in_force_among(&list, date).cloned()))
    }

    /// Decimal value of an enacted parameter on a date (spec `param(code, date)`).
    pub(crate) fn norm(&self, code: &str, date: NaiveDate) -> Result<Decimal> {
        let v = self.norm_str(code, date)?;
        v.trim()
            .parse::<Decimal>()
            .map_err(|_| Error::internal(format!("норма «{code}» має нечислове значення «{v}»")))
    }

    /// Text value of an enacted parameter on a date.
    pub(crate) fn norm_str(&self, code: &str, date: NaiveDate) -> Result<String> {
        match self.norm_version(code, date)? {
            Some(p) => Ok(p.value),
            None => Err(match self.app().norm_def(code) {
                Some(def) => not_set_named(def.label, code, date),
                None => not_set(code, date),
            }),
        }
    }

    /// The versions of both layers as they are stored (optionally of one code), withdrawn ones
    /// included, sorted by code, start, kind of basis and layer.
    pub(crate) fn norm_version_rows(&self, code: Option<&str>) -> Result<Vec<NormVersion>> {
        // The class of the read for a judgement (`platform::verdict::capture`).
        let _class = crate::platform::verdict::capture::norms(self.capture_key());
        // One code is read by the table's key (`code = ?1` uses its index; `?1 IS NULL OR …` would
        // scan every version of every norm).
        let mut stmt = match code {
            Some(_) => self.conn().prepare_cached(&format!(
                "SELECT {COLUMNS} FROM pri_core_norm_versions WHERE code = ?1
                 ORDER BY code, valid_from, status, origin"
            ))?,
            None => self.conn().prepare_cached(&format!(
                "SELECT {COLUMNS} FROM pri_core_norm_versions
                 ORDER BY code, valid_from, status, origin"
            ))?,
        };
        let rows = match code {
            Some(c) => stmt.query_map([c], row_to_norm_version)?,
            None => stmt.query_map([], row_to_norm_version)?,
        };
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The stored versions, from both layers, of the norms `codes` (the core's production calendar
    /// reads ten norms on every load), each read by the cached statement for one code; [`layered`]
    /// by code is left to the reader. The histories that a calculation reads count as its use.
    pub(crate) fn norm_rows_of(&self, codes: &[&str]) -> Result<Vec<NormVersion>> {
        let mut out = Vec::new();
        for code in codes {
            super::norm_usage::note(code, super::norm_usage::Read::Any);
            out.extend(self.norm_version_rows(Some(code))?);
        }
        Ok(out)
    }

    /// The versions of one layer (the synchronization reads the layer of the program only).
    pub(crate) fn norm_layer(&self, origin: Origin) -> Result<Vec<NormVersion>> {
        // The class of the read for a judgement (`platform::verdict::capture`).
        let _class = crate::platform::verdict::capture::norms(self.capture_key());
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {COLUMNS} FROM pri_core_norm_versions WHERE origin = ?1 ORDER BY code, valid_from, status"
        ))?;
        let rows = stmt.query_map([origin.code()], row_to_norm_version)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The versions as calculations and the code see them (optionally of one code): per code, start
    /// and kind of basis, the accountant's over a built-in one, without the withdrawn ones; an
    /// applying version without its own end gets an effective one (the day before the next applying
    /// version).
    pub(crate) fn norm_versions(&self, code: Option<&str>) -> Result<Vec<NormVersion>> {
        // Reading one norm's history counts as its use by a calculation; reading all of them is a
        // listing.
        if let Some(code) = code {
            super::norm_usage::note(code, super::norm_usage::Read::Any);
        }
        Ok(with_effective_ends(visible(self.norm_version_rows(code)?)))
    }
}

impl ReadCtx<'_> {
    /// Value of an enacted monthly series for a month (`None` when the month has no value).
    pub(crate) fn norm_month(&self, code: &str, period: Period) -> Result<Option<Decimal>> {
        let _class = crate::platform::verdict::capture::norms(self.capture_key());
        super::norm_usage::note(code, super::norm_usage::Read::On(period.first_day()));
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {COLUMNS} FROM pri_core_norm_versions
             WHERE code = ?1 AND valid_from = ?2 AND status <> ?3 AND withdrawn = 0"
        ))?;
        let candidates: Vec<NormVersion> = stmt
            .query_map(
                params![code, period.first_day(), BasisKind::Proposed.sql()],
                row_to_norm_version,
            )?
            .collect::<rusqlite::Result<_>>()?;
        in_force_on(&candidates, period.first_day())
            .map(|v| {
                parse_decimal(&v.value).ok_or_else(|| {
                    Error::internal(format!(
                        "норма «{code}» за {} має нечислове значення «{}»",
                        period.label_ua(),
                        v.value
                    ))
                })
            })
            .transpose()
    }

    /// Values of a monthly series for `from..=to` (months without a value are absent). Proposed
    /// values are included only when `with_proposed`; an applying value (the accountant's over a
    /// built-in one, an act over a clarification) wins over a proposed one of the same month.
    pub(crate) fn norm_series(
        &self,
        code: &str,
        from: Period,
        to: Period,
        with_proposed: bool,
    ) -> Result<Vec<SeriesPoint>> {
        super::norm_usage::note(
            code,
            super::norm_usage::Read::Span(from.first_day(), to.first_day()),
        );
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {COLUMNS} FROM pri_core_norm_versions
             WHERE code = ?1 AND valid_from >= ?2 AND valid_from <= ?3 AND withdrawn = 0
             ORDER BY valid_from"
        ))?;
        let rows: Vec<NormVersion> = stmt
            .query_map(
                params![code, from.first_day(), to.first_day()],
                row_to_norm_version,
            )?
            .collect::<rusqlite::Result<_>>()?;
        let mut out: Vec<SeriesPoint> = Vec::new();
        let mut months: Vec<NaiveDate> = rows.iter().map(|v| v.valid_from).collect();
        months.dedup();
        for month in months {
            let of_month: Vec<NormVersion> = rows
                .iter()
                .filter(|v| v.valid_from == month)
                .cloned()
                .collect();
            let chosen = in_force_on(&of_month, month).or_else(|| {
                with_proposed
                    .then(|| {
                        of_month
                            .iter()
                            .filter(|v| v.status == BasisKind::Proposed)
                            .min_by_key(|v| v.rank())
                            .cloned()
                    })
                    .flatten()
            });
            let Some(v) = chosen else {
                continue;
            };
            let period = Period::of(month);
            let value = parse_decimal(&v.value).ok_or_else(|| {
                Error::internal(format!(
                    "норма «{code}» за {} має нечислове значення «{}»",
                    period.label_ua(),
                    v.value
                ))
            })?;
            out.push(SeriesPoint {
                period,
                value,
                status: v.status,
                legal_ref: v.legal_ref,
            });
        }
        Ok(out)
    }
}

impl WriteCtx<'_> {
    /// Writes an accountant's version (key: code + validFrom + status in the layer `USER`); a
    /// version on the date of a built-in one overrides it, and the built-in one stays in the
    /// history.
    ///
    /// Only a declared parameter ([`crate::App::norm_def`]: `AppBuilder::norm_defs` or a family of
    /// codes) is written, and its value is checked against its kind. A code that no module declares
    /// is rejected on the field `code` (D11, [`undeclared_norm_text`]); the values already in a
    /// database are still read, listed and kept. A value of a monthly series must start on the
    /// first day of a month and is valid until the last day of that month (filled in automatically
    /// when `validTo` is empty).
    pub fn set_norm_version(&mut self, p: &NormVersion) -> Result<()> {
        // The staleness rules read the norms of every organization.
        let mut errors = Vec::new();
        if p.code.trim().is_empty() {
            errors.push(FieldError::new("code", "Не заповнено код норми"));
        } else if self.app().norm_def(p.code.trim()).is_none() {
            // D11: a new value of a parameter that no module declares (a misspelt code, or a module
            // that forgot `norm_defs`) would be stored without the check of its kind and read by
            // nothing
            errors.push(FieldError::new("code", undeclared_norm_text(p.code.trim())));
        }
        if p.value.trim().is_empty() {
            errors.push(FieldError::new("value", "Не заповнено значення норми"));
        }
        let mut valid_to = p.valid_to;
        if let Some(to) = valid_to
            && to < p.valid_from
        {
            errors.push(FieldError::new(
                "validTo",
                "Дата закінчення дії раніша за дату початку",
            ));
        }
        if let Some(def) = self.app().norm_def(p.code.trim()) {
            if !p.value.trim().is_empty()
                && let Some(problem) = def.value_problem(&p.value)
            {
                errors.push(FieldError::new(
                    "value",
                    format!("Норма «{}»: {problem}", def.label),
                ));
            }
            if def.kind == NormKind::MonthlySeries {
                let month = Period::of(p.valid_from);
                if p.valid_from != month.first_day() {
                    errors.push(FieldError::new(
                        "validFrom",
                        format!(
                            "Норма «{}» задається помісячно: дата початку має бути першим днем місяця",
                            def.label
                        ),
                    ));
                } else if valid_to.is_some_and(|t| t != month.last_day()) {
                    errors.push(FieldError::new(
                        "validTo",
                        format!(
                            "Норма «{}» задається помісячно: значення діє до {}",
                            def.label,
                            kernel::format_date_ua(month.last_day())
                        ),
                    ));
                }
                valid_to = Some(month.last_day());
            }
        }
        Error::check(errors)?;
        let code = p.code.trim();
        // The code is declared, since an undeclared code is rejected above with the same text.
        let def = self
            .app()
            .norm_def(code)
            .ok_or_else(|| Error::field("code", undeclared_norm_text(code)))?;
        let value = if matches!(def.kind, NormKind::MonthlySeries) {
            parse_decimal(&p.value).map_or_else(|| p.value.trim().to_string(), series_text)
        } else {
            p.value.trim().to_string()
        };
        // The value the key had for the accountant: theirs, else the built-in one.
        let before: Option<String> = self
            .conn()
            .prepare_cached(
                "SELECT value FROM pri_core_norm_versions
                 WHERE code = ?1 AND valid_from = ?2 AND status = ?3 AND withdrawn = 0
                 ORDER BY CASE origin WHEN ?4 THEN 0 ELSE 1 END LIMIT 1",
            )?
            .query_row(
                params![code, p.valid_from, p.status.code(), Origin::User.sql()],
                |r| r.get(0),
            )
            .optional()?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "INSERT INTO pri_core_norm_versions(code, valid_from, origin, status, valid_to, value,
                     article, act, act_date, redaction, note, verified_on, withdrawn)
                 VALUES (?1, ?2, ?11, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, 0)
                 ON CONFLICT(code, valid_from, origin, status) DO UPDATE SET
                   valid_to = excluded.valid_to, value = excluded.value,
                   article = excluded.article, act = excluded.act, act_date = excluded.act_date,
                   redaction = excluded.redaction, note = excluded.note, withdrawn = 0",
                params![
                    code,
                    p.valid_from,
                    p.status.code(),
                    valid_to,
                    value,
                    p.legal_ref,
                    p.act,
                    p.act_date,
                    p.redaction,
                    p.note,
                    Origin::User.sql()
                ],
            )
        })?;
        self.note_norm(p.valid_from);
        let label = def.label.to_string();
        self.audit_entry(crate::audit::AuditEntry {
            action: "SET",
            entity: crate::audit::AuditEntity::Norm.into(),
            entity_id: code.to_string(),
            object_type: code.to_string(),
            label,
            org: None,
            version: None,
            details: json!({"code": code, "validFrom": p.valid_from, "value": value,
                            "status": p.status, "before": before, "after": value}),
        })?;
        self.notify(crate::audit::AuditEntity::Norms, &p.code, "CHANGED");
        Ok(())
    }

    /// Withdraws an accountant's version: sets the `withdrawn` mark on the row with the key «code,
    /// діє з, вид підстави» in the layer `USER`. The row stays in the history, calculations no
    /// longer take it, and a built-in version with the same start applies again («повернути
    /// вбудовану»). A built-in version is never withdrawn: the business error says what to do
    /// instead. `then` is what the journal says the withdrawal was for (`acceptBuiltin`).
    pub fn withdraw_norm_version(
        &mut self,
        code: &str,
        valid_from: NaiveDate,
        status: BasisKind,
        then: Option<&str>,
    ) -> Result<()> {
        let code = code.trim();
        let def = self
            .app()
            .norm_def(code)
            .ok_or_else(|| Error::field("code", undeclared_norm_text(code)))?;
        let day = kernel::format_date_ua(valid_from);
        let rows: Vec<NormVersion> = self
            .norm_version_rows(Some(code))?
            .into_iter()
            .filter(|v| v.valid_from == valid_from && v.status == status)
            .collect();
        let own = rows.iter().find(|v| v.origin == Origin::User);
        let value = match own {
            Some(v) if v.withdrawn => {
                return Err(Error::business(format!(
                    "Вашу версію норми «{}» з {day} уже вилучено: вона лишається в історії, \
                     розрахунки її не беруть",
                    def.label
                )));
            }
            Some(v) => v.value.clone(),
            None if rows.iter().any(|v| v.origin == Origin::Builtin) => {
                return Err(Error::business(format!(
                    "Вбудовану версію норми «{}» з {day} вилучити не можна: її дає програма. \
                     Щоб розрахунки брали інше значення, додайте свою версію з тією самою датою — \
                     вбудована лишиться в історії",
                    def.label
                )));
            }
            None => {
                return Err(Error::not_found(
                    "norm",
                    code,
                    format!(
                        "Версії норми «{}» з {day} ({}) немає",
                        def.label,
                        status.label()
                    ),
                ));
            }
        };
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_norm_versions SET withdrawn = 1
                 WHERE code = ?1 AND valid_from = ?2 AND origin = ?4 AND status = ?3",
                params![code, valid_from, status.code(), Origin::User.sql()],
            )
        })?;
        self.note_norm(valid_from);
        let mut details = json!({"code": code, "validFrom": valid_from, "value": value,
                                 "status": status, "before": value, "after": null});
        if let Some(then) = then {
            details["then"] = json!(then);
        }
        self.audit_entry(crate::audit::AuditEntry {
            action: "WITHDRAW",
            entity: crate::audit::AuditEntity::Norm.into(),
            entity_id: code.to_string(),
            object_type: code.to_string(),
            label: def.label.to_string(),
            org: None,
            version: None,
            details,
        })?;
        self.notify(crate::audit::AuditEntity::Norms, code, "CHANGED");
        Ok(())
    }

    /// Notes a `Norms` change of the database from the day a version of a norm is valid.
    fn note_norm(&mut self, valid_from: NaiveDate) {
        self.tx_changes_mut().note(
            super::writer::Scope::Global,
            super::writer::InputClass::Norms,
            valid_from.into(),
        );
    }

    /// Writes a built-in version into the layer of the program (the synchronization
    /// `engine.norms_sync` only).
    pub(crate) fn put_builtin_norm_version(&mut self, v: &NormVersion) -> Result<()> {
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "INSERT INTO pri_core_norm_versions(code, valid_from, origin, status, valid_to, value,
                     article, act, act_date, redaction, note, verified_on, withdrawn)
                 VALUES (?1, ?2, ?12, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0)
                 ON CONFLICT(code, valid_from, origin, status) DO UPDATE SET
                   valid_to = excluded.valid_to, value = excluded.value,
                   article = excluded.article, act = excluded.act, act_date = excluded.act_date,
                   redaction = excluded.redaction, note = excluded.note,
                   verified_on = excluded.verified_on",
                params![
                    v.code,
                    v.valid_from,
                    v.status.code(),
                    v.valid_to,
                    v.value,
                    v.legal_ref,
                    v.act,
                    v.act_date,
                    v.redaction,
                    v.note,
                    v.verified_on,
                    Origin::Builtin.sql()
                ],
            )
        })?;
        self.note_norm(v.valid_from);
        Ok(())
    }

    /// Removes a built-in version that no data file has any more (for the synchronization only).
    pub(crate) fn remove_builtin_norm_version(&mut self, v: &NormVersion) -> Result<()> {
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "DELETE FROM pri_core_norm_versions
                 WHERE code = ?1 AND valid_from = ?2 AND origin = ?4 AND status = ?3",
                params![v.code, v.valid_from, v.status.code(), Origin::Builtin.sql()],
            )
        })?;
        self.note_norm(v.valid_from);
        Ok(())
    }

    /// Sets the value of a monthly series for one month.
    pub fn set_norm_month(
        &mut self,
        code: &str,
        period: Period,
        value: Decimal,
        status: BasisKind,
        legal_ref: &str,
    ) -> Result<()> {
        self.set_norm_version(&NormVersion::new(
            code,
            period.first_day(),
            Some(period.last_day()),
            &series_text(value),
            status,
            legal_ref,
        ))
    }

    /// Imports a monthly series from CSV text (see [`parse_series_csv`]). The code must be a
    /// known parameter of the kind [`NormKind::MonthlySeries`]. Every value is checked first;
    /// nothing is written when any line is wrong.
    pub fn import_norm_series(
        &mut self,
        code: &str,
        csv: &str,
        status: BasisKind,
        legal_ref: &str,
    ) -> Result<SeriesImport> {
        let def = self
            .app()
            .norm_def(code)
            .filter(|d| d.kind == NormKind::MonthlySeries)
            .ok_or_else(|| {
                Error::field(
                    "code",
                    format!("Норма «{code}» не є помісячним рядом — імпорт з CSV неможливий"),
                )
            })?;
        let rows = parse_series_csv(csv)?;
        let mut errors = Vec::new();
        for (period, value) in &rows {
            if let Some(problem) = def.value_problem(&series_text(*value)) {
                errors.push(FieldError::new(
                    "csv",
                    format!("{}: {problem}", period.label_ua()),
                ));
            }
        }
        Error::check(errors)?;
        let mut report = SeriesImport {
            code: crate::usecase::Code::new(code)?,
            added: Vec::new(),
            replaced: Vec::new(),
            unchanged: Vec::new(),
        };
        for (period, value) in rows {
            // The month's value as the accountant sees it: their own, else the built-in one.
            let old: Option<String> = self
                .conn()
                .prepare_cached(
                    "SELECT value FROM pri_core_norm_versions
                     WHERE code = ?1 AND valid_from = ?2 AND status = ?3 AND withdrawn = 0
                     ORDER BY CASE origin WHEN ?4 THEN 0 ELSE 1 END LIMIT 1",
                )?
                .query_row(
                    params![code, period.first_day(), status.code(), Origin::User.sql()],
                    |r| r.get(0),
                )
                .optional()?;
            match old.as_deref().and_then(parse_decimal) {
                Some(v) if v == value => {
                    report.unchanged.push(period);
                    continue;
                }
                Some(_) => report.replaced.push(period),
                None => report.added.push(period),
            }
            self.set_norm_month(code, period, value, status, legal_ref)?;
        }
        Ok(report)
    }
}

#[cfg(test)]
mod effect_tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn v(from: &str, to: Option<&str>, status: BasisKind) -> NormVersion {
        NormVersion::new("min_wage", d(from), to.map(d), "1", status, "")
    }

    #[test]
    fn the_interval_of_an_enacted_value_is_inclusive() {
        let p = v("2026-01-01", Some("2026-12-31"), BasisKind::Enacted);
        let at = |t| NormEffect::of(&p, std::slice::from_ref(&p), &[], d(t));
        assert_eq!(at("2025-12-31"), NormEffect::Future);
        assert_eq!(at("2026-01-01"), NormEffect::Current);
        assert_eq!(at("2026-12-31"), NormEffect::Current);
        assert_eq!(at("2027-01-01"), NormEffect::Past);
        let open = v("2026-01-01", None, BasisKind::Enacted);
        assert_eq!(
            NormEffect::of(&open, &[], &[], d("2099-01-01")),
            NormEffect::Current
        );
    }

    #[test]
    fn a_version_under_a_temporary_one_is_in_force_before_and_after_it() {
        let open = v("2018-01-01", None, BasisKind::Enacted);
        let temporary = v("2025-01-01", Some("2026-12-31"), BasisKind::Enacted);
        let draft = v("2027-01-01", None, BasisKind::Proposed);
        let all = [open.clone(), temporary.clone(), draft];
        let intervals = in_force_intervals(&all);
        let i = |from: &str, to: Option<&str>| NormInterval {
            from: d(from),
            to: to.map(d),
        };
        assert_eq!(
            intervals[0],
            [i("2018-01-01", Some("2024-12-31")), i("2027-01-01", None)]
        );
        assert_eq!(intervals[1], [i("2025-01-01", Some("2026-12-31"))]);
        assert!(intervals[2].is_empty());
        let at = |t| NormEffect::of(&open, &all, &intervals[0], d(t));
        assert_eq!(at("2017-06-01"), NormEffect::Future);
        assert_eq!(at("2024-12-31"), NormEffect::Current);
        assert_eq!(at("2026-03-01"), NormEffect::Resumes(d("2027-01-01")));
        assert_eq!(at("2027-01-01"), NormEffect::Current);
        let ends = with_effective_ends(all.to_vec());
        assert_eq!(
            (ends[0].valid_to, ends[1].valid_to),
            (None, Some(d("2026-12-31")))
        );
    }

    #[test]
    fn a_proposed_value_never_applies() {
        let p = v("2027-01-01", None, BasisKind::Proposed);
        assert_eq!(
            NormEffect::of(&p, &[], &[], d("2026-12-31")),
            NormEffect::Future
        );
        // Its date has come, the act has not: calculations take the enacted value.
        assert_eq!(
            NormEffect::of(&p, &[], &[], d("2027-01-01")),
            NormEffect::NotApplied
        );
        // An enacted value of another start date does not replace it.
        let other = v("2027-04-01", None, BasisKind::Enacted);
        assert_eq!(
            NormEffect::of(&p, &[other], &[], d("2027-05-01")),
            NormEffect::NotApplied
        );
        let adopted = v("2027-01-01", None, BasisKind::Enacted);
        assert_eq!(
            NormEffect::of(&p, &[adopted], &[], d("2026-12-31")),
            NormEffect::Superseded
        );
    }

    #[test]
    fn a_clarification_applies_and_an_act_of_its_date_wins() {
        assert!(BasisKind::Clarification.applies() && BasisKind::Enacted.applies());
        assert!(!BasisKind::Proposed.applies());
        assert_eq!(
            BasisKind::parse(BasisKind::Clarification.code()),
            Some(BasisKind::Clarification)
        );
        let c = v("2026-01-01", None, BasisKind::Clarification);
        assert_eq!(
            NormEffect::of(&c, &[], &[], d("2026-03-01")),
            NormEffect::Current
        );
        // A draft with the same start is replaced by the clarification, just as by an act.
        let draft = v("2026-01-01", None, BasisKind::Proposed);
        assert_eq!(
            NormEffect::of(&draft, std::slice::from_ref(&c), &[], d("2025-12-01")),
            NormEffect::Superseded
        );
        let row = NormVersionRow::of(c, &[], Vec::new(), d("2026-03-01"));
        assert_eq!(
            (row.basis.code.as_str(), row.basis.label.as_str()),
            ("CLARIFICATION", "Роз'яснення")
        );
        assert_eq!(row.basis.outcome, crate::meta::ValueOutcome::Attention);
    }

    #[test]
    fn the_labels_name_the_dates() {
        let past = v("2025-01-01", Some("2025-12-31"), BasisKind::Enacted);
        let row = NormVersionRow::of(past, &[], Vec::new(), d("2026-11-12"));
        assert_eq!(
            (row.effect.code.as_str(), row.effect.label.as_str()),
            ("PAST", "Діяло до 31.12.2025")
        );
        assert_eq!(row.basis.label, "Нормативний акт");
        let json = serde_json::to_value(&row).unwrap();
        assert_eq!(json["validFrom"], "2025-01-01");
        assert_eq!(json["status"], "ENACTED");
        assert_eq!(json["effect"]["outcome"], "NEUTRAL");
        let draft = NormVersionRow::of(
            v("2027-01-01", None, BasisKind::Proposed),
            &[],
            Vec::new(),
            d("2026-11-12"),
        );
        assert_eq!(draft.effect.label, "Діятиме з 01.01.2027");
        assert_eq!(
            (draft.basis.label.as_str(), draft.basis.outcome),
            ("Проєкт акта", crate::meta::ValueOutcome::Attention)
        );
    }
}
