//! The rules for the guarantees of the write API: what the ledger write API maintains and the check
//! recalculates.
//!
//! | rule | what | where |
//! |---|---|---|
//! | `engine.ledger_journal_intact` | the hash chain of the movement journal recalculates correctly, and the rows of every recorder match what the journal last sealed | [`crate::platform::ledger::journal`] |
//! | `engine.derived_matches_full` | the monthly totals equal the sums of the entries and the movements | [`crate::platform::ledger::totals`] |
//! | `<calculator>.incremental_equals_full` | the rows a calculator wrote equal a full recalculation in a dry run ([`crate::calc::Calculator::verify`]); one rule per calculator, registered by the engine | [`IncrementalEqualsFull`] |
//! | `engine.derived_write_scope`, `engine.step_writes_outcome`, `engine.calculator_reads_no_today`, `engine.derived_balance_not_negative` | the limits on the derived writers and the balance control for every source, enforced by the write API | [`crate::platform::ledger::derived`] |
//! | `engine.moment_unique` | a document's moment (date, sequence) is unique within its organization | here |
//! | `engine.document_lines_equal_totals` | document totals declared as sums of a column of its table equal the sums of its lines (`DocumentTypeMeta::lines_total`) | here |
//! | `engine.cost_columns_equal_entries` | the cost column of a posted document equals the entries of its calculator, with every costing request numbered to its row (`DocumentTypeMeta::cost_column`) | here |
//! | `engine.info_written_by_owner` | a record of an information register is written only by the module that registered it | [`crate::platform::ledger::info`] |
//! | `engine.movement_register_granted` | a document's own movement (`primary`) is written only to a register its type may move (its owner declared it in `moves`, or the register's module granted it); its own entry is written only by a type that writes records (`movements` not NONE: it moves a register or declared `writes_entries`) | [`crate::platform::ledger::registers`] |
//! | `engine.explanation_matches_document` | a calculation trace produced by the recalculation on save agrees with the document's number at its address (otherwise the trace is not stored) | [`crate::platform::explain`] |

use std::collections::HashSet;

use kernel::Id;
use serde_json::json;

use super::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome,
    RecorderData, RuleMeta,
};
use crate::error::Result;
use crate::platform::ledger::derived::{
    CALCULATOR_READS_NO_TODAY, DERIVED_BALANCE_NOT_NEGATIVE, DERIVED_WRITE_SCOPE,
    STEP_WRITES_OUTCOME,
};
use crate::platform::ledger::info::INFO_WRITTEN_BY_OWNER;
use crate::platform::ledger::journal::{JournalProblem, verify_journal};
use crate::platform::ledger::registers::MOVEMENT_REGISTER_GRANTED;

/// The redaction of Закон № 996-XIV the references were checked against
/// (01.04.2026, № 4791-IX).
const R996: kernel::trace::Redaction = (2026, 4, 1);
/// The redaction of Положення № 88 (наказ Мінфіну № 88) the references were checked against.
const R88: kernel::trace::Redaction = (2023, 3, 9);
/// The program version that introduced the rules.
const SINCE: &str = "0.5.0";
/// The version of the program that added the rest of the guarantee rules.
const SINCE_W8: &str = "0.8.0";
/// How many findings one rule reports for an organization (the rest are counted).
const LIMIT: usize = 20;
/// How many rows of a fold a rule reads: one more than [`LIMIT`] (keep the two in step), so the
/// message knows there are more.
const FOLD_ROWS: u32 = 21;

fn law_996(article: &str) -> Basis {
    Basis::verified("Закон № 996-XIV", article, R996.0, R996.1, R996.2)
}

/// `engine.ledger_journal_intact`.
pub struct LedgerJournalIntact;

impl Invariant for LedgerJournalIntact {
    fn code(&self) -> &str {
        "engine.ledger_journal_intact"
    }

    fn label(&self) -> &str {
        "Журнал рухів цілий: ланцюг хешів не розірваний, рухи документів збігаються із записаним"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 7 (запобігання несанкціонованому та непомітному виправленню записів); Положення № 88 п. 6.4 (зберігання з можливістю перевірити цілісність)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(law_996("ст. 9 ч. 7"))
            .also(Basis::verified("Положення № 88", "п. 6.4", R88.0, R88.1, R88.2))
            .area("document")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::an_entry_changed_past_the_write_api_breaks_the_journal")
            .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::an_edited_record_breaks_the_chain_of_the_journal")
    }

    /// The database has one chain, so it is recalculated for the first organization of a check.
    /// Rows are checked for the recorders in the area's organizations.
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let conn = ctx.read.conn();
        let mut docs: HashSet<Id> = HashSet::new();
        {
            let mut stmt = conn.prepare_cached(
                "SELECT id FROM pri_core_documents WHERE org_id = ?1 AND (?2 IS NULL OR date >= ?2)
                   AND (?3 IS NULL OR date <= ?3)",
            )?;
            let rows = stmt.query_map(rusqlite::params![org, area.from, area.to], |r| r.get(0))?;
            for r in rows {
                docs.insert(r?);
            }
        }
        let chain = ctx.first_time(self.code());
        // Rows and journal records of recorders that are not documents of any organization (a
        // document row removed outside the program, with the foreign keys switched off) are checked
        // too. Rows are checked by the organization they carry, and journal records with neither
        // rows nor a document left are checked once per check, with the chain. Otherwise such a
        // removal would hide the change of the rows it made.
        {
            let mut stmt = conn.prepare_cached(
                "SELECT recorder_id FROM led_core_gl_entries g WHERE org_id = ?1
                   AND NOT EXISTS (SELECT 1 FROM pri_core_documents d WHERE d.id = g.recorder_id)
                 UNION SELECT recorder_id FROM led_core_reg_movements m WHERE org_id = ?1
                   AND NOT EXISTS (SELECT 1 FROM pri_core_documents d WHERE d.id = m.recorder_id)",
            )?;
            let rows = stmt.query_map([org], |r| r.get(0))?;
            for r in rows {
                docs.insert(r?);
            }
        }
        if chain {
            let mut stmt = conn.prepare_cached(
                "SELECT DISTINCT recorder_id FROM led_core_journal j
                  WHERE NOT EXISTS (SELECT 1 FROM pri_core_documents d WHERE d.id = j.recorder_id)
                    AND NOT EXISTS (SELECT 1 FROM led_core_gl_entries g WHERE g.recorder_id = j.recorder_id)
                    AND NOT EXISTS (SELECT 1 FROM led_core_reg_movements m WHERE m.recorder_id = j.recorder_id)",
            )?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            for r in rows {
                docs.insert(r?);
            }
        }
        let check = verify_journal(conn, &|id| docs.contains(id))?;
        let mut shown = 0;
        for p in check.problems {
            match p {
                JournalProblem::Chain { id, reason } => {
                    if !chain {
                        continue;
                    }
                    let text = match reason {
                        "link" => format!(
                            "Журнал рухів: ланцюг розірвано перед записом № {id} (запис вилучено або вставлено)"
                        ),
                        _ => format!("Журнал рухів: змінено запис № {id}"),
                    };
                    out.push(
                        Finding::new(text)
                            .key(json!({"record": id}))
                            .details(json!({"record": id, "reason": reason})),
                    );
                }
                JournalProblem::Rows {
                    recorder,
                    source,
                    sealed,
                    now,
                } => {
                    shown += 1;
                    if shown > LIMIT {
                        continue;
                    }
                    let text = match &sealed {
                        Some(_) => format!(
                            "Рухи документа (джерело «{source}») відрізняються від записаних у журналі рухів: їх змінено поза програмою"
                        ),
                        None => format!(
                            "Рухи документа (джерело «{source}») не записані в журналі рухів: їх додано поза програмою"
                        ),
                    };
                    out.push(
                        Finding::new(text)
                            .document(recorder)
                            .key(json!({"source": source}))
                            .details(json!({"source": source, "sealed": sealed, "now": now})),
                    );
                }
            }
        }
        if shown > LIMIT {
            out.push(
                Finding::new(format!(
                    "Журнал рухів: ще {} з рухами, що відрізняються від записаних",
                    kernel::words::counted(shown - LIMIT, ["документ", "документи", "документів"])
                ))
                .key(json!({"more": true}))
                .details(json!({"more": shown - LIMIT})),
            );
        }
        Ok(())
    }
}

/// `engine.derived_matches_full`: every derived table of a fold equals the full fold of the books
/// (`platform/storage/tiers.rs`). This covers the monthly totals of the ledger and the registers
/// and every aggregate a module declares.
pub struct DerivedMatchesFull;

impl Invariant for DerivedMatchesFull {
    fn code(&self) -> &str {
        "engine.derived_matches_full"
    }

    fn label(&self) -> &str {
        "Похідні підсумки (обороти рахунків і регістрів за місяцями) дорівнюють перерахунку з проводок і рухів"
    }

    fn norm(&self) -> &str {
        "Наказ Мінфіну № 356 п. 13, 14 (правильність записів перевіряють підрахунком оборотів і сальдо); Закон № 996-XIV ст. 9 ч. 3"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Наказ Мінфіну № 356", "п. 13, 14", 2023, 11, 6))
            .also(law_996("ст. 9 ч. 3"))
            .area("balance")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_movement_changed_past_the_write_api_breaks_the_totals")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        use crate::platform::storage::tiers::{DerivedKind, describe, fold_mismatches};
        let month = |d: chrono::NaiveDate| d.format("%Y-%m").to_string();
        let (from, to) = (area.from.map(month), area.to.map(month));
        let mut total = 0;
        for declared in ctx.read.app().derived() {
            let d = declared.derived;
            let DerivedKind::Fold(fold) = &d.kind else {
                continue;
            };
            let found = fold_mismatches(
                &ctx.read.folds()?,
                d,
                Some(org),
                (from.as_deref(), to.as_deref()),
                FOLD_ROWS,
            )?;
            for m in found {
                total += 1;
                if total > LIMIT {
                    continue;
                }
                out.push(
                    Finding::new(format!("{}: {}", d.title, describe(fold, &m)))
                        .key(json!({"table": m.table, "stored": m.stored, "row": m.row}))
                        .details(json!({"table": m.table, "stored": m.stored, "row": m.row})),
                );
            }
        }
        if total > LIMIT {
            out.push(
                Finding::new(format!(
                    "Похідні підсумки: ще {} {} від перерахунку з книги",
                    kernel::words::counted(total - LIMIT, ["рядок", "рядки", "рядків"]),
                    kernel::words::plural(
                        total - LIMIT,
                        ["відрізняється", "відрізняються", "відрізняються"]
                    )
                ))
                .key(json!({"more": true}))
                .details(json!({"more": total - LIMIT})),
            );
        }
        Ok(())
    }
}

/// `<calculator>.incremental_equals_full`: the engine registers it for every calculator
/// (`AppBuilder::build`), and the module of the calculator owns it. The code of a module's
/// calculator includes its namespace (`inventory.costing`). A calculator of the core has none
/// (`settlement_split`), so its rule takes the namespace of the core:
/// `engine.settlement_split.incremental_equals_full` (all rules have the form
/// `<space>.<calculator>.incremental_equals_full`).
pub struct IncrementalEqualsFull {
    code: String,
    calculator: String,
    label: String,
}

impl IncrementalEqualsFull {
    /// The rule of the calculator `calculator`, labelled by its source label (such as «Собівартість
    /// списання»). `space` is the namespace that a calculator of the core puts before its code
    /// (`engine`).
    pub fn new(calculator: &str, source_label: Option<&str>, space: Option<&str>) -> Self {
        let name = source_label
            .map(str::to_string)
            .unwrap_or_else(|| format!("Розрахунок «{calculator}»"));
        IncrementalEqualsFull {
            code: match space {
                Some(space) => format!("{space}.{calculator}.incremental_equals_full"),
                None => format!("{calculator}.incremental_equals_full"),
            },
            calculator: calculator.to_string(),
            label: format!("{name}: записані рухи дорівнюють повному перерахунку"),
        }
    }
}

impl Invariant for IncrementalEqualsFull {
    fn code(&self) -> &str {
        &self.code
    }

    fn label(&self) -> &str {
        &self.label
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (тотожність даних); НП(С)БО 1 (достовірність) (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        // This rule recalculates the calculator in full in a dry run, so only the heavy review runs
        // it.
        RuleMeta::of(self)
            .recalculating()
            .norm(law_996("ст. 9 ч. 3 абз. 2"))
            .also(Basis::new("НП(С)БО 1", "розд. III п. 3"))
            .area("calc")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_calculator_whose_stored_rows_drifted_is_reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let app = ctx.read.app();
        let Some(calc) = app
            .calculators()
            .iter()
            .find(|c| c.code() == self.calculator)
        else {
            return Ok(());
        };
        let mut tx = crate::ctx::WriteCtx::with_actor(app, ctx.read.conn(), ctx.read.actor());
        let mut derived = crate::platform::ledger::derived::DerivedTx::new(&mut tx, calc.code());
        let diffs = match calc.verify(&mut derived, org) {
            Ok(d) => d,
            // A lock that was not free is not a finding about the books: the check is repeated.
            Err(e @ crate::error::Error::Busy { .. }) => return Err(e),
            Err(e) => {
                out.push(
                    Finding::new(format!(
                        "Повний перерахунок «{}» завершився помилкою: {e}",
                        self.calculator
                    ))
                    .key(json!({"error": true}))
                    .details(json!({"calculator": self.calculator, "error": e.to_string()})),
                );
                return Ok(());
            }
        };
        let total = diffs.len();
        for d in diffs.into_iter().take(LIMIT) {
            let date: Option<chrono::NaiveDate> = rusqlite::OptionalExtension::optional(
                ctx.read
                    .conn()
                    .prepare_cached("SELECT date FROM pri_core_documents WHERE id = ?1")?
                    .query_row([d.recorder], |r| r.get(0)),
            )?;
            let mut f = Finding::new(format!(
                "Рухи «{}» документа відрізняються від повного перерахунку (джерела: {})",
                self.calculator,
                d.sources.join(", ")
            ));
            // Judged by the date of the document (a closed month under an older rule set).
            if let Some(date) = date {
                f = f.at(date);
            }
            out.push(
                f.document(d.recorder)
                    .key(json!({"sources": d.sources}))
                    .details(json!({"calculator": self.calculator, "sources": d.sources})),
            );
        }
        if total > LIMIT {
            out.push(
                Finding::new(format!(
                    "«{}»: ще {} {} від повного перерахунку",
                    self.calculator,
                    kernel::words::counted(total - LIMIT, ["документ", "документи", "документів"]),
                    kernel::words::plural(
                        total - LIMIT,
                        ["відрізняється", "відрізняються", "відрізняються"]
                    )
                ))
                .key(json!({"more": true}))
                .details(json!({"more": total - LIMIT})),
            );
        }
        Ok(())
    }
}

/// A rule the write API of the ledger checks itself (`Invariant::write_time`): the limits of
/// the derived writers and the balance control of the derived writes.
pub struct WriteApiRule {
    code: &'static str,
    label: &'static str,
    norm: &'static str,
    meta: fn(RuleMeta) -> RuleMeta,
}

impl Invariant for WriteApiRule {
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
                .gate(Gate::Commit)
                .since(SINCE)
                .cost(Cost::PerRecorder),
        )
    }
}

/// `engine.derived_write_scope`.
pub fn derived_write_scope() -> WriteApiRule {
    WriteApiRule {
        code: DERIVED_WRITE_SCOPE,
        label: "Калькулятор пише лише своє джерело, оголошені регістри й рахунки, після дати заборони змін",
        norm: "Закон № 996-XIV ст. 9 ч. 5 (операції — у тому звітному періоді, в якому їх здійснено), ч. 7 (запобігання непомітному виправленню записів)",
        meta: |m| {
            m.norm(law_996("ст. 9 ч. 5, 7"))
                .area("document")
                .level(Level::L0)
                .outcome(Outcome::Bug)
                .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_calculator_writing_outside_its_declaration_is_a_defect")
                .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_calculator_writing_the_closed_period_is_a_defect")
                .legal_paths(&["manual_operation"])
        },
    }
}

/// `engine.step_writes_outcome`.
pub fn step_writes_outcome() -> WriteApiRule {
    WriteApiRule {
        code: STEP_WRITES_OUTCOME,
        label: "Крок закриття записує рухи лише через свій результат",
        norm: "Закон № 996-XIV ст. 9 ч. 7 (запобігання непомітному виправленню записів)",
        // A trial pass of a step goes through `WriteCtx::provisional` (rolled back and not
        // checked).
        meta: |m| {
            m.norm(law_996("ст. 9 ч. 7"))
                .area("closing")
                .level(Level::L0)
                .outcome(Outcome::Bug)
                .legal_paths(&["month_closing"])
                .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_closing_step_writing_rows_itself_is_a_defect")
        },
    }
}

/// `engine.calculator_reads_no_today`.
pub fn calculator_reads_no_today() -> WriteApiRule {
    WriteApiRule {
        code: CALCULATOR_READS_NO_TODAY,
        label: "Калькулятор не залежить від поточної дати",
        norm: "Закон № 996-XIV ст. 9 ч. 5 (операція відображається в періоді, в якому її здійснено, — не в день перерахунку)",
        // What depends on today (the organization card of a single tax payer) is kept by a use case
        // or a document (`DocumentType::after`), not by a calculator.
        meta: |m| {
            m.norm(law_996("ст. 9 ч. 5"))
                .area("calc")
                .level(Level::L0)
                .outcome(Outcome::Bug)
                .legal_paths(&["manual_operation"])
                .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_calculator_reading_today_is_a_defect")
        },
    }
}

/// `engine.derived_balance_not_negative`.
pub fn derived_balance_not_negative() -> WriteApiRule {
    WriteApiRule {
        code: DERIVED_BALANCE_NOT_NEGATIVE,
        label: "Перерахунок похідних рухів не залишає від'ємних залишків",
        norm: "НП(С)БО 9 «Запаси» п. 16 (вибуття — з наявних запасів); Положення НБУ № 148 п. 39 (касова книга, залишок готівки) (норму ще звіряємо)",
        meta: |m| {
            m.norm(Basis::new("НП(С)БО 9", "п. 16"))
                .also(Basis::new("Положення НБУ № 148", "п. 39"))
                .area("balance")
                .level(Level::L2)
                .outcome(Outcome::Bug)
                .legal_paths(&["opening_balance", "manual_operation"])
                .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_recalculation_leaving_a_negative_balance_is_a_defect")
        },
    }
}

/// `engine.info_written_by_owner`.
pub fn info_written_by_owner() -> WriteApiRule {
    WriteApiRule {
        code: INFO_WRITTEN_BY_OWNER,
        label: "Записи регістру відомостей робить лише модуль, що його веде",
        norm: "Закон № 996-XIV ст. 9 ч. 7 (запобігання несанкціонованому та непомітному виправленню записів у регістрах)",
        // The writer is the module of the RPC method (a direct `set_info`), or of the document
        // type, the calculator or the closing step (a movement set); the API of the core writes the
        // registers of the core (the policy, the rates, the status of Дія Сіті) for any caller.
        meta: |m| {
            m.norm(law_996("ст. 9 ч. 7"))
                .area("document")
                .level(Level::L0)
                .outcome(Outcome::Bug)
                .since(SINCE_W8)
                .legal_paths(&["manual_operation"])
                .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_module_writing_the_information_register_of_another_is_a_defect")
        },
    }
}

/// `engine.movement_register_granted`.
pub fn movement_register_granted() -> WriteApiRule {
    WriteApiRule {
        code: MOVEMENT_REGISTER_GRANTED,
        label: "Документ рухає лише регістри, на які його тип має дозвіл, і пише проводки, лише коли їх оголошує тип",
        norm: "Закон № 996-XIV ст. 9 ч. 7 (запобігання несанкціонованому та непомітному виправленню записів у регістрах)",
        // The grant: the register is in the `related` of the type, either because the owner of the
        // type declared it in `moves` (its own registers and those of the core) or because the
        // module of the register granted it (`document_moves`). An entry is allowed if the type
        // moves a register or declared `writes_entries` (so `movements` NONE is truthful). This
        // applies only to the source `primary`.
        meta: |m| {
            m.norm(law_996("ст. 9 ч. 7"))
                .area("document")
                .level(Level::L1)
                .outcome(Outcome::Bug)
                .since("0.13.2")
                .legal_paths(&["manual_operation"])
                .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_document_moving_a_register_its_type_may_not_move_is_a_defect")
        },
    }
}

/// `engine.explanation_matches_document`: it is a defect of the program when a trace from the
/// recalculation of `doc.save` has a result that differs from the number of the document at its
/// address. Under `ExplainPolicy::Record` (the build of `ledgerd`) the trace is not stored and the
/// save goes on (a warning, not a block). The tests and the runner of the cases fail the save
/// (`ExplainPolicy::Fail`).
pub fn explanation_matches_document() -> WriteApiRule {
    WriteApiRule {
        code: crate::platform::explain::EXPLANATION_RULE,
        label: "Пояснення розрахунку дає те саме число, що й документ",
        norm: "Закон № 996-XIV ст. 9 ч. 1 (первинний документ і розрахунок, що підтверджує операцію, перевірити формулювання)",
        meta: |m| {
            m.norm(Basis::new("Закон № 996-XIV", "ст. 9 ч. 1 (норму ще звіряємо)"))
                .area("document")
                .level(Level::L2)
                .outcome(Outcome::Warn)
                .since("0.11.0")
                .violation_test("engine/crates/engine/tests/it/explain.rs::a_trace_that_disagrees_with_the_document_is_a_defect")
        },
    }
}

/// `engine.document_lines_equal_totals`.
pub struct DocumentLinesEqualTotals;

/// Code of [`DocumentLinesEqualTotals`].
pub const DOCUMENT_LINES_EQUAL_TOTALS: &str = "engine.document_lines_equal_totals";

impl Invariant for DocumentLinesEqualTotals {
    fn code(&self) -> &str {
        DOCUMENT_LINES_EQUAL_TOTALS
    }

    fn label(&self) -> &str {
        "Підсумки документа дорівнюють сумам його рядків"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 2 (первинний документ містить обсяг господарської операції); ст. 9 ч. 3 (правильність перенесення даних первинних документів до регістрів)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2, `Cm·Bug`: before every save, the recalculation of the document (`DocumentType::fill`)
    /// computes its totals from its lines, so a posted document whose stored total differs from the
    /// sum of its lines is a defect of the program, not of the data.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(law_996("ст. 9 ч. 2"))
            .also(law_996("ст. 9 ч. 3"))
            .area("document")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE_W8)
            .cost(Cost::PerRecorder)
            .legal_paths(&["manual_operation"])
            .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::a_document_whose_total_is_not_the_sum_of_its_lines_is_a_defect")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        use crate::fields::Fields;
        let Some(meta) = ctx.read.app().document_meta(&doc.doc_type) else {
            return Ok(());
        };
        if meta.line_totals.is_empty() {
            return Ok(());
        }
        let Some(document) = ctx.read.document_opt(&doc.id)? else {
            return Ok(());
        };
        for t in &meta.line_totals {
            let mut lines = kernel::Decimal::ZERO;
            for row in document.rows(&t.table) {
                // saturate: an empty amount cell of a row adds nothing to the sum of the lines
                lines += row.opt_decimal(&t.column)?.unwrap_or_default();
            }
            // saturate: an absent total is compared as 0, so a document with lines and without the total is reported, not skipped
            let total = document.totals.opt_decimal(&t.key)?.unwrap_or_default();
            if total == lines {
                continue;
            }
            let label = meta
                .totals
                .iter()
                .find(|m| m.key == t.key)
                .map_or_else(|| t.key.clone(), |m| m.label.clone());
            let table = meta
                .tables
                .iter()
                .find(|m| m.name == t.table)
                .map_or_else(|| t.table.clone(), |m| m.label.clone());
            out.push(
                Finding::new(format!(
                    "Підсумок «{label}» документа ({total}) не дорівнює сумі рядків таблиці «{table}» ({lines})"
                ))
                .document(doc.id)
                .key(json!({"total": t.key}))
                .magnitude((total - lines).abs())
                .details(json!({"total": t.key, "table": t.table, "column": t.column,
                    "document": total, "lines": lines, "difference": total - lines})),
            );
        }
        Ok(())
    }
}

/// `engine.cost_columns_equal_entries` (Т12 `DocTotalsMirror` of the cost columns).
pub struct CostColumnsEqualEntries;

/// Code of [`CostColumnsEqualEntries`].
pub const COST_COLUMNS_EQUAL_ENTRIES: &str = "engine.cost_columns_equal_entries";

impl Invariant for CostColumnsEqualEntries {
    fn code(&self) -> &str {
        COST_COLUMNS_EQUAL_ENTRIES
    }

    fn label(&self) -> &str {
        "Колонка собівартості проведеного документа дорівнює проводкам розрахунку собівартості"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 2 (первинний документ містить обсяг господарської операції); ст. 9 ч. 3 (правильність перенесення даних первинних документів до регістрів)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// L2, `In·Bug`: a posted document shows the cost of its entries row by row
    /// (`platform::document::cost_columns`), so an entry of the calculator outside the rows of
    /// the cost table, or a costing request numbered to a row of another item or quantity, is
    /// a defect of the program: the document would show a cost the books do not have.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(law_996("ст. 9 ч. 2"))
            .also(law_996("ст. 9 ч. 3"))
            .area("document")
            .level(Level::L2)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.22.0")
            .cost(Cost::PerRecorder)
            .violation_test(
                "engine/crates/engine/tests/it/cost_columns.rs::an_entry_of_the_source_outside_the_rows_is_a_defect",
            )
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        use crate::fields::Fields;
        use crate::platform::document::cost_columns::row_of_line;
        let Some(meta) = ctx.read.app().document_meta(&doc.doc_type) else {
            return Ok(());
        };
        let Some(cost) = meta.cost_columns.iter().find(|c| c.rest_of.is_none()) else {
            return Ok(());
        };
        let Some(stored) = ctx.read.stored_document_opt(&doc.id)? else {
            return Ok(());
        };
        let Some(posted) = ctx.read.posted_totals(&stored)? else {
            return Ok(());
        };
        let table = meta
            .tables
            .iter()
            .find(|t| t.name == cost.table)
            .map_or_else(|| cost.table.clone(), |t| t.label.clone());
        // The column shows every entry of the source: none is at the header or past the rows.
        let entries: kernel::Amount = doc
            .entries
            .iter()
            .filter(|e| e.source == cost.source)
            .map(|e| e.entry.amount)
            .sum();
        let column = posted
            .columns
            .iter()
            .find(|c| c.column.rest_of.is_none())
            .map(|c| c.total.amount())
            // saturate: a type whose cost columns are all rests compares nothing (App::build refuses it)
            .unwrap_or_default();
        if column != entries {
            out.push(
                Finding::new(format!(
                    "Сума колонки собівартості таблиці «{table}» ({column}) не дорівнює проводкам розрахунку собівартості документа ({entries}): частина проводок не належить жодному рядку"
                ))
                .document(doc.id)
                .key(json!({"table": cost.table, "check": "entries"}))
                .magnitude((entries - column).decimal().abs())
                .details(json!({"table": cost.table, "column": cost.column,
                    "source": cost.source, "document": column, "entries": entries,
                    "difference": entries - column})),
            );
        }
        // Costing requests are numbered to their rows: each has the item of its row, and they cover
        // the quantity of the row in parts.
        let requests = ctx.read.recorder_costing_requests(&doc.id)?;
        if requests.is_empty() {
            return Ok(());
        }
        let rows = stored.rows(&cost.table);
        let mut qty = vec![kernel::Qty::ZERO; rows.len()];
        for r in &requests {
            let line = r.request.line_no;
            let item = row_of_line(rows.len(), line)
                .and_then(|i| rows.get(i).map(|row| (i, row)))
                .map(|(i, row)| -> Result<_> { Ok((i, row.get_id("item")?)) })
                .transpose()?;
            match item {
                Some((i, Some(it))) if it == r.request.item => {
                    if let Some(q) = qty.get_mut(i) {
                        *q += r.request.qty;
                    }
                }
                Some((i, _)) => out.push(
                    Finding::new(format!(
                        "Запит собівартості рядка {line} належить рядку {} таблиці «{table}» іншої номенклатури",
                        i + 1
                    ))
                    .document(doc.id)
                    .key(json!({"table": cost.table, "line": line}))
                    .details(json!({"table": cost.table, "line": line, "row": i + 1})),
                ),
                None => out.push(
                    Finding::new(format!(
                        "Запит собівартості рядка {line} не належить жодному рядку таблиці «{table}»"
                    ))
                    .document(doc.id)
                    .key(json!({"table": cost.table, "line": line}))
                    .details(json!({"table": cost.table, "line": line})),
                ),
            }
        }
        for (i, row) in rows.iter().enumerate() {
            // saturate: a blank quantity of a stored row is zero
            let want = row.opt_qty("qty")?.unwrap_or_default();
            // saturate: a row no request names has issued nothing
            let got = qty.get(i).copied().unwrap_or_default();
            // In a column of valued rows, a row that the posting valued another way (a cost entered
            // by hand) asks the calculator for nothing.
            let valued_otherwise =
                cost.rows == crate::meta::CostRows::Valued && got == kernel::Qty::ZERO;
            if want != got && !valued_otherwise {
                out.push(
                    Finding::new(format!(
                        "Рядок {} таблиці «{table}»: кількість {want}, а запити собівартості — {got}",
                        i + 1
                    ))
                    .document(doc.id)
                    .key(json!({"table": cost.table, "row": i + 1}))
                    .details(json!({"table": cost.table, "row": i + 1, "qty": want,
                        "requested": got})),
                );
            }
        }
        Ok(())
    }
}

/// `engine.moment_unique`.
pub struct MomentUnique;

impl Invariant for MomentUnique {
    fn code(&self) -> &str {
        "engine.moment_unique"
    }

    fn label(&self) -> &str {
        "Момент документа (дата і порядковий номер) унікальний в організації"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 (хронологічне відображення операцій у регістрах) (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Закон № 996-XIV", "ст. 9 ч. 3"))
            .area("document")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_guarantees.rs::two_documents_of_one_moment_are_reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut stmt = ctx.read.conn().prepare_cached(
            "SELECT date, seq, COUNT(*), MIN(id) FROM pri_core_documents
              WHERE org_id = ?1 AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)
              GROUP BY date, seq HAVING COUNT(*) > 1 ORDER BY date, seq",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, area.from, area.to], |r| {
            Ok((
                r.get::<_, chrono::NaiveDate>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, Id>(3)?,
            ))
        })?;
        for row in rows {
            let (date, seq, n, first) = row?;
            out.push(
                Finding::new(format!(
                    "Документи ({n}) мають однаковий момент у хронології: {}, позиція {seq}",
                    kernel::format_date_ua(date)
                ))
                .document(first)
                .at(date)
                .key(json!({"date": date, "seq": seq}))
                .details(json!({"date": date, "seq": seq, "documents": n})),
            );
        }
        Ok(())
    }
}

/// The guarantee rules that the accounting core registers (`core_invariants`), in their order. The
/// engine registers the `<calculator>.incremental_equals_full` rules for every calculator.
pub fn guarantee_rules() -> Vec<Box<dyn Invariant>> {
    let rules: Vec<Box<dyn Invariant>> = vec![
        Box::new(LedgerJournalIntact),
        Box::new(DerivedMatchesFull),
        Box::new(derived_write_scope()),
        Box::new(step_writes_outcome()),
        Box::new(calculator_reads_no_today()),
        Box::new(derived_balance_not_negative()),
        Box::new(MomentUnique),
        Box::new(info_written_by_owner()),
        Box::new(movement_register_granted()),
        Box::new(DocumentLinesEqualTotals),
        Box::new(CostColumnsEqualEntries),
        Box::new(explanation_matches_document()),
        // the typed bodies
        Box::new(crate::platform::typed::bodies::BodyMatchesStructure),
        Box::new(crate::platform::typed::bodies::DraftBodyMatchesStructure),
        Box::new(super::unregistered_types::DocumentTypeRegistered),
    ];
    rules
        .into_iter()
        // The rules of the analytics R format.
        .chain(crate::platform::analytics::rules::analytics_rules())
        .collect()
}
