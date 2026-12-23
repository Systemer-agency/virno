//! The group of a method in the journal of changes is a
//! value of `AuditKind`. A string is no group: a typo (`Some("user")`) would have made the
//! operation «Інше» and its effect `DATA`.
use engine::prelude::*;
use engine::usecase::{Access, Command, WriteEffect};

/// The group «users» written as a string.
const USERS: engine::audit::AuditKind = "users";

struct Grant;

impl Command for Grant {
    const NAME: &'static str = "shop.grant";
    const DESCRIPTION: &'static str = "Надати";
    const ACCESS: Access = Access::Public;
    const EFFECT: WriteEffect = WriteEffect::Data;
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(USERS);
    type Input = NoInput;
    type Output = ();

    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<()> {
        Ok(())
    }
}

fn main() {
    let _ = Grant;
}
