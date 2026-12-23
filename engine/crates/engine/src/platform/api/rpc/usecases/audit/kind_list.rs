//! `audit.kind.list {}` returns the journal's groups, entities and actions with their labels (for
//! the client's filters).

use schemars::JsonSchema;
use serde::Serialize;

use crate::audit::kinds::{ACTIONS, AuditKind};
use crate::error::Result;
use crate::usecase::{NoInput, Query};

/// A code with its Ukrainian label.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AuditCodeLabel {
    pub code: &'static str,
    pub label: &'static str,
}

/// An action on an entity of the journal.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AuditActionLabel {
    pub entity: &'static str,
    pub action: &'static str,
    pub label: &'static str,
}

/// The value lists of the journal filters.
#[derive(Debug, Serialize, JsonSchema)]
pub struct AuditKindsOutput {
    /// The groups of operations (`kind`).
    pub kinds: Vec<AuditCodeLabel>,
    /// The kinds of objects (`entity`): the journaled kinds in the app registry, the core's and
    /// those the modules declare ([`crate::App::audit_entities`]); they are the `entity` values of
    /// `audit.operation.list` and `audit.entry.list`.
    pub entities: Vec<AuditCodeLabel>,
    pub actions: Vec<AuditActionLabel>,
}

pub struct AuditKindList;

impl Query for AuditKindList {
    const NAME: &'static str = "audit.kind.list";
    /// The journal groups are only a list of names, so everyone may read them.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Групи операцій, види об'єктів і дії журналу змін з назвами";
    type Speed = crate::usecase::Fast;
    type Input = NoInput;
    type Output = AuditKindsOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        _input: NoInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<AuditKindsOutput> {
        Ok(AuditKindsOutput {
            kinds: AuditKind::ALL
                .iter()
                .map(|k| AuditCodeLabel {
                    code: k.code(),
                    label: k.label(),
                })
                .collect(),
            entities: super::filter_entities(ctx.app())
                .map(|e| AuditCodeLabel {
                    code: e.code(),
                    label: e.label(),
                })
                .collect(),
            actions: ACTIONS
                .iter()
                .filter_map(|&(entity, action, label)| {
                    entity.map(|e| AuditActionLabel {
                        entity: e.code(),
                        action,
                        label,
                    })
                })
                .collect(),
        })
    }
}
