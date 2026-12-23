//! «Оплатити до» (`dueDate`) of a document with a contract: blank means the document date plus the
//! payment days of the contract (`paymentDays`), and the print forms
//! ([`crate::print::common::due_date`]), the settlements and the limitation period read it that
//! way. The form shows that date under the blank field ([`due_date_state`]), so the accountant sees
//! what the program will use. The contract sets the term of the obligation: ЦК України ст. 530.

use engine::field_states::FieldState;
use engine::prelude::*;
use engine::typed::TypedRow;

/// The header field of the payment term.
pub const DUE_DATE: &str = "dueDate";

/// The date and the days by the contract of `doc`: the document date plus `paymentDays`; `None`
/// without a contract or a term.
pub fn contract_due_date(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<(chrono::NaiveDate, i64)>> {
    let Some(contract) = doc.header.read(super::TradeHeader::F.contract)? else {
        return Ok(None);
    };
    let days = ctx
        .catalog_item(&contract.id())?
        .data
        .read(engine::core_catalogs::ContractData::F.payment_days)?
        // saturate: a contract without a term of payment has no due date (zero days)
        .unwrap_or(0);
    Ok((days > 0).then(|| (doc.date + chrono::Duration::days(days), days)))
}

/// The state of a blank «Оплатити до»: its hint is the date by the contract («За договором — до
/// 03.12.2026 (строк оплати 30 дн.)»). Nothing if a date is typed in the field or there is no term.
pub fn due_date_state(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<(String, FieldState)>> {
    if doc.header.get_date(DUE_DATE)?.is_some() {
        return Ok(Vec::new());
    }
    let Some((date, days)) = contract_due_date(ctx, doc)? else {
        return Ok(Vec::new());
    };
    Ok(vec![(
        DUE_DATE.to_string(),
        FieldState::default().with_hint(format!(
            "За договором — до {} (строк оплати {days} дн.)",
            kernel::format_date_ua(date)
        )),
    )])
}
