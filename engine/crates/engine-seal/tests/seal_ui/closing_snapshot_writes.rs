//! `take` of a closing snapshot (`engine::closing::ClosingSnapshot`) gets a read context: the
//! figures a module keeps with a closed month are read, not written.
use engine::prelude::*;

struct Snapshot;

impl engine::closing::ClosingSnapshot for Snapshot {
    fn code(&self) -> &str {
        "x"
    }

    fn take(&self, tx: &mut WriteCtx<'_>, org: &Id, _period: Period) -> Result<Option<Value>> {
        tx.notify(engine::audit::AuditEntity::Closing, org, "CHANGED");
        Ok(None)
    }

    fn compare(&self, _before: Option<&Value>, _after: Option<&Value>) -> Option<Value> {
        None
    }
}

fn main() {
    let _ = Snapshot;
}
