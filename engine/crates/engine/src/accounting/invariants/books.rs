//! Rules on the books as a whole, checked by `integrity.start`:
//!
//! * `engine.trial_balance_balanced`: the trial balance of an organization balances: the debit
//!   turnovers of the balance accounts equal the credit turnovers, and the balances of the balance
//!   accounts net to zero (наказ № 356 п. 13, 14: правильність записів перевіряють підрахунком
//!   оборотів і сальдо; Закон № 996-XIV ст. 9 ч. 3 абз. 1 — подвійний запис);
//! * `engine.audit_chain_intact`: the SHA-256 chain of the database's operations verifies (Закон
//!   № 996-XIV ст. 9 ч. 7: запобігання непомітному виправленню записів; Положення № 88 п. 6.4:
//!   зберігання, що дає змогу перевірити цілісність);
//! * `engine.document_history_consistent`: every change of a document has a version, so the
//!   document's version is the last one in its history (Положення № 88 п. 4.10: інформація, що
//!   виправляється, зберігається разом із датою і особами).

use kernel::{Amount, Id, MomentBound};
use serde::Serialize;

use super::links::value;

use super::{REDACTION_996, SINCE};
use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// `engine.trial_balance_balanced`.
pub struct TrialBalanceBalanced;

impl Invariant for TrialBalanceBalanced {
    fn code(&self) -> &str {
        "engine.trial_balance_balanced"
    }

    fn label(&self) -> &str {
        "Оборотно-сальдова відомість збалансована"
    }

    fn norm(&self) -> &str {
        "Наказ Мінфіну № 356 п. 13, 14 (дебетові й кредитові обороти та сальдо рівні); Закон № 996-XIV ст. 9 ч. 3 абз. 1 (подвійний запис)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Наказ Мінфіну № 356", "п. 13, 14", 2023, 11, 6))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 1", y, m, d))
            .area("balance")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_one_sided_balance_entry_breaks_the_trial_balance")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // The turnovers of the area and the balances at its end, by the pair of accounts.
        let mut stmt = ctx.read.conn().prepare_cached(
            "SELECT COALESCE(dr_account,''), COALESCE(cr_account,''),
                    SUM(CASE WHEN ?2 IS NULL OR date >= ?2 THEN amount ELSE 0 END), SUM(amount)
               FROM led_core_gl_entries WHERE org_id = ?1 AND (?3 IS NULL OR date <= ?3)
              GROUP BY dr_account, cr_account",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, area.from, area.to], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Amount>(2)?,
                r.get::<_, Amount>(3)?,
            ))
        })?;
        let balance =
            |code: &str| !code.is_empty() && ctx.chart.get(code).is_some_and(|a| !a.off_balance);
        let (mut dr, mut cr, mut net) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        for row in rows {
            let (d, c, turnover, total) = row?;
            if balance(&d) {
                dr += turnover;
                net += total;
            }
            if balance(&c) {
                cr += turnover;
                net -= total;
            }
        }
        if dr != cr || !net.is_zero() {
            // saturate: an area without an end names no date
            let at = area.to.map(kernel::format_date_ua).unwrap_or_default();
            out.push(
                Finding::new(format!(
                    "Оборотно-сальдова відомість не збалансована: дебетові обороти {}, кредитові {}; сальдо балансових рахунків {at} не дорівнює нулю на {}",
                    kernel::format_amount_ua(dr),
                    kernel::format_amount_ua(cr),
                    kernel::format_amount_ua(net),
                ))
                .magnitude((dr - cr).decimal().abs() + net.decimal().abs())
                .details(value(&TrialFigures {
                    debit_turnover: dr,
                    credit_turnover: cr,
                    net_balance: net,
                })),
            );
        }
        Ok(())
    }
}

/// `engine.audit_chain_intact`.
pub struct AuditChainIntact;

/// The number of operations the chain check reads in one portion.
const CHAIN_PORTION: i64 = 5_000;

impl Invariant for AuditChainIntact {
    fn code(&self) -> &str {
        "engine.audit_chain_intact"
    }

    fn label(&self) -> &str {
        "Ланцюг журналу операцій не розірваний"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 7 (запобігання непомітному виправленню записів); Положення № 88 п. 6.4 (зберігання з можливістю перевірити цілісність)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 7", y, m, d))
            .also(Basis::verified("Положення № 88", "п. 6.4", 2023, 3, 9))
            .area("document")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::an_edited_operation_breaks_the_audit_chain")
    }

    /// The database has a single chain, so it is verified once per check run (for the first
    /// organization).
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        _org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if !ctx.first_time(self.code()) {
            return Ok(());
        }
        let mut from = None;
        loop {
            let v = crate::platform::audit::chain::verify(ctx.read.conn(), from, CHAIN_PORTION)?;
            if let Some(b) = v.broken {
                out.push(
                    Finding::new(format!("Журнал операцій: {}", b.message))
                        .key(value(&ChainKey { op: &b.id }))
                        .details(value(&ChainFigures {
                            op: &b.id,
                            at: &b.at,
                            reason: &b.reason,
                        })),
                );
                return Ok(());
            }
            match v.next_from_id {
                Some(next) => from = Some(next),
                None => return Ok(()),
            }
        }
    }
}

/// `engine.document_history_consistent`.
pub struct DocumentHistoryConsistent;

impl Invariant for DocumentHistoryConsistent {
    fn code(&self) -> &str {
        "engine.document_history_consistent"
    }

    fn label(&self) -> &str {
        "Кожна зміна документа має версію"
    }

    fn norm(&self) -> &str {
        "Положення № 88 п. 4.10 (інформація, що виправляється, зберігається з датою і особами, які виправили)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Положення № 88", "п. 4.10", 2023, 3, 9))
            .area("document")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_version_without_its_history_is_reported")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut stmt = ctx.read.conn().prepare_cached(
            "SELECT d.id, d.version, (SELECT MAX(v.version) FROM pri_core_document_versions v WHERE v.doc_id = d.id)
               FROM pri_core_documents d
              WHERE d.org_id = ?1 AND (?2 IS NULL OR d.date >= ?2) AND (?3 IS NULL OR d.date <= ?3)
                AND d.version IS NOT (SELECT MAX(v.version) FROM pri_core_document_versions v WHERE v.doc_id = d.id)
              ORDER BY d.date, d.seq, d.id",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, area.from, area.to], |r| {
            Ok((
                r.get::<_, Id>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<i64>>(2)?,
            ))
        })?;
        for row in rows {
            let (id, version, last) = row?;
            let text = match last {
                Some(l) => format!("версія документа {version}, остання версія в історії {l}"),
                None => format!("версія документа {version}, історії змін немає"),
            };
            out.push(
                Finding::new(format!("Історія документа неповна: {text}"))
                    .document(id)
                    .details(value(&HistoryFigures {
                        version,
                        last_version: last,
                    })),
            );
        }
        Ok(())
    }
}

/// The balances of an organization at the end of an area by account (and by the leading
/// subconto `levels`), for the rules of the balances.
pub(super) fn balances_at(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
    account: &str,
    levels: usize,
) -> Result<Vec<crate::gl::AccBalanceRow>> {
    let at = match area.to {
        Some(d) => MomentBound::end_of_day(d),
        None => MomentBound::end_of_day(
            // saturate: the last day of `MAX_YEAR` is a date; the maximum date otherwise
            kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or(chrono::NaiveDate::MAX),
        ),
    };
    ctx.read.account_balance(
        org,
        &crate::gl::AccountQuery::new(account).by_subconto(levels),
        at,
    )
}

/// The details of an `engine.trial_balance_balanced` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TrialFigures {
    debit_turnover: Amount,
    credit_turnover: Amount,
    net_balance: Amount,
}

/// The key of a break of the audit chain.
#[derive(Serialize)]
struct ChainKey<'a, I: Serialize> {
    op: &'a I,
}

/// The details of a break in the audit chain.
#[derive(Serialize)]
struct ChainFigures<'a, I: Serialize, A: Serialize, R: Serialize> {
    op: &'a I,
    at: &'a A,
    reason: &'a R,
}

/// The details of an `engine.document_history_consistent` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryFigures<V: Serialize, L: Serialize> {
    version: V,
    last_version: L,
}
