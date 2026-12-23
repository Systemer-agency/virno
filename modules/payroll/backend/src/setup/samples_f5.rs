//! Print samples (`ledgerd print-samples`) for Ф5 and military registration: a disciplinary action,
//! its removal and an incentive order dated December of the demo year, and a business trip, a ТЦК
//! notice about the hire of a sample employee on military registration and a reconciliation with
//! the ТЦК dated January of the next year. The January dates keep the December samples of other
//! forms (the timesheet, the payroll sheets) unchanged. The server runs the builder inside a
//! savepoint that it rolls back. Catalog items get the suffix «(зразок)».

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::accounting::people::EmployeeData;
use engine::accounting::people::person::{Person, PersonData, Sex};
use engine::prelude::*;
use engine::typed::{Body, Kind, Ref, TypedRow};

use super::samples::save;
use crate::hr::documents::business_trip::{
    BUSINESS_TRIP, BusinessTripHeader, BusinessTripTables, TravellerRow, TripKind,
};
use crate::hr::documents::common::TermsFields;
use crate::hr::documents::disciplinary_action::{
    DISCIPLINARY_ACTION, DisciplinaryActionHeader, DisciplinaryKind,
};
use crate::hr::documents::disciplinary_removal::{DISCIPLINARY_REMOVAL, DisciplinaryRemovalHeader};
use crate::hr::documents::hire::HireHeader;
use crate::hr::documents::incentive_order::{
    INCENTIVE_ORDER, IncentiveKind, IncentiveLine, IncentiveTables,
};
use crate::hr::documents::military_reconciliation::{
    MILITARY_RECONCILIATION, MilitaryReconciliationHeader, ReconciliationKind,
};
use crate::hr::documents::tck_notice::{TCK_NOTICE, TckMethod, TckNoticeHeader};
use crate::hr::model::catalogs::employee::{EMPLOYEE, Employee, EmployeeTerms};
use crate::hr::model::catalogs::person::{
    MILITARY, MilitaryCategory, MilitaryRow, PersonHr, StaffKind, VodKind,
};
use crate::hr::model::catalogs::tck::{TCK, TckData, TckKind};
use crate::hr::model::work_rate::WorkRate;
use crate::hr::queries::employment::{Absences, Timeline, doc_types};

/// The document types the builder covers.
pub const TYPES: &[&str] = &[
    BUSINESS_TRIP,
    DISCIPLINARY_ACTION,
    DISCIPLINARY_REMOVAL,
    INCENTIVE_ORDER,
    TCK_NOTICE,
    MILITARY_RECONCILIATION,
];

fn date(year: i32, month: u32, day: u32) -> Result<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, day)
        .ok_or_else(|| Error::internal("зразок: некоректна дата"))
}

/// Builds and posts the sample documents of December of `year`; returns them by type.
pub fn build(ctx: &mut WriteCtx<'_>, org: Id, year: i32) -> Result<BTreeMap<String, Id>> {
    let mut out = BTreeMap::new();
    let first = date(year, 12, 1)?;
    let next = year + 1;
    let (trip_from, trip_to) = (date(next, 1, 13)?, date(next, 1, 15)?);
    let staff: Vec<Employee> = {
        let read = ctx.read();
        let absences = Absences::load(&read, &org, None)?;
        let mut v = Vec::new();
        for e in Employee::list(&read, &org)? {
            if e.employment.is_contractor() {
                continue;
            }
            let tl = Timeline::load(&read, &org, &e)?;
            if tl.employed_throughout(first, trip_to)
                && absences.overlapping(&e.id, trip_from, trip_to).is_empty()
            {
                v.push(e);
            }
        }
        v.sort_by_cached_key(|e| engine::catalog::uk_sort_key(&e.name));
        v
    };
    let Some(first_emp) = staff.first().cloned() else {
        return Err(Error::business(format!(
            "зразок: в організації немає працівників, що працюють з 01.12.{year} до 15.01.{next} без відсутностей 13–15 січня"
        )));
    };
    let second = staff.get(1).cloned().unwrap_or_else(|| first_emp.clone());

    // A business trip 8–10 December.
    let doc = ctx.new_document_on(BUSINESS_TRIP, &org, None, Some(date(next, 1, 9)?))?;
    let (h, t) = (BusinessTripHeader::F, TravellerRow::F);
    let traveller = Body::new()
        .set(t.employee, Ref::new(first_emp.id))
        .set(t.from, trip_from)
        .set(t.to, trip_to)
        .set(t.advance, Amount::from_int(3000));
    let id = save(
        ctx,
        doc,
        Body::new()
            .set(h.trip_kind, TripKind::Domestic)
            .set(h.destination, "Україна, м. Львів".to_string())
            .set(
                h.purpose,
                "Участь у переговорах щодо постачання (зразок)".to_string(),
            ),
        Body::new().table(BusinessTripTables::F.travellers, [traveller]),
    )?;
    out.insert(BUSINESS_TRIP.to_string(), id);

    // Posts a reprimand dated 3 December and its removal on 22 December.
    let doc = ctx.new_document_on(DISCIPLINARY_ACTION, &org, None, Some(date(year, 12, 3)?))?;
    let h = DisciplinaryActionHeader::F;
    let action = save(
        ctx,
        doc,
        Body::new()
            .set(h.employee, Ref::new(second.id))
            .set(h.kind, DisciplinaryKind::Reprimand)
            .set(
                h.violation,
                "Запізнення на роботу на 2 години без поважних причин (зразок)".to_string(),
            )
            .set(h.violation_date, first)
            .set(h.discovery_date, first)
            .set(h.explanation_date, date(year, 12, 2)?)
            .set(h.announced_on, date(year, 12, 3)?),
        Body::new(),
    )?;
    out.insert(DISCIPLINARY_ACTION.to_string(), action);
    let doc = ctx.new_document_on(
        DISCIPLINARY_REMOVAL,
        &org,
        Some(engine::typed::AnyDocRef(action)),
        Some(date(year, 12, 22)?),
    )?;
    let id = save(
        ctx,
        doc,
        Body::new().set(
            DisciplinaryRemovalHeader::F.basis,
            "Клопотання керівника підрозділу (зразок)".to_string(),
        ),
        Body::new(),
    )?;
    out.insert(DISCIPLINARY_REMOVAL.to_string(), id);

    // An incentive after the removal (ч. 3 ст. 151 КЗпП).
    let doc = ctx.new_document_on(INCENTIVE_ORDER, &org, None, Some(date(year, 12, 23)?))?;
    let r = IncentiveLine::F;
    let incentive = |employee: Id, kind: IncentiveKind, reason: &str| {
        Body::new()
            .set(r.employee, Ref::new(employee))
            .set(r.kind, kind)
            .set(r.reason, reason.to_string())
    };
    let id = save(
        ctx,
        doc,
        Body::new(),
        Body::new().table(
            IncentiveTables::F.rows,
            [
                incentive(
                    first_emp.id,
                    IncentiveKind::Gratitude,
                    "за сумлінну працю за підсумками року (зразок)",
                ),
                incentive(
                    second.id,
                    IncentiveKind::Diploma,
                    "за високі показники в роботі (зразок)",
                ),
            ],
        ),
    )?;
    out.insert(INCENTIVE_ORDER.to_string(), id);

    // A sample employee on military registration hired on 1 December, the notice and the
    // reconciliation with the ТЦК.
    let card = Body::new()
        .set(TckData::F.kind, TckKind::Tck)
        .set(TckData::F.region, "м. Київ".to_string());
    let tck = ctx
        .create_catalog_item(
            TCK,
            "",
            "Печерський РТЦК та СП м. Києва (зразок)",
            card.into(),
        )?
        .id;
    let (p, m) = (PersonData::F, MilitaryRow::F);
    let military = Body::new()
        .set(m.from, date(year, 1, 10)?)
        .set(m.category, MilitaryCategory::Liable)
        .set(m.staff_kind, StaffKind::Soldier)
        .set(m.rank, "солдат".to_string())
        .set(m.vos, "100500".to_string())
        .set(m.registry_number, "000000000000 (зразок)".to_string())
        .set(m.vod_kind, VodKind::Electronic)
        .set(m.tck, Ref::new(tck));
    let mut card = Body::new()
        .set(p.last_name, "Зразковий".to_string())
        .set(p.first_name, "Захар".to_string())
        .set(p.middle_name, "Петрович".to_string())
        .set(p.rnokpp, "3000000403".to_string())
        .set(p.birth_date, date(1990, 5, 14)?)
        .set(p.sex, Sex::Male)
        .set(
            PersonHr::F.address_registered,
            "м. Київ, вул. Зразкова, 1 (зразок)".to_string(),
        )
        .into_row();
    // The table «Військовий облік» of the extension: an array in the data of the card.
    card.insert(MILITARY.into(), Value::Array(vec![military.into()]));
    let person = ctx
        .create_catalog_item(
            Person::CODE,
            "",
            "Зразковий Захар Петрович",
            Value::Object(card),
        )?
        .id;
    let position = ctx
        .read()
        .catalog_items(crate::hr::model::catalogs::position::POSITION, None)?
        .into_iter()
        .next()
        .map(|p| p.id);
    let (core, terms) = (EmployeeData::F, EmployeeTerms::F);
    // The salary as written (`catalog.save` keeps the text of a card).
    let salary = Amount::from_int(20_000);
    let card = Body::new()
        .org(org)
        .set(core.person, Ref::new(person))
        .set(core.rnokpp, "3000000403".to_string())
        .set(
            terms.expense,
            engine::analytics::CostAddress::new(
                engine::acc::ADMINISTRATIVE_EXPENSES.account(),
                engine::analytics::Analytics::new(),
            ),
        )
        .text(terms.salary, salary)
        .set_or_null(core.position, position.map(Ref::new));
    let emp = ctx
        .create_catalog_item(EMPLOYEE, "", "Зразковий Захар Петрович", card.into())?
        .id;
    let hired = date(next, 1, 5)?;
    let hire = ctx.new_document_on(doc_types::HIRE, &org, None, Some(hired))?;
    let (h, t) = (HireHeader::F, TermsFields::F);
    save(
        ctx,
        hire,
        Body::new()
            .set(h.employee, Ref::new(emp))
            .set(h.start_date, hired)
            .set(t.salary, salary)
            .set(t.work_rate, WorkRate::FULL)
            .set_or_null(t.position, position.map(Ref::new)),
        Body::new(),
    )?;
    let mut notice = ctx.new_document_on(TCK_NOTICE, &org, None, Some(date(next, 1, 8)?))?;
    let n = TckNoticeHeader::F;
    notice.header.write(n.tck, Ref::new(tck));
    notice.header.write(n.sent_on, date(next, 1, 8)?);
    notice.header.write(n.method, TckMethod::Cabinet);
    crate::hr::documents::tck_notice::fill(&ctx.read(), &mut notice, None, None)?;
    let id = ctx.save_document(notice, true)?.id;
    out.insert(TCK_NOTICE.to_string(), id);

    let mut rec = ctx.new_document_on(
        MILITARY_RECONCILIATION,
        &org,
        None,
        Some(date(next, 1, 15)?),
    )?;
    let r = MilitaryReconciliationHeader::F;
    // The person who checks is the entrepreneur of a ФОП; otherwise, the person of an employee
    // record of the sample who is working on the document's date.
    if let Some(checker) =
        engine::people::working_person_signer(&ctx.read(), &org, &[], date(next, 1, 15)?)?
    {
        rec.header.write(r.checked_by, checker);
    }
    rec.header.write(r.kind, ReconciliationKind::Tck);
    rec.header.write(r.tck, Ref::new(tck));
    rec.header.write(r.stamped_on, date(next, 1, 16)?);
    rec.header
        .write(r.result, "Списки звірено з даними ТЦК (зразок)".to_string());
    rec.header
        .write(r.decision, "Усунути розбіжності до кінця року".to_string());
    crate::hr::documents::military_reconciliation::fill(&ctx.read(), &mut rec)?;
    let id = ctx.save_document(rec, true)?.id;
    out.insert(MILITARY_RECONCILIATION.to_string(), id);
    Ok(out)
}
