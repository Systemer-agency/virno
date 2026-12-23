//! HR record seeders: run twice on a database with an organization that has employees, they create
//! `5x40` / `6x40` once and the 30 codes of П-5 once.

use engine::prelude::*;
use mod_payroll::hr::model::catalogs::{time_code as time_codes, work_schedule};

use super::common::{app, employee};

#[test]
fn seeders_are_idempotent() {
    let mut t = app();
    let org = t.org("ТОВ «Сідери»");
    employee(
        &mut t,
        org,
        "Андрієнко Андрій",
        "20000",
        json!({"hireDate": "2025-01-10"}),
    );
    for _ in 0..2 {
        t.write(|ctx| {
            work_schedule::seed_defaults(ctx)?;
            time_codes::seed(ctx)
        });
    }
    let schedules = t.read(|ctx| {
        Ok(ctx
            .catalog_items(work_schedule::WORK_SCHEDULE, Some(&org))?
            .len())
    });
    assert_eq!(schedules, 2);
    let codes = t.read(|ctx| Ok(ctx.catalog_items(time_codes::TIME_CODE, None)?.len()));
    assert_eq!(codes, 30);
}
