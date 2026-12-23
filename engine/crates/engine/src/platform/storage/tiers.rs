//! The registry of a database's tiers and derived data («кеші в базі — обережно: пише лише ядро в
//! тій самій транзакції, інваріант «агрегат = перерахунок з первинних», похідні дані окремо від
//! первинних і легко вичищаються повністю однією командою з перебудовою»).
//!
//! **The tiers.** Every table of a database belongs to exactly one tier, and the tier is the first
//! segment of its name ([`Tier`], [`crate::platform::storage::Table`]): `pri` primary, `led` the
//! books (rebuilt only by reposting or reclosing), `drv` derived, `sys` service. No list is kept by
//! hand: the registry is [`crate::App::tables`], and the tier of a table is read from its
//! declaration.
//!
//! **A derived table** (`drv_*`) holds nothing that cannot be computed again from the primary data
//! and the books: deleting every one of them at any moment loses no information. Each is covered by
//! exactly one declaration [`Derived`], from the core ([`core`]) or from the module that owns the
//! table ([`crate::platform::app::ModuleBuilder::derived`]). The declaration says how the table is
//! rebuilt and carries a **version**: [`DRV_META`] keeps the version each declaration was built
//! with (`name, version, built_at`).
//!
//! * [`DerivedKind::Fold`]: a fold of the book rows by a key: sums of numbers only (no norm, no
//!   policy and no «today» in it; the reading applies them on top of the keys, so the aggregate has
//!   nothing to become stale from). The incremental path (deltas of the write API in the
//!   transaction of the rows, `platform/ledger/totals.rs`) and the full fold give the same rows: a
//!   key whose values are all zero has no row ([`Fold::select`] keeps the others).
//! * [`DerivedKind::Projection`]: rows that one pure function derives from one object, written by
//!   the writer of the object; the rebuild and the check project every object
//!   (`storage/projection.rs`).
//! * [`DerivedKind::Marks`]: a row per marked object: the change marks written by the seal
//!   ([`Marks::Changes`]), or the document marks by a rule ([`Marks::Of`]). The writer of a call
//!   writes `judge(now) − stored` for the documents it touched, and the rebuild and the check judge
//!   every document of the rule's types (`storage/marks.rs`).
//! * [`DerivedKind::Memo`]: remembered verdicts (`platform::verdict`). [`DerivedKind::Checkpoint`]:
//!   checkpoints of a computation of a module. For both, an empty state is valid.
//!
//! **The lifecycle**. A database is not current for this build when its revision names another
//! build of the program ([`crate::App::is_current`]), so every update of the program makes it not
//! current. Opening such a database creates every derived table anew from its declaration
//! ([`recreate`]) and rebuilds every declaration ([`build_opened`]) in the transaction of the
//! upgrade. The version of a declaration is not trusted; it only makes a new revision while the
//! code is being developed. On the server this is a job of the queue that reports its progress
//! ([`observe_rebuild`], `server::upgrade`), and the calls to the database wait for it (1009
//! `UPGRADING`, as for a migration). There is no lazy rebuild and no second way of reading
//! («compute from the books when the aggregate is missing»). `ledgerd bases derived clear` empties
//! every `drv_*` table of the registry (one `DELETE` each, [`DRV_META`] among them), `rebuild`
//! rebuilds them all in one writer transaction, and `check` compares each fold with the books
//! ([`check`]). The integrity rule `engine.derived_matches_full` does the same per organization and
//! months.
//!
//! **Who writes.** Only the core: the derived tables are in the list of platform writes
//! (`write_guard`), a module has no writer for them (`raw-sql`), and
//! [`crate::posting::PostingReads`] has no method that reads them. No primary row or row of the
//! books is computed from an aggregate, so an aggregate can be erased at any moment.

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension};

use super::{DeclaredTable, Table, Tier};
use crate::app::App;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::sql::Sql;
use crate::platform::write_guard::platform_write;

/// The versions of the derived data of a database: one row per declaration ([`Derived::name`]) with
/// the version it was built with and when (`ledgerd bases derived check` shows them). It is a
/// derived table itself: `clear` deletes its rows, and the opening creates it anew with the others.
pub const DRV_META: Table = store::table! {
    tier: Derived, owner: core, entity: meta,
    columns: {
        name: Text [pk],
        version: Integer,
        built_at: Text,
    },
    without_rowid: true,
    writer: Derived,
};

/// A declaration of derived data: the `drv_*` tables it covers, its version and how it is
/// rebuilt.
#[derive(Debug)]
pub struct Derived {
    /// The tables it covers (a fold: one; a replay: those its owner writes together). The first one
    /// names the declaration in [`DRV_META`].
    pub tables: &'static [Table],
    /// The version of the declaration, raised when the fold, the projection or the columns change.
    /// It is part of the build revision, so a database built with another version is not current
    /// and its opening rebuilds every declaration. This matters only while the code is being
    /// developed, because a new build of the program does so anyway.
    pub version: u32,
    /// What it is, for the messages of `ledgerd bases derived` («Обороти рахунків за місяцями»).
    pub title: &'static str,
    /// How it is rebuilt.
    pub kind: DerivedKind,
}

impl Derived {
    /// The name of the declaration in [`DRV_META`]: its first table.
    pub fn name(&self) -> &'static str {
        self.tables[0].name()
    }
}

/// The kind of derived data: how it is written, rebuilt and checked. A type fixes who writes each
/// kind: the seal of the writer writes a fold and the marks ([`crate::platform::ledger::writer`]);
/// the writer of its group writes a projection, in the method that writes the object;
/// [`crate::platform::verdict`] writes a memo (after the seal or from the buffer of a read); its
/// owner writes a checkpoint through its derived transaction
/// ([`crate::platform::ledger::DerivedTx::write_own_derived`]). A memo, a checkpoint and the marks
/// of changes have a valid empty state, so the rebuild writes nothing for them; a fold, a
/// projection and the other marks are rebuilt.
#[derive(Debug)]
pub enum DerivedKind {
    /// A fold of the books ([`Fold`]): `INSERT INTO … SELECT` of the fold.
    Fold(Fold),
    /// Rows one pure function derives from one object ([`Projection`]): the rebuild projects
    /// every object, the check compares the projection of every object with the rows.
    Projection(&'static dyn Projection),
    /// Marks ([`Marks`]): the change marks written by the seal, or the document marks by a rule.
    Marks(Marks),
    /// Remembered verdicts and reads ([`crate::platform::verdict::memo`]). The empty state is valid
    /// (a missing value is computed when read). A clearing raises the floor of the counters
    /// (`ledger::writer::seal::raise_floor`), so a value computed before it is not kept afterwards.
    /// The check compares every stored value that holds now with its computation now
    /// ([`Memo::check`]).
    Memo(Memo),
    /// The checkpoints of a computation of its owner ([`Checkpoint`]): where a replay of a flow
    /// may continue from; the empty state is valid (the replay from the start).
    Checkpoint(Checkpoint),
}

impl DerivedKind {
    /// Whether the empty state is valid: the rebuild writes nothing.
    pub fn empty_is_valid(&self) -> bool {
        matches!(
            self,
            DerivedKind::Marks(Marks::Changes) | DerivedKind::Memo(_) | DerivedKind::Checkpoint(_)
        )
    }

    /// Whether a clearing raises the floor of the counters (for the change marks and the verdicts).
    pub fn clears_with_floor(&self) -> bool {
        matches!(
            self,
            DerivedKind::Marks(Marks::Changes) | DerivedKind::Memo(_)
        )
    }
}

/// The two sources of marks. Both are one kind: a row per marked object, with reads bounded by the
/// mark.
#[derive(Debug)]
pub enum Marks {
    /// The change marks: «the largest change counter of a class dated up to the end of a month»,
    /// written by the seal of the writer. They are monotone, and an empty state with the floor is
    /// valid (a missing mark is below the floor that a clearing raises), so the rebuild writes
    /// nothing.
    Changes,
    /// The document marks by a rule ([`MarkRule`]): a row `(mark, doc_id → org_id)` for every mark
    /// a document carries now. The writer of a call writes `judge(now) − stored` for the documents
    /// it touched, the rebuild judges every document of the rule's types, and the check compares
    /// the two (`storage/marks.rs`, the same code for every rule).
    Of(&'static dyn MarkRule),
}

/// The rule of document marks (`Marks::Of`): which marks a document carries now, as a function of
/// the document over the state the write left. The rule may read the database: the movements of the
/// document, the cards it names, the documents that name it.
pub trait MarkRule: std::fmt::Debug + Sync {
    /// The document types of `app` that may carry a mark of the rule; the rebuild and the check
    /// judge every document of these types.
    fn types(&self, app: &App) -> Vec<&'static str>;

    /// The marks that the type of `doc` may carry, each with whether `doc` carries it now. A
    /// failure is an error of the call (the write, the rebuild or the check), never a silent «no
    /// mark».
    fn judge(
        &self,
        r: &ReadCtx<'_>,
        doc: &crate::document::Document,
    ) -> Result<Vec<(&'static str, bool)>>;
}

/// A projection: rows derived from one object by one pure function. Its signature has only the
/// metadata of the app and the object: no time, no database, no norms and no other object (a
/// projection across objects would rebuild documents when a card changes, which is a trigger in
/// another form). Its table is the one table of its declaration. The writer of the object rewrites
/// the rows of the object in the transaction of its body (`storage::projection::write_object`); the
/// rebuild and the check project every object.
pub trait Projection: std::fmt::Debug + Sync {
    /// The objects it projects.
    fn source(&self) -> super::projection::Source;

    /// The table column that holds the id of the object a row comes from (`doc_id`, `item_id`); the
    /// rows of one object are replaced by this column.
    fn object_column(&self) -> &'static str;

    /// The rows of `object`, each holding the values of the table columns in order. An error (a
    /// field value that does not match its kind) fails the object's write, the rebuild and the
    /// check, never a silent «no rows».
    fn project(
        &self,
        app: &App,
        object: super::projection::Object<'_>,
    ) -> Result<Vec<Vec<rusqlite::types::Value>>>;
}

/// The checkpoints of a computation of a module (`drv_inventory_cost_checkpoints`), written only by
/// the owner through its derived transaction; the empty state is valid. The owner checks that a
/// replay from the start gives the same result as a replay from a checkpoint.
#[derive(Debug)]
pub struct Checkpoint {
    /// Describes how a replay from the checkpoints differs from a replay from the start; `None`
    /// means the owner verifies it on every replay in its own verification mode.
    pub check: Option<ReplayCheck>,
}

/// The remembered values of a [`DerivedKind::Memo`] declaration: how its stored values are compared
/// with a computation now.
#[derive(Debug)]
pub struct Memo {
    /// Describes every stored value that holds now (from this build, with no class of its input
    /// changed after its stamp) but differs from its computation now.
    pub check: ReplayCheck,
}

/// A fold of the book rows by a key: a member of a family in [`crate::platform::ledger::totals`].
/// Its table, the full fold, the projection of the seal's deltas and the check all follow from it.
pub use crate::platform::ledger::totals::Fold;
/// The members of the two families of folds and the parts of a key of the general ledger: what
/// `#[derive(Aggregate)]` generates (`engine-macros`).
pub use crate::platform::ledger::totals::{GlTotalsBy, KeyPart, RegTotalsBy};

/// The check of a [`Checkpoint`]: the differences of a replay from the checkpoints from a replay
/// from the start, in words.
pub type ReplayCheck = fn(&ReadCtx<'_>) -> Result<Vec<String>>;

/// The fold `f` for the organizations `org` stands for (`1` or `org_id = ?1`).
fn select_for(f: &Fold, org: &'static str) -> Sql {
    f.select(org)
}

/// `v1 <> 0 OR v2 <> 0 …`: a row that carries something.
fn nonzero(f: &Fold) -> Sql {
    Sql::join(
        f.values()
            .into_iter()
            .map(|v| Sql::join([Sql::lit(v), Sql::lit(" <> 0")], "")),
        " OR ",
    )
}

/// The key and value columns, in table order.
fn columns(f: &Fold) -> Sql {
    Sql::join(f.key().into_iter().chain(f.values()).map(Sql::lit), ", ")
}

/// The name of a table declared in the code, as a piece of SQL.
fn table_sql(t: &Table) -> Sql {
    Sql::lit(t.name())
}

/// The derived data of the platform: the monthly totals of the general ledger and the registers
/// (`platform/ledger/totals.rs`), the change marks and the remembered verdicts
/// (`platform::verdict`).
pub mod core {
    use super::{Derived, DerivedKind};
    use crate::platform::storage::tables::{
        self, GlAnalyticsTotalsRow, GlBalanceRow, GlCorrTotalsRow, GlDetailBalanceRow,
        GlSub1TotalsRow, GlTotalsRow, RegTotalsRow,
    };

    /// `drv_core_gl_totals (org, account, month → debit and credit turnovers, quantities)`.
    pub static GL_TOTALS: Derived = Derived {
        tables: &[tables::GL_TOTALS],
        // 2: the table is made from the declaration, its key ends with the month
        version: 2,
        title: "Обороти рахунків за місяцями",
        kind: DerivedKind::Fold(GlTotalsRow::FOLD),
    };

    /// `drv_core_gl_sub1_totals (org, account, first subconto, month → turnovers)`.
    pub static GL_SUB1_TOTALS: Derived = Derived {
        tables: &[tables::GL_SUB1_TOTALS],
        // 2: the sides without a first subconto under the empty one (the parts of a key of the
        // family)
        version: 2,
        title: "Обороти рахунків за першою аналітикою за місяцями",
        kind: DerivedKind::Fold(GlSub1TotalsRow::FOLD),
    };

    /// `drv_core_gl_balances (org, account → net balance)`: the accounts with a balance.
    pub static GL_BALANCES: Derived = Derived {
        tables: &[tables::GL_BALANCES],
        version: 1,
        title: "Сальдо рахунків",
        kind: DerivedKind::Fold(GlBalanceRow::FOLD),
    };

    /// `drv_core_gl_detail_balances (org, account, subconto 1–3, currency → net balance,
    /// quantity, currency amount)`: the open keys of the accounts by their full detail.
    pub static GL_DETAIL_BALANCES: Derived = Derived {
        tables: &[tables::GL_DETAIL_BALANCES],
        version: 1,
        title: "Сальдо рахунків за аналітикою",
        kind: DerivedKind::Fold(GlDetailBalanceRow::FOLD),
    };

    /// `drv_core_gl_corr_totals (org, account, month, corresponding account → turnovers)`: the
    /// figures of an income statement by whole months.
    pub static GL_CORR_TOTALS: Derived = Derived {
        tables: &[tables::GL_CORR_TOTALS],
        version: 1,
        title: "Обороти рахунків за кореспондуючими рахунками за місяцями",
        kind: DerivedKind::Fold(GlCorrTotalsRow::FOLD),
    };

    /// `drv_core_gl_analytics_totals (org, account, cost object, set, month → turnovers, the
    /// internal turnovers of an allocation)`: the member `BY_ANALYTICS` of the family (R). Like
    /// every fold, it is checked by `engine.derived_matches_full` and `ledgerd bases derived check`
    /// (the incremental fold equals the full one).
    pub static GL_ANALYTICS_TOTALS: Derived = Derived {
        tables: &[tables::GL_ANALYTICS_TOTALS],
        version: 1,
        title: "Обороти рахунків за аналітикою R за місяцями",
        kind: DerivedKind::Fold(GlAnalyticsTotalsRow::FOLD),
    };

    /// `drv_core_reg_totals (register, org, key, month → net resources)`.
    pub static REG_TOTALS: Derived = Derived {
        tables: &[tables::REG_TOTALS],
        // 2: the table is made from the declaration, its key ends with the month
        version: 2,
        title: "Обороти регістрів за місяцями",
        kind: DerivedKind::Fold(RegTotalsRow::FOLD),
    };

    /// Every derived declaration of the core, the monthly totals of the ledger and the registers
    /// among them.
    pub static ALL: [&Derived; 10] = [
        &GL_TOTALS,
        &GL_SUB1_TOTALS,
        &GL_ANALYTICS_TOTALS,
        &GL_BALANCES,
        &GL_DETAIL_BALANCES,
        &GL_CORR_TOTALS,
        &REG_TOTALS,
        &CHANGE_MARKS,
        &READ_MEMOS,
        &DOC_COUNTS,
    ];

    /// `drv_core_doc_counts (org, type → documents, marked for deletion)`: the exact total of the
    /// journal without a condition (`ledger::totals::DocCountsBy`).
    pub static DOC_COUNTS: Derived = Derived {
        tables: &[tables::DOC_COUNTS],
        version: 1,
        title: "Кількість документів за видами",
        kind: DerivedKind::Fold(crate::platform::ledger::totals::Fold::Docs(
            crate::platform::ledger::totals::DocCountsBy,
        )),
    };

    /// `drv_core_change_marks`: the change marks (`ledger::writer::seal`); the empty state with the
    /// floor is valid.
    pub static CHANGE_MARKS: Derived = Derived {
        tables: &[tables::CHANGE_MARKS],
        version: 1,
        title: "Позначки змін",
        kind: DerivedKind::Marks(super::Marks::Changes),
    };

    /// The remembered reads of what is served ready-made (`platform::verdict::memo`): the deadlines
    /// of the panel, its light reviews, the heavy signals of the sections and the registration
    /// deadlines; the empty state is valid.
    pub static READ_MEMOS: Derived = Derived {
        tables: &[tables::READ_MEMOS],
        version: 1,
        title: "Запам'ятовані читання: панель «Потребує уваги», строки, показники розділів",
        kind: DerivedKind::Memo(super::Memo {
            check: crate::platform::verdict::memo::differing,
        }),
    };
}

/// The tables of the remembered verdicts of `app`, from the declarations of the kind
/// [`DerivedKind::Memo`]. A read may remember into them (through the buffer of the read, written
/// «if free» after it), so the statement «a read changes nothing» applies to the database apart
/// from these tables. The list comes from the declarations, not from a list of names.
pub fn memo_tables(app: &App) -> Vec<&'static str> {
    app.derived()
        .iter()
        .filter(|d| matches!(d.derived.kind, DerivedKind::Memo(_)))
        .flat_map(|d| d.derived.tables.iter().map(|t| t.name()))
        .collect()
}

/// A derived declaration of an app with the module that registered it.
#[derive(Debug, Clone)]
pub struct DeclaredDerived {
    pub derived: &'static Derived,
    /// The code of the module (`engine` for the core).
    pub module: String,
}

/// Finds problems in the derived declarations of an app (`App::build`): every `drv_*` table of
/// [`App::tables`] (except [`DRV_META`]) must be covered by exactly one declaration of the module
/// that declared the table, and a declaration may cover only declared `drv_*` tables.
pub(crate) fn declaration_errors(
    tables: &[DeclaredTable],
    derived: &[DeclaredDerived],
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut covered: BTreeSet<&str> = BTreeSet::new();
    for d in derived {
        if d.derived.tables.is_empty() {
            errors.push(format!("похідні дані «{}»: немає таблиць", d.derived.title));
            continue;
        }
        for t in d.derived.tables {
            if t.tier() != Tier::Derived || *t == DRV_META {
                errors.push(format!(
                    "похідні дані «{}»: таблиця {} не похідна (шар {})",
                    d.derived.title,
                    t.name(),
                    t.tier()
                ));
            }
            match tables.iter().find(|x| x.table == *t) {
                None => errors.push(format!(
                    "похідні дані «{}»: таблицю {} не оголошено (table!)",
                    d.derived.title,
                    t.name()
                )),
                Some(x) if x.module != d.module => errors.push(format!(
                    "похідні дані «{}»: таблицю {} оголосив модуль {}, а не {}",
                    d.derived.title,
                    t.name(),
                    x.module,
                    d.module
                )),
                Some(_) => {}
            }
            // A hand-written fold next to `#[derive(Aggregate)]`: its table must match the fold.
            if let DerivedKind::Fold(f) = &d.derived.kind
                && let Some(diff) = f.table_mismatch(*t)
            {
                errors.push(format!(
                    "похідні дані «{}»: таблиця не відповідає згортці — {diff}",
                    d.derived.title
                ));
            }
            if let DerivedKind::Projection(_) = d.derived.kind
                && d.derived.tables.len() != 1
            {
                errors.push(format!(
                    "похідні дані «{}»: проєкція пише одну таблицю, а не {}",
                    d.derived.title,
                    d.derived.tables.len()
                ));
            }
            if let DerivedKind::Marks(Marks::Of(_)) = d.derived.kind
                && let Some(e) = super::marks::shape_errors(t)
            {
                errors.push(format!("похідні дані «{}»: {e}", d.derived.title));
            }
            if !covered.insert(t.name()) {
                errors.push(format!(
                    "таблиця {} — у двох оголошеннях похідних даних",
                    t.name()
                ));
            }
        }
    }
    for t in tables {
        if t.table.tier() == Tier::Derived
            && t.table != DRV_META
            && !covered.contains(t.table.name())
        {
            errors.push(format!(
                "похідна таблиця {} без оголошення перебудови (Derived)",
                t.table.name()
            ));
        }
    }
    errors
}

/// One step of a rebuild of the derived data ([`observe_rebuild`]): the declaration `title`
/// («Обороти рахунків за місяцями») is rebuilt, `done` of `total` before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RebuildStep {
    pub done: usize,
    pub total: usize,
    pub title: &'static str,
}

/// Who follows the steps of a rebuild ([`observe_rebuild`]).
pub type RebuildObserver = Box<dyn FnMut(RebuildStep)>;

thread_local! {
    /// Who follows the rebuilds of this thread ([`observe_rebuild`]).
    static OBSERVER: std::cell::RefCell<Option<RebuildObserver>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `f` and tells `observer` about every step of a derived data rebuild that `f` makes on this
/// thread: in the opening of a database of another build ([`App::init`]; the server shows the
/// progress of its upgrade job to the user whose calls are waiting, `server::upgrade`) and in
/// `ledgerd bases derived rebuild`.
pub fn observe_rebuild<R>(observer: RebuildObserver, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<RebuildObserver>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let before = self.0.take();
            OBSERVER.with(|o| *o.borrow_mut() = before);
        }
    }
    let before = OBSERVER.with(|o| o.borrow_mut().replace(observer));
    let _restore = Restore(before);
    f()
}

fn report(step: RebuildStep) {
    OBSERVER.with(|o| {
        if let Some(observer) = o.borrow_mut().as_mut() {
            observer(step);
        }
    });
}

/// Rebuilds the derived declarations `which` in the transaction of `ctx`
/// (`ledgerd bases derived rebuild`): empties each table, writes it anew from the books and records
/// its version in [`DRV_META`].
pub(crate) fn rebuild(ctx: &mut WriteCtx<'_>, which: &[&'static Derived]) -> Result<()> {
    if which.is_empty() {
        return Ok(());
    }
    // Flush the fold buffer into the tables first: the fold rebuilt from the books then replaces
    // them, so no delta of its rows is added twice (`ledger::folds`).
    crate::platform::ledger::folds::flush(ctx.conn())?;
    platform_write(|| ctx.conn().execute_batch(&DRV_META.create_table(true)))?;
    for (done, d) in which.iter().enumerate() {
        report(RebuildStep {
            done,
            total: which.len(),
            title: d.title,
        });
        rebuild_one(ctx, d)?;
    }
    Ok(())
}

/// Empties the tables of `d`, writes them anew and records its version.
fn rebuild_one(ctx: &mut WriteCtx<'_>, d: &'static Derived) -> Result<()> {
    let _span = store::perf::span_with("derived:rebuild", d.name());
    let mut emptied = 0;
    for t in d.tables {
        let sql = format!("DELETE FROM {}", table_sql(t).sql_text());
        emptied += platform_write(|| ctx.conn().execute(&sql, []))?;
    }
    // A remembered declaration is never just emptied: the floor of the clearing is written again,
    // so a verdict computed before and flushed after is not taken.
    if d.kind.clears_with_floor()
        && emptied > 0
        && store::table_exists(ctx.conn(), super::tables::CHANGE_SEQ)?
    {
        crate::platform::ledger::writer::seal::raise_floor(ctx.conn())?;
    }
    match &d.kind {
        DerivedKind::Fold(f) => {
            let sql = format!(
                "INSERT INTO {table}({cols}) SELECT {cols} FROM ({fold}) WHERE {nz}",
                table = table_sql(&d.tables[0]).sql_text(),
                cols = columns(f).sql_text(),
                fold = select_for(f, "1").sql_text(),
                nz = nonzero(f).sql_text(),
            );
            platform_write(|| ctx.conn().execute(&sql, []))?;
        }
        DerivedKind::Projection(p) => super::projection::rebuild(ctx, d.tables, *p)?,
        DerivedKind::Marks(Marks::Of(rule)) => super::marks::rebuild(ctx, &d.tables[0], *rule)?,
        DerivedKind::Marks(Marks::Changes) | DerivedKind::Memo(_) | DerivedKind::Checkpoint(_) => {}
    }
    built(ctx.conn(), d)
}

/// Keeps in [`DRV_META`] that `d` is built at its version.
fn built(conn: &Connection, d: &Derived) -> Result<()> {
    let built_at = crate::platform::ctx::now_ts();
    platform_write(|| {
        conn.execute(
            "INSERT INTO drv_core_meta(name, version, built_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(name) DO UPDATE SET version = excluded.version,
               built_at = excluded.built_at",
            rusqlite::params![d.name(), d.version, built_at],
        )
    })?;
    Ok(())
}

/// Runs when a database that is not current for this build is opened ([`App::init`]: a new
/// database, a database of another build after a program update, or one whose revision
/// `derived clear` forgot), before its seeders. It creates **every** derived table anew from its
/// declaration (`table!`, the only source of the derived data schema: the tables are not part of
/// the format, so a release that changes one needs no migration). On a database with data (`floor`)
/// it also raises the floor of the counters, so a verdict that a process computed before is not
/// taken after. After every update of the program every derived declaration is rebuilt, and the
/// version of a declaration is not trusted. [`build_opened`] fills the tables after the seeders.
pub(crate) fn recreate(app: &App, conn: &Connection, floor: bool) -> Result<()> {
    // The fold buffer holds deltas of rows of the books, which stay; the folds are rebuilt from the
    // books after the seeders.
    crate::platform::ledger::folds::flush(conn)?;
    let mut derived: Vec<&Table> = app.tables_of(Tier::Derived).collect();
    if !derived.iter().any(|t| t.name() == DRV_META.name()) {
        derived.push(&DRV_META);
    }
    for t in derived {
        if !t.has_columns() {
            // A declaration with a name only (a test table): delete just its rows.
            if store::table_exists(conn, *t)? {
                let sql = format!("DELETE FROM {}", table_sql(t).sql_text());
                platform_write(|| conn.execute(&sql, []))?;
            }
            continue;
        }
        // Create the table and its text search indexes anew from its declaration.
        for drop in t.drop_sql() {
            platform_write(|| conn.execute_batch(&drop))?;
        }
        for sql in t.ddl() {
            platform_write(|| conn.execute_batch(&sql))?;
        }
    }
    if floor && store::table_exists(conn, super::tables::CHANGE_SEQ)? {
        crate::platform::ledger::writer::seal::raise_floor(conn)?;
    }
    Ok(())
}

/// Builds the derived data of an opened database after its seeders ([`App::init`], after
/// [`recreate`]). Every declaration whose empty state is not valid (the folds, the projections, the
/// document marks) is rebuilt from the books and the objects. The rest (the change marks, the
/// verdicts, the checkpoints) stay as the seeders wrote them: their empty state is valid, and what
/// a seeder kept comes from this build and was stored after the floor was raised. Every declaration
/// is recorded as built at its version, and progress is reported as one step per declaration
/// ([`observe_rebuild`]).
pub(crate) fn build_opened(ctx: &mut WriteCtx<'_>) -> Result<()> {
    crate::platform::ledger::folds::flush(ctx.conn())?;
    // Name sort keys: the build revision includes the version of their algorithm
    // (`catalog::UK_SORT_KEY_VERSION`), so a database of another build gets them recomputed here.
    rekey_names(ctx.conn())?;
    // Movement attribute keys come before the derived data (costing reads them): a build that keys
    // a register in a new way rekeys the rows that an older build wrote.
    rekey_attrs(ctx.app(), ctx.conn())?;
    let all: Vec<&'static Derived> = ctx.app().derived().iter().map(|d| d.derived).collect();
    for (done, d) in all.iter().enumerate() {
        report(RebuildStep {
            done,
            total: all.len(),
            title: d.title,
        });
        if d.kind.empty_is_valid() {
            built(ctx.conn(), d)?;
        } else {
            rebuild_one(ctx, d)?;
        }
    }
    Ok(())
}

/// Empties every derived table of `app` in the database `conn` (one `DELETE` each, [`DRV_META`]
/// among them) in one transaction: `ledgerd bases derived clear`. The database revision is
/// forgotten, so the next opening rebuilds everything ([`recreate`], [`build_opened`]). A table the
/// database does not have yet is skipped.
pub fn clear(app: &App, conn: &mut Connection) -> Result<Vec<&'static str>> {
    let folds = crate::platform::ledger::folds::Savepoint::opening(conn)?;
    let tx = conn.transaction()?;
    let cleared = clear_in(app, &tx)?;
    // The database is no longer current: the next opening takes the full path and rebuilds.
    if store::table_exists(&tx, super::tables::BASE_META)? {
        crate::platform::base_meta::forget_revision(&tx)?;
    }
    folds.kept(&tx)?;
    tx.commit()?;
    Ok(cleared)
}

/// [`clear`] within its transaction: empties the derived tables and raises the floor of the
/// verdicts and marks.
fn clear_in(app: &App, conn: &Connection) -> Result<Vec<&'static str>> {
    // The fold buffer holds deltas of rows of the books, which stay: flush it into the tables
    // first, then empty everything.
    crate::platform::ledger::folds::flush(conn)?;
    let mut cleared = Vec::new();
    for t in app.tables_of(Tier::Derived) {
        if !store::table_exists(conn, *t)? {
            continue;
        }
        let sql = format!("DELETE FROM {}", table_sql(t).sql_text());
        platform_write(|| conn.execute(&sql, []))?;
        cleared.push(t.name());
    }
    // The remembered verdicts and marks are gone: raise every counter and write the floor, so a
    // verdict computed before the clearing and flushed after it is not taken.
    if store::table_exists(conn, super::tables::CHANGE_SEQ)? {
        crate::platform::ledger::writer::seal::raise_floor(conn)?;
    }
    Ok(cleared)
}

/// Rebuilds every derived declaration of `app` in the database `conn` in one writer transaction
/// under the exclusive lock of the database (`ledgerd bases derived rebuild`, the administrator's
/// RPC) and returns the names rebuilt. A database that still waits for migrations or seeders of
/// this build is rejected: its opening upgrades it (after making a copy), not this function.
pub fn rebuild_all(app: &App, conn: &mut Connection) -> Result<Vec<&'static str>> {
    store::check_format(conn)?;
    if !store::pending_migrations(conn, &app.migrations)?.is_empty()
        || !app.pending_seeders(conn)?.is_empty()
    {
        return Err(Error::business(
            "Базу ще не оновлено до цієї версії програми: спершу відкрийте її або виконайте \
             «ledgerd migrate», потім перебудуйте похідні дані",
        ));
    }
    store::with_exclusive(conn, |conn| -> Result<Vec<&'static str>> {
        let folds = crate::platform::ledger::folds::Savepoint::opening(conn)?;
        let tx = conn.savepoint()?;
        let all: Vec<&'static Derived> = app.derived().iter().map(|d| d.derived).collect();
        {
            let mut ctx = WriteCtx::new(app, &tx);
            rekey_attrs(app, ctx.conn())?;
            rebuild(&mut ctx, &all)?;
            rekey_names(ctx.conn())?;
        }
        folds.kept(&tx)?;
        tx.commit()?;
        Ok(all.iter().map(|d| d.name()).collect())
    })
    .map_err(Error::while_upgrading)
}

/// The name of the card name sort keys among the states of [`check`]: the column `name_key` of
/// `pri_core_catalog_items`. It is a value derived from the name and stored in a primary table (the
/// index of a list order must hold it next to the type and the organization), not a `drv_*` table,
/// so it has no [`Derived`] declaration. The card writer writes it in the statement that writes the
/// name, a full opening and [`rebuild_all`] write it anew ([`rekey_names`]), and [`check`] compares
/// it with `ukey(name)`.
pub const NAME_KEYS: &str = "pri_core_catalog_items.name_key";

/// Writes `name_key = ukey(name)` for every card whose key differs, through the card writer
/// ([`crate::platform::catalog::rekey_names`]), and returns the number written (none for a database
/// without the card table).
pub(crate) fn rekey_names(conn: &Connection) -> Result<usize> {
    if !store::table_exists(conn, super::tables::CATALOG_ITEMS)? {
        return Ok(0);
    }
    crate::platform::catalog::rekey_names(conn)
}

/// The name of the movement attribute keys among the states of [`check`]: the column `attr_key` of
/// `led_core_reg_movements`. It holds the value of the attribute by which the register keys queries
/// of its movements (`RegisterDef::keyed_attr`, `coverOf` of a valued register), a mirror of
/// `attrs` in the book row. The movement writer writes it in the statement that writes the row. It
/// is technical (no seal, no journal), so a full opening and [`rebuild_all`] write it anew
/// ([`rekey_attrs`]) and [`check`] compares it with the attributes, also after every accounting
/// scenario (`check_replays`).
pub const ATTR_KEYS: &str = "led_core_reg_movements.attr_key";

/// The version of the [`ATTR_KEYS`] rule (`ledger::registers::attr_key_of`).
const ATTR_KEYS_VERSION: u32 = 1;

/// Writes `attr_key` of every movement whose key does not match its attributes, through the
/// movement writer ([`crate::platform::ledger::registers::rekey_attrs`]); none for a database
/// without the movement table.
pub(crate) fn rekey_attrs(app: &App, conn: &Connection) -> Result<usize> {
    if !store::table_exists(conn, super::tables::REG_MOVEMENTS)? {
        return Ok(0);
    }
    crate::platform::ledger::registers::rekey_attrs(app, conn)
}

/// The state of the movement attribute keys among the states of [`check`].
fn attr_keys_state(app: &App, conn: &Connection) -> Result<DerivedState> {
    let problems = if store::table_exists(conn, super::tables::REG_MOVEMENTS)? {
        crate::platform::ledger::registers::attr_key_mismatches(app, conn, Some(CHECK_LIMIT))?
            .into_iter()
            .map(|m| {
                // A key is either a value or nothing: the wording for each.
                let shown = |v: Option<&str>| match v {
                    Some(v) => format!("«{v}»"),
                    None => "порожньо".to_string(),
                };
                format!(
                    "рух {} регістру «{}» документа {}: ключ атрибута — {}, атрибути руху дають {}",
                    m.id,
                    m.register,
                    m.recorder,
                    shown(m.stored.as_deref()),
                    shown(m.expected.as_deref())
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(DerivedState {
        name: ATTR_KEYS,
        title: "Ключі атрибутів рухів регістрів",
        version: ATTR_KEYS_VERSION,
        built: Some(ATTR_KEYS_VERSION),
        built_at: None,
        problems,
    })
}

/// Describes the cards whose `name_key` is not `ukey(name)` (at most [`CHECK_LIMIT`]).
fn name_key_problems(conn: &Connection) -> Result<Vec<String>> {
    if !store::table_exists(conn, super::tables::CATALOG_ITEMS)? {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT id, type, name FROM pri_core_catalog_items
          WHERE name_key IS NOT ukey(name) ORDER BY id LIMIT ?1",
    )?;
    let rows = stmt.query_map([CHECK_LIMIT], |r| {
        Ok(format!(
            "картка {} виду «{}» «{}»: ключ сортування назви не дорівнює перерахунку з назви",
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The state of the name sort keys among the states of [`check`]: always «built» at the version of
/// their algorithm (the writer and the opening maintain them), and sound when every key matches its
/// name.
fn name_keys_state(conn: &Connection) -> Result<DerivedState> {
    let version = crate::platform::catalog::UK_SORT_KEY_VERSION;
    Ok(DerivedState {
        name: NAME_KEYS,
        title: "Ключі сортування назв карток довідників",
        version,
        built: Some(version),
        built_at: None,
        problems: name_key_problems(conn)?,
    })
}

/// Rebuilds the core's derived declarations and the name sort keys in the transaction of `ctx`. A
/// test calls it after deliberately writing documents or cards past the writer (a document type
/// renamed, documents copied by SQL), just as an upgrade that changes such rows rebuilds them on
/// opening. Only the core declarations: a test called as a module may not write another module's
/// tables (`write_guard`), and it has not touched the book rows. Available only with the test
/// features.
#[cfg(any(test, feature = "test-stubs"))]
pub fn rebuild_in(ctx: &mut WriteCtx<'_>) -> Result<()> {
    // The database is already open, so its derived tables exist (no DDL from a call of a test
    // module).
    crate::platform::ledger::folds::flush(ctx.conn())?;
    let core: Vec<&'static Derived> = ctx
        .app()
        .derived()
        .iter()
        .map(|d| d.derived)
        .filter(|d| d.tables.iter().all(|t| t.owner() == "core"))
        .collect();
    rekey_attrs(ctx.app(), ctx.conn())?;
    for d in core {
        rebuild_one(ctx, d)?;
    }
    rekey_names(ctx.conn())?;
    Ok(())
}

/// [`check`] of the database `conn` as «Система» (`ledgerd bases derived check`).
pub fn check_base(app: &App, conn: &Connection) -> Result<Vec<DerivedState>> {
    check(&ReadCtx::new(app, conn))
}

/// [`check_replays`] on a database.
pub fn check_replays_base(app: &App, conn: &Connection) -> Result<Vec<DerivedState>> {
    check_replays(&ReadCtx::new(app, conn))
}

/// One row on which a fold and its stored table differ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoldMismatch {
    /// The derived table.
    pub table: &'static str,
    /// `true`: a table row that the fold does not produce (or produces with other values); `false`:
    /// a fold row that the table does not hold as is.
    pub stored: bool,
    /// The key and the values of the row, as text, in the order of [`Fold::key`] and
    /// [`Fold::values`].
    pub row: Vec<String>,
}

/// The rows in which the fold `d` and its table differ, for the organization `org` (every
/// organization if `None`) and the months `from`..=`to` (`YYYY-MM`), at most `limit` of them. For
/// folds only; empty for a replay.
pub fn fold_mismatches(
    folds: &crate::platform::ledger::folds::Folds<'_>,
    d: &Derived,
    org: Option<&kernel::Id>,
    months: (Option<&str>, Option<&str>),
    limit: u32,
) -> Result<Vec<FoldMismatch>> {
    let DerivedKind::Fold(f) = &d.kind else {
        return Ok(Vec::new());
    };
    let table = d.tables[0].name();
    let columns = columns(f);
    let cols = columns.sql_text();
    let full = select_for(f, if org.is_some() { "org_id = ?1" } else { "1" });
    let fold = full.sql_text();
    // The months bound a fold by month; a fold of the balance (no month) is compared whole.
    let area = if f.key().contains(&crate::platform::ledger::totals::PERIOD) {
        format!(
            "({org} IS NULL OR {oc} = ?1) AND (?2 IS NULL OR {p} >= ?2) AND (?3 IS NULL OR {p} <= ?3)",
            org = "?1",
            oc = crate::platform::ledger::totals::ORG,
            p = crate::platform::ledger::totals::PERIOD,
        )
    } else {
        format!(
            "({org} IS NULL OR {oc} = ?1) AND (?2 IS NULL OR 1) AND (?3 IS NULL OR 1)",
            org = "?1",
            oc = crate::platform::ledger::totals::ORG,
        )
    };
    let sql = format!(
        "WITH s AS (SELECT {cols} FROM {table} WHERE {area}),
              f AS (SELECT {cols} FROM ({fold}) WHERE ({nz}) AND {area})
         SELECT 1, * FROM (SELECT * FROM s EXCEPT SELECT * FROM f)
         UNION ALL
         SELECT 0, * FROM (SELECT * FROM f EXCEPT SELECT * FROM s)
         LIMIT ?4",
        table = table_sql(&d.tables[0]).sql_text(),
        nz = nonzero(f).sql_text(),
    );
    let width = f.key().len() + f.values().len();
    let mut stmt = folds.conn().prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params![org, months.0, months.1, limit], |r| {
        let stored: i64 = r.get(0)?;
        let mut row = Vec::with_capacity(width);
        for i in 0..width {
            let v: rusqlite::types::Value = r.get(i + 1)?;
            row.push(match v {
                rusqlite::types::Value::Null => String::new(),
                rusqlite::types::Value::Integer(n) => n.to_string(),
                rusqlite::types::Value::Real(x) => x.to_string(),
                rusqlite::types::Value::Text(s) => s,
                rusqlite::types::Value::Blob(_) => "<blob>".into(),
            });
        }
        Ok(FoldMismatch {
            table,
            stored: stored == 1,
            row,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The state of one derived declaration in a database (`ledgerd bases derived check`).
#[derive(Debug, Clone)]
pub struct DerivedState {
    pub name: &'static str,
    pub title: &'static str,
    /// The version of the declaration in this build.
    pub version: u32,
    /// The version the database holds; `None` if not built.
    pub built: Option<u32>,
    /// When it was built (UTC).
    pub built_at: Option<String>,
    /// The differences from the books, in words (at most 20 of a fold).
    pub problems: Vec<String>,
}

impl DerivedState {
    /// Whether the database holds it at the current version and it matches the books.
    pub fn is_sound(&self) -> bool {
        self.built == Some(self.version) && self.problems.is_empty()
    }
}

/// How many differing rows of one fold `check` reports.
const CHECK_LIMIT: u32 = 20;

/// For every derived declaration of `app` in the database of `ctx`: the version it is built at and
/// whether it equals a computation from the books now (`ledgerd bases derived check`,
/// `integrity.start`).
pub fn check(ctx: &ReadCtx<'_>) -> Result<Vec<DerivedState>> {
    check_where(ctx, |_| true)
}

/// [`check`] of only the replays (the caches of the module and core rules), the name sort keys
/// ([`NAME_KEYS`]) and the movement attribute keys ([`ATTR_KEYS`]). The runner of the accounting
/// scenarios compares these after every case; `engine.derived_matches_full` of `integrity.start`
/// compares the folds, and no rule compares a replay (its check replays the whole database).
pub fn check_replays(ctx: &ReadCtx<'_>) -> Result<Vec<DerivedState>> {
    check_where(ctx, |d| {
        matches!(
            d.kind,
            DerivedKind::Projection(_)
                | DerivedKind::Marks(Marks::Of(_))
                | DerivedKind::Checkpoint(_)
        )
    })
}

fn check_where(ctx: &ReadCtx<'_>, wanted: impl Fn(&Derived) -> bool) -> Result<Vec<DerivedState>> {
    let conn = ctx.conn();
    let meta = store::table_exists(conn, DRV_META)?;
    let mut out = Vec::new();
    for d in ctx.app().derived() {
        let d = d.derived;
        if !wanted(d) {
            continue;
        }
        let (built, built_at) = if meta {
            match conn
                .prepare_cached("SELECT version, built_at FROM drv_core_meta WHERE name = ?1")?
                .query_row([d.name()], |r| {
                    Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?))
                })
                .optional()?
            {
                Some((version, at)) => (Some(version), Some(at)),
                // not built yet
                None => (None, None),
            }
        } else {
            (None, None)
        };
        let problems = match &d.kind {
            DerivedKind::Fold(f) => {
                fold_mismatches(&ctx.folds()?, d, None, (None, None), CHECK_LIMIT)?
                    .into_iter()
                    .map(|m| describe(f, &m))
                    .collect()
            }
            DerivedKind::Projection(p) => super::projection::check(ctx, d.tables, *p)?,
            DerivedKind::Marks(Marks::Of(rule)) => super::marks::check(ctx, &d.tables[0], *rule)?,
            DerivedKind::Checkpoint(Checkpoint { check: Some(check) }) => check(ctx)?,
            DerivedKind::Checkpoint(_) => Vec::new(),
            // Every stored value that holds now equals its computation now (the same comparison as
            // in the rule `engine.verdicts_current`).
            DerivedKind::Memo(m) => (m.check)(ctx)?,
            // Their writer keeps the marks monotone.
            DerivedKind::Marks(Marks::Changes) => Vec::new(),
        };
        out.push(DerivedState {
            name: d.name(),
            title: d.title,
            version: d.version,
            built,
            built_at,
            problems,
        });
    }
    // Name sort keys: a derived column of the cards, checked with the replays (a card written past
    // the writer leaves its key stale, as a projection would be).
    out.push(name_keys_state(conn)?);
    // Movement attribute keys: a technical column of the books that mirrors the attributes, checked
    // the same way.
    out.push(attr_keys_state(ctx.app(), conn)?);
    Ok(out)
}

/// A differing row of a fold in words.
pub fn describe(f: &Fold, m: &FoldMismatch) -> String {
    let key_names = f.key();
    let (key, values) = m.row.split_at(key_names.len().min(m.row.len()));
    let pairs = |names: &[&str], vals: &[String]| {
        names
            .iter()
            .zip(vals)
            .map(|(n, v)| format!("{n}={v}"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "{}: {} [{}] — {}",
        m.table,
        if m.stored {
            "збережений рядок, якого немає в перерахунку з книги"
        } else {
            "рядок перерахунку з книги, якого немає серед збережених"
        },
        pairs(&key_names, key),
        pairs(&f.values(), values),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fold_of_the_core_names_its_columns_and_the_area() {
        use crate::platform::ledger::totals::{ORG, PERIOD};
        for d in core::ALL {
            if let DerivedKind::Fold(f) = &d.kind {
                let key = f.key();
                assert!(key.contains(&ORG), "{}", d.name());
                // In a fold by month the month follows the key, and after it come only the parts
                // that the fold declares as read by a range of months (`GlTotalsBy::tail`: the
                // corresponding account of a year's turnovers); a balance fold has neither.
                let (by_month, tail) = match f {
                    Fold::Gl(g) => (g.by_month, g.tail.iter().map(|p| p.column()).collect()),
                    Fold::Reg(r) => (r.by_month, Vec::new()),
                    Fold::Docs(_) => (false, Vec::new()),
                };
                if !by_month {
                    assert!(!key.contains(&PERIOD), "{}", d.name());
                } else {
                    let at = key.len() - tail.len() - 1;
                    assert_eq!(key.get(at), Some(&PERIOD), "{}", d.name());
                    assert_eq!(key[at + 1..], tail[..], "{}", d.name());
                }
                let select = f.select("org_id = ?1").sql_text().to_string();
                assert!(select.contains("org_id = ?1"), "{}", d.name());
                for c in key.iter().chain(&f.values()) {
                    assert!(select.contains(c), "{}: {c}", d.name());
                }
            }
        }
    }

    /// The only source of a fold's schema is the `table!` of its table: the fold writes exactly its
    /// columns and primary key (the opening rejects a fold whose table differs).
    #[test]
    fn every_fold_is_its_declared_table() {
        let all = core::ALL
            .iter()
            .copied()
            .chain([&crate::accounting::accountable::BALANCES]);
        for d in all {
            if let DerivedKind::Fold(f) = &d.kind {
                assert_eq!(d.tables.len(), 1, "{}", d.name());
                assert_eq!(f.table_mismatch(d.tables[0]), None, "{}", d.name());
            }
        }
    }

    #[test]
    fn the_fold_of_the_register_totals_follows_the_movements() {
        use crate::platform::ledger::totals::{ORG, PERIOD, reg_dimensions, reg_resources};
        let DerivedKind::Fold(f) = &core::REG_TOTALS.kind else {
            panic!("a fold");
        };
        let mut key = vec!["register", ORG];
        key.extend(reg_dimensions());
        key.push(PERIOD);
        assert_eq!(f.key(), key);
        assert_eq!(f.values(), reg_resources());
    }

    #[derive(Debug)]
    struct NoMarks;

    impl MarkRule for NoMarks {
        fn types(&self, _: &App) -> Vec<&'static str> {
            Vec::new()
        }

        fn judge(
            &self,
            _: &ReadCtx<'_>,
            _: &crate::document::Document,
        ) -> Result<Vec<(&'static str, bool)>> {
            Ok(Vec::new())
        }
    }

    /// The generic code for document marks writes `(mark, doc_id, org_id)`: the app build rejects a
    /// declaration of this kind over a table with other columns, and the core table has that shape.
    #[test]
    fn a_table_of_marks_of_documents_has_the_columns_of_the_kind() {
        static WRONG: Derived = Derived {
            tables: &[super::super::tables::GL_TOTALS],
            version: 1,
            title: "Позначки не тієї форми",
            kind: DerivedKind::Marks(Marks::Of(&NoMarks)),
        };
        let tables = vec![DeclaredTable {
            table: super::super::tables::GL_TOTALS,
            module: "engine".into(),
        }];
        let errors = declaration_errors(
            &tables,
            &[DeclaredDerived {
                derived: &WRONG,
                module: "engine".into(),
            }],
        );
        assert!(
            errors.iter().any(|e| e.contains("таблиця позначок")),
            "{errors:?}"
        );
        assert_eq!(
            super::super::marks::shape_errors(&super::super::tables::DOCUMENT_MARKS),
            None
        );
        assert!(matches!(
            crate::platform::marks::DERIVED.kind,
            DerivedKind::Marks(Marks::Of(_))
        ));
        assert!(!crate::platform::marks::DERIVED.kind.empty_is_valid());
        assert!(core::CHANGE_MARKS.kind.empty_is_valid());
        assert!(core::CHANGE_MARKS.kind.clears_with_floor());
    }

    #[test]
    fn the_declarations_must_cover_every_derived_table_once() {
        let t = |table: Table, module: &str| DeclaredTable {
            table,
            module: module.into(),
        };
        let tables = vec![
            t(super::super::tables::GL_TOTALS, "engine"),
            t(super::super::tables::REG_TOTALS, "engine"),
            t(DRV_META, "engine"),
        ];
        let one = |d: &'static Derived| DeclaredDerived {
            derived: d,
            module: "engine".into(),
        };
        assert!(
            declaration_errors(&tables, &[one(&core::GL_TOTALS), one(&core::REG_TOTALS)])
                .is_empty()
        );
        let missing = declaration_errors(&tables, &[one(&core::GL_TOTALS)]);
        assert_eq!(missing.len(), 1, "{missing:?}");
        assert!(missing[0].contains("drv_core_reg_totals"));
        let twice = declaration_errors(
            &tables,
            &[
                one(&core::GL_TOTALS),
                one(&core::REG_TOTALS),
                one(&core::GL_TOTALS),
            ],
        );
        assert!(twice.iter().any(|e| e.contains("у двох")), "{twice:?}");
        let foreign = declaration_errors(
            &tables,
            &[
                one(&core::GL_TOTALS),
                DeclaredDerived {
                    derived: &core::REG_TOTALS,
                    module: "vat".into(),
                },
            ],
        );
        assert!(
            foreign.iter().any(|e| e.contains("оголосив модуль")),
            "{foreign:?}"
        );
    }
}
