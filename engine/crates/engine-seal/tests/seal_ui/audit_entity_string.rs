//! The type of the writer holds the value of an open list: the kind of objects in the journal of
//! changes and in the feed of changes is an `EntityKind` of the registry, either the core's
//! `AuditEntity` or a list a module names in its manifest (`Manifest::audit_entities`). A string is
//! not a kind: a typo («statement») would go into the journal unfiltered and into the feed with
//! nobody listening.
use engine::prelude::*;

fn notify(ctx: &mut WriteCtx<'_>) {
    ctx.notify("statements", "1", "CHANGED");
}

fn record(ctx: &mut WriteCtx<'_>) -> Result<()> {
    ctx.audit_entry(engine::AuditEntry {
        action: "CHANGED",
        entity: "statements",
        entity_id: String::new(),
        object_type: String::new(),
        label: String::new(),
        org: None,
        version: None,
        details: Default::default(),
    })
}

fn main() {
    let _ = notify;
    let _ = record;
}
