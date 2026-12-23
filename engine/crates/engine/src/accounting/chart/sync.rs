//! The chart of accounts in a database and the program's chart (`engine.chart_sync`,
//! `engine.chart_matches_program`).
//!
//! The chart is seeded once per database (`engine.chart_of_accounts`), so an attribute corrected in
//! the reference chart of a newer version (the currency accounting of 531; 308 / 309 of the order
//! № 10 of 10.01.2024) would never reach a database created earlier. A release updates the system
//! data of a database by their codes when it opens the database, with an operation in the journal
//! (as it does for the system roles). Here:
//!
//! * [`sync_chart`] is a revised seeder: it runs once per database and per revision of the
//!   reference chart ([`reference_revision`]: a digest of the attributes of
//!   [`super::standard_chart`]), so every future correction of the chart reaches existing databases
//!   the next time they are opened;
//! * an account of the reference chart **without entries and without movements of registers** gets
//!   the attributes of the reference chart (kind, quantitative, currency, off-balance, subconto
//!   kinds); its name and parent stay; a record «Ознаки рахунку оновлено до плану рахунків
//!   програми» goes to the journal of the operation «Оновлено дані бази» (author — «Система»);
//! * an account the database lacks is added (when its parent is not a leaf with entries);
//! * an account **with entries or movements** keeps its attributes, so that the entries made keep
//!   their meaning (`engine.chart_attributes_frozen`, НП(С)БО 1 розд. III п. 6), and
//!   [`ChartMatchesProgram`] warns the accountant what differs, what it threatens and what to do;
//! * an account the user made is never rewritten. The program cannot change the attributes of an
//!   account of the reference chart (the wizard adds only sub-accounts with new codes,
//!   `setup/draft.rs`), so every difference in such an account comes from an older version, except
//!   for a user's sub-account whose code a later reference chart took. The name tells them apart:
//!   an account seeded by the program has the name from the reference chart; any other name is the
//!   user's, and the account is left as it is (the warning names it).

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::standard_chart;
use crate::App;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::platform::ledger::accounts::{Account, AccountKind};
use crate::platform::ledger::registers::DimFormat;
use crate::platform::sql;

/// The name of the revised seeder (`sys_core_seeders` keeps `engine.chart_sync@<revision>`).
pub const CHART_SYNC: &str = "engine.chart_sync";

/// The code of `engine.chart_matches_program`.
pub const CHART_MATCHES_PROGRAM: &str = "engine.chart_matches_program";

/// The revision of the application's reference chart: the first 16 hex digits of SHA-256 over the
/// attributes that [`sync_chart`] updates (not the names: a renamed account keeps the meaning of
/// its entries).
pub fn reference_revision(app: &App) -> String {
    let mut h = Sha256::new();
    for a in standard_chart(app) {
        h.update(
            format!(
                "{}|{}|{}|{}|{}|{}\n",
                a.code,
                a.kind.code(),
                u8::from(a.quantitative),
                u8::from(a.currency),
                u8::from(a.off_balance),
                a.subconto.join(",")
            )
            .as_bytes(),
        );
    }
    let digest = h.finalize();
    digest[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// An account attribute that differs between the database and the program's chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Difference {
    Kind {
        base: AccountKind,
        program: AccountKind,
    },
    Quantitative {
        base: bool,
        program: bool,
    },
    Currency {
        base: bool,
        program: bool,
    },
    OffBalance {
        base: bool,
        program: bool,
    },
    Subconto {
        base: Vec<String>,
        program: Vec<String>,
    },
}

fn kind_label(k: AccountKind) -> &'static str {
    match k {
        AccountKind::Active => "активний",
        AccountKind::Passive => "пасивний",
        AccountKind::ActivePassive => "активно-пасивний",
    }
}

fn flag(b: bool) -> &'static str {
    if b { "так" } else { "ні" }
}

fn kinds_label(app: &App, kinds: &[String]) -> String {
    if kinds.is_empty() {
        return "немає".into();
    }
    kinds
        .iter()
        .map(|k| {
            app.subconto_kind(k)
                // saturate: a kind of analytics without a label is named by its code
                .map_or(k.as_str(), |s| s.label.as_str())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

impl Difference {
    /// The code of the attribute (`details.differences[].attribute`).
    pub fn attribute(&self) -> &'static str {
        match self {
            Difference::Kind { .. } => "kind",
            Difference::Quantitative { .. } => "quantitative",
            Difference::Currency { .. } => "currency",
            Difference::OffBalance { .. } => "offBalance",
            Difference::Subconto { .. } => "subconto",
        }
    }

    /// What differs, in Ukrainian: «валютний облік: у базі — ні, у плані рахунків програми — так».
    pub fn text(&self, app: &App) -> String {
        let (what, base, program) = match self {
            Difference::Kind { base, program } => (
                "вид рахунку",
                kind_label(*base).to_string(),
                kind_label(*program).to_string(),
            ),
            Difference::Quantitative { base, program } => (
                "кількісний облік",
                flag(*base).to_string(),
                flag(*program).to_string(),
            ),
            Difference::Currency { base, program } => (
                "валютний облік",
                flag(*base).to_string(),
                flag(*program).to_string(),
            ),
            Difference::OffBalance { base, program } => (
                "позабалансовий облік",
                flag(*base).to_string(),
                flag(*program).to_string(),
            ),
            Difference::Subconto { base, program } => (
                "види аналітики",
                kinds_label(app, base),
                kinds_label(app, program),
            ),
        };
        format!("{what}: у базі — {base}, у плані рахунків програми — {program}")
    }

    /// What the difference threatens, in Ukrainian.
    pub fn threat(&self) -> &'static str {
        match self {
            Difference::Currency { program: true, .. } => {
                "на рахунку не ведуться суми в іноземній валюті, тож зобов'язання й вимоги за договорами в іноземній валюті не переоцінюються на дату балансу і курсові різниці за ними не визнаються (НП(С)БО 21 п. 7)"
            }
            Difference::Currency { .. } => {
                "програма веде рахунок лише в гривні: суми у валюті, що є на ньому, не переоцінюються так, як за планом рахунків програми"
            }
            Difference::Quantitative { program: true, .. } => {
                "кількість на рахунку не ведеться: залишки в кількісному вимірі, собівартість вибуття й відомості за кількістю неповні"
            }
            Difference::Quantitative { .. } => {
                "документи програми не пишуть кількість на цей рахунок, тож кількісні залишки на ньому не збігаються з регістрами"
            }
            Difference::OffBalance { .. } => {
                "залишок рахунку потрапляє в баланс і оборотно-сальдову відомість не так, як за планом рахунків"
            }
            Difference::Kind { .. } => {
                "сальдо рахунку показується у звітах і перевіряється за видом рахунку не так, як за планом рахунків"
            }
            Difference::Subconto { .. } => {
                "аналітика, яку програма веде на рахунку (зокрема розрахунки за договорами), не зберігається: розшифровки, звірки й перевірки за нею неповні"
            }
        }
    }

    fn record(&self) -> DifferenceRecord {
        let (base, program) = match self {
            Difference::Kind { base, program } => {
                (Value::from(base.code()), Value::from(program.code()))
            }
            Difference::Quantitative { base, program }
            | Difference::Currency { base, program }
            | Difference::OffBalance { base, program } => {
                (Value::from(*base), Value::from(*program))
            }
            Difference::Subconto { base, program } => {
                (Value::from(base.clone()), Value::from(program.clone()))
            }
        };
        DifferenceRecord {
            attribute: self.attribute(),
            base,
            program,
        }
    }
}

/// The attributes of `base` that differ from those of `program`, the account from the program's
/// chart.
pub fn differences(base: &Account, program: &Account) -> Vec<Difference> {
    let mut out = Vec::new();
    if base.kind != program.kind {
        out.push(Difference::Kind {
            base: base.kind,
            program: program.kind,
        });
    }
    if base.quantitative != program.quantitative {
        out.push(Difference::Quantitative {
            base: base.quantitative,
            program: program.quantitative,
        });
    }
    if base.currency != program.currency {
        out.push(Difference::Currency {
            base: base.currency,
            program: program.currency,
        });
    }
    if base.off_balance != program.off_balance {
        out.push(Difference::OffBalance {
            base: base.off_balance,
            program: program.off_balance,
        });
    }
    if base.subconto != program.subconto {
        out.push(Difference::Subconto {
            base: base.subconto.clone(),
            program: program.subconto.clone(),
        });
    }
    out
}

/// Whether the program seeded the database's account: it has the name of the reference chart. Any
/// other name is the user's (a sub-account whose code a later reference chart took), and the
/// account is not rewritten. A release that renames an account of the reference chart lists its
/// former name here, so that an account seeded under that name still counts as the program's.
fn seeded(base: &Account, program: &Account) -> bool {
    base.name == program.name
}

/// Whether the account has entries or movements of a register that stores account codes (a
/// dimension of [`DimFormat::Account`]: the settlement account of payroll, the consumer account of
/// production). If so, its attributes are those of the entries made and are kept.
pub fn account_used(read: &ReadCtx<'_>, code: &str) -> Result<bool> {
    let conn = read.conn();
    let entries: bool = conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM led_core_gl_entries WHERE dr_account = ?1)
                 OR EXISTS(SELECT 1 FROM led_core_gl_entries WHERE cr_account = ?1)",
        )?
        .query_row([code], |r| r.get(0))?;
    if entries {
        return Ok(true);
    }
    for def in read.app().register_defs() {
        for (i, dim) in def.dims.iter().enumerate() {
            if dim.format != Some(DimFormat::Account) {
                continue;
            }
            let moved: bool = conn
                .prepare_cached(&format!(
                    "SELECT EXISTS(SELECT 1 FROM led_core_reg_movements WHERE register = ?1 AND {} = ?2)",
                    sql::dim(i + 1)
                ))?
                .query_row([def.code.as_str(), code], |r| r.get(0))?;
            if moved {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// A difference in the details of a finding: `{attribute, base, program}`.
#[derive(Serialize)]
struct DifferenceRecord {
    attribute: &'static str,
    base: Value,
    program: Value,
}

/// An account's attributes in the journal of changes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Attributes {
    kind: &'static str,
    quantitative: bool,
    currency: bool,
    off_balance: bool,
    subconto: Vec<String>,
}

fn attributes(a: &Account) -> Attributes {
    Attributes {
        kind: a.kind.code(),
        quantitative: a.quantitative,
        currency: a.currency,
        off_balance: a.off_balance,
        subconto: a.subconto.clone(),
    }
}

/// The details of a `CHART_SYNC` / `CHART_ADD` journal record.
#[derive(Serialize)]
struct SyncRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<Attributes>,
    after: Attributes,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    changes: Vec<String>,
    reason: String,
    revision: String,
}

/// The key of a [`ChartMatchesProgram`] finding.
#[derive(Serialize)]
struct AccountKey<'a> {
    account: &'a str,
}

/// The details of a [`ChartMatchesProgram`] finding.
#[derive(Serialize)]
struct FindingDetails<'a> {
    account: &'a str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    missing: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    differences: Vec<DifferenceRecord>,
    used: bool,
    own: bool,
}

/// Whether the parent of a missing account can take it: the parent is in the database and is not a
/// leaf with entries (`engine.chart_leaf_stays_leaf`).
fn parent_takes(read: &ReadCtx<'_>, account: &Account) -> Result<bool> {
    let Some(parent) = account.parent_code.as_deref() else {
        return Ok(true);
    };
    if read.account(parent)?.is_none() {
        return Ok(false);
    }
    let leaf: bool = read
        .conn()
        .prepare_cached(
            "SELECT NOT EXISTS(SELECT 1 FROM pri_core_accounts WHERE parent_code = ?1)",
        )?
        .query_row([parent], |r| r.get(0))?;
    Ok(!leaf || !account_used(read, parent)?)
}

/// Revised seeder [`CHART_SYNC`]: updates the attributes of the accounts in the database to the
/// program's reference chart (see the module documentation). In a new database it changes nothing:
/// the chart was just seeded from the same reference.
pub(crate) fn sync_chart(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let version = ctx.app().version().to_string();
    let revision = reference_revision(ctx.app());
    for program in standard_chart(ctx.app()) {
        match ctx.account(&program.code)? {
            None => {
                if !parent_takes(ctx, &program)? {
                    continue;
                }
                ctx.upsert_account(&program)?;
                ctx.audit_entry(crate::audit::AuditEntry {
                    action: "CHART_ADD",
                    entity: crate::audit::AuditEntity::Account.into(),
                    entity_id: program.code.clone(),
                    object_type: "account".into(),
                    label: format!("Рахунок {} «{}»", program.code, program.name),
                    org: None,
                    version: None,
                    details: serde_json::to_value(SyncRecord {
                        before: None,
                        after: attributes(&program),
                        changes: Vec::new(),
                        reason: format!(
                            "Рахунок додано з плану рахунків програми версії {version}"
                        ),
                        revision: revision.clone(),
                    })?,
                })?;
            }
            Some(base) => {
                let diffs = differences(&base, &program);
                if diffs.is_empty() || !seeded(&base, &program) || account_used(ctx, &base.code)? {
                    continue;
                }
                let updated = Account {
                    name: base.name.clone(),
                    parent_code: base.parent_code.clone(),
                    ..program.clone()
                };
                ctx.upsert_account(&updated)?;
                let app = ctx.app();
                let changes: Vec<String> = diffs.iter().map(|d| d.text(app)).collect();
                ctx.audit_entry(crate::audit::AuditEntry {
                    action: "CHART_SYNC",
                    entity: crate::audit::AuditEntity::Account.into(),
                    entity_id: base.code.clone(),
                    object_type: "account".into(),
                    label: format!("Рахунок {} «{}»", base.code, base.name),
                    org: None,
                    version: None,
                    details: serde_json::to_value(SyncRecord {
                        before: Some(attributes(&base)),
                        after: attributes(&updated),
                        changes,
                        reason: format!(
                            "Ознаки рахунку оновлено до плану рахунків програми версії {version}: рахунок без проводок і рухів регістрів"
                        ),
                        revision: revision.clone(),
                    })?,
                })?;
            }
        }
    }
    Ok(())
}

/// What the accountant can do about an account with entries whose attributes differ from the
/// program's chart: the only way the program offers (a new database).
const FIX_USED: &str = "Ознак рахунку, на якому вже є проводки, програма не змінює: проведені записи зберігають свій зміст (НП(С)БО 1 розд. III п. 6). Щоб вести рахунок за планом рахунків програми, створіть нову базу (екран входу → «Керування базами…» → «Створити базу…») і введіть у ній залишки на дату початку обліку документом «Введення залишків»: у новій базі рахунок має ознаки плану рахунків програми. Іншого способу програма поки не має";

/// `engine.chart_matches_program` (L3, `integrity.start`, a warning): the accounts in the database
/// have the attributes of the program's chart, and every account of that chart is in the database.
/// What [`sync_chart`] could not update remains a finding: an account with entries or movements, a
/// user's account with a code of the program's chart, or an account whose parent is a leaf with
/// entries.
pub struct ChartMatchesProgram;

impl Invariant for ChartMatchesProgram {
    fn code(&self) -> &str {
        CHART_MATCHES_PROGRAM
    }

    fn label(&self) -> &str {
        "Ознаки рахунку відповідають плану рахунків програми"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291 розд. I (план рахунків і порядок його застосування); Закон № 996-XIV ст. 8 ч. 5 (робочий план рахунків — на основі плану Мінфіну); НП(С)БО 1 розд. III п. 6 (рахунок із проводками не змінює ознак)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Інструкція № 291", "розд. I"))
            .area("chart")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.13.2")
            .cost(Cost::PerKey)
            .violation_test("engine/crates/engine/tests/it/chart_sync.rs::an_account_with_entries_keeps_its_attributes_and_is_reported")
    }

    /// There is one chart per database, so it is checked once per integrity check.
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        _org: &kernel::Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !ctx.first_time(self.code()) {
            return Ok(());
        }
        let read = &ctx.read;
        let app = read.app();
        let chart = read.chart()?;
        for program in standard_chart(app) {
            let Some(base) = chart.get(&program.code) else {
                out.push(
                    Finding::new(format!(
                        "Рахунку {} «{}» з плану рахунків програми немає в базі",
                        program.code, program.name
                    ))
                    .key(serde_json::to_value(AccountKey {
                        account: &program.code,
                    })?)
                    .cause("Документи програми, що проводяться на цей рахунок, не проведуться")
                    .fix(format!(
                        "Програма додає рахунок сама, коли відкриває базу, але лише якщо рахунок вищого рівня {} не має проводок без субрахунків. Щоб мати рахунок, створіть нову базу (екран входу → «Керування базами…» → «Створити базу…») і введіть у ній залишки документом «Введення залишків»",
                        // saturate: an account of the program at the top of the tree has no parent:
                        // «—» in the message
                        program.parent_code.as_deref().unwrap_or("—")
                    ))
                    .details(serde_json::to_value(FindingDetails {
                        account: &program.code,
                        missing: true,
                        differences: Vec::new(),
                        used: false,
                        own: false,
                    })?),
                );
                continue;
            };
            let diffs = differences(base, &program);
            if diffs.is_empty() {
                continue;
            }
            let what: Vec<String> = diffs.iter().map(|d| d.text(app)).collect();
            let threats: Vec<&str> = diffs.iter().map(Difference::threat).collect();
            let used = account_used(read, &base.code)?;
            let own = !seeded(base, &program);
            let (reason, fix) = if own {
                (
                    format!(
                        "рахунок створено в базі (у плані рахунків програми рахунок {} називається «{}»), тому програма його не змінює",
                        program.code, program.name
                    ),
                    format!(
                        "Документи програми проводяться на рахунок {} з ознаками плану рахунків програми. Перевірте, чи ваш рахунок призначено для того самого; якщо ні — ведіть свій облік на субрахунку з іншим кодом (майстер «Нова організація» або нова база)",
                        program.code
                    ),
                )
            } else if used {
                (
                    "рахунок має проводки, тому програма його не змінює".to_string(),
                    FIX_USED.to_string(),
                )
            } else {
                (
                    "рахунок проводок не має, але ознаки не оновлено: програма оновлює їх, коли відкриває базу новою версією з іншим планом рахунків".to_string(),
                    FIX_USED.to_string(),
                )
            };
            out.push(
                Finding::new(format!(
                    "Рахунок {} «{}»: ознаки відрізняються від плану рахунків програми — {}; {reason}",
                    base.code,
                    base.name,
                    what.join("; ")
                ))
                .key(serde_json::to_value(AccountKey {
                    account: &base.code,
                })?)
                .cause(format!("Чим це загрожує: {}", threats.join("; ")))
                .fix(fix)
                .details(serde_json::to_value(FindingDetails {
                    account: &base.code,
                    missing: false,
                    differences: diffs.iter().map(Difference::record).collect(),
                    used,
                    own,
                })?),
            );
        }
        Ok(())
    }
}
