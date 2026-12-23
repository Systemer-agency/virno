//! Income from an activity outside the register of single tax payers (the КВЕД of the tax status).
//! Groups 1–2 pay 15 % on it (пп. 2 п. 293.4 ПКУ, the calculator `fop.income`). A 3rd group payer
//! pays its own rate on it but must move to the general system from the first day of the month
//! after the quarter (пп. 7 пп. 298.2.3 ПКУ, LAW). The warning appears on the posted receipt or the
//! manual record of the book.

use engine::kinds::Kved;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use engine::typed::Ref;
use kernel::OnDate;

use crate::domain::calendar;
use crate::model::status::{Group, Timeline};
use crate::queries::income;

/// Warnings for a FOP of the 3rd group on a posted document that wrote income into the book from an
/// activity outside the register: the rate stays the group's, and the transition is mandatory
/// (пп. 7 пп. 298.2.3 ПКУ). The extension
/// `crate::extensions::money_receipts::OutsideRegisterWarning` shows them on money receipts (bank
/// and cash, the `Cap::MoneyReceipt` capabilities), and the manual record of the book shows them
/// through its own type (`IncomeEntryDoc::warnings`).
pub fn outside_register_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<Notice>> {
    let mut w = Vec::new();
    if !doc.is_posted() {
        return Ok(w);
    }
    let mut rows = Vec::new();
    for m in income::own_income_rows(ctx, doc)? {
        if income::signed_income(&m)?.is_positive() {
            rows.push(m);
        }
    }
    if rows.is_empty() {
        return Ok(w);
    }
    if crate::model::status::org_kind(ctx, &doc.org)? == engine::core_catalogs::OrgKind::Legal {
        return Ok(w);
    }
    let t = Timeline::load(ctx, &doc.org)?;
    let Some(status) = t.on(doc.date).map(OnDate::into_value) else {
        return Ok(w);
    };
    if status.group != Some(Group::G3) {
        return Ok(w);
    }
    let mut seen: Vec<Ref<Kved>> = Vec::new();
    for m in &rows {
        let kved = income::record(m)?.kved;
        let Some(k) = kved.filter(|_| status.outside_register(kved)) else {
            continue;
        };
        if seen.contains(&k) {
            continue;
        }
        seen.push(k);
        let code = ctx
            .catalog_item(&k.id())
            .map(|i| i.code)
            // saturate: a blank activity code is shown as blank
            .unwrap_or_default();
        w.push(Notice::new(
            FopNotice::KvedOutsideRegister,
            format!(
                "Вид діяльності {code} не зазначено в реєстрі платників єдиного податку: платник групи 3 сплачує з цього доходу єдиний податок за своєю ставкою (15 % — лише для 1–2 груп, пп. 2 п. 293.4 ПКУ), але з {} зобов'язаний перейти на сплату інших податків і зборів (пп. 7 пп. 298.2.3 ПКУ). Якщо вид діяльності внесено до реєстру, додайте його в документ «Податковий статус»",
                calendar::next_quarter_start(doc.date).format("%d.%m.%Y")
            ),
        )
        .at("kved"));
    }
    Ok(w)
}
