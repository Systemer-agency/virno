//! Calculators of derived movements ("two layers of movements").
//!
//! After a document's primary movements are written, the engine collects the register keys that
//! changed (old and new movements, costing requests) and calls every calculator that watches those
//! registers, with the earliest affected moment. Calculators write derived movements with
//! `source = code()` and `recorder_id` = the document that owns the derived movement (e.g. the
//! sales invoice whose costing request is being valued). When a recorder is unposted, its derived
//! movements are deleted with it and the keys are recalculated.
//!
//! Keys that a calculator writes itself do not trigger it again (it handles its own propagation,
//! e.g. transfers, with early cutoff), but they do trigger other calculators watching the same
//! registers.
//!
//! **Order.** In every round the calculators run in the order `AppBuilder::build` gives them
//! ([`run_order`], D12); the rounds repeat until no key is dirty. A calculator may read what
//! another one wrote *in the same round* without being triggered by it again (it reads ledger
//! entries, which make no key dirty, or does not watch the register). It declares that calculator
//! in [`Calculator::after`]. `build` sorts the calculators stably-topologically by these
//! declarations (of the ready ones, the one registered first goes next), so the order of the
//! modules in the application builder does not matter; a cycle or a missing required predecessor
//! makes `build` refuse the application. A calculator that another one's writes trigger again (it
//! watches the register they are written to) converges in the next round and needs no declaration.
//!
//! **Entries.** Ledger entries make no key dirty. A calculator that reads the entries other
//! calculators write on a document (the split of settlements counts the cost of a return and its
//! price difference on 63x) declares the account groups in [`Calculator::watches_entries`]. When
//! another calculator writes or deletes an entry on such an account of a recorder, the keys of that
//! recorder's movements in the registers the calculator watches become dirty for it (from their
//! moments), and it converges in the next round like a register watcher. It then needs no place
//! after the writers in a round, even when a writer changes its result only in a later round, which
//! an `after` declaration cannot express.
//!
//! **Limits and idempotence.** A running calculator writes only what [`Writes`] declares and reads
//! no `today()` (`platform::ledger::derived`). [`Calculator::verify`], by default [`verify_full`]
//! (a full recalculation of the history in a dry run), gives the rule
//! `<code>.incremental_equals_full` that the engine registers for every calculator.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use kernel::{Id, Moment};
use serde::Serialize;

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;
use crate::platform::ledger::derived::{CalcScope, DerivedTx};
use crate::platform::ledger::digest::{org_digests_after, recorder_digests};

/// A dirty register key: values of all dimensions `d1..dN` of the register.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DimKey {
    pub register: String,
    pub dims: Vec<Option<String>>,
}

impl DimKey {
    /// Value of the dimension at `index` (0-based).
    pub fn dim(&self, index: usize) -> Option<&str> {
        self.dims.get(index).and_then(|d| d.as_deref())
    }

    /// Key projected to the first `n` dimensions (e.g. stock key without the batch).
    pub fn prefix(&self, n: usize) -> DimKey {
        DimKey {
            register: self.register.clone(),
            dims: self.dims.iter().take(n).cloned().collect(),
        }
    }
}

/// What a calculator writes ([`Calculator::writes`]).
///
/// `AppBuilder::build` checks that the registers exist. While the calculator runs, the write API
/// lets it write only what it declares here (`DerivedWriter`, `platform::ledger::derived`): its own
/// `source`, these registers, entries on these accounts (or on the accounts its costing requests
/// name), nothing in the closed period. A violation is `engine.derived_write_scope` (1008).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Writes {
    /// Registers of its movements (written with `source = code()`).
    pub registers: &'static [&'static str],
    /// Account prefixes of its ledger entries, debit or credit (`"643"`, `"94"`): by default the
    /// accounts of the chart of accounts, before the overrides of the accounting policy.
    pub accounts: &'static [&'static str],
    /// Its entries also use the accounts named by the costing requests it serves (`dr_account`,
    /// `cr_account`, accounts in the request attributes): the document chooses them.
    pub request_accounts: bool,
    /// It rewrites part of a document's own posting as a repost would build it
    /// (`DocumentType::post`): entries and movements of the source `primary` on the registers
    /// and accounts above.
    pub reposts: bool,
}

impl Writes {
    /// Writes nothing (the default).
    pub const NOTHING: Writes = Writes {
        registers: &[],
        accounts: &[],
        request_accounts: false,
        reposts: false,
    };
}

/// What a calculator reads besides the books ([`Calculator::reads`]). A change of such data is not
/// a row of a recorder, so the engine makes the calculator's keys dirty at the place where the data
/// is written (`platform::ledger::calc_reads`). The declaration is checked, not trusted: in a test
/// build (the cases), reading an information register, a catalog or a module table that the
/// calculator does not declare is a program error, and `AppBuilder::build` checks where each
/// catalog goes and that each table is an input table of a module.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reads {
    /// Information registers (`exchange_rate`, `accounting_policy`): writing or deleting a record
    /// valid from a day makes every key of the watched registers dirty from that day.
    pub info: &'static [&'static str],
    /// Catalogs that replay the calculator when a card changes in a field that the books read
    /// (`DataClass::ClosingInput` or `PostingInput`; any field of a catalog without classes). For a
    /// catalog that is a dimension of a watched register (the counterparty and the contract of a
    /// settlement), the keys that name the card are replayed; for a classified catalog that is no
    /// such dimension (the organization), every key of the organization.
    pub cards: &'static [&'static str],
    /// Catalogs it reads the way a posting reads them: the cards that the documents of its keys
    /// name (the item of a line of a posting it rebuilds, `Writes::reposts`) and the classifiers
    /// found by their codes (an expense item, a tax: the postings use their ids only). A change of
    /// a field of such a card makes dirty, from the first open day, the keys moved by the documents
    /// that name it (the full recalculation rebuilds them with the current card). None of them is
    /// in `cards`.
    pub posted_cards: &'static [&'static str],
    /// Module tables of the tiers `pri` and `led` (`Table::name`) that it reads across the
    /// organization's documents, as an aggregate of their rows rather than the row of the document
    /// of its step (the decreasing adjustments registered in ЄРПН in a month, which the share of
    /// ст. 199 ПКУ reads). Any write to such a table for an organization from a day
    /// (`WriteCtx::write_own`, or `WriteCtx::write_own_of` for the rows of one document) makes
    /// every key of the watched registers dirty from that day (from the first open day of the books
    /// for a table without a date).
    pub tables: &'static [&'static str],
    /// Module tables keyed by a document (their primary key references the documents) whose rows it
    /// reads only as facts of the document of its step (the manual classification of a receipt,
    /// read at the step of the receipt). A write of a document's rows (`WriteCtx::write_own_of`)
    /// makes dirty from its day only the keys that the document moves. A table read across
    /// documents belongs in [`Reads::tables`].
    pub document_tables: &'static [&'static str],
}

impl Reads {
    /// In [`Reads::posted_cards`]: every catalog that the documents of its keys name. A calculator
    /// that rebuilds the postings of any module's documents (`Writes::reposts`, the settlement
    /// split of the core) reads whatever their postings read, and the engine names no module's
    /// catalog. A change of a card of any catalog not in `cards` replays the keys of the documents
    /// that name it (`platform::ledger::calc_reads`).
    pub const ANY_POSTED: &'static str = "*";

    /// Whether it reads the cards of `catalog` as a posting reads them ([`Reads::posted_cards`],
    /// [`Reads::ANY_POSTED`]).
    pub fn reads_posted(&self, catalog: &str) -> bool {
        self.posted_cards
            .iter()
            .any(|c| *c == catalog || *c == Self::ANY_POSTED)
    }

    /// Reads nothing besides the books (the default).
    pub const NOTHING: Reads = Reads {
        info: &[],
        cards: &[],
        posted_cards: &[],
        tables: &[],
        document_tables: &[],
    };
}

/// The registers valued by costing requests (`engine::stock::valued`). The calculator that values
/// the requests ([`Calculator::values_costing_requests`]) watches all of them besides its own
/// [`Calculator::watches`], so a module registers a valued register without the provider of the
/// valuation naming it (an extension slot of the application, filled by
/// `AppBuilder::valued_register`).
#[derive(Debug, Default)]
pub struct CostingRegisters(pub Vec<&'static str>);

/// The registers a calculator watches: [`Calculator::watches`], those the ports of the application
/// name ([`Calculator::watches_of_ports`]) and, for the calculator that values costing requests, the
/// valued registers ([`CostingRegisters`]).
pub fn watched<'a>(app: &'a crate::App, calc: &'a dyn Calculator) -> Vec<&'a str> {
    let mut out: Vec<&str> = calc.watches().to_vec();
    out.extend(calc.watches_of_ports(app));
    if calc.values_costing_requests()
        && let Some(valued) = app.slot::<CostingRegisters>()
    {
        for r in &valued.0 {
            if !out.contains(r) {
                out.push(r);
            }
        }
    }
    out
}

/// A calculator known by a type. The calculators it runs after are named by their markers
/// (`fn after(&self) -> &[&'static str] { &[Costing::CODE] }`), and the registers it watches and
/// writes by their records (`&[StockMove::CODE]`, [`crate::typed::RegisterRecord::CODE`]). Declared
/// next to the calculator by [`calculator_kind!`](crate::calculator_kind).
pub trait CalculatorKind {
    /// The code of the calculator ([`Calculator::code`]).
    const CODE: &'static str;
}

/// Declares the marker of a calculator: `engine::calculator_kind!(pub Costing = "inventory.costing");`.
#[macro_export]
macro_rules! calculator_kind {
    ($(#[$m:meta])* $vis:vis $name:ident = $code:expr) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        $vis struct $name;
        impl $crate::platform::ledger::calc::CalculatorKind for $name {
            const CODE: &'static str = $code;
        }
    };
}

/// Calculator of derived movements.
#[engine_macros::scoped]
pub trait Calculator: Send + Sync {
    /// Code used as `source` of derived movements, e.g. `inventory.costing`.
    fn code(&self) -> &str;
    /// The name shown to the accountant for the source of its movements («Джерело» in the register
    /// reports and the report builder, e.g. «Собівартість списання»). Without one, the source is
    /// shown as «Розрахунок «code»».
    fn label(&self) -> Option<&str> {
        None
    }
    /// Registers whose changes trigger the calculator.
    fn watches(&self) -> &[&str];

    /// The registers of other modules whose changes trigger it too, as their ports name them: an
    /// application without such a module has no port and nothing to watch.
    fn watches_of_ports(&self, app: &crate::App) -> Vec<&'static str> {
        let _ = app;
        Vec::new()
    }

    /// Codes of the calculators that must run before this one in every round: it reads their
    /// results of the same round and is not re-triggered by them (see the module documentation).
    /// Each of them must be registered; `AppBuilder::build` puts them before this one
    /// ([`run_order`]).
    fn after(&self) -> &[&'static str] {
        &[]
    }

    /// Like [`Calculator::after`], for calculators of modules the application may lack (the
    /// module of this calculator works without them): checked only when they are registered.
    fn after_if_registered(&self) -> &[&'static str] {
        &[]
    }

    /// Account codes or prefixes of the chart (`"63"`, `"361"`) whose ledger entries, written or
    /// deleted by **another** calculator on a recorder, re-trigger this calculator for the keys of
    /// that recorder's movements in the registers it [`watches`](Calculator::watches), from their
    /// moments (see the module documentation). Empty by default.
    fn watches_entries(&self) -> &[&'static str] {
        &[]
    }

    /// What the calculator writes (declarative, see [`Writes`]).
    fn writes(&self) -> Writes {
        Writes::NOTHING
    }

    /// What the calculator reads besides the books (declarative, see [`Reads`]): its changes
    /// make its keys dirty.
    fn reads(&self) -> Reads {
        Reads::NOTHING
    }

    /// Whether the calculator values the costing requests of documents (`CostingRequest`, the cost
    /// of what a document issues), that is, serves requests of that kind. A document with costing
    /// requests is complete only in an application with such a calculator, so without one (a module
    /// tested alone) the document rules of the books skip it.
    fn values_costing_requests(&self) -> bool {
        false
    }
    /// Recomputes derived movements of `keys` starting from `from` (inclusive). `tx` writes only
    /// the rows of the calculator's own source ([`DerivedTx`]).
    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()>;

    /// The idempotence of the recalculation: compares the rows the calculator wrote incrementally
    /// for `org` against a full recalculation made in a dry run, and returns the recorders whose
    /// rows differ. The engine derives the rule `<code>.incremental_equals_full` from it. The
    /// default ([`verify_full`]) removes the calculator's rows and recalculates every key of the
    /// watched registers from the first day of the books; a calculator overrides it only with an
    /// equivalent check.
    fn verify(&self, tx: &mut DerivedTx<'_, '_>, org: &Id) -> Result<Vec<CalcDifference>> {
        verify_full(self, tx, org)
    }

    /// The last day whose rows a full recalculation is not compared with: a release changed a rule
    /// of the calculator, and a database of an earlier release keeps its closed and filed periods
    /// as the former rule wrote them ([`crate::rule_start::fixed_through`]). `None` (the default):
    /// the whole history is compared.
    fn verified_after(&self, _ctx: &ReadCtx<'_>, _org: &Id) -> Result<Option<NaiveDate>> {
        Ok(None)
    }

    /// The entry point the engine uses: it gets every dirty key with the earliest moment at which
    /// *that key* changed. The default takes the minimum of the moments and calls
    /// [`Calculator::recalc`]. Calculators that process keys independently (costing) override it so
    /// as not to replay keys from an earlier moment than needed.
    fn recalc_keys(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Moment)],
    ) -> Result<()> {
        let Some(from) = keys.iter().map(|(_, m)| *m).min() else {
            return Ok(());
        };
        let keys: Vec<DimKey> = keys.iter().map(|(k, _)| k.clone()).collect();
        self.recalc(tx, org, &keys, from)
    }

    /// Whether [`Calculator::recalc_spans`] honours [`Span::through`]: the calculator replays a
    /// key only through that moment when asked (the early cutoff of a repost,
    /// `platform::ledger::cutoff`). `false` by default — every key is replayed to the end.
    fn replays_spans(&self) -> bool {
        false
    }

    /// The entry point the engine uses: it gets every dirty key with the span of moments to replay.
    /// A span with [`Span::through`] belongs to a key that only reposted documents made dirty
    /// (`platform::ledger::cutoff`): a calculator that [replays spans](Calculator::replays_spans)
    /// replays it from `from` through `through` (both included) and leaves the later moments as
    /// they are; the engine asks for the rest if the documents come out changed. The default
    /// replays every key from `from` to the end ([`Calculator::recalc_keys`]).
    fn recalc_spans(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Span)],
    ) -> Result<()> {
        let keys: Vec<(DimKey, Moment)> = keys.iter().map(|(k, s)| (k.clone(), s.from)).collect();
        self.recalc_keys(tx, org, &keys)
    }
}

/// The moments of a dirty key a calculator replays ([`Calculator::recalc_spans`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The earliest moment the key changed at (included).
    pub from: Moment,
    /// The last moment to replay (included); `None` means to the end of the history.
    pub through: Option<Moment>,
}

/// A recorder where the rows a calculator wrote differ from a full recalculation
/// ([`Calculator::verify`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalcDifference {
    pub recorder: Id,
    /// The sources whose rows differ (the calculator's own; for a calculator that rewrites part of
    /// a document's posting, the document's sources too).
    pub sources: Vec<String>,
}

/// The default [`Calculator::verify`]: in a dry run, removes the rows of `calc` for `org`,
/// recalculates every key of the watched registers from the first day of the organization's books
/// ([`WriteCtx::calculated_keys`]; the period lock does not judge a dry run, so the closed months
/// are recomputed too), and compares the canonical digests (`platform::ledger::digest`) of every
/// recorder the recalculation wrote with those from before. A calculator that reads `today()` or
/// writes outside its declaration is judged by the scope of the write API, as in any recalculation.
pub fn verify_full<C: Calculator + ?Sized>(
    calc: &C,
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
) -> Result<Vec<CalcDifference>> {
    // The engine's own work: the removal of the rows and the capture of the digests below are not a
    // calculator's writes.
    let tx = tx.raw();
    // For the provider of the valuation, add the valued registers too, and the registers the ports
    // name (`watched`): their keys are recomputed like those of its own registers.
    let app = tx.app();
    let mut watched: BTreeSet<&str> = calc.watches().iter().copied().collect();
    watched.extend(calc.watches_of_ports(app));
    if calc.values_costing_requests()
        && let Some(valued) = app.slot::<CostingRegisters>()
    {
        watched.extend(valued.0.iter().copied());
    }
    let code = calc.code().to_string();
    let writes = calc.writes();
    let calculators: BTreeSet<String> = tx
        .app()
        .calculators()
        .iter()
        .map(|c| c.code().to_string())
        .collect();
    let keep = |s: &str| s == code || (writes.reposts && !calculators.contains(s));
    // The whole history: a dry run is never judged by the period lock, and a closed month
    // recomputed now must give the rows it was closed with.
    let Some(from) = tx.first_movement_date(org)? else {
        return Ok(Vec::new());
    };
    // A changed rule keeps the rows of the fixed periods: only the later rows are compared.
    let after = calc.verified_after(&tx.read(), org)?;
    let later = |tx: &WriteCtx<'_>| match after {
        Some(day) => org_digests_after(tx.conn(), org, day, keep).map(Some),
        None => Ok(None),
    };
    tx.probe(|tx| {
        let was_later = later(tx)?;
        let ((), before) = tx.capturing(|tx| {
            tx.remove_source_rows(org, &code)?;
            let keys: Vec<(DimKey, Moment)> = tx
                .calculated_keys(org, from, &watched)?
                .into_iter()
                .map(|e| {
                    (
                        DimKey {
                            register: e.register,
                            dims: e.dims,
                        },
                        e.moment,
                    )
                })
                .collect::<std::collections::BTreeMap<_, _>>()
                .into_iter()
                .collect();
            if keys.is_empty() {
                return Ok(());
            }
            tx.as_calculator(CalcScope::of(calc), org, |tx| {
                calc.recalc_keys(tx, org, &keys)
            })
        })?;
        let mut out = Vec::new();
        let now_later = later(tx)?;
        for (recorder, was) in before {
            let (was, now) = match (&was_later, &now_later) {
                (Some(was), Some(now)) => {
                    let of = |later: &std::collections::BTreeMap<_, _>| {
                        // saturate: a recorder without later rows has nothing to compare
                        later.get(&recorder).cloned().unwrap_or_default()
                    };
                    (of(was), of(now))
                }
                _ => (was, recorder_digests(tx.conn(), &recorder)?),
            };
            let sources: BTreeSet<&String> =
                was.keys().chain(now.keys()).filter(|s| keep(s)).collect();
            let differ: Vec<String> = sources
                .into_iter()
                .filter(|s| was.get(*s) != now.get(*s))
                .cloned()
                .collect();
            if !differ.is_empty() {
                out.push(CalcDifference {
                    recorder,
                    sources: differ,
                });
            }
        }
        Ok(out)
    })
}

impl WriteCtx<'_> {
    /// The earliest date of a movement, a costing request or an entry of the organization.
    pub(crate) fn first_movement_date(&self, org: &Id) -> Result<Option<NaiveDate>> {
        // Read the entries through a named index: `dr` and `cr` tie on `org_id = ?` (the query
        // plans of the demo databases, `golden_tests::plans`).
        static SQL: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
            use crate::platform::storage::tables::{GL_ENTRIES, GL_ENTRIES_IX_DR};
            format!(
                "SELECT MIN(d) FROM (SELECT MIN(date) AS d FROM led_core_reg_movements WHERE org_id = ?1
                 UNION ALL SELECT MIN(date) FROM led_core_costing_requests WHERE org_id = ?1
                 UNION ALL SELECT MIN(date) FROM led_core_gl_entries{} WHERE org_id = ?1)",
                crate::platform::sql::indexed_by(&GL_ENTRIES, GL_ENTRIES_IX_DR)
            )
        });
        Ok(self
            .conn()
            .prepare_cached(&SQL)?
            .query_row([org], |r| r.get(0))?)
    }

    /// For a verification inside a dry run ([`verify_full`]): removes every row of `source` of the
    /// organization, from the first date of its books, keeping the digests of their recorders
    /// first.
    ///
    /// It removes them through the writers of the books, never with a bare `DELETE`: the removal is
    /// a write of the books like any other. It is noted as unsealed, so the recalculation after it
    /// reads the books, not the folds of the derived data that still hold the rows just removed
    /// (otherwise `fx_settlement` would read the balance of the debt with its own exchange
    /// difference still in it, and every document with a difference would «differ» from the full
    /// recalculation). The folds get their deltas, and the shared reads of the source
    /// (`WriteCtx::derived_memo`) are dropped.
    fn remove_source_rows(&mut self, org: &Id, source: &str) -> Result<()> {
        let recorders: Vec<Id> = {
            let mut stmt = self.conn().prepare_cached(
                "SELECT recorder_id FROM led_core_gl_entries WHERE org_id = ?1 AND source = ?2
                 UNION SELECT recorder_id FROM led_core_reg_movements
                  WHERE org_id = ?1 AND source = ?2",
            )?;
            let rows = stmt.query_map(rusqlite::params![org, source], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for r in &recorders {
            self.delete_gl_entries(r, Some(source), None)?;
            self.delete_movements(r, Some(source), None)?;
        }
        Ok(())
    }
}

/// The source of rows that does not belong to a calculator: the document's own posting
/// (`Writes::reposts` rewrites it). The exchange differences of the settlements belong to a
/// calculator (`fx_settlement`).
const RESERVED_SOURCES: &[&str] = &["primary"];

/// Calculators whose code is the source of someone else's rows. A calculator's code is the source
/// of every row it writes and deletes ([`DerivedTx`]), so a calculator named `primary` would
/// rewrite the documents' own postings as «its own», and one named like a closing step would
/// rewrite the rows of that step on the closing document. `calcs` are `(calculator, module)`,
/// `steps` the codes of the closing steps. Returns texts for `AppBuilder::build`; empty if there
/// are none.
///
/// [`DerivedTx`]: crate::DerivedTx
pub(crate) fn source_errors(calcs: &[(&dyn Calculator, &str)], steps: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for (calc, module) in calcs {
        let code = calc.code();
        if RESERVED_SOURCES.contains(&code) {
            out.push(format!(
                "D02 [{module}] калькулятор «{code}»: код зайнято джерелом рядків самих документів \
                 — код калькулятора є джерелом його рядків, назвіть його за тим, що він рахує"
            ));
        }
        if steps.contains(&code) {
            out.push(format!(
                "D02 [{module}] калькулятор «{code}» має код кроку закриття «{code}»: код \
                 калькулятора є джерелом його рядків, а рядки кроку на документі закриття мають \
                 те саме джерело"
            ));
        }
    }
    out
}

/// The registers whose rows a calculator may declare in [`Writes`]: those of its own module and of
/// the core (`stock`, `settlements`, `vat_events`), never those of another module. A calculator of
/// `x` writing rows of its source into a register of `y` would give `y` movements that its owner
/// does not know about. `Writes::reposts` (rewriting a document's own posting) is reserved for the
/// core: its write goes through `DerivedTx::raw`, which a module cannot reach, so a module that
/// declares it is refused instead of quietly getting nothing. `calcs` are `(calculator, module)`,
/// `owner` gives the module of a register (`None` if it is not registered, which is reported
/// separately). Returns texts for `AppBuilder::build`; empty if there are none.
pub(crate) fn scope_errors(
    calcs: &[(&dyn Calculator, &str)],
    owner: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let core = crate::platform::manifest::ModuleId::ENGINE.as_str();
    let mut out = Vec::new();
    for (calc, module) in calcs {
        let code = calc.code();
        let writes = calc.writes();
        for register in writes.registers {
            if let Some(owner) = owner(register)
                && owner != *module
                && owner != core
            {
                out.push(format!(
                    "D06 [{module}] калькулятор «{code}» оголошує запис регістру «{register}» \
                     модуля «{owner}» (Writes): калькулятор пише лише регістри свого модуля і ядра"
                ));
            }
        }
        if writes.reposts && *module != core {
            out.push(format!(
                "D06 [{module}] калькулятор «{code}» оголошує Writes::reposts: переписувати власне \
                 проведення документа може лише ядро — приберіть його"
            ));
        }
    }
    out
}

/// The order in which the calculators run in every round (D12): a stable topological sort by the
/// declared order ([`Calculator::after`], and [`Calculator::after_if_registered`] for a registered
/// calculator). Of the calculators whose predecessors are already placed, the one registered first
/// goes next. So the result does not depend on the order of the modules, and a registration order
/// that already agrees with the declarations stays as it is. `calcs` are `(calculator, module)` in
/// registration order. Returns the indices into `calcs` in running order and the error texts for
/// `AppBuilder::build` (empty if consistent): a required predecessor that is not registered, a
/// calculator after itself, a cycle of declarations (its calculators keep their registration order
/// at the end).
pub(crate) fn run_order(calcs: &[(&dyn Calculator, &str)]) -> (Vec<usize>, Vec<String>) {
    let mut errors = Vec::new();
    // The registered predecessors of every calculator.
    let mut preds: Vec<Vec<usize>> = Vec::with_capacity(calcs.len());
    for (i, (calc, module)) in calcs.iter().enumerate() {
        let code = calc.code();
        let required = calc.after().iter().map(|d| (*d, true));
        let optional = calc.after_if_registered().iter().map(|d| (*d, false));
        let mut own = Vec::new();
        for (dep, required) in required.chain(optional) {
            match calcs.iter().position(|(c, _)| c.code() == dep) {
                None if required => errors.push(format!(
                    "D05 [{module}] калькулятор «{code}»: попередник «{dep}» (Calculator::after) \
                     не існує: зареєструйте модуль калькулятора «{dep}» або оголосіть його в \
                     after_if_registered(), якщо «{module}» працює без нього"
                )),
                None => {}
                Some(j) if j == i => errors.push(format!(
                    "D05 [{module}] калькулятор «{code}» оголошує, що виконується після самого \
                     себе: приберіть «{dep}» з його after()"
                )),
                Some(j) => own.push(j),
            }
        }
        preds.push(own);
    }
    let mut placed = vec![false; calcs.len()];
    let mut order = Vec::with_capacity(calcs.len());
    while order.len() < calcs.len() {
        let ready = (0..calcs.len()).find(|&i| !placed[i] && preds[i].iter().all(|&j| placed[j]));
        match ready {
            Some(i) => {
                placed[i] = true;
                order.push(i);
            }
            None => {
                let rest: Vec<usize> = (0..calcs.len()).filter(|&i| !placed[i]).collect();
                let names: Vec<String> = rest
                    .iter()
                    .map(|&i| format!("«{}» (модуль «{}»)", calcs[i].0.code(), calcs[i].1))
                    .collect();
                errors.push(format!(
                    "D12 калькулятори: {} не впорядкувати — їхні Calculator::after утворюють цикл, \
                     приберіть одне з оголошень",
                    names.join(", ")
                ));
                order.extend(rest);
            }
        }
    }
    (order, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Calc {
        code: &'static str,
        after: &'static [&'static str],
        optional: &'static [&'static str],
    }

    impl Calculator for Calc {
        fn code(&self) -> &str {
            self.code
        }
        fn watches(&self) -> &[&str] {
            &["stock"]
        }
        fn after(&self) -> &[&'static str] {
            self.after
        }
        fn after_if_registered(&self) -> &[&'static str] {
            self.optional
        }
        fn recalc(&self, _: &mut DerivedTx<'_, '_>, _: &Id, _: &[DimKey], _: Moment) -> Result<()> {
            Ok(())
        }
    }

    const fn calc(code: &'static str, after: &'static [&'static str]) -> Calc {
        Calc {
            code,
            after,
            optional: &[],
        }
    }

    /// The codes in the order of running and the errors.
    fn order(calcs: &[(&Calc, &str)]) -> (Vec<&'static str>, Vec<String>) {
        let dyns: Vec<(&dyn Calculator, &str)> = calcs
            .iter()
            .map(|(c, m)| (*c as &dyn Calculator, *m))
            .collect();
        let (order, errors) = run_order(&dyns);
        (order.iter().map(|&i| calcs[i].0.code).collect(), errors)
    }

    fn errors(calcs: &[(&Calc, &str)]) -> Vec<String> {
        order(calcs).1
    }

    #[test]
    fn an_order_that_agrees_with_the_declarations_stays() {
        let costing = calc("inventory.costing", &[]);
        let markup = calc("markup", &["inventory.costing"]);
        let split = Calc {
            code: "split",
            after: &[],
            optional: &["inventory.costing", "return_diff"],
        };
        // In order; an optional predecessor that is not registered is fine.
        let calcs = [
            (&costing, "inventory"),
            (&markup, "retail"),
            (&split, "cash"),
        ];
        assert_eq!(
            order(&calcs),
            (vec!["inventory.costing", "markup", "split"], vec![])
        );
        assert_eq!(order(&[(&split, "cash")]), (vec!["split"], vec![]));
        // No declarations — the registration order.
        let a = calc("a", &[]);
        let b = calc("b", &[]);
        assert_eq!(order(&[(&b, "m"), (&a, "m")]), (vec!["b", "a"], vec![]));
    }

    #[test]
    fn a_predecessor_registered_later_is_moved_before_its_follower() {
        let costing = calc("inventory.costing", &[]);
        let markup = calc("markup", &["inventory.costing"]);
        let a = calc("a", &[]);
        // Modules in reverse order give the same running order (D12).
        assert_eq!(
            order(&[(&markup, "retail"), (&a, "m"), (&costing, "inventory")]),
            (vec!["a", "inventory.costing", "markup"], vec![])
        );
        // The same module: the order of its own registrations does not matter either.
        assert_eq!(
            order(&[(&markup, "inventory"), (&costing, "inventory")]),
            (vec!["inventory.costing", "markup"], vec![])
        );
        // An optional predecessor is ordered once it is registered.
        let split = Calc {
            code: "split",
            after: &[],
            optional: &["inventory.costing"],
        };
        assert_eq!(
            order(&[(&split, "cash"), (&costing, "inventory")]),
            (vec!["inventory.costing", "split"], vec![])
        );
        // A stable result: every permutation of a chain gives the chain.
        let b = calc("b", &["a"]);
        let c = calc("c", &["b"]);
        let a = calc("a", &[]);
        let perms: [[(&Calc, &str); 3]; 6] = [
            [(&a, "m"), (&b, "m"), (&c, "m")],
            [(&a, "m"), (&c, "m"), (&b, "m")],
            [(&b, "m"), (&a, "m"), (&c, "m")],
            [(&b, "m"), (&c, "m"), (&a, "m")],
            [(&c, "m"), (&a, "m"), (&b, "m")],
            [(&c, "m"), (&b, "m"), (&a, "m")],
        ];
        for p in &perms {
            assert_eq!(order(p), (vec!["a", "b", "c"], vec![]));
        }
    }

    #[test]
    fn a_missing_required_predecessor_and_cycles_are_errors() {
        let markup = calc("markup", &["inventory.costing"]);
        let e = errors(&[(&markup, "retail")]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("попередник «inventory.costing» (Calculator::after) не існує"));
        assert!(e[0].contains("after_if_registered()"));
        // A cycle: both calculators named, both still run.
        let a = calc("a", &["b"]);
        let b = calc("b", &["a"]);
        let (codes, e) = order(&[(&a, "m"), (&b, "m")]);
        assert_eq!(codes, ["a", "b"]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(
            e[0].contains("D12 калькулятори: «a» (модуль «m»), «b» (модуль «m») не впорядкувати"),
            "{e:?}"
        );
        let own = calc("own", &["own"]);
        let e = errors(&[(&own, "m")]);
        assert_eq!(e.len(), 1, "{e:?}");
        assert!(e[0].contains("виконується після самого себе"));
    }

    #[test]
    fn writes_nothing_by_default() {
        let c = calc("c", &[]);
        assert_eq!(c.writes(), Writes::NOTHING);
        assert_eq!(Writes::default(), Writes::NOTHING);
    }

    #[test]
    fn dim_key_projection() {
        let k = DimKey {
            register: "stock".into(),
            dims: vec![Some("w".into()), Some("i".into()), None],
        };
        assert_eq!(k.dim(0), Some("w"));
        assert_eq!(k.dim(2), None);
        assert_eq!(k.dim(9), None);
        assert_eq!(
            k.prefix(2).dims,
            vec![Some("w".to_string()), Some("i".to_string())]
        );
    }

    /// Removing a calculator's rows before its full recalculation ([`verify_full`]) is a write of
    /// the books: later reads in the same transaction take the entries, not the monthly folds that
    /// still hold the removed rows. After a bare `DELETE` the writer would see «nothing unsealed»,
    /// `fx_settlement` would read the balance of the debt with its own exchange difference in it,
    /// and every currency payment would «differ» from the full recalculation
    /// (`engine.fx_settlement.incremental_equals_full`).
    #[test]
    fn the_rows_a_verification_removes_are_gone_for_the_reads_after_it() {
        use crate::gl::GlEntry;
        use crate::platform::ledger::registers::Recorder;
        let (mut t, org, recorders) = crate::platform::ledger::saldo::tests::stub_base(1);
        let day = |d: u32| NaiveDate::from_ymd_opt(2026, 1, d).unwrap();
        t.write(|tx| {
            let chart = tx.chart()?;
            let rec = Recorder {
                id: recorders[0],
                org,
                moment: Moment::new(day(5), 1),
            };
            tx.test_insert_gl_entry(
                &rec,
                &"test_calc".into(),
                &GlEntry::new("301", "441", kernel::Amount::from_int(100)),
                &chart,
            )?;
            Ok(())
        });
        let seen = t.write(|tx| {
            tx.remove_source_rows(&org, "test_calc")?;
            let chart = tx.chart()?;
            // The removal is a write of the books not sealed yet: read from the folds with it.
            tx.account_saldo(&org, "301", day(1), day(31), &chart)
        });
        assert!(
            !seen.contains_key("301"),
            "the entry removed is read: {seen:?}"
        );
        // And the folds lost it at the seal of the transaction.
        let after = t.read(|ctx| {
            let chart = ctx.chart()?;
            ctx.account_saldo(&org, "301", day(1), day(31), &chart)
        });
        assert!(
            !after.contains_key("301"),
            "the folds keep the entry: {after:?}"
        );
    }
}
