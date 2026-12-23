//! The module's sample documents made on demand for the print samples (`ledgerd print-samples`, the
//! server test `every_print_form_prints_on_the_demo_year`, `print::samples::on_demand`). The demo
//! year pays the salary once a month and keeps no timesheet, so the payroll sheet of the first half
//! of a month and the timesheet П-5 would have nothing to print. When their forms are printed, the
//! salary for the first half of December is calculated (`payroll.calculate {firstHalf}`) and
//! December is filed as worked in full by everyone employed. Every call goes through the RPC
//! methods the clients use, and the server runs the builders in a savepoint it rolls back, so the
//! demo database never changes.

use std::collections::BTreeMap;

use engine::prelude::*;
use serde::Serialize;

use crate::hr::documents::time_sheet::{
    TIMESHEET_DOC, TimesheetHeader, TimesheetRow, TimesheetTables,
};
use crate::payroll::documents::interim::ADVANCE_DOC;
use crate::payroll::usecases::{Calculate, EmployeeList};

/// The sample builder for «Нарахування за першу половину місяця».
pub(crate) fn advance() -> ::print::samples::SampleSet {
    ::print::samples::on_demand(&[ADVANCE_DOC], |ctx, org, year| {
        Ok(BTreeMap::from([(ADVANCE_DOC, first_half(ctx, org, year)?)]))
    })
}

/// The sample builder for «Табель обліку використання робочого часу».
pub(crate) fn timesheet() -> ::print::samples::SampleSet {
    ::print::samples::on_demand(&[TIMESHEET_DOC], |ctx, org, year| {
        Ok(BTreeMap::from([(
            TIMESHEET_DOC,
            worked_in_full(ctx, org, year)?,
        )]))
    })
}

fn december(year: i32) -> Result<Period> {
    Period::new(year, 12).map_err(Error::from)
}

/// The params of `payroll.calculate` (it always saves): the first half of the month, posted.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FirstHalf {
    org: Id,
    period: Period,
    first_half: bool,
    post: bool,
}

/// The salary for the first half of December.
fn first_half(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let params = FirstHalf {
        org,
        period: december(year)?,
        first_half: true,
        post: true,
    };
    let doc = ctx.call_method(<Calculate as Command>::NAME, serde_json::to_value(params)?)?;
    ::print::samples::id_of(&doc)
}

/// The params of `payroll.employee.list`.
#[derive(Serialize)]
struct Employees {
    org: Id,
    date: Date,
}

/// The parameters of `doc.recalculate` and `doc.save` (`post` is for the save only).
#[derive(Serialize)]
struct WithDoc<'a> {
    doc: &'a Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    post: Option<bool>,
}

/// A draft December timesheet: its period and a row for every employee.
#[derive(Serialize)]
struct NewTimesheet {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: Date,
    header: Value,
    tables: Value,
}

/// December worked in full by everyone employed on the 31st.
fn worked_in_full(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let period = december(year)?;
    let date = period.last_day();
    let params = Employees { org, date };
    let employees =
        ctx.call_method(<EmployeeList as Query>::NAME, serde_json::to_value(params)?)?;
    let r = TimesheetRow::F;
    let mut rows = Vec::new();
    for e in employees.as_array().into_iter().flatten() {
        if e["employed"] != Value::Bool(true) {
            continue;
        }
        let mut row = Row::new();
        row.insert(r.employee.name().to_string(), e["id"].clone());
        row.insert(r.worked_days.name().to_string(), Value::from(0));
        rows.push(Value::Object(row));
    }
    let mut header = Row::new();
    header.insert(
        TimesheetHeader::F.period.name().to_string(),
        serde_json::to_value(period)?,
    );
    let mut tables = Row::new();
    tables.insert(
        TimesheetTables::F.rows.name().to_string(),
        Value::Array(rows),
    );
    let draft = NewTimesheet {
        doc_type: TIMESHEET_DOC,
        org,
        date,
        header: Value::Object(header),
        tables: Value::Object(tables),
    };
    let draft = serde_json::to_value(draft)?;
    let mut d = ctx.call_method(
        "doc.recalculate",
        serde_json::to_value(WithDoc {
            doc: &draft,
            post: None,
        })?,
    )?;
    let rows = TimesheetTables::F.rows.name();
    for row in d["tables"][rows].as_array_mut().into_iter().flatten() {
        row[r.worked_days.name()] = row[r.available_days.name()].clone();
    }
    let saved = ctx.call_method(
        "doc.save",
        serde_json::to_value(WithDoc {
            doc: &d,
            post: Some(true),
        })?,
    )?;
    ::print::samples::id_of(&saved)
}
