//! The transformation on the ledger write path: a layer above the platform (the accounting core)
//! may write an entry as rows other than the writer built. This serves the expenses by element of
//! class 8 (Інструкція № 291, клас 8): under the «класи 8 і 9» scheme of the accounting policy a
//! module keeps posting «Дт 92 Кт 661», and the core writes «Дт 811 Кт 661» with the function
//! account 92 as the origin of the entry ([`super::gl::GlEntry::origin`]); the closing writes it
//! off to 92. The modules stay untouched.
//!
//! The hook gets the entry after the writer's checks ([`WriteCtx::insert_gl_entry`]: the chart and
//! the limits of a calculator or a closing step), so the limits apply to what the writer built; the
//! rows it returns are checked against the chart again. `None` means the entry is written as is.
//! The first hook that returns rows wins.
//!
//! The mechanism is internal to the engine (`pub(crate)`): a hook rewrites the entries of every
//! module, so only the accounting core registers one.

use std::sync::Arc;

use crate::app::AppBuilder;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::gl::GlEntry;
use crate::platform::ledger::registers::Recorder;

/// What the hook knows about a write.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EntryWrite<'a> {
    pub(crate) recorder: &'a Recorder,
    /// The writer is a closing step (the source is the code of a registered step).
    pub(crate) closing_step: bool,
    /// The chart the entry was checked against.
    pub(crate) chart: &'a Chart,
}

/// A transformation of the write path: the rows the entry is written as, or `None`.
pub(crate) type EntryTransformFn = Arc<
    dyn Fn(&ReadCtx<'_>, &EntryWrite<'_>, &GlEntry) -> Result<Option<Vec<GlEntry>>> + Send + Sync,
>;

/// The registered transformations (an extension slot of the application).
#[derive(Default)]
pub(crate) struct EntryTransforms(pub(crate) Vec<EntryTransformFn>);

/// Registration of a transformation of the write path (`app.entry_transform(…)`).
pub(crate) trait EntryTransformExt {
    fn entry_transform<F>(&mut self, transform: F) -> &mut Self
    where
        F: Fn(&ReadCtx<'_>, &EntryWrite<'_>, &GlEntry) -> Result<Option<Vec<GlEntry>>>
            + Send
            + Sync
            + 'static;
}

impl EntryTransformExt for AppBuilder {
    fn entry_transform<F>(&mut self, transform: F) -> &mut Self
    where
        F: Fn(&ReadCtx<'_>, &EntryWrite<'_>, &GlEntry) -> Result<Option<Vec<GlEntry>>>
            + Send
            + Sync
            + 'static,
    {
        self.slot_mut::<EntryTransforms>()
            .0
            .push(Arc::new(transform));
        self
    }
}

/// The rows an entry is written as; `None` writes it as is.
pub(crate) fn transform_entry(
    tx: &WriteCtx<'_>,
    recorder: &Recorder,
    source: &str,
    e: &GlEntry,
    chart: &Chart,
) -> Result<Option<Vec<GlEntry>>> {
    let app = tx.app();
    let Some(transforms) = app.slot::<EntryTransforms>() else {
        return Ok(None);
    };
    if transforms.0.is_empty() {
        return Ok(None);
    }
    let write = EntryWrite {
        recorder,
        closing_step: app.closing_steps().iter().any(|s| s.code() == source),
        chart,
    };
    let read = tx.read();
    for t in &transforms.0 {
        if let Some(rows) = t(&read, &write, e)? {
            return Ok(Some(rows));
        }
    }
    Ok(None)
}
