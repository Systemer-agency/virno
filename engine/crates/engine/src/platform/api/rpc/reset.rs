//! `system.reset`: recreates the database and, if asked, seeds the demo data, as one unit.

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use std::panic::{AssertUnwindSafe, catch_unwind};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::dates::check_dates;
use super::usecases;
use crate::app::App;
use crate::ctx::Change;
use crate::error::{Error, Result};
use crate::platform::api::access::key::Static;

impl App {
    /// A template other than `demo_trade` must be listed as available by the demo module
    /// (`demo.template.list`: `[{code, available}]` or `{templates: […]}`), because the `demo.seed`
    /// of a module that does not know templates would silently seed the trading company instead.
    fn check_demo_template(&self, conn: &mut Connection, template: &str) -> Result<()> {
        let refuse = || {
            Err(Error::business(format!(
                "Шаблон демо-даних «{template}» недоступний: модуль демо-даних його не пропонує"
            )))
        };
        let Some((_, templates)) = self.demo_methods() else {
            return refuse();
        };
        if self.rpc_method(templates).is_none() {
            return refuse();
        }
        let (listed, _) = self.call(conn, templates, json!({}))?;
        let list = match &listed {
            Value::Array(a) => a.clone(),
            other @ (Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            // saturate: a reset without templates restores none
            | Value::Object(_)) => other["templates"].as_array().cloned().unwrap_or_default(),
        };
        if list
            .iter()
            .any(|t| t["code"] == template && t["available"] != false)
        {
            Ok(())
        } else {
            refuse()
        }
    }

    /// Runs a call planned as [`super::plan::Planned::Reset`] (`system.reset`). Its access is the
    /// static part only (`ADMIN_BASES`), its input checks its params, and the database is recreated
    /// (with the demo data if asked) as one unit under the write lock, without a call transaction
    /// or a handler. The journal operation names the method of the call.
    pub(super) fn system_reset(
        &self,
        conn: &mut Connection,
        passed: Static<'_>,
    ) -> Result<(Value, Vec<Change>)> {
        let actor = passed.actor();
        let method = passed.method().name();
        let params = passed.into_params();
        check_dates(&params, "")?;
        let p = crate::usecase::validate_input::<usecases::system::SystemReset>(self, params)?;
        // saturate: an optional parameter; no demo data unless asked
        let seed_demo = p.seed_demo.unwrap_or(false);
        // No year: `demo.seed` picks its default (the last finished year).
        let year = p.year;
        let seed_method = self
            .demo_methods()
            .map(|(seed, _)| seed)
            .filter(|seed| self.rpc_method(seed).is_some());
        if seed_demo && seed_method.is_none() {
            return Err(Error::business("Модуль демо-даних не підключено"));
        }
        // The database is recreated with the packs of the installation.
        if seed_demo && let Some(why) = self.demo_data_refusal() {
            return Err(Error::business(why));
        }
        // Re-initialization and the demo data are one unit, so a failure keeps the old database.
        // `demo_trade` (or no template) uses the original `demo.seed {year}`; another template of
        // the demo module is seeded with `demo.seed {template, year}`.
        let template = p
            .template
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty() && *t != "demo_trade");
        if let Some(t) = template
            && seed_demo
        {
            self.check_demo_template(conn, t)?;
        }
        let mut seed_norms = match template {
            Some(t) => json!({"template": t, "year": year}),
            None => json!({"year": year}),
        };
        // A volume database: this call's volume, cutoff and months are passed to `demo.seed` as
        // they are; with the volume `OFF`, the story is seeded without them.
        let volume = p.volume.map(|v| v.get()).filter(|v| v.is_on());
        if let Some(v) = volume {
            seed_norms["volume"] = json!(v.code());
            if let Some(t) = &p.through {
                seed_norms["through"] = json!(t);
            }
            if let Some(m) = p.months {
                seed_norms["months"] = json!(m);
            }
            if seed_norms["year"].is_null()
                && let Value::Object(o) = &mut seed_norms
            {
                o.remove("year");
            }
        }
        let (summary, seeded) = reset_locked(conn, |conn| {
            self.reset_then(conn, |conn, head| {
                self.write_base_event(conn, actor, method, "RESET", json!({"previousHead": head}))?;
                if let Some(seed) = seed_method.filter(|_| seed_demo) {
                    self.call_as(conn, actor, seed, seed_norms)
                        .map(|(summary, changes)| (Some(summary), changes))
                } else {
                    Ok((None, Vec::new()))
                }
            })
        })?;
        let mut changes = vec![Change::new("SYSTEM", "", "RESET")];
        changes.extend(seeded);
        let mut out = json!({"ok": true});
        if volume.is_some()
            && let Some(summary) = summary
        {
            out["demo"] = summary;
        }
        Ok((out, changes))
    }
}

/// `system.reset` under the database write lock (`BEGIN IMMEDIATE` at the top level, like any
/// writing call), so another connection waits instead of seeing a half-dropped schema or failing to
/// upgrade its read. [`App::reset_then`] drops the tables with foreign keys off, and that pragma is
/// a no-op inside a transaction, so it is turned off before the lock and back on after it
/// (`reset_then` checks the references itself before it releases its savepoint).
fn reset_locked<T>(
    conn: &mut Connection,
    f: impl FnOnce(&mut Connection) -> Result<T>,
) -> Result<T> {
    if !conn.is_autocommit() {
        return f(conn);
    }
    store::set_foreign_keys(conn, false)?;
    // A panic during the reset (rolled back by `with_immediate`) must not leave the connection
    // without foreign keys for every later call.
    let result = catch_unwind(AssertUnwindSafe(|| store::with_immediate(conn, f)));
    let restore = store::set_foreign_keys(conn, true);
    let result = match result {
        Ok(r) => r,
        Err(panic) => std::panic::resume_unwind(panic),
    };
    let value = result?;
    restore?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_of_the_reset_restores_the_foreign_keys_and_ends_the_transaction() {
        let mut conn = store::open_in_memory().unwrap();
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _ = reset_locked(&mut conn, |_| -> Result<()> {
                panic!("збій скиду")
            });
        }));
        assert!(panicked.is_err());
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
        assert!(conn.is_autocommit());
        // And the same after an error.
        let err = reset_locked(&mut conn, |_| -> Result<()> {
            Err(Error::business("ні"))
        });
        assert!(err.is_err());
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
        assert!(conn.is_autocommit());
    }
}
