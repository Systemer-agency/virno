//! The warning of a «Взаємозалік заборгованостей» with a nonresident that settles a debt for an
//! export of goods: from 06.09.2022 the bank does not end the currency supervision of the limit
//! term on the documents of an offset of mutual claims (п. 14-6 Постанови НБУ № 18, the switch
//! `trade.fx_offset_keeps_supervision`). The offset still posts, because it is lawful (ЦКУ
//! ст. 601), but for the bank the part it settles stays unpaid, and the term and the penalty run on
//! (the report `trade.fx_settlement_terms`).

use engine::format;
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldSet};

use super::F;
use crate::model::norms::{FX_OFFSET_KEEPS_SUPERVISION, FX_PENALTY_RATE};
use crate::queries::fx_supervision::{FxKind, open_operations};
use crate::rules::TradeNotice;
use engine::notice::Notice;

/// The warning of the offset, if it settles a debt for an export of goods under the supervision.
pub(super) fn warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let h = super::DebtOffsetHeader::read_draft(&doc.header).value;
    let (Some(cp), Some(contract), Some(amount)) = (h.counterparty, h.customer_contract, h.amount)
    else {
        return Ok(out);
    };
    if !FX_OFFSET_KEEPS_SUPERVISION.in_force(ctx, doc.date)?
        || !engine::settlements::accounts::is_nonresident(ctx, &cp.id())?
    {
        return Ok(out);
    }
    if !amount.is_positive() {
        return Ok(out);
    }
    // The exports of the contract before the offset, the oldest first: what is still owed in the
    // books (the unpaid part not yet settled by an offset) is what this offset settles.
    let mut left = amount;
    let mut settled = Amount::ZERO;
    let mut first = None;
    for op in open_operations(
        ctx,
        doc.org,
        MomentBound::Before(doc.moment()),
        Some(AnyDocRef(doc.id)),
    )? {
        if op.kind != FxKind::Export || op.contract != contract.id() {
            continue;
        }
        let owed = op.unpaid - op.offset;
        if !owed.is_positive() || !left.is_positive() {
            continue;
        }
        let take = owed.min(left);
        left -= take;
        settled += take;
        first.get_or_insert(op);
    }
    let Some(op) = first else {
        return Ok(out);
    };
    let violation = crate::domain::fx_term::violation_day(op.deadline);
    let rate = match FX_PENALTY_RATE.on(ctx, violation)? {
        Some(p) => format!(
            ", далі пеня {} % за кожен день (ст. 13 ч. 5 Закону № 2473-VIII)",
            p.value().normalize().to_string().replace('.', ",")
        ),
        None => String::new(),
    };
    out.push(Notice::on(TradeNotice::OffsetKeepsFxSupervision, FieldError::new(
        F.customer_contract.name(),
        format!(
            "{} — нерезидент, а залік погашає борг за експортом товарів за {}. Зарахування зустрічних вимог не завершує валютного нагляду за граничними строками розрахунків (п. 14-6 Постанови НБУ № 18): для банку {} грн лишаються неоплаченими, граничний строк — {}{rate}",
            ctx.repr(&cp.id().to_string())?,
            op.title,
            format::amount(settled),
            format::date(op.deadline),
        ),
    )));
    Ok(out)
}
