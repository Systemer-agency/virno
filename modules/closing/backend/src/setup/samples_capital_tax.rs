//! Sample documents of the operation equated to the withdrawal of capital and of the return under
//! it (`print::samples::on_demand`, registered by `super::contributions`). They are drafts made on
//! top of the demo year, because the demo company is not a Дія Сіті resident on the special
//! conditions. Their amounts and dates are sample data, not norms.

use engine::prelude::*;
use engine::typed::{Body, Kind};
use serde::Serialize;

use crate::documents::capital_withdrawal::WithdrawalHeader;
use crate::documents::capital_withdrawal_return::ReturnHeader;
use crate::documents::{CapitalWithdrawal, CapitalWithdrawalReturn};
use crate::queries::capital_tax::{ReturnKind, WithdrawalKind};

/// The params of `doc.save`: the document, a draft.
#[derive(Serialize)]
struct DocSave {
    doc: NewDoc,
    post: bool,
}

/// The document of [`DocSave`].
#[derive(Serialize)]
struct NewDoc {
    #[serde(rename = "type")]
    doc_type: &'static str,
    org: Id,
    date: Date,
    header: Value,
    tables: Value,
}

fn december(year: i32, day: u32) -> Result<Date> {
    Date::from_ymd_opt(year, 12, day).ok_or_else(|| Error::internal("зразок: некоректна дата"))
}

/// A draft of `doc_type` with the header `header` and no table parts.
fn draft(
    ctx: &mut WriteCtx<'_>,
    doc_type: &'static str,
    org: Id,
    date: Date,
    header: Body,
) -> Result<Id> {
    let params = DocSave {
        doc: NewDoc {
            doc_type,
            org,
            date,
            header: header.into(),
            tables: Value::Object(serde_json::Map::new()),
        },
        post: false,
    };
    let saved = ctx.call_method("doc.save", serde_json::to_value(params)?)?;
    print::samples::id_of(&saved)
}

/// The demo company is not a Дія Сіті resident on the special conditions: the operation equated to
/// the withdrawal of capital is a draft (dividends).
pub(super) fn capital_withdrawal(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let f = WithdrawalHeader::F;
    let header = Body::new()
        .set(f.kind, WithdrawalKind::Dividends)
        .text(f.base, Amount::from_int(100_000));
    draft(
        ctx,
        CapitalWithdrawal::CODE,
        org,
        december(year, 15)?,
        header,
    )
}

/// The demo company is not a Дія Сіті resident on the special conditions, so the return of the
/// funds of such an operation is a draft (пп. 137.10.5 ПКУ).
pub(super) fn capital_withdrawal_return(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<Id> {
    let f = ReturnHeader::F;
    let header = Body::new()
        .set(f.return_kind, ReturnKind::FinAid)
        .text(f.amount, Amount::from_int(40_000));
    draft(
        ctx,
        CapitalWithdrawalReturn::CODE,
        org,
        december(year, 20)?,
        header,
    )
}
