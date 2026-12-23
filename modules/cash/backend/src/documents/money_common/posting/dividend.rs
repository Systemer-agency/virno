//! «Виплата дивідендів» (`DIVIDEND_PAYMENT`): Дт 671 (the participant) Кт 311 / 301, the item
//! «Витрачання на сплату дивідендів» (НП(С)БО 1, дод. 3, рядок 3355), not more than is left to
//! pay to the participant before the document ([`crate::documents::money_common::dividends`]).

use engine::prelude::*;
use engine::typed::TypedRow;

use super::{Input, Plan, cash_flow};
use crate::documents::money_common::dividends::{DIVIDENDS_ACCOUNT, due, excess_message};
use crate::documents::money_common::shared::{AMOUNT, MoneyShared};

/// The dividends paid to the participant of the document. `at` is the bound at which the sum left
/// to pay is read (the moment of the document during posting).
pub(super) fn payment(i: &Input<'_>, at: MomentBound, plan: &mut Plan) -> Result<()> {
    let (ctx, doc, op, total) = (i.ctx, i.doc, i.op, i.total);
    let participant = doc.header.read_req(MoneyShared::F.counterparty)?;
    let left = due(ctx, &doc.org, participant, at)?;
    if let Some(text) = excess_message(ctx, participant, total.uah(), left)? {
        return Err(Error::field(AMOUNT, text));
    }
    plan.leg(
        DIVIDENDS_ACCOUNT,
        vec![participant.to_string()],
        total,
        cash_flow(ctx, doc, op.cash_flow())?,
        op.label(),
    );
    Ok(())
}
