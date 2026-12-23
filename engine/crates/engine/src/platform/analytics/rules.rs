//! The format rules of analytics R: what the write API enforces when the books are written and what
//! `integrity.start` recomputes.
//!
//! | rule | what | where |
//! |---|---|---|
//! | `engine.analytics_ceiling` | a cost object only on an account with the ceiling Р (23, 24, 701–704, 901–903); in `origin_carrier` only when `origin_account` is Р (the function account of class 8 or the replaced account of a correction of the prior years) | entry writes (`accounting/analytics/entry.rs`) and `integrity.start` (`accounting/analytics/rules.rs`) |
//! | `engine.allocation_kind` | `ALLOCATION`: a turnover of the same 23 or 24 between different side keys; such a turnover without the kind is rejected | entry writes and `integrity.start` |
//! | `engine.prior_year_correction_kind` | `PRIOR_YEAR_CORRECTION`: 44x against an account of classes 1–6, with the replaced account of class 7 or 9 in `origin_account`, by an accounting note; an entry between an account with the ceiling `CostObject` and 44x without the kind is rejected | entry writes and `integrity.start` |
//! | `engine.dims_only_on_dimension_accounts` | a dimension set only on a side with the ceiling `CostObject` or `Dimensions` | entry writes and `integrity.start` |
//! | `engine.ledger_json_integers` | the numbers in the JSON of the books (movement attributes, record values) are integers within `i64`: the canonical line rejects others | movement and record writes and `integrity.start` |
//! | `engine.analytics_register_org` | a record of the analytics registers (`analytics_rules`, `analytics_derived`, `cost_object_estimates`, `cost_object_prices`, `cost_object_revenue_methods`) belongs to an organization | record writes and `integrity.start` |
//! | `engine.dim_set_key_matches` | the key of every stored dimension set is the hash of its pairs, and `pair_count` is their number | `integrity.start` |

use kernel::Id;
use serde_json::json;

use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// The program version that introduced the rules.
pub(crate) const SINCE: &str = "0.22.0";

/// The code of `engine.analytics_ceiling`.
pub const ANALYTICS_CEILING: &str = "engine.analytics_ceiling";

/// The code of `engine.allocation_kind`.
pub const ALLOCATION_KIND: &str = "engine.allocation_kind";

/// The code of `engine.ledger_json_integers`.
pub const LEDGER_JSON_INTEGERS: &str = "engine.ledger_json_integers";

/// The code of `engine.analytics_register_org`.
pub const ANALYTICS_REGISTER_ORG: &str = "engine.analytics_register_org";

/// The code of `engine.prior_year_correction_kind`.
pub const PRIOR_YEAR_CORRECTION_KIND: &str = "engine.prior_year_correction_kind";

/// The code of `engine.dims_only_on_dimension_accounts`.
pub const DIMS_ONLY_ON_DIMENSION_ACCOUNTS: &str = "engine.dims_only_on_dimension_accounts";

/// The code of `engine.analytics_enabled`.
pub const ANALYTICS_ENABLED: &str = "engine.analytics_enabled";

/// The code of `engine.analytic_value`.
pub const ANALYTIC_VALUE: &str = "engine.analytic_value";

/// The code of `engine.cost_object_value`.
pub const COST_OBJECT_VALUE: &str = "engine.cost_object_value";

/// The code of `engine.analytics_required`.
pub const ANALYTICS_REQUIRED: &str = "engine.analytics_required";

/// The code of `engine.dim_set_key_matches`.
pub const DIM_SET_KEY_MATCHES: &str = "engine.dim_set_key_matches";

pub(crate) fn nsbo16(points: &str) -> Basis {
    Basis::new("НП(С)БО 16 «Витрати»", points)
}

/// A rule that the write API enforces on write and `integrity.start` recomputes over the whole
/// database (it finds a row changed bypassing the write API, by `sqlite3` or a raw statement).
pub(crate) struct BaseRule {
    pub(crate) code: &'static str,
    pub(crate) label: &'static str,
    pub(crate) norm: &'static str,
    pub(crate) meta: fn(RuleMeta) -> RuleMeta,
    pub(crate) check: fn(&CheckCtx<'_>, &Id, &Area, &mut Vec<Finding>) -> Result<()>,
}

impl Invariant for BaseRule {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        (self.meta)(
            RuleMeta::of(self)
                .gate(Gate::Integrity)
                .since(SINCE)
                .cost(Cost::PerOrgPeriod),
        )
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        (self.check)(ctx, org, area, out)
    }
}

/// `engine.ledger_json_integers` over the database: the movement attributes of `org` and the values
/// of its records (and of the shared ones, once per check) whose JSON has a number that is not an
/// integer within `i64`, or is not JSON.
fn json_integers_check(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
    out: &mut Vec<Finding>,
) -> Result<()> {
    use crate::platform::ledger::canonical::json_integers_only;
    let conn = ctx.read.conn();
    let mut stmt = conn.prepare_cached(
        "SELECT register, recorder_id, date, attrs FROM led_core_reg_movements
          WHERE org_id = ?1 AND attrs IS NOT NULL
            AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)",
    )?;
    let rows = stmt.query_map(rusqlite::params![org, area.from, area.to], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Id>(1)?,
            r.get::<_, chrono::NaiveDate>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    for row in rows {
        let (register, recorder, date, attrs) = row?;
        if let Err(why) = json_integers_only(&attrs) {
            out.push(
                Finding::new(format!("Рух регістру «{register}»: {why}"))
                    .org(*org)
                    .document(recorder)
                    .at(date)
                    .key(json!({"register": register, "date": date}))
                    .details(json!({"register": register, "date": date})),
            );
        }
    }
    let shared = ctx.first_time(LEDGER_JSON_INTEGERS);
    let mut stmt = conn.prepare_cached(
        "SELECT register, period, value FROM pri_core_info_records
          WHERE org_id = ?1 OR (?2 AND org_id IS NULL)",
    )?;
    let rows = stmt.query_map(rusqlite::params![org.to_string(), shared], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, chrono::NaiveDate>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (register, period, value) = row?;
        if let Err(why) = json_integers_only(&value) {
            out.push(
                Finding::new(format!("Запис відомості «{register}» з {period}: {why}"))
                    .org(*org)
                    .at(period)
                    .key(json!({"register": register, "period": period}))
                    .details(json!({"register": register, "period": period})),
            );
        }
    }
    Ok(())
}

/// `engine.analytics_register_org` over the database: records of the analytics registers without an
/// organization (once per check, since they belong to no organization).
fn register_org_check(
    ctx: &CheckCtx<'_>,
    org: &Id,
    _area: &Area,
    out: &mut Vec<Finding>,
) -> Result<()> {
    if !ctx.first_time(ANALYTICS_REGISTER_ORG) {
        return Ok(());
    }
    let list = serde_json::to_string(super::registers::ORG_REQUIRED)?;
    let sql = format!(
        "SELECT register, period FROM pri_core_info_records
          WHERE org_id IS NULL AND register IN {}",
        crate::platform::sql::json_list(1)
    );
    let mut stmt = ctx.read.conn().prepare_cached(&sql)?;
    let rows = stmt.query_map([list], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, chrono::NaiveDate>(1)?))
    })?;
    for row in rows {
        let (register, period) = row?;
        out.push(
            Finding::new(format!(
                "Запис відомості «{register}» з {period} без організації: потрапив би до відбитка кожної організації бази"
            ))
            .org(*org)
            .at(period)
            .key(json!({"register": register, "period": period}))
            .details(json!({"register": register, "period": period})),
        );
    }
    Ok(())
}

/// `engine.ledger_json_integers`.
fn ledger_json_integers() -> BaseRule {
    BaseRule {
        code: LEDGER_JSON_INTEGERS,
        check: json_integers_check,
        label: "Числа в JSON книги — лише цілі (суми й ставки — рядками)",
        norm: "Положення № 88 п. 6.4 (зберігання з можливістю перевірити цілісність); Закон № 996-XIV ст. 9 ч. 7",
        meta: |m| {
            m.norm(Basis::new("Положення № 88", "п. 6.4"))
                .area("ledger")
                .level(Level::L0)
                .outcome(Outcome::Bug)
                .violation_test("engine/crates/engine/tests/it/analytics_format.rs::a_fraction_in_the_json_of_the_books_is_a_defect")
        },
    }
}

/// `engine.analytics_register_org`.
fn analytics_register_org() -> BaseRule {
    BaseRule {
        code: ANALYTICS_REGISTER_ORG,
        check: register_org_check,
        label: "Записи відомостей аналітики належать організації",
        norm: "Закон № 996-XIV ст. 8 ч. 5 (облікова політика й організація обліку — рішення підприємства)",
        meta: |m| {
            m.norm(Basis::new("Закон № 996-XIV", "ст. 8 ч. 5"))
                .area("ledger")
                .level(Level::L0)
                .outcome(Outcome::Business)
                .violation_test("engine/crates/engine/tests/it/analytics_format.rs::a_record_of_the_analytics_without_an_organization_is_refused")
        },
    }
}

/// `engine.dim_set_key_matches`.
pub struct DimSetKeyMatches;

impl Invariant for DimSetKeyMatches {
    fn code(&self) -> &str {
        DIM_SET_KEY_MATCHES
    }

    fn label(&self) -> &str {
        "Ключ кожного набору вимірів дорівнює хешу його пар"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 7 (запобігання несанкціонованому та непомітному виправленню записів); Положення № 88 п. 6.4"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Закон № 996-XIV", "ст. 9 ч. 7"))
            .also(Basis::new("Положення № 88", "п. 6.4"))
            .area("ledger")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/analytics_format.rs::a_set_whose_key_is_not_its_hash_is_found")
    }

    /// The sets belong to the database, so they are checked once per check, with the first
    /// organization.
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !ctx.first_time(self.code()) {
            return Ok(());
        }
        for p in super::dim_set::check_stored(ctx.read.conn())? {
            let (key, text) = match &p {
                super::dim_set::StoredSetProblem::KeyNotHash { stored, computed } => (
                    stored.clone(),
                    match computed {
                        Some(c) => {
                            format!("Набір вимірів {stored}: ключ не дорівнює хешу пар ({c})")
                        }
                        None => format!(
                            "Набір вимірів {stored}: ключ не дорівнює хешу пар (пар немає або значення не в канонічному записі)"
                        ),
                    },
                ),
                super::dim_set::StoredSetProblem::Count {
                    key,
                    declared,
                    actual,
                } => (
                    key.clone(),
                    format!("Набір вимірів {key}: записано {declared} пар, насправді {actual}"),
                ),
            };
            out.push(
                Finding::new(text)
                    .org(*org)
                    .key(json!({"set": key}))
                    .details(json!({"set": key})),
            );
        }
        Ok(())
    }
}

/// A decomposition rule for a side, enforced when an entry is written
/// ([`super::resolve::resolve_side`]): the write rejects what it finds. There is nothing to check
/// over the database: the values of a side are input, and stored sides are checked by
/// `engine.analytics_ceiling` and `engine.dims_only_on_dimension_accounts`.
pub(crate) struct WriteRule {
    code: &'static str,
    label: &'static str,
    norm: &'static str,
    meta: fn(RuleMeta) -> RuleMeta,
}

impl Invariant for WriteRule {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn write_time(&self) -> bool {
        true
    }

    fn meta(&self) -> RuleMeta {
        (self.meta)(
            RuleMeta::of(self)
                .area("analytics")
                .level(Level::L1)
                .gate(Gate::Commit)
                .outcome(Outcome::Business)
                .since(SINCE),
        )
    }
}

/// The core documents with an «Аналітика» block: their postings are the legal operations of the
/// decomposition rules. A module adds its documents that have a block
/// (`ModuleBuilder::legal_paths`).
const CORE_BLOCK_DOCUMENTS: &[&str] = &["manual_operation", "opening_balance"];

/// `engine.analytics_required`.
fn analytics_required() -> WriteRule {
    WriteRule {
        code: ANALYTICS_REQUIRED,
        label: "Обов'язковий за правилами організації вид аналітики вказано в документі",
        norm: "Закон № 996-XIV ст. 8 ч. 5 (форми й методи обліку визначає підприємство); НП(С)БО 16 п. 7 (витрати об'єкта витрат)",
        meta: |m| {
            m.norm(Basis::new("Закон № 996-XIV", "ст. 8 ч. 5"))
                .also(nsbo16("п. 7"))
                .legal_paths(CORE_BLOCK_DOCUMENTS)
        },
    }
}

/// `engine.analytic_value`.
fn analytic_value() -> WriteRule {
    WriteRule {
        code: ANALYTIC_VALUE,
        label: "Значення аналітики — елемент довідника свого виду й організації проводки",
        norm: "Закон № 996-XIV ст. 9 ч. 3 (дані аналітичних рахунків тотожні синтетичним)",
        meta: |m| {
            m.norm(Basis::new("Закон № 996-XIV", "ст. 9 ч. 3"))
                .legal_paths(CORE_BLOCK_DOCUMENTS)
        },
    }
}

/// `engine.cost_object_value`.
fn cost_object_value() -> WriteRule {
    WriteRule {
        code: COST_OBJECT_VALUE,
        label: "Об'єкт витрат сторони — один, об'єкт виду, що може бути об'єктом витрат, організації проводки",
        norm: "НП(С)БО 16 «Витрати» п. 7, 11 (витрати об'єкта витрат); НП(С)БО 9 п. 6",
        meta: |m| {
            m.norm(nsbo16("п. 7, 11"))
                .also(Basis::new("НП(С)БО 9 «Запаси»", "п. 6"))
                .legal_paths(CORE_BLOCK_DOCUMENTS)
        },
    }
}

/// `engine.analytics_enabled`: a side's set holds only the types that the organization's rules
/// enable at the date and allow on the account, never a subconto kind of the account or the type of
/// the side's cost object. The decomposition never builds any other set, and a stored entry written
/// again keeps the set it was resolved with.
fn analytics_enabled() -> WriteRule {
    WriteRule {
        code: ANALYTICS_ENABLED,
        label: "У наборі сторони — лише види, увімкнені правилами організації на дату й дозволені на рахунку",
        norm: "Закон № 996-XIV ст. 8 ч. 5; НП(С)БО 16 п. 17",
        meta: |m| {
            m.norm(Basis::new("Закон № 996-XIV", "ст. 8 ч. 5"))
                .also(nsbo16("п. 17"))
                .legal_paths(CORE_BLOCK_DOCUMENTS)
        },
    }
}

/// The analytics rules that the core registers, in order.
pub fn analytics_rules() -> Vec<Box<dyn Invariant>> {
    vec![
        Box::new(ledger_json_integers()),
        Box::new(analytics_register_org()),
        Box::new(DimSetKeyMatches),
        Box::new(analytics_required()),
        Box::new(analytic_value()),
        Box::new(cost_object_value()),
        Box::new(analytics_enabled()),
    ]
}
