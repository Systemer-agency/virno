//! «Особа документа»: one declaration for every field of a document or a card that names a person
//! of the organization responsible for an operation or signing a form (the master who hands over
//! the products, the storekeeper who accepts them, the head of a shop, the person who approves an
//! order or an act). It is a reference to the employee record of the organization
//! (`Ref<Employee>`), never a text «посада, ПІБ». The cashier of a cash desk and the person who
//! checked the military registration may be the entrepreneur himself (a ФОП without staff is not
//! his own employee), so they are a reference to the natural person (`Ref<Person>`) who works in
//! the organization or is its entrepreneur ([`PERSON_OF_ORG_ON`], [`person_signatory`]).
//!
//! **Why a reference.** The type of a stored field does not change after the launch: a text would
//! stay a text forever, and the forms would keep guessing the position and the initials from its
//! wording. The record gives the name from the person card and the position on the date of the
//! document (Закон № 996-XIV ст. 9 ч. 2: the positions and the surnames of the persons responsible
//! for the operation). The forms read them through [`super::signatory`]: «Власне ім'я ПРІЗВИЩЕ»
//! under a signature, and a form set by a normative act by its own caption.
//!
//! **Who may be one.** The employees working in the organization on the date (`@employedOn ← date`,
//! [`EMPLOYED_ON`]: the personnel records of the payroll module, otherwise the dates of the card).
//! A document rejects anyone else at the posting, and a draft warns ([`signer`], strict). A card
//! only warns ([`signer_of_card`], soft), because the card outlives the employment of the person it
//! names, as with the materially responsible person of a warehouse ([`super::mvo_of_card`]). If the
//! build has no personnel records, the condition is inactive (`CorePredicate`).
//!
//! A person outside the organization (the driver of a carrier in a consignment note) is a reference
//! to the person card ([`Person`]); [`person_name`] reads that person's name.

use std::collections::HashSet;

use kernel::PersonName;

use super::EMPLOYED_ON;
use super::employee::EmployeeData;
use super::person::{Person, PersonData};
use crate::accounting::catalogs::{OrgKind, OrganizationData};
use crate::catalog::{CatalogFilter, CatalogItem};
use crate::choice::{ChoiceHolds, ChoicePredicate};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::kinds::Employee;
use crate::meta::{ChoiceContextKey, ChoiceParam, FieldMeta, PartyMeta};
use crate::platform::api::interactive::PAGE_MAX;
use crate::posting::BoundedReads;
use crate::typed::{FieldSet, Ref, TypedRow};

/// The field hint on a document, unless the form provides its own.
const SIGNER_HINT: &str =
    "Працівник організації, який працює на дату документа; друк бере ім'я й посаду з його картки";

/// The field hint on a card, unless the form provides its own.
const SIGNER_OF_CARD_HINT: &str =
    "Працівник організації; друк бере ім'я й посаду з його картки на дату документа";

/// Declares a person field of a **document** (`meta = engine::people::signer`): the employees
/// working in the organization on the date of the document. The condition is strict: the posting
/// rejects anyone else, and a draft is written with a warning.
pub fn signer(f: FieldMeta) -> FieldMeta {
    // An additional party of the document without a settlement role (every reference to a person
    // declares its party).
    let party = PartyMeta {
        extra: true,
        ..PartyMeta::default()
    };
    with_hint(f, SIGNER_HINT).party(party).choice(
        EMPLOYED_ON
            .by_context(ChoiceContextKey::Date)
            .message("{field}: «{value}» не працює в організації на дату документа"),
    )
}

/// Declares a person field of a **card** (`meta = engine::people::signer_of_card`): the employees
/// working today. The condition is soft: a dismissed person stays, with a notice, until the card
/// names someone else.
pub fn signer_of_card(f: FieldMeta) -> FieldMeta {
    with_hint(f, SIGNER_OF_CARD_HINT).choice(
        EMPLOYED_ON
            .by_context(ChoiceContextKey::Date)
            .soft()
            .message("{field}: «{value}» зараз не працює в організації"),
    )
}

/// Sets the field hint to `hint`, unless the form provides its own.
fn with_hint(f: FieldMeta, hint: &str) -> FieldMeta {
    if f.hint.as_deref().is_some_and(|h| !h.trim().is_empty()) {
        f
    } else {
        f.hint(hint)
    }
}

/// The name on the person card `person`; `None` if the card is gone or names nobody (a dangling
/// reference is printed blank).
pub fn person_name(ctx: &dyn BoundedReads, person: Ref<Person>) -> Result<Option<PersonName>> {
    let Some(item) = ctx.catalog_item_opt(&person.id())? else {
        return Ok(None);
    };
    if item.catalog_type != super::PERSON {
        return Ok(None);
    }
    let d = item.data_draft::<PersonData>().strict()?;
    // saturate: a part of the name not entered (no middle name) is an empty part
    let part = |v: Option<String>| v.unwrap_or_default();
    let name = PersonName::new(
        &part(d.last_name),
        &part(d.first_name),
        &part(d.middle_name),
    );
    Ok(Some(if name.is_empty() {
        // A card without the parts of the name: its full name.
        crate::accounting::catalogs::person_name_of_full(&item.name)
    } else {
        name
    })
    .filter(|n| !n.is_empty()))
}

/// Whether the employee record works in its organization on `on`, by the condition of the field
/// ([`EMPLOYED_ON`], the personnel records); `None` if the build has no personnel records (the
/// condition is inactive there).
pub fn employed_on(
    ctx: &ReadCtx<'_>,
    employee: Ref<Employee>,
    on: kernel::Date,
) -> Result<Option<bool>> {
    let app = ctx.app();
    let Some(p) = app.choice_predicate(EMPLOYED_ON.code) else {
        return Ok(None);
    };
    let Some(item) = ctx.catalog_item_opt(&employee.id())? else {
        return Ok(Some(false));
    };
    let Some(org) = item.org else {
        return Ok(Some(false));
    };
    let arg = serde_json::Value::String(on.format("%Y-%m-%d").to_string());
    let q = ChoiceHolds {
        org: &org,
        arg: &arg,
        on: Some(on),
        id: &employee.id(),
    };
    app.holds_choice_predicate(p, ctx, &q).map(Some)
}

/// Picks the person for a document the program creates itself (the demo, the samples of the forms)
/// on `on`: the first of `preferred` that works on that date, otherwise the first employee record
/// of `org` by name that does; `None` if nobody works then. If the build has no personnel records,
/// every record counts as working.
pub fn working_signer(
    ctx: &ReadCtx<'_>,
    org: &kernel::Id,
    preferred: &[kernel::Id],
    on: kernel::Date,
) -> Result<Option<Ref<Employee>>> {
    let all: Vec<kernel::Id> = super::employees(ctx, Some(org))?
        .into_iter()
        .map(|e| e.id)
        .collect();
    for id in preferred.iter().chain(all.iter()) {
        let r = Ref::new(*id);
        // If the build has no personnel records (`None`), every record counts as working.
        if employed_on(ctx, r, on)? != Some(false) {
            return Ok(Some(r));
        }
    }
    Ok(None)
}

// =============================================================================================
// A person of an operation who may be the entrepreneur himself
// =============================================================================================

/// `@personOfOrgOn ← date`: the natural persons who may be a person of an operation of the
/// organization on the date. These are persons with an employee record working in it then
/// ([`EMPLOYED_ON`]; if the build has no personnel records, every record counts) and, for an
/// organization of kind ФОП, the entrepreneur himself ([`entrepreneur_person`]): a ФОП without
/// staff keeps the cash desk and the military registration of his hired workers himself, and he is
/// not his own employee. The core provides the predicate (both the cash desk and the military
/// registration of payroll name it).
pub const PERSON_OF_ORG_ON: ChoicePredicate = ChoicePredicate {
    code: "personOfOrgOn",
    target: super::PERSON,
    label: "Працює в організації на дату або є підприємцем",
    eval: person_of_org_on,
    holds: person_of_org_on_holds,
};

/// The field hint for a person who may be the entrepreneur, unless the form provides its own.
const PERSON_SIGNER_HINT: &str = "Фізична особа — працівник організації на дату документа, а у ФОП — і сам підприємець (картка фізичної особи з його РНОКПП); друк бере ім'я з картки, посаду — з кадрів на дату";

/// Declares a person field of a **document** for someone who may be the entrepreneur himself
/// (`meta = engine::people::person_signer`; the person who checked the military registration):
/// [`PERSON_OF_ORG_ON`] on the date of the document. The condition is strict: the posting rejects
/// anyone else, and a draft is written with a warning.
pub fn person_signer(f: FieldMeta) -> FieldMeta {
    let party = PartyMeta {
        extra: true,
        ..PartyMeta::default()
    };
    with_hint(f, PERSON_SIGNER_HINT)
        .party(party)
        .choice(person_of_org_on_param().message(
            "{field}: «{value}» не працює в організації на дату документа і не є підприємцем організації",
        ))
}

/// Declares a person field of a **card** for someone who may be the entrepreneur himself
/// (`meta = engine::people::person_signer_of_card`; the cashier of a cash desk). The condition is
/// soft: a dismissed person stays, with a notice, until the card names someone else.
pub fn person_signer_of_card(f: FieldMeta) -> FieldMeta {
    with_hint(f, PERSON_SIGNER_HINT).choice(
        person_of_org_on_param().soft().message(
            "{field}: «{value}» зараз не працює в організації і не є підприємцем організації",
        ),
    )
}

fn person_of_org_on_param() -> ChoiceParam {
    ChoiceParam::context(
        &format!("@{}", PERSON_OF_ORG_ON.code),
        ChoiceContextKey::Date,
    )
}

/// The person card of the entrepreneur of `org`, an organization of kind ФОП: the card of a natural
/// person whose РНОКПП is the code of the organization, not marked for deletion (a ФОП is
/// identified by his РНОКПП, ПКУ п. 70.12; the person card has the rule of one card per РНОКПП).
/// `None` for a legal entity, for an organization without a code, or if there is no such card yet.
pub fn entrepreneur_person(
    ctx: &dyn BoundedReads,
    org: &kernel::Id,
) -> Result<Option<Ref<Person>>> {
    let Some(item) = ctx.catalog_item_opt(org)? else {
        return Ok(None);
    };
    if OrgKind::of(&item)? != OrgKind::Fop {
        return Ok(None);
    }
    // A ФОП without a code yet has no entrepreneur card to find. Only the code is read, so damage
    // in another field of the card is not judged here; otherwise the check of a person field at
    // posting, reading the whole card, would reject it over, for example, its КАТОТТГ code.
    let Some(code) = item.data.read(OrganizationData::F.edrpou)? else {
        return Ok(None);
    };
    let code = code.trim();
    if code.is_empty() {
        return Ok(None);
    }
    // The search of the person cards covers their РНОКПП; the exact match is picked below.
    let filter = CatalogFilter {
        catalog_type: super::PERSON.to_string(),
        search: Some(code.to_string()),
        limit: Some(PAGE_MAX),
        ..CatalogFilter::default()
    };
    let (cards, _) = ctx.catalog_page(&filter)?;
    for c in cards {
        if !c.deletion_mark
            && c.data.read(PersonData::F.rnokpp)?.as_deref().map(str::trim) == Some(code)
        {
            return Ok(Some(Ref::new(c.id)));
        }
    }
    Ok(None)
}

/// The employee records of the person `person` in the organization `org` (not marked for deletion,
/// not groups), found by the `person` key of the record, as a bounded page.
fn records_of(
    ctx: &dyn BoundedReads,
    org: &kernel::Id,
    person: Ref<Person>,
) -> Result<Vec<CatalogItem>> {
    let f = <EmployeeData as FieldSet>::F;
    let mut filter = CatalogFilter {
        catalog_type: super::EMPLOYEE.to_string(),
        org: Some(*org),
        is_group: Some(false),
        limit: Some(PAGE_MAX),
        ..CatalogFilter::default()
    };
    filter.data_in.insert(
        f.person.name().to_string(),
        vec![serde_json::Value::String(person.id().to_string())],
    );
    let (items, _) = ctx.catalog_page(&filter)?;
    Ok(items.into_iter().filter(|e| !e.deletion_mark).collect())
}

/// The date of the predicate: its argument, otherwise the date of the form.
fn arg_date(arg: &serde_json::Value, on: Option<kernel::Date>) -> Option<kernel::Date> {
    // saturate: a date argument that does not parse counts as not given, so the date of the form
    // applies
    arg.as_str().and_then(|s| kernel::parse_date(s).ok()).or(on)
}

fn person_of_org_on(
    ctx: &ReadCtx<'_>,
    org: &kernel::Id,
    arg: &serde_json::Value,
    on: Option<kernel::Date>,
) -> Result<HashSet<kernel::Id>> {
    let app = ctx.app();
    let date = arg_date(arg, on);
    let working = match (app.choice_predicate(EMPLOYED_ON.code), date) {
        (Some(p), Some(d)) => {
            let arg = serde_json::Value::String(d.format("%Y-%m-%d").to_string());
            Some(app.eval_choice_predicate(p, ctx, org, &arg, Some(d))?)
        }
        // Without the personnel records (or a date), every record counts as working.
        _ => None,
    };
    let mut out = HashSet::new();
    for e in super::employees(ctx, Some(org))? {
        if working.as_ref().is_some_and(|w| !w.contains(&e.id)) {
            continue;
        }
        if let Some(p) = e.data_draft::<EmployeeData>().strict()?.person
            && is_person_card(ctx, p)?
        {
            out.insert(p.id());
        }
    }
    if let Some(p) = entrepreneur_person(ctx, org)? {
        out.insert(p.id());
    }
    Ok(out)
}

/// Evaluates [`PERSON_OF_ORG_ON`] for one person: reads the person card, the organization card and
/// the person's records in it by their key (bounded reads).
fn person_of_org_on_holds(ctx: &dyn crate::InteractiveReads, q: &ChoiceHolds<'_>) -> Result<bool> {
    let ChoiceHolds { org, arg, on, id } = *q;
    let person = Ref::<Person>::new(*id);
    if !is_person_card(ctx, person)? {
        return Ok(false);
    }
    if entrepreneur_person(ctx, org)? == Some(person) {
        return Ok(true);
    }
    let date = arg_date(arg, on);
    let app = ctx.app();
    for e in records_of(ctx, org, person)? {
        let works = match (app.choice_predicate(EMPLOYED_ON.code), date) {
            (Some(p), Some(d)) => {
                let arg = serde_json::Value::String(d.format("%Y-%m-%d").to_string());
                let q = ChoiceHolds {
                    org,
                    arg: &arg,
                    on: Some(d),
                    id: &e.id,
                };
                app.holds_choice_predicate(p, ctx, &q)?
            }
            // Without the personnel records (or a date), every record counts as working.
            _ => true,
        };
        if works {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether `person` is a person card not marked for deletion.
fn is_person_card(ctx: &dyn BoundedReads, person: Ref<Person>) -> Result<bool> {
    Ok(ctx
        .catalog_item_opt(&person.id())?
        .is_some_and(|c| c.catalog_type == super::PERSON && !c.deletion_mark && !c.is_group))
}

/// The signatory for the person `person` of an operation of the organization `org` on `on`: the
/// name from the person card and the position from the person's employee record in the organization
/// on that date (the personnel records, otherwise the card; [`super::signatory`]), otherwise, for
/// the entrepreneur of a ФОП, «Фізична особа — підприємець» (the label of [`OrgKind::Fop`]); `None`
/// if no person is named or the card is gone (printed blank).
pub fn person_signatory(
    ctx: &dyn BoundedReads,
    org: &kernel::Id,
    person: Option<Ref<Person>>,
    on: kernel::Date,
) -> Result<Option<super::Signatory>> {
    let Some(person) = person else {
        return Ok(None);
    };
    let Some(name) = person_name(ctx, person)? else {
        return Ok(None);
    };
    let mut position = String::new();
    for e in records_of(ctx, org, person)? {
        if let Some(s) = super::signatory(ctx, Ref::new(e.id), on)?
            && !s.position.trim().is_empty()
        {
            position = s.position;
            break;
        }
    }
    if position.is_empty() && entrepreneur_person(ctx, org)? == Some(person) {
        position = OrgKind::Fop.label().to_string();
    }
    Ok(Some(super::Signatory { name, position }))
}

/// The person card of the employee record `employee` (`None` if the record is gone or names no
/// person card).
pub fn person_of_record(
    ctx: &dyn BoundedReads,
    employee: Ref<Employee>,
) -> Result<Option<Ref<Person>>> {
    match ctx
        .catalog_item_opt(&employee.id())?
        .filter(|e| e.catalog_type == super::EMPLOYEE)
    {
        Some(e) => Ok(e.data_draft::<EmployeeData>().strict()?.person),
        None => Ok(None),
    }
}

/// Picks, for a document the program creates itself (the demo, the samples of the forms), the
/// person of an operation on `on` who may be the entrepreneur ([`PERSON_OF_ORG_ON`]): the
/// entrepreneur of a ФОП if he has a person card, otherwise the person of [`working_signer`];
/// `None` if there is nobody.
pub fn working_person_signer(
    ctx: &ReadCtx<'_>,
    org: &kernel::Id,
    preferred: &[kernel::Id],
    on: kernel::Date,
) -> Result<Option<Ref<Person>>> {
    if let Some(p) = entrepreneur_person(ctx, org)? {
        return Ok(Some(p));
    }
    match working_signer(ctx, org, preferred, on)? {
        Some(e) => person_of_record(ctx, e),
        None => Ok(None),
    }
}
