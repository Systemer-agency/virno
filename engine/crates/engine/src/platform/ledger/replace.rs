//! Rewriting only the rows that changed. A document reposted with the same result for most of its
//! rows keeps those rows untouched (registering a tax invoice in the ЄРПН dates a few rows by the
//! day of the registration, and the rest stay as they were: template Т10 «перепроведення з тим
//! самим результатом»). Rewriting a row of a closed period without changing it is no change for
//! `engine.period_lock_movements` either way; here such a row is not deleted and not inserted at
//! all, so the journal of the movements, the monthly totals and the dirty keys of the calculators
//! see only what changed.

use std::collections::BTreeSet;

use crate::ctx::WriteCtx;
use crate::document::MovementSet;
use crate::error::Result;
use crate::platform::ledger::registers::Recorder;
use crate::platform::ledger::source::MovementSource;

/// What [`WriteCtx::replace_changed`] rewrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Replaced {
    /// The lines of the entries deleted, written or rewritten.
    pub entries: Vec<i64>,
    /// The lines of the movements deleted, written or rewritten.
    pub movements: Vec<i64>,
    /// The set had rows that are compared differently (costing requests, information records,
    /// entries with another own source), so everything of the source was replaced.
    pub whole: bool,
}

impl Replaced {
    /// Nothing was rewritten.
    pub fn is_empty(&self) -> bool {
        !self.whole && self.entries.is_empty() && self.movements.is_empty()
    }
}

impl WriteCtx<'_> {
    /// A variant of [`WriteCtx::replace_movements`] that rewrites only the lines whose row differs
    /// from the stored row of `source`, deletes the stored lines that the set no longer has, and
    /// runs the calculators. Lines are matched by line number, numbered as the write numbers them
    /// (the stated number, else 1, 2, … in the order of the set). A set with costing requests,
    /// information records or entries with another own source (`GlEntry::source`) is replaced
    /// whole, as `replace_movements` does.
    #[cfg_attr(
        not(any(test, feature = "test-stubs")),
        expect(
            dead_code,
            reason = "no path of the product rewrites only the changed rows yet (the registration \
                      in the ЄРПН reposts the document whole, `WriteCtx::repost_primary`); the \
                      tests reach it through `engine::testing::raw`"
        )
    )]
    pub(crate) fn replace_changed(
        &mut self,
        recorder: &Recorder,
        source: &MovementSource,
        mut set: MovementSet,
    ) -> Result<Replaced> {
        if !set.costing.is_empty()
            || !set.info.is_empty()
            || set.gl.iter().any(|e| e.source.is_some())
        {
            self.replace_movements(&super::writer::BooksCap::new(), recorder, source, set)?;
            return Ok(Replaced {
                whole: true,
                ..Replaced::default()
            });
        }
        number(set.gl.iter_mut().map(|e| &mut e.line_no));
        number(set.regs.iter_mut().map(|m| &mut m.line_no));
        let mut out = Replaced::default();
        let chart = self.chart()?;
        // The author of a rewritten row is the module of the writer of `source`, as
        // `write_movements` takes it (`writer::author`); a kept row keeps the author that wrote it.
        let author = self.writer_author(&recorder.id, source)?;

        let stored = self.stored_lines("led_core_gl_entries", recorder, source)?;
        let mut kept: BTreeSet<i64> = BTreeSet::new();
        for e in &set.gl {
            kept.insert(e.line_no);
            if self.read().gl_line_unchanged(recorder, source, e)? {
                continue;
            }
            self.delete_gl_entries(&recorder.id, Some(source.as_str()), Some(e.line_no))?;
            self.insert_gl_entry(recorder, source, e, &chart, author)?;
            out.entries.push(e.line_no);
        }
        for line in stored.difference(&kept) {
            self.delete_gl_entries(&recorder.id, Some(source.as_str()), Some(*line))?;
            out.entries.push(*line);
        }

        // A movement line belongs to its register: table rows keep their numbers in every register
        // they move, and the other movements are numbered 1, 2, …, so the same number in two
        // registers is two lines, each compared and rewritten separately.
        let stored = self.stored_register_lines(recorder, source)?;
        let mut kept: BTreeSet<(String, i64)> = BTreeSet::new();
        for m in &set.regs {
            kept.insert((m.register.clone(), m.line_no));
            if self.read().movement_line_unchanged(recorder, source, m)? {
                continue;
            }
            self.delete_register_line(&recorder.id, source, m.line_no, &m.register)?;
            // A movement an extension contributed keeps its module (`insert_movement`).
            self.insert_movement(recorder, source, m, author)?;
            out.movements.push(m.line_no);
        }
        for (register, line) in stored.difference(&kept) {
            self.delete_register_line(&recorder.id, source, *line, register)?;
            out.movements.push(*line);
        }
        out.entries.sort_unstable();
        out.movements.sort_unstable();
        out.movements.dedup();
        self.run_calculators()?;
        Ok(out)
    }

    /// The line numbers of the stored rows of `source` of `recorder` in `table`.
    fn stored_lines(
        &self,
        table: &'static str,
        recorder: &Recorder,
        source: &str,
    ) -> Result<BTreeSet<i64>> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT DISTINCT line_no FROM {table} WHERE recorder_id = ?1 AND source = ?2"
        ))?;
        let rows = stmt.query_map(rusqlite::params![recorder.id, source], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The (register, line number) of the stored movements of `source` of `recorder`.
    fn stored_register_lines(
        &self,
        recorder: &Recorder,
        source: &str,
    ) -> Result<BTreeSet<(String, i64)>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT DISTINCT register, line_no FROM led_core_reg_movements
              WHERE recorder_id = ?1 AND source = ?2",
        )?;
        let rows = stmt.query_map(rusqlite::params![recorder.id, source], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// Numbers the lines as the write does: a stated number stays, the others get 1, 2, … in order.
fn number<'a>(lines: impl Iterator<Item = &'a mut i64>) {
    let mut line = 0;
    for l in lines {
        if *l == 0 {
            line += 1;
            *l = line;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::number;

    #[test]
    fn lines_are_numbered_as_the_write_numbers_them() {
        let mut lines = [0, 7, 0, 0];
        number(lines.iter_mut());
        assert_eq!(lines, [1, 7, 2, 3]);
    }
}
