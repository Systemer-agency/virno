//! `template.act_responsible_on_date` (template Т11 `NormPresent`): the storage place of an act has
//! its materially responsible person on the date of the act. That person signs the act for the
//! custodian, and the positions, names and signatures of the persons responsible for the operation
//! are mandatory details of a primary document (Закон № 996-XIV ст. 9 ч. 2). It is a warning at the
//! commit: the act is posted, and the print form leaves the custodian's line blank.
//!
//! The rule's owner defines what it demands ([`Demands::Document`]: the place of the act on its
//! date) and also what «defined» means ([`Presence::Custom`]: the card of the place names an
//! employee hired by that date). The same template can check a legal norm or a rate on a date
//! ([`Presence::Norm`]).

use engine::invariants::{Absent, CheckCtx, Demand, Demands, NormPresent, Presence};
use engine::prelude::*;
use engine::{Basis, Cost, Gate, Level, Outcome, RecorderData, RuleMeta};

use super::SINCE;
use engine::people::EmployeeData;
use engine::typed::TypedRow;

use crate::documents::template_operation::{OperationHeader, TEMPLATE_OPERATION};
use crate::model::MODULE;
use crate::model::catalogs::TemplateItemData;
use crate::registers::TEMPLATE_BALANCE;

/// Code of the rule.
pub const CODE: &str = "template.act_responsible_on_date";

/// The place of an act on its date.
fn place_of_act(ctx: &CheckCtx<'_>, doc: &RecorderData) -> Result<Vec<Demand>> {
    if doc.doc_type != TEMPLATE_OPERATION {
        return Ok(Vec::new());
    }
    let Some(d) = ctx.read.document_opt(&doc.id)? else {
        return Ok(Vec::new());
    };
    let Some(place) = d.header.read(OperationHeader::F.place)?.map(|r| r.id()) else {
        return Ok(Vec::new());
    };
    let field = OperationHeader::F.place.name();
    Ok(vec![
        Demand::new(place.to_string(), d.date)
            .label(ctx.name(&place.to_string()))
            .key(json!({field: place}))
            .details(json!({field: place, "date": d.date})),
    ])
}

/// Returns `None` if the place names an employee hired by the date (or its card is gone, so there
/// is nothing to judge). The demand is the one [`place_of_act`] made: its subject is the id of the
/// place, so any other text is a defect, not «no place».
fn responsible(ctx: &ReadCtx<'_>, d: &Demand) -> Result<Option<String>> {
    let id = Id::parse(&d.what)
        .map_err(|_| Error::internal(format!("{CODE}: the place `{}` of a demand", d.what)))?;
    let Some(place) = ctx.catalog_item_opt(&id)? else {
        return Ok(None);
    };
    let Some(person) = place
        .data
        .read(TemplateItemData::F.responsible)?
        .map(|r| r.id())
    else {
        return Ok(Some(
            "не вказано матеріально відповідальну особу — акт не матиме підпису зберігача".into(),
        ));
    };
    let Some(card) = ctx.catalog_item_opt(&person)? else {
        return Ok(Some("матеріально відповідальну особу не знайдено".into()));
    };
    // The core's base card, read through its typed field.
    Ok(match card.data.read(EmployeeData::F.hire_date)? {
        Some(hired) if hired > d.at => Some(format!(
            "матеріально відповідальну особу «{}» прийнято на роботу лише {}",
            card.name,
            kernel::format_date_ua(hired)
        )),
        _ => None,
    })
}

fn message(a: &Absent<'_>) -> String {
    format!(
        "Акт від {}, місце зберігання «{}»: {}",
        kernel::format_date_ua(a.demand.at),
        a.demand.label,
        a.why
    )
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 2", 2026, 4, 1))
        .area(MODULE)
        .level(Level::L2)
        .gate(Gate::Commit)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        // The acts move the register: the index runs the rule for them only.
        .registers(&[TEMPLATE_BALANCE])
        .legal_paths(&[TEMPLATE_OPERATION])
}

/// The rule declaration (see the module documentation).
pub const RULE: NormPresent = NormPresent::new(
    CODE,
    "Місце зберігання акта має матеріально відповідальну особу на дату акта",
    "Закон № 996-XIV ст. 9 ч. 2 (посади й прізвища осіб, відповідальних за господарську операцію, — обов'язкові реквізити)",
    Demands::Document(place_of_act),
    Presence::Custom(responsible),
)
.message(message)
.cause("У картці місця зберігання не вказано матеріально відповідальну особу (або її прийнято на роботу пізніше за дату акта)")
.fix("Вкажіть матеріально відповідальну особу в картці місця зберігання і роздрукуйте акт знову")
.meta(meta);
