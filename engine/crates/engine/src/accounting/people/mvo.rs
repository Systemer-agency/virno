//! «Матеріально відповідальна особа»: one field type for every document and card that names the
//! person in charge of the valuables. It is a reference to the employee record of the organization
//! (`Ref<Employee>`), never a text, and it is read one way for the signatures of the forms: the
//! name from the person card and the position on the date.
//!
//! **Why the employee record, not the person card.** The record is the natural person in relation
//! to one organization (every record has its person card). It gives the organization (a person of
//! another organization cannot be the МВО of this one), the position on the date (Закон № 996-XIV
//! ст. 9: the positions of the persons who sign a primary document) and the state of the relation,
//! whether a labour contract, a combined job or a gig contract of a Дія Сіті resident
//! (`employmentType` `GIG` of the personnel records: a gig specialist has a record too). The person
//! card belongs to the tenant and has no position or organization.
//!
//! **Who may be one.** The employees working on the date of the document under a labour or a gig
//! contract, not the performers of ЦПХ ([`MVO_ON`], `@mvoOn`, based on the personnel records of the
//! payroll module: the hire and dismissal orders, otherwise the dates of the card). A document
//! rejects anyone else (the invariant «МВО на дату документа — особа в трудових відносинах або з
//! гіг-контрактом», checked at the write). A card (a warehouse, a store) only warns: the card
//! outlives the employment of the person it names, and a dismissed person stays until the card is
//! corrected. If the build has no personnel records, the condition is inactive (`CorePredicate`).
//!
//! **Law.** КЗпП ст. 135¹ (повна матеріальна відповідальність — письмовий договір з працівником);
//! Закон № 1667-IX «Про стимулювання розвитку цифрової економіки в Україні» (гіг-контракт; стаття
//! про матеріальну відповідальність гіг-спеціаліста — unverified); Положення про інвентаризацію
//! (наказ Мінфіну від 02.09.2014 № 879), розд. II п. 9, 18 (розписки й підписи матеріально
//! відповідальних осіб); Закон № 996-XIV ст. 9 (посади й підписи осіб у первинному документі).

use kernel::{Date, PersonName};

use super::employee::EmployeeData;
use super::person::PersonData;
use super::{EMPLOYEE, PERSON};
use crate::accounting::catalogs::person_name_of_full;
use crate::accounting::ports::Staffing;
use crate::choice::CorePredicate;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::kinds::Employee;
use crate::meta::{ChoiceContextKey, FieldMeta, PartyMeta, PartyRole};
use crate::posting::BoundedReads;
use crate::typed::Ref;

/// The label of every field of the materially responsible person. The architecture test of the
/// metadata finds those fields by it (none of them is a text).
pub const MVO_LABEL: &str = "Матеріально відповідальна особа";

/// «Може бути матеріально відповідальною особою на дату» (`@mvoOn ← date`): the employee records
/// working in the organization on the date under a labour contract (a main or a combined job) or a
/// gig contract. A performer of a civil-law contract (ЦПХ) does not qualify: a contract of full
/// material liability is made with an employee (КЗпП ст. 135¹), and a performer of ЦПХ is not in
/// labour relations even if the card gives a «Дата прийняття» (the invariant «особа в трудових
/// відносинах або з гіг-контрактом»). The core declares the predicate over its card; mod-payroll
/// evaluates it from the personnel records and the employment type ([`CorePredicate::provide`]); if
/// that module is not in the build, the condition is not applied.
pub const MVO_ON: CorePredicate = CorePredicate {
    code: "mvoOn",
    target: super::EMPLOYEE,
    label: "Може бути матеріально відповідальною особою на дату",
};

/// The field hint that says who may be chosen.
const MVO_HINT: &str = "Працівник організації, який працює на дату, — за трудовим договором чи гіг-контрактом; друк бере прізвище, ініціали й посаду з його картки";

/// Declares the field of a **document** (`meta = engine::people::mvo`): the employees working on
/// the date of the document. The condition is strict: the write rejects anyone else.
pub fn mvo(f: FieldMeta) -> FieldMeta {
    with_hint(f)
        .party(PartyMeta::of(PartyRole::MATERIALLY_RESPONSIBLE).extra())
        .choice(MVO_ON.by_context(ChoiceContextKey::Date).message(
            "Матеріально відповідальна особа «{value}» не працює в організації на дату документа за трудовим договором чи гіг-контрактом",
        ))
}

/// Declares the field of a **card** (`meta = engine::people::mvo_of_card`): the employees working
/// today. The condition is soft: a dismissed person stays, with a notice, until the card names
/// someone else.
pub fn mvo_of_card(f: FieldMeta) -> FieldMeta {
    with_hint(f).choice(
        MVO_ON
            .by_context(ChoiceContextKey::Date)
            .soft()
            .message("Матеріально відповідальна особа «{value}» зараз не працює в організації за трудовим договором чи гіг-контрактом"),
    )
}

/// Sets the field hint, unless the form provides its own.
fn with_hint(f: FieldMeta) -> FieldMeta {
    if f.hint.as_deref().is_some_and(|h| !h.trim().is_empty()) {
        f
    } else {
        f.hint(MVO_HINT)
    }
}

/// A signatory of a form: the name from the person card and the position on the date.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Signatory {
    /// The name from the person card (from the record if it names no person card).
    pub name: PersonName,
    /// The position on the date (from the personnel records, otherwise from the card of the
    /// record); empty means unknown, and the line is left blank to be filled in by hand.
    pub position: String,
}

impl Signatory {
    /// The name printed under a signature on forms: «Власне ім'я ПРІЗВИЩЕ»
    /// ([`kernel::SignatoryName`]).
    pub fn signature(&self) -> kernel::SignatoryName {
        self.name.signatory()
    }

    /// «Прізвище Ім'я По батькові».
    #[must_use]
    pub fn full(&self) -> String {
        self.name.full()
    }

    /// «Прізвище Ім'я По батькові, посада», for naming a person within a line of text; just the
    /// name if there is no position.
    #[must_use]
    pub fn full_with_position(&self) -> String {
        match (self.full(), self.position.trim()) {
            (name, "") => name,
            (name, position) => format!("{name}, {position}"),
        }
    }
}

/// The signatory for the employee record `employee` on the date `on`: the name from its person card
/// and the position from the personnel records on that date (the port [`Staffing`]), otherwise from
/// the card. `None` if the record is gone (a dangling reference is printed blank).
pub fn signatory(
    ctx: &dyn BoundedReads,
    employee: Ref<Employee>,
    on: Date,
) -> Result<Option<Signatory>> {
    let Some(item) = ctx.catalog_item_opt(&employee.id())? else {
        return Ok(None);
    };
    if item.catalog_type != EMPLOYEE {
        return Ok(None);
    }
    let card = item.data_draft::<EmployeeData>().strict()?;
    let person = match card.person {
        Some(p) => ctx
            .catalog_item_opt(&p.id())?
            .filter(|c| c.catalog_type == PERSON)
            .map(|c| -> Result<PersonName> {
                let d = c.data_draft::<PersonData>().strict()?;
                // saturate: a part of the name not entered (no middle name) is an empty part
                let part = |v: Option<String>| v.unwrap_or_default();
                Ok(PersonName::new(
                    &part(d.last_name),
                    &part(d.first_name),
                    &part(d.middle_name),
                ))
            })
            .transpose()?
            .filter(|n| !n.is_empty()),
        None => None,
    };
    // A record without a person card (an old one) uses its full name without the note in brackets.
    let name = person.unwrap_or_else(|| {
        let full = match item.name.split_once('(') {
            Some((full, _note)) => full,
            None => item.name.as_str(),
        };
        person_name_of_full(full)
    });
    let by_records = match (ctx.port::<dyn Staffing>(), item.org) {
        (Some(staffing), Some(org)) => {
            staffing.position_on(ctx, &org, crate::typed::Ref::new(item.id), on)?
        }
        _ => None,
    };
    let position = match by_records.or(card.position.map(|p| p.id())) {
        Some(p) => ctx.repr(&p.to_string())?,
        None => String::new(),
    };
    Ok(Some(Signatory { name, position }))
}

/// [`signatory`] for an optional reference; `None` if no person is named.
pub fn signatory_of(
    ctx: &dyn BoundedReads,
    employee: Option<Ref<Employee>>,
    on: Date,
) -> Result<Option<Signatory>> {
    match employee {
        Some(e) => signatory(ctx, e, on),
        None => Ok(None),
    }
}

/// The materially responsible person on the card of the warehouse `warehouse`
/// (`warehouse.data.responsible`); `None` if there is no warehouse, no such item or no person on
/// the card.
pub fn warehouse_mvo(
    ctx: &dyn BoundedReads,
    warehouse: Option<Ref<crate::kinds::Warehouse>>,
) -> Result<Option<Ref<Employee>>> {
    let Some(w) = warehouse else {
        return Ok(None);
    };
    let reads = crate::platform::document::posting::reads::reads_of(ctx);
    let Some(item) = reads.catalog_item_opt(&w.id())? else {
        return Ok(None);
    };
    Ok(item
        .data_draft::<crate::accounting::catalogs::WarehouseData>()
        .strict()?
        .responsible)
}

/// Whether the employee record works in its organization on `on`, by the condition of the field
/// ([`MVO_ON`]: the personnel records and the employment type); `None` if the build has no
/// personnel records (the condition is inactive there).
pub fn works_on(ctx: &ReadCtx<'_>, employee: Ref<Employee>, on: Date) -> Result<Option<bool>> {
    holds_on(ctx, &MVO_ON, employee, on)
}

/// Whether the employee record predicate `predicate` (`MVO_ON`, `EMPLOYED_ON`) holds for `employee`
/// on `on`; `None` if no module in the build evaluates it (the condition is inactive).
pub(crate) fn holds_on(
    ctx: &ReadCtx<'_>,
    predicate: &CorePredicate,
    employee: Ref<Employee>,
    on: Date,
) -> Result<Option<bool>> {
    let app = ctx.app();
    let Some(p) = app.choice_predicate(predicate.code) else {
        return Ok(None);
    };
    let Some(item) = ctx.catalog_item_opt(&employee.id())? else {
        return Ok(Some(false));
    };
    let Some(org) = item.org else {
        return Ok(Some(false));
    };
    let arg = serde_json::Value::String(on.format("%Y-%m-%d").to_string());
    let q = crate::choice::ChoiceHolds {
        org: &org,
        arg: &arg,
        on: Some(on),
        id: &employee.id(),
    };
    app.holds_choice_predicate(p, ctx, &q).map(Some)
}

/// Picks the materially responsible person for a document the program creates itself (the demo, the
/// samples of the forms) on `on`: the first of `preferred` that works on that date, otherwise the
/// first employee record of `org` by name that does; `None` if nobody works then. If the build has
/// no personnel records, every record counts as working.
pub fn working_mvo(
    ctx: &ReadCtx<'_>,
    org: &kernel::Id,
    preferred: &[kernel::Id],
    on: Date,
) -> Result<Option<Ref<Employee>>> {
    let all: Vec<kernel::Id> = super::employees(ctx, Some(org))?
        .into_iter()
        .map(|e| e.id)
        .collect();
    for id in preferred.iter().chain(all.iter()) {
        let r = Ref::new(*id);
        // If the build has no personnel records (`None`), every record counts as working.
        if works_on(ctx, r, on)? != Some(false) {
            return Ok(Some(r));
        }
    }
    Ok(None)
}
