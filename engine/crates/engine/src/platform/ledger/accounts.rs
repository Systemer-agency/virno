//! Chart of accounts: the model and its storage (the built-in chart of Наказ 291 and its seeder
//! are in [`crate::accounting::chart`]).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};

/// Account kind: active, passive, active-passive.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[code_enum(closed)]
pub enum AccountKind {
    #[serde(rename = "A")]
    #[value(code = "A")]
    Active,
    #[serde(rename = "P")]
    #[value(code = "P")]
    Passive,
    #[serde(rename = "AP")]
    #[value(code = "AP")]
    ActivePassive,
}

impl AccountKind {
    /// The kind for a stored code; a code that is not on the list is an internal error.
    fn parse_stored(code: &str) -> Result<Self> {
        Self::parse(code).ok_or_else(|| Error::internal(format!("невідомий вид рахунку «{code}»")))
    }
}

/// A change a module makes to the standard chart the core seeds: the module adds what its analytics
/// need to an account of the core instead of editing the built-in chart. The seeder of the chart
/// applies it, and so does the standard chart that `build` checks the mirrors against
/// ([`ChartPatches`]); conflicts are errors of `build`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChartPatch {
    /// Appends the subconto `kind` to the account `account` and to its sub-accounts in the standard
    /// chart (e.g. «Договори» on 283 «Товари на комісії» for the register of goods at commission
    /// agents, kept per contract).
    AddSubconto {
        account: &'static str,
        kind: &'static str,
    },
}

impl ChartPatch {
    /// [`ChartPatch::AddSubconto`].
    pub fn add_subconto(account: &'static str, kind: &'static str) -> Self {
        ChartPatch::AddSubconto { account, kind }
    }

    /// The account the patch changes, with the accounts under it.
    pub fn account(&self) -> &'static str {
        match self {
            ChartPatch::AddSubconto { account, .. } => account,
        }
    }

    /// Applies the patch to the accounts of a chart: the error text when it cannot be applied.
    pub fn apply(&self, accounts: &mut [Account]) -> std::result::Result<(), String> {
        match self {
            ChartPatch::AddSubconto { account, kind } => {
                let mut found = false;
                for a in accounts.iter_mut() {
                    let under = a.code == *account
                        || (a.code.starts_with(account) && a.code.len() > account.len());
                    if !under {
                        continue;
                    }
                    found = true;
                    if a.subconto.iter().any(|k| k == kind) {
                        continue;
                    }
                    if a.subconto.len() >= 3 {
                        return Err(format!(
                            "chart patch: account {} already has three subconto kinds, `{kind}` cannot be added",
                            a.code
                        ));
                    }
                    a.subconto.push((*kind).to_string());
                }
                if found {
                    Ok(())
                } else {
                    Err(format!(
                        "chart patch: account {account} is not in the standard chart"
                    ))
                }
            }
        }
    }
}

/// The patches of the standard chart registered by the modules, with the module of each
/// (resolved from the contributions of the modules to the point `ChartPatches`).
#[derive(Debug, Default)]
pub struct ChartPatches(pub Vec<(ChartPatch, String)>);

impl ChartPatches {
    /// Applies every patch in registration order (the errors are reported by `build`).
    pub fn apply(&self, accounts: &mut [Account]) {
        for (p, _) in &self.0 {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "a patch that does not apply is an error of `build` \
                          (`ChartPatches::errors`), so an application with it never starts; the \
                          patches of a built application all apply"
            )]
            let _ = p.apply(accounts);
        }
    }

    /// The errors from applying the patches to the standard chart, each with its module.
    pub fn errors(&self, standard: &[Account]) -> Vec<String> {
        let mut accounts = standard.to_vec();
        let mut out = Vec::new();
        for (p, module) in &self.0 {
            if let Err(e) = p.apply(&mut accounts) {
                out.push(format!("module `{module}`: {e}"));
            }
        }
        out
    }
}

/// An account of the chart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ChartAccount")]
pub struct Account {
    pub code: String,
    pub name: String,
    pub kind: AccountKind,
    pub parent_code: Option<String>,
    pub quantitative: bool,
    pub currency: bool,
    pub off_balance: bool,
    /// Subconto kinds (≤ 3), e.g. `["counterparty", "contract"]`.
    pub subconto: Vec<String>,
}

impl Account {
    /// Position (0-based) of a subconto kind on this account.
    pub fn subconto_index(&self, kind: &str) -> Option<usize> {
        self.subconto.iter().position(|k| k == kind)
    }
}

/// The whole chart loaded in memory, with tree navigation. Cloning is cheap: the accounts are
/// shared ([`ReadCtx::chart`] hands out the cached chart of the connection).
#[derive(Debug, Clone, Default)]
pub struct Chart {
    inner: Arc<ChartInner>,
}

#[derive(Debug, Default)]
struct ChartInner {
    accounts: BTreeMap<String, Account>,
    children: BTreeMap<String, Vec<String>>,
}

impl Chart {
    pub fn from_accounts(list: Vec<Account>) -> Self {
        let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for a in &list {
            if let Some(p) = &a.parent_code {
                children.entry(p.clone()).or_default().push(a.code.clone());
            }
        }
        for v in children.values_mut() {
            v.sort();
        }
        Chart {
            inner: Arc::new(ChartInner {
                accounts: list.into_iter().map(|a| (a.code.clone(), a)).collect(),
                children,
            }),
        }
    }

    pub fn get(&self, code: &str) -> Option<&Account> {
        self.inner.accounts.get(code)
    }

    /// Account by code or a validation error.
    pub fn require(&self, code: &str) -> Result<&Account> {
        self.get(code).ok_or_else(|| {
            Error::validation(format!("Рахунок «{code}» відсутній у плані рахунків"))
        })
    }

    /// All accounts sorted by code.
    pub fn all(&self) -> impl Iterator<Item = &Account> {
        self.inner.accounts.values()
    }

    /// Direct sub-accounts.
    pub fn children(&self, code: &str) -> &[String] {
        self.inner
            .children
            .get(code)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Whether the account has no sub-accounts (only leaf accounts take entries).
    pub fn is_leaf(&self, code: &str) -> bool {
        self.children(code).is_empty()
    }

    /// The account itself and all its descendants (depth-first, sorted).
    pub fn subtree(&self, code: &str) -> Vec<&Account> {
        let mut out = Vec::new();
        let mut stack = vec![code.to_string()];
        while let Some(c) = stack.pop() {
            if let Some(a) = self.get(&c) {
                out.push(a);
            }
            for ch in self.children(&c).iter().rev() {
                stack.push(ch.clone());
            }
        }
        out.sort_by(|a, b| a.code.cmp(&b.code));
        out
    }

    /// Leaf accounts under `code` (the account itself when it is a leaf).
    pub fn leaves(&self, code: &str) -> Vec<&Account> {
        self.subtree(code)
            .into_iter()
            .filter(|a| self.is_leaf(&a.code))
            .collect()
    }

    /// Top-level (synthetic) ancestor of an account.
    pub fn top_level<'a>(&'a self, code: &'a str) -> &'a str {
        let mut current = code;
        while let Some(parent) = self.get(current).and_then(|a| a.parent_code.as_deref()) {
            current = parent;
        }
        current
    }

    /// Whether `code` equals `ancestor` or is below it in the tree.
    pub fn is_under(&self, code: &str, ancestor: &str) -> bool {
        let mut current = Some(code);
        while let Some(c) = current {
            if c == ancestor {
                return true;
            }
            current = self.get(c).and_then(|a| a.parent_code.as_deref());
        }
        false
    }

    /// Top-level accounts sorted by code.
    pub fn roots(&self) -> Vec<&Account> {
        self.inner
            .accounts
            .values()
            .filter(|a| a.parent_code.is_none())
            .collect()
    }
}

fn row_to_account(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Account, String)> {
    let subconto: String = r.get(7)?;
    Ok((
        Account {
            code: r.get(0)?,
            name: r.get(1)?,
            kind: AccountKind::Active,
            parent_code: r.get(3)?,
            quantitative: r.get(4)?,
            currency: r.get(5)?,
            off_balance: r.get(6)?,
            // An unreadable description means a damaged chart of accounts, never an account without
            // analytics.
            subconto: serde_json::from_str(&subconto).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    7,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?,
        },
        r.get(2)?,
    ))
}

const ACCOUNT_COLS: &str =
    "code, name, kind, parent_code, quantitative, currency, off_balance, subconto";

// The cache of the chart. Posting a document reads the chart of accounts some thirty times (every
// write of entries, the posting context, the rules of the books, the closing steps), and loading it
// from `accounts` each time took 40 % of the time of seeding a demo database. So the chart is kept
// in memory, one entry per database, in the [`ChartCache`] of the [`crate::App`], and a read checks
// the key first:
//
// * **a committed state** of `accounts` is identified by the database itself:
//   `sys_core_base_meta.generation` and `sys_core_base_meta.chart_version`. The writer of the
//   accounts raises the version with every write (`WriteCtx::upsert_account`,
//   `base_meta::bump_chart_version`), and the frame of the migrations raises it after them; the
//   code of the writer does this, with no trigger and no hook. Every connection and every process
//   sees the same pair after a commit; a commit that did not touch `accounts` keeps it. The entry
//   of a file database is shared by every connection to the file (`Connection::path`); an in-memory
//   database belongs to its one connection. The generation is part of the key because
//   `system.reset` starts the version again;
// * **a transaction that changed `accounts`** (and is not committed yet) is not a committed state:
//   a rolled back savepoint or a probe returns `chart_version` to its old value, and the next
//   change gives the same value again with another content. So the writer of the accounts marks the
//   connection ([`note_chart_edit`]: a number of the edit, never repeated in the process), and the
//   connection reads the chart from its own entry keyed by that number together with the version it
//   sees, until its next transaction of a call begins ([`forget_chart_edits`]); a committed edit
//   keeps the same content under that key, a rolled back one has another version;
// * a connection the profile did not prepare (no `oblik_connection()`) or a database without
//   `sys_core_base_meta` reads the table every time.

/// The connections whose transaction changed `accounts`: the identity of the connection
/// (`store::profile::connection_id`) → the number of its last edit.
static EDITED: Mutex<Option<HashMap<u64, u64>>> = Mutex::new(None);

/// The numbers of the edits of `accounts`, unique in the process.
static NEXT_EDIT: AtomicU64 = AtomicU64::new(1);

fn edited() -> std::sync::MutexGuard<'static, Option<HashMap<u64, u64>>> {
    // A map changed in one statement under the lock: a poisoned map is still whole.
    EDITED.lock().unwrap_or_else(|p| p.into_inner())
}

/// Records that the writer of the accounts changed `accounts` in the transaction of `conn`.
pub(crate) fn note_chart_edit(conn: &Connection) {
    if let Some(id) = store::profile::connection_id(conn) {
        let edit = NEXT_EDIT.fetch_add(1, Ordering::Relaxed);
        edited().get_or_insert_with(HashMap::new).insert(id, edit);
    }
}

/// A transaction of a call begins on `conn`: whatever an earlier one changed is now committed or
/// discarded.
pub(crate) fn forget_chart_edits(conn: &Connection) {
    if let Some(id) = store::profile::connection_id(conn)
        && let Some(map) = edited().as_mut()
    {
        map.remove(&id);
    }
}

fn chart_edit_of(id: u64) -> Option<u64> {
    edited().as_ref().and_then(|m| m.get(&id).copied())
}

/// Where an entry of the cache lives.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Place {
    /// A file database, shared by every connection to it.
    File(String),
    /// One connection: an in-memory database, or a transaction that changed `accounts`.
    Connection(u64),
}

/// Which content of `accounts` an entry holds.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Tag {
    /// A committed state: `(generation, chart_version)` of `sys_core_base_meta`.
    Committed(String, String),
    /// An uncommitted state of one connection: `(edits, chart_version)`.
    Edited(u64, String),
}

/// The cache key for what `conn` sees now; `None` if it is not cached (the profile did not prepare
/// the connection, or the database has no `sys_core_base_meta`).
fn chart_key(conn: &Connection) -> Option<(Place, Tag)> {
    let mut stmt = conn
        .prepare_cached(
            "SELECT oblik_connection(),
                    (SELECT value FROM main.sys_core_base_meta WHERE key = 'generation'),
                    (SELECT value FROM main.sys_core_base_meta WHERE key = 'chart_version')",
        )
        .ok()?;
    let (id, generation, version): (i64, Option<String>, Option<String>) = stmt
        .query_row([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .ok()?;
    let id = u64::try_from(id).ok()?;
    let version = version?;
    if let Some(edit) = chart_edit_of(id) {
        return Some((Place::Connection(id), Tag::Edited(edit, version)));
    }
    let tag = Tag::Committed(generation?, version);
    match conn.path() {
        Some(path) if !path.is_empty() => Some((Place::File(path.to_string()), tag)),
        _ => Some((Place::Connection(id), tag)),
    }
}

/// At most this many databases (and as many connections) keep a chart in the cache.
const CACHED_BASES: usize = 64;

/// The charts of the databases, one entry per database; part of the [`crate::App`].
#[derive(Debug, Default)]
pub struct ChartCache {
    slots: Mutex<ChartSlots>,
    /// How many times a chart was read from the table.
    loads: AtomicU64,
}

#[derive(Debug, Default)]
struct ChartSlots {
    tick: u64,
    entries: HashMap<Place, (Tag, Chart, u64)>,
}

impl ChartCache {
    fn lock(&self) -> std::sync::MutexGuard<'_, ChartSlots> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn get(&self, place: &Place, tag: &Tag) -> Option<Chart> {
        let mut slots = self.lock();
        slots.tick += 1;
        let tick = slots.tick;
        let (t, chart, used) = slots.entries.get_mut(place)?;
        if t != tag {
            return None;
        }
        *used = tick;
        Some(chart.clone())
    }

    fn put(&self, place: Place, tag: Tag, chart: Chart) {
        let mut slots = self.lock();
        slots.tick += 1;
        let tick = slots.tick;
        if !slots.entries.contains_key(&place) {
            let file = matches!(place, Place::File(_));
            let same_kind = |p: &Place| matches!(p, Place::File(_)) == file;
            let count = slots.entries.keys().filter(|p| same_kind(p)).count();
            if count >= CACHED_BASES
                && let Some(oldest) = slots
                    .entries
                    .iter()
                    .filter(|(p, _)| same_kind(p))
                    .min_by_key(|(_, (_, _, used))| *used)
                    .map(|(p, _)| p.clone())
            {
                slots.entries.remove(&oldest);
            }
        }
        slots.entries.insert(place, (tag, chart, tick));
    }

    /// Forgets the chart of the database in file `path`, which was closed to be replaced, deleted
    /// or rebuilt (the pool of the server closes a database for `infobase.restore` and the like).
    pub fn forget(&self, path: &str) {
        self.lock().entries.remove(&Place::File(path.to_string()));
    }

    /// How many times a chart was read from the table (tests, measurements).
    pub fn loads(&self) -> u64 {
        self.loads.load(Ordering::Relaxed)
    }
}

impl ReadCtx<'_> {
    /// The whole chart of accounts (from the cache when `accounts` did not change since it was
    /// read).
    pub fn chart(&self) -> Result<Chart> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "chart");
        // The class of the read for a judgement (`platform::verdict::capture`): the chart of the
        // database, which every write of it marks (`Accounts`).
        let _class = crate::platform::verdict::capture::typed(
            self.capture_key(),
            crate::platform::verdict::Input::any_date(crate::platform::verdict::What::Class(
                super::writer::InputClass::Accounts,
            )),
        );
        let key = chart_key(self.conn());
        let cache = self.app().chart_cache();
        if let Some((place, tag)) = &key
            && let Some(chart) = cache.get(place, tag)
        {
            return Ok(chart);
        }
        let chart = self.load_chart()?;
        cache.loads.fetch_add(1, Ordering::Relaxed);
        if let Some((place, tag)) = key {
            cache.put(place, tag, chart.clone());
        }
        Ok(chart)
    }

    /// Loads the whole chart of accounts from the table.
    fn load_chart(&self) -> Result<Chart> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {ACCOUNT_COLS} FROM pri_core_accounts ORDER BY code"
        ))?;
        let rows = stmt.query_map([], row_to_account)?;
        let mut list = Vec::new();
        for row in rows {
            let (mut a, kind) = row?;
            a.kind = AccountKind::parse_stored(&kind)?;
            list.push(a);
        }
        Ok(Chart::from_accounts(list))
    }

    /// One account by code.
    pub fn account(&self, code: &str) -> Result<Option<Account>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "account");
        let found = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {ACCOUNT_COLS} FROM pri_core_accounts WHERE code = ?1"
            ))?
            .query_row([code], row_to_account)
            .optional()?;
        match found {
            None => Ok(None),
            Some((mut a, kind)) => {
                a.kind = AccountKind::parse_stored(&kind)?;
                Ok(Some(a))
            }
        }
    }
}

impl WriteCtx<'_> {
    /// Inserts or replaces an account (seeders, module-specific sub-accounts).
    pub(crate) fn upsert_account(&mut self, account: &Account) -> Result<()> {
        // `engine.chart_attributes_frozen`: an account with entries keeps its meaning
        self.guard_frozen_account(account)?;
        if account.subconto.len() > 3 {
            return Err(Error::validation(format!(
                "Рахунок {}: допускається не більше трьох видів аналітики",
                account.code
            )));
        }
        if let Some(parent) = &account.parent_code
            && self.account(parent)?.is_none()
        {
            return Err(Error::validation(format!(
                "Рахунок {}: рахунку вищого рівня {parent} немає",
                account.code
            )));
        }
        let json_255 = serde_json::to_string(&account.subconto)?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO pri_core_accounts(code, name, kind, parent_code, quantitative, currency, off_balance, subconto)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(code) DO UPDATE SET name=excluded.name, kind=excluded.kind,
               parent_code=excluded.parent_code, quantitative=excluded.quantitative,
               currency=excluded.currency, off_balance=excluded.off_balance, subconto=excluded.subconto",
            params![
                account.code,
                account.name,
                account.kind.code(),
                account.parent_code,
                account.quantitative,
                account.currency,
                account.off_balance,
                json_255,
            ],
        )
        })?;
        // The version of the chart and the mark of the uncommitted edit make up the key of its
        // cache.
        crate::platform::base_meta::bump_chart_version(self.conn())?;
        note_chart_edit(self.conn());
        // Note a chart change in the database that applies from the start.
        self.tx_changes_mut().note(
            super::writer::Scope::Global,
            super::writer::InputClass::Accounts,
            super::writer::ChangeFrom::Start,
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestApp;

    fn account(code: &str, name: &str) -> Account {
        Account {
            code: code.into(),
            name: name.into(),
            kind: AccountKind::Active,
            parent_code: None,
            quantitative: false,
            currency: false,
            off_balance: false,
            subconto: Vec::new(),
        }
    }

    fn name_of(t: &TestApp, code: &str) -> Option<String> {
        t.read(|c| Ok(c.chart()?.get(code).map(|a| a.name.clone())))
    }

    /// The cached chart follows every change of `accounts` on its connection: a write, a rolled
    /// back savepoint, a write without the platform API.
    #[test]
    fn the_cached_chart_follows_the_table() {
        let mut t = TestApp::new();
        assert!(chart_key(&t.conn).is_some(), "the tracking is installed");
        assert_eq!(name_of(&t, "9990"), None);
        t.write(|c| c.upsert_account(&account("9990", "Перший")));
        assert_eq!(name_of(&t, "9990").as_deref(), Some("Перший"));
        // Rolling back a savepoint undoes its change of the chart too.
        let r: Result<()> = t.try_write(|c| {
            c.savepoint(|c| {
                c.upsert_account(&account("9990", "Другий"))?;
                assert_eq!(c.chart()?.get("9990").unwrap().name, "Другий");
                Err(Error::business("назад"))
            })
        });
        assert!(r.is_err());
        assert_eq!(name_of(&t, "9990").as_deref(), Some("Перший"));
        // A write without the writer of the accounts is a migration, and the frame of the
        // migrations raises the version of the chart after it.
        crate::platform::write_guard::unguarded(|| {
            t.conn
                .execute(
                    "UPDATE pri_core_accounts SET name = 'Третій' WHERE code = '9990'",
                    [],
                )
                .unwrap()
        });
        crate::platform::write_guard::unguarded(|| {
            crate::platform::base_meta::bump_chart_version(&t.conn)
        })
        .unwrap();
        assert_eq!(name_of(&t, "9990").as_deref(), Some("Третій"));
        // A connection the profile did not prepare reads the table.
        assert!(chart_key(&rusqlite::Connection::open_in_memory().unwrap()).is_none());
    }

    /// A probe that adds an account gives `chart_version` a value that it gives again to another
    /// account after the rollback: the chart seen inside the dry run is never returned for that
    /// value again.
    #[test]
    fn a_dry_run_with_a_new_account_does_not_spoil_the_cache() {
        let mut t = TestApp::new();
        let r: Result<()> = t.try_write(|c| {
            c.probe(|c| {
                c.upsert_account(&account("9991", "Пробний"))?;
                assert_eq!(c.chart()?.get("9991").unwrap().name, "Пробний");
                Ok(())
            })
        });
        assert!(r.is_ok());
        assert_eq!(name_of(&t, "9991"), None);
        // Brings the chart to the same version again, now with another account, without reading the
        // chart in between.
        crate::platform::write_guard::unguarded(|| {
            t.conn
                .execute(
                    "INSERT INTO pri_core_accounts(code, name, kind, quantitative, currency, off_balance, subconto)
                     VALUES ('9992', 'Справжній', 'A', 0, 0, 0, '[]')",
                    [],
                )
                .unwrap()
        });
        // As the frame of the migrations does after a write past the writer.
        crate::platform::write_guard::unguarded(|| {
            crate::platform::base_meta::bump_chart_version(&t.conn)
        })
        .unwrap();
        assert_eq!(name_of(&t, "9991"), None, "the dry run is not in the chart");
        assert_eq!(name_of(&t, "9992").as_deref(), Some("Справжній"));
        // Inside one transaction: a change, a rolled back savepoint, another change.
        t.write(|c| {
            c.upsert_account(&account("9993", "А"))?;
            assert!(c.chart()?.get("9993").is_some());
            let back: Result<()> = c.savepoint(|c| {
                c.upsert_account(&account("9994", "Б"))?;
                assert!(c.chart()?.get("9994").is_some());
                Err(Error::business("назад"))
            });
            assert!(back.is_err());
            crate::platform::write_guard::unguarded(|| {
                c.conn().execute(
                    "INSERT INTO pri_core_accounts(code, name, kind, quantitative, currency, off_balance, subconto)
                     VALUES ('9995', 'В', 'A', 0, 0, 0, '[]')",
                    [],
                )
            })?;
            let chart = c.chart()?;
            assert!(chart.get("9994").is_none() && chart.get("9995").is_some());
            Ok(())
        });
    }

    fn temp_base(t: &TestApp) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("oblik-chart-{}", kernel::Id::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("base.db");
        drop(t.app.open(&path).unwrap());
        path
    }

    fn reader(t: &TestApp, path: &std::path::Path) -> Connection {
        let mut conn = store::open(path).unwrap();
        t.app.prepare_connection(&mut conn).unwrap();
        conn.execute_batch("PRAGMA query_only=ON").unwrap();
        conn
    }

    fn chart_of(t: &TestApp, conn: &Connection) -> Chart {
        conn.execute_batch("BEGIN DEFERRED").unwrap();
        let chart = ReadCtx::new(&t.app, conn).chart().unwrap();
        conn.execute_batch("COMMIT").unwrap();
        chart
    }

    /// One file with a write connection and a read-only one: the read connection sees a sub-account
    /// the write connection committed; a commit that does not touch `accounts` keeps the cached
    /// chart; the connections of the file share the cache.
    #[test]
    fn a_sub_account_of_the_write_connection_is_seen_by_a_read_connection() {
        let t = TestApp::new();
        let path = temp_base(&t);
        let writer = t.app.open(&path).unwrap();
        let read = reader(&t, &path);
        let cache = t.app.chart_cache();
        assert!(chart_of(&t, &read).get("9996").is_none());
        let loads = cache.loads();
        // The other connection of the same file takes the chart from the cache.
        assert!(chart_of(&t, &writer).get("9996").is_none());
        assert_eq!(cache.loads(), loads);
        WriteCtx::new(&t.app, &writer)
            .upsert_account(&account("9996", "Субрахунок"))
            .unwrap();
        // Committed (autocommit): the next call on the writer begins as a dispatcher begins one, so
        // the edit of the connection is forgotten and it reads the committed entry of the file.
        forget_chart_edits(&writer);
        assert_eq!(chart_of(&t, &read).get("9996").unwrap().name, "Субрахунок");
        let loads = cache.loads();
        // A commit of something else (a counterparty) keeps the chart in the cache.
        crate::platform::write_guard::unguarded(|| {
            writer
                .execute_batch("CREATE TABLE IF NOT EXISTS chart_probe(x); INSERT INTO chart_probe VALUES (1);")
                .unwrap()
        });
        assert!(chart_of(&t, &read).get("9996").is_some());
        assert!(chart_of(&t, &writer).get("9996").is_some());
        assert_eq!(
            cache.loads(),
            loads,
            "a commit without accounts keeps the cache"
        );
        // The read connection really cannot write.
        assert!(read.execute("DELETE FROM chart_probe", []).is_err());
        drop((writer, read));
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    /// Two databases read in turn each keep a chart: neither evicts the other.
    #[test]
    fn two_bases_read_in_turn_do_not_evict_each_other() {
        let t = TestApp::new();
        let (a, b) = (temp_base(&t), temp_base(&t));
        let (ca, cb) = (t.app.open(&a).unwrap(), t.app.open(&b).unwrap());
        WriteCtx::new(&t.app, &cb)
            .upsert_account(&account("9997", "Лише в Б"))
            .unwrap();
        assert!(chart_of(&t, &ca).get("9997").is_none());
        assert!(chart_of(&t, &cb).get("9997").is_some());
        let loads = t.app.chart_cache().loads();
        for _ in 0..10 {
            assert!(chart_of(&t, &ca).get("9997").is_none());
            assert!(chart_of(&t, &cb).get("9997").is_some());
        }
        assert_eq!(t.app.chart_cache().loads(), loads);
        // A forgotten database is read again.
        t.app.forget_chart(ca.path().unwrap());
        assert!(chart_of(&t, &ca).get("9997").is_none());
        assert_eq!(t.app.chart_cache().loads(), loads + 1);
        drop((ca, cb));
        let _ = std::fs::remove_dir_all(a.parent().unwrap());
        let _ = std::fs::remove_dir_all(b.parent().unwrap());
    }

    /// `system.reset` starts `chart_version` again: the new generation keeps the old chart from
    /// coming back.
    #[test]
    fn a_reset_base_does_not_get_the_chart_of_before() {
        let mut t = TestApp::new();
        let before = crate::platform::base_meta::chart_version(&t.conn).unwrap();
        t.write(|c| c.upsert_account(&account("9998", "До скидання")));
        assert!(name_of(&t, "9998").is_some());
        t.app.reset(&mut t.conn).unwrap();
        assert_eq!(
            crate::platform::base_meta::chart_version(&t.conn).unwrap(),
            before
        );
        t.write(|c| c.upsert_account(&account("9999", "Після скидання")));
        assert_eq!(name_of(&t, "9998"), None);
        assert!(name_of(&t, "9999").is_some());
    }

    /// In a probe (`WriteCtx::probe`, [`store::profile::forbid_commits`]), a commit of the
    /// connection is turned into a rollback: if the run loses its transaction (SQLite rolled it
    /// back whole), the next statement is in autocommit, and that statement fails instead of
    /// writing into the database. Another connection, and the same one once the guard is gone,
    /// commit as always.
    #[test]
    fn a_commit_is_refused_only_during_a_dry_run() {
        let t = TestApp::new();
        let insert = |conn: &Connection, code: &str| {
            crate::platform::write_guard::unguarded(|| {
                conn.execute(
                    "INSERT INTO pri_core_accounts(code, name, kind, quantitative, currency, off_balance, subconto)
                     VALUES (?1, 'Сухий прогін', 'A', 0, 0, 0, '[]')",
                    [code],
                )
            })
        };
        let in_base = |code: &str| {
            t.conn
                .query_row(
                    "SELECT COUNT(*) FROM pri_core_accounts WHERE code = ?1",
                    [code],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap()
        };
        {
            t.conn.execute_batch("BEGIN; SAVEPOINT dry_0").unwrap();
            let no_commit = store::profile::forbid_commits(&t.conn);
            assert!(no_commit.is_armed(), "the profile prepared the connection");
            // The run loses its transaction: the next statement is in autocommit.
            t.conn.execute_batch("ROLLBACK").unwrap();
            assert!(t.conn.is_autocommit());
            assert!(
                insert(&t.conn, "9981").is_err(),
                "a commit during a dry run"
            );
            assert_eq!(in_base("9981"), 0);
            // Dropping a nested guard of the same connection keeps the outer one.
            drop(store::profile::forbid_commits(&t.conn));
            assert!(
                insert(&t.conn, "9981").is_err(),
                "the outer dry run still forbids"
            );
            assert_eq!(in_base("9981"), 0);
        }
        // With the guard gone, the same statement commits.
        insert(&t.conn, "9981").unwrap();
        assert_eq!(in_base("9981"), 1);
    }
}
