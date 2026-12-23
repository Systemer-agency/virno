//! `engine.schema_guards_match`: the guard triggers of the database are exactly those that the
//! declarations generate ([`crate::platform::storage::guards`]): a journal that is only added to, a
//! user and a role that are not deleted, a posted document that is not deleted physically, a stored
//! file that does not change. A trigger dropped or changed through `sqlite3` or another program, or
//! one written by hand, is a finding: the static invariants of the data hold only while their
//! guards are in the database. This includes the check that the trigger behind
//! `engine.no_physical_delete` exists.

use kernel::Id;
use serde::Serialize;

use super::links::value;
use super::{REDACTION_996, SINCE};
use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::platform::storage::guards::{self, Mismatch};

/// The code of `engine.schema_guards_match`.
pub const SCHEMA_GUARDS_MATCH: &str = "engine.schema_guards_match";

/// `engine.schema_guards_match`.
pub struct SchemaGuardsMatch;

/// The key of a finding: the trigger.
#[derive(Serialize)]
struct TriggerKey<'a> {
    trigger: &'a str,
}

impl Invariant for SchemaGuardsMatch {
    fn code(&self) -> &str {
        SCHEMA_GUARDS_MATCH
    }

    fn label(&self) -> &str {
        "Захисні тригери бази відповідають оголошенням таблиць"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 7 (запобігання несанкціонованому та непомітному виправленню записів); Положення № 88 п. 4.1 (виправлення — способом сторно, зі збереженням виправленої інформації)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 7", y, m, d))
            .also(Basis::verified("Положення № 88", "п. 4.1", 2023, 3, 9))
            .area("document")
            .level(Level::L0)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_posted_document_cannot_be_deleted")
    }

    /// The schema is shared by the whole database, so it is checked once per check run.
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
        let declared = ctx.read.app().declared_tables();
        for m in guards::mismatches(ctx.read.conn(), &declared)? {
            let name = match &m {
                Mismatch::Missing { name }
                | Mismatch::Changed { name }
                | Mismatch::Extra { name, .. } => name.clone(),
            };
            out.push(
                Finding::new(m.message())
                    .key(value(&TriggerKey { trigger: &name }))
                    .cause("Схему бази змінено поза програмою")
                    .fix("Відновіть базу з копії; захисні тригери будує лише програма"),
            );
        }
        Ok(())
    }
}
