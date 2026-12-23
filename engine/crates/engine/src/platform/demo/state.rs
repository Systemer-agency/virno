//! The saved session of a volume seeding: what `demo.extend` needs to continue a database month by
//! month, namely the plan, the cursor, the story months and what the parts share (roles, values,
//! taxes due, months kept open). The parts are pure functions of the session and the database, so
//! nothing else is saved. The application crate keeps it in its table (`sys_demo_sessions` of
//! `mod-demo`); this is its serde form.

use std::collections::{BTreeMap, BTreeSet};

use kernel::{Id, Period};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::plan::{Cursor, SeedPlan, StoryMonths};
use super::{Demo, GEN_VERSION, TaxDue};
use crate::app::{Optional, Point};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;

/// The saved sessions of the volume seedings (`Optional`, a platform extension point). The module
/// of the demo data keeps them in its table and reads them for the server (to continue a volume
/// database, for its demo image), which names neither the module nor its table.
/// [`crate::App::port`] returns `None` when the build has no demo data.
#[engine_macros::scoped]
pub trait DemoSessions: Send + Sync {
    /// The session of the first seeded organization in the database (by organization); `None` if
    /// the database was not seeded with a volume.
    fn first(&self, ctx: &ReadCtx<'_>) -> Result<Option<DemoState>>;

    /// The template of that session (`demo_trade`, …). A module that brings the data of an upgraded
    /// demo database up to date reads it to give the database what a new database of the template
    /// gets from its parts. `None` if the database was not seeded with a volume.
    fn template(&self, ctx: &ReadCtx<'_>) -> Result<Option<String>>;
}

// surface: the point DemoSessions — the saved sessions of the volume seedings (`Optional`, a
// platform extension point)
impl Point for dyn DemoSessions {
    type Item = dyn DemoSessions;
    type Arity = Optional;
    const NAME: &'static str = "demo_sessions";

    // The contributor runs on behalf of its own module (the guard of the module tables).
    fn scoped(
        item: std::sync::Arc<dyn DemoSessions>,
        scope: crate::platform::acting::ModuleScope,
    ) -> std::sync::Arc<dyn DemoSessions> {
        std::sync::Arc::new(scope.wrap(item))
    }
}

impl<T: DemoSessions + 'static> crate::platform::app::Accepts<T> for dyn DemoSessions {
    fn item(value: T) -> std::sync::Arc<dyn DemoSessions> {
        std::sync::Arc::new(value)
    }
}

/// A volume seeding session as it is saved between calls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DemoState {
    /// The generator version that seeded the database (`demo.extend` rejects any other).
    pub gen_version: u32,
    pub plan: SeedPlan,
    pub cursor: Cursor,
    pub story: StoryMonths,
    pub refs: BTreeMap<String, Id>,
    pub values: BTreeMap<String, Value>,
    pub dues: Vec<TaxDue>,
    pub kept_open: BTreeSet<Period>,
}

impl<'c, 'a> Demo<'c, 'a> {
    /// The session to save after a call.
    pub fn state(&self) -> DemoState {
        DemoState {
            gen_version: GEN_VERSION,
            plan: self.plan,
            cursor: self.cursor,
            story: self.story,
            refs: self.refs.clone(),
            values: self.values.clone(),
            dues: self.dues.clone(),
            kept_open: self.kept_open.clone(),
        }
    }

    /// The session of a saved seeding of `template` (its organization `org`), to continue it.
    pub fn restore(
        ctx: &'c mut WriteCtx<'a>,
        template: &'static str,
        org: Id,
        state: DemoState,
    ) -> Self {
        let mut demo = Demo::with_plan(ctx, template, org, state.plan, state.story);
        demo.cursor = state.cursor;
        demo.refs = state.refs;
        demo.values = state.values;
        // A session saved before the hand-over keys were typed.
        let renamed = demo.ctx.read().app().demo_former_keys();
        super::handover::carry_renamed(&mut demo.values, &renamed);
        demo.dues = state.dues;
        demo.kept_open = state.kept_open;
        demo
    }
}
