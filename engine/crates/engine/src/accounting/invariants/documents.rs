//! The documents and their records (queue Я+):
//!
//! * `engine.movement_date_in_operation_period`: the entries and the movements of the registers
//!   with a ledger mirror that a document writes itself are dated by the document (Закон № 996-XIV
//!   ст. 9 ч. 5: своєчасна реєстрація операцій у регістрах у тому звітному періоді, в якому вони
//!   були здійснені). A document type that dates some of its rows by another event of the operation
//!   (the registration of a tax invoice, a bonus for an earlier period) declares itself a legal
//!   operation of the rule (`app.legal_path`). Its rows may then be dated later than the document,
//!   never earlier; the closed period is still guarded by `engine.period_lock_movements`;
//! * `engine.posted_has_movements`: a posted document has records, namely entries, movements,
//!   costing requests or records of information registers. A type that is legally empty sometimes
//!   (a tax invoice with zero VAT, an order without accruals) declares itself a legal operation of
//!   the rule (`may_be_empty`); otherwise an empty posted document is a hint (`Info`);
//! * `engine.no_physical_delete`: a posted document is never removed from the database; a
//!   correction is a red storno or a mark for deletion (Положення № 88 п. 4.1, 4.9, 4.10; Закон
//!   № 996-XIV ст. 9 ч. 7). The guard `pri_core_documents__trg_no_delete_when` (generated) rejects
//!   the deletion of a posted document (L0, a trigger of the core schema), and
//!   `engine.schema_guards_match` reports a database without it. The state rule reports a version
//!   history left without its document.

use kernel::Id;
use serde::Serialize;

use super::links::value;

use super::{REDACTION_996, SINCE_WAVE8};
use crate::codes::CodeEnum;
use crate::error::Result;
use crate::platform::integrity::{
    ANY_ACCOUNT, Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level,
    Outcome, RecorderData, RuleMeta,
};

/// The code of `engine.movement_date_in_operation_period`.
pub const MOVEMENT_DATE_IN_OPERATION_PERIOD: &str = "engine.movement_date_in_operation_period";
/// The code of `engine.posted_has_movements`.
pub const POSTED_HAS_MOVEMENTS: &str = "engine.posted_has_movements";
/// The code of `engine.no_physical_delete`.
pub const NO_PHYSICAL_DELETE: &str = "engine.no_physical_delete";

/// The source of the rows that a document's own posting writes.
const PRIMARY: &str = "primary";

/// Whether the rule `code` names `doc_type` among its legal operations (the core's and those
/// the modules declared, `app.legal_path`).
fn declared(ctx: &CheckCtx<'_>, code: &str, doc_type: &str) -> bool {
    let registry = ctx.read.app().rule_registry();
    registry
        .position(code)
        .is_some_and(|i| registry.meta(i).legal_paths.iter().any(|d| d == doc_type))
}

fn doc_label(ctx: &CheckCtx<'_>, doc_type: &str) -> String {
    ctx.read
        .app()
        .document_meta(doc_type)
        .map_or_else(|| doc_type.to_string(), |m| m.label.clone())
}

/// `engine.movement_date_in_operation_period`.
pub struct MovementDateInOperationPeriod;

impl Invariant for MovementDateInOperationPeriod {
    fn code(&self) -> &str {
        MOVEMENT_DATE_IN_OPERATION_PERIOD
    }

    fn label(&self) -> &str {
        "Проводки й рухи регістрів-дзеркал документа датовані датою документа"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 5 (своєчасна реєстрація операцій у регістрах у тому звітному періоді, в якому вони здійснені)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 5", y, m, d))
            .area("document")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Warn)
            .since(SINCE_WAVE8)
            .cost(Cost::PerRecorder)
            .accounts(&[ANY_ACCOUNT])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // A type that dates some rows by a later event of the operation declares it
        // (`app.legal_path`): its rows may be dated later than the document, never earlier.
        let later_allowed = declared(ctx, self.code(), &doc.doc_type);
        let shifted = |date: chrono::NaiveDate| {
            if later_allowed {
                date < doc.date
            } else {
                date != doc.date
            }
        };
        let mirrors: Vec<&str> = ctx
            .read
            .app()
            .mirrors()
            .iter()
            .map(|m| m.register)
            .collect();
        let mut dates: std::collections::BTreeMap<chrono::NaiveDate, usize> = Default::default();
        for e in doc.entries.iter().filter(|e| e.source == PRIMARY) {
            if shifted(e.moment.date) {
                *dates.entry(e.moment.date).or_default() += 1;
            }
        }
        for m in doc
            .movements
            .iter()
            .filter(|m| m.source == PRIMARY && mirrors.contains(&m.register.as_str()))
        {
            if shifted(m.moment.date) {
                *dates.entry(m.moment.date).or_default() += 1;
            }
        }
        for (date, rows) in dates {
            out.push(
                Finding::new(format!(
                    "Документ «{}» від {} записує {} обліку датою {}",
                    doc_label(ctx, &doc.doc_type),
                    kernel::format_date_ua(doc.date),
                    kernel::words::counted(rows, ["рядок", "рядки", "рядків"]),
                    kernel::format_date_ua(date)
                ))
                .key(value(&DateKey { date }))
                .magnitude(kernel::count::len_i64(rows).into())
                .details(value(&DateFigures {
                    doc_type: &doc.doc_type,
                    document_date: doc.date,
                    date,
                    rows,
                }))
                .cause("Операцію реєструють у регістрах у тому періоді, в якому її здійснено — датою первинного документа")
                .fix("Перевірте дату документа: інша дата операції — окремий документ цією датою"),
            );
        }
        Ok(())
    }
}

/// Whether a posted document of the type may legally have no records (`may_be_empty`): either the
/// type moves no register (a source document of a calculation, such as a vacation, a sick leave or
/// a deduction order, or a declaration or a schedule), or the type is a legal operation of the rule
/// (the month closing, whose steps may write nothing; modules declare theirs with
/// `app.legal_path`).
fn may_be_empty(ctx: &CheckCtx<'_>, doc_type: &str) -> bool {
    if declared(ctx, POSTED_HAS_MOVEMENTS, doc_type) {
        return true;
    }
    ctx.read.app().document_meta(doc_type).is_none_or(|m| {
        !m.related
            .iter()
            .any(|r| r.kind == crate::platform::meta::RelatedKind::Register)
    })
}

/// `engine.posted_has_movements`.
pub struct PostedHasMovements;

impl Invariant for PostedHasMovements {
    fn code(&self) -> &str {
        POSTED_HAS_MOVEMENTS
    }

    fn label(&self) -> &str {
        "Проведений документ має записи обліку"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 1 (первинний документ — підстава запису в обліку); правило програми: проведений документ без записів — підказка"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 1", y, m, d))
            .area("document")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Info)
            .since(SINCE_WAVE8)
            .cost(Cost::PerOrgPeriod)
            // A month closing whose steps wrote nothing (a month without operations).
            .legal_paths(&[crate::accounting::closing::MONTH_CLOSING])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut stmt = ctx.read.conn().prepare_cached(
            "SELECT d.id, d.type FROM pri_core_documents d
              WHERE d.org_id = ?1 AND d.status = ?4
                AND (?2 IS NULL OR d.date >= ?2) AND (?3 IS NULL OR d.date <= ?3)
                AND NOT EXISTS (SELECT 1 FROM led_core_gl_entries g WHERE g.recorder_id = d.id)
                AND NOT EXISTS (SELECT 1 FROM led_core_reg_movements m WHERE m.recorder_id = d.id)
                AND NOT EXISTS (SELECT 1 FROM led_core_costing_requests c WHERE c.recorder_id = d.id)
                AND NOT EXISTS (SELECT 1 FROM pri_core_info_records i WHERE i.recorder_id = d.id)
              ORDER BY d.date, d.seq, d.id",
        )?;
        let rows = stmt.query_map(
            rusqlite::params![org, area.from, area.to, crate::DocStatus::Posted.sql()],
            |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?)),
        )?;
        for row in rows {
            let (id, doc_type) = row?;
            if may_be_empty(ctx, &doc_type) {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "Документ «{}» проведено, але він не має записів обліку",
                    doc_label(ctx, &doc_type)
                ))
                .document(id)
                .details(value(&TypeFigures {
                    doc_type: &doc_type,
                }))
                .cause("Проведений документ не змінив жодного рахунку, регістру чи відомості")
                .fix("Перевірте, чи заповнено суми й рядки документа"),
            );
        }
        Ok(())
    }
}

/// `engine.no_physical_delete`.
pub struct NoPhysicalDelete;

impl Invariant for NoPhysicalDelete {
    fn code(&self) -> &str {
        NO_PHYSICAL_DELETE
    }

    fn label(&self) -> &str {
        "Проведений документ не видаляється з бази фізично"
    }

    fn norm(&self) -> &str {
        "Положення № 88 п. 4.1, 4.9, 4.10 (виправлення — способом сторно або додатковою бухгалтерською довідкою, зі збереженням виправленої інформації); Закон № 996-XIV ст. 9 ч. 7"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Положення № 88", "п. 4.1, 4.9, 4.10", 2023, 3, 9))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 7", y, m, d))
            .area("document")
            .level(Level::L0)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE_WAVE8)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_posted_document_cannot_be_deleted")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        _org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // The documents belong to the whole database, so they are checked once per check run.
        if !ctx.first_time(self.code()) {
            return Ok(());
        }
        let conn = ctx.read.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT v.doc_id, MAX(v.version), COUNT(*) FROM pri_core_document_versions v
              WHERE NOT EXISTS (SELECT 1 FROM pri_core_documents d WHERE d.id = v.doc_id)
              GROUP BY v.doc_id ORDER BY v.doc_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (doc, last, versions) = row?;
            out.push(
                Finding::new(format!(
                    "Документ видалено з бази фізично: лишилася історія його версій ({versions}, остання — {last})"
                ))
                .key(value(&DeletedKey { doc: &doc }))
                .details(value(&DeletedFigures {
                    doc: &doc,
                    last_version: last,
                    versions,
                })),
            );
        }
        Ok(())
    }
}

/// The key of `engine.movement_date_in_operation_period`.
#[derive(Serialize)]
struct DateKey<D: Serialize> {
    date: D,
}

/// The details of an `engine.movement_date_in_operation_period` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DateFigures<'a, D: Serialize, R: Serialize> {
    doc_type: &'a str,
    document_date: chrono::NaiveDate,
    date: D,
    rows: R,
}

/// The details of an `engine.posted_has_movements` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TypeFigures<'a> {
    doc_type: &'a str,
}

/// The key of a physically deleted document.
#[derive(Serialize)]
struct DeletedKey<'a> {
    doc: &'a str,
}

/// The details of a physically deleted document.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DeletedFigures<'a> {
    doc: &'a str,
    last_version: i64,
    versions: i64,
}
