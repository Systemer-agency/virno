//! The military registration of the demo employees: a demo company's HR officer keeps it as the law
//! requires of an employer (Порядок військового обліку, постанова КМУ від 30.12.2022 № 1487,
//! п. 34), so «Контроль військового обліку» of a demo database shows no false «Немає облікових
//! даних».
//!
//! - Every person card a demo creates ([`engine::demo::DemoCard`]) gets in its first save a row of
//!   «Військовий облік» from the running day, when the card calls for registration
//!   ([`person_duty`]: a citizen of Ukraine, a man by the card, of the ages): the template staff
//!   and the people of the volume layer, with no second save of the card (each save switches
//!   `query_only`, `demo_volume::invariants`). The data are fictional: a liable private on the
//!   e-ВОД of «Резерв+», one ТЦК per database, a registry number from the database's counter.
//! - Every October the lists are checked against the military documents and reconciled with the ТЦК
//!   ([`reconcile`]: абз. 13 п. 34, at least once a year; п. 46, by 1 December), so the November
//!   closing does not stop on «не проведено звіряння».
//! - Every personnel order for which a notice to the ТЦК is due (hire, dismissal, transfer to
//!   another position; абз. 5, 14 п. 34) is notified on its day ([`notify_tck`]), so the control
//!   does not show the order as overdue.
use chrono::NaiveDate;
use engine::accounting::people::person::Person;
use engine::accounting::people::person::{Citizenship, PersonData, birth_and_sex};
use engine::demo::{Demo, DemoCard, DemoPart};
use engine::prelude::*;
use engine::typed::{Body, FieldSet, Kind, Ref, TypedRow};

use super::save_card_of;
use crate::hr::documents::military_reconciliation::{
    self, MILITARY_RECONCILIATION, MilitaryReconciliationHeader, ReconciliationKind,
};
use crate::hr::documents::tck_notice::{self, T_ROWS, TCK_NOTICE, TckMethod, TckNoticeHeader};
use crate::hr::model::catalogs::person::{
    MILITARY, MilitaryCategory, MilitaryRow, StaffKind, VodKind,
};
use crate::hr::model::catalogs::tck::{TCK, TckData, TckKind};
use crate::hr::queries::military::{MilitaryAges, MilitaryDuty, person_duty, registered_on};

/// The templates with employees: the four staffed ones and the sole proprietor's assistant.
const TEMPLATES: [&str; 5] = [
    "demo_trade",
    "demo_trade_retail",
    "demo_production",
    "demo_it_diia",
    "demo_fop3",
];

/// The role of the database's ТЦК (`Demo::set_ref`).
const TCK_ROLE: &str = "hr.tck";

/// The database's counter of registry numbers (`Demo::put`).
const REGISTRY_NEXT: &str = "hr.military_registry_next";

/// The registration ages as of the running day (`Demo::put`): the norms are read once a day, not
/// for every card.
const AGES_OF_DAY: &str = "hr.military_ages_of_day";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo_card(DemoCard {
        catalog_type: Person::CODE,
        fill: person_card,
    });
    let reconciliation = DemoPart::month(
        "",
        62,
        "Жовтень: звіряння військового обліку з ТЦК",
        reconcile,
    )
    .multi_year();
    for template in TEMPLATES {
        m.demo(DemoPart {
            template,
            ..reconciliation
        });
    }
}

/// Every year on 15 October: the internal check of the lists against the military documents and the
/// reconciliation with the database's ТЦК (the extract stamped «звірено» on that day), if the
/// organization has employees on the registration.
fn reconcile(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.yearly(10) {
        return Ok(());
    }
    let (org, date) = (demo.org, demo.day(15)?);
    if registered_on(&demo.ctx.read(), &org, date)?.is_empty() {
        return Ok(());
    }
    // The person who checks: for a ФОП, the entrepreneur themselves; otherwise the person of an
    // employee record working on that date (the template's accountant first). If there is none,
    // there is no check.
    let preferred: Vec<Id> = demo.find_ref("employee.accountant").into_iter().collect();
    let Some(checker) =
        engine::people::working_person_signer(&demo.ctx.read(), &org, &preferred, date)?
    else {
        return Ok(());
    };
    let tck = tck(demo)?;
    let r = MilitaryReconciliationHeader::F;
    for kind in [ReconciliationKind::Internal, ReconciliationKind::Tck] {
        let mut doc = demo
            .ctx
            .new_document_on(MILITARY_RECONCILIATION, &org, None, Some(date))?;
        doc.header.write(r.kind, kind);
        if kind.with_tck() {
            doc.header.write(r.tck, Ref::new(tck));
            doc.header.write(r.stamped_on, date);
        }
        doc.header.write(r.checked_by, checker);
        doc.header
            .write(r.result, "Розбіжностей не виявлено".to_string());
        military_reconciliation::fill(&demo.ctx.read(), &mut doc)?;
        demo.ctx.save_document(doc, true)?;
    }
    Ok(())
}

/// Adds a «Військовий облік» row from the running day to a person card that a demo creates, when
/// the card calls for registration ([`MilitaryDuty::Missing`]); a card that has rows keeps them.
fn person_card(demo: &mut Demo<'_, '_>, row: &mut Row) -> Result<()> {
    if row.contains_key(MILITARY) {
        return Ok(());
    }
    let on = demo.today_of_run();
    let d = PersonData::read_draft(row).strict()?;
    let (birth, sex) = birth_and_sex(&d, demo.ctx.read().app().today());
    let citizen_ua = d.citizenship != Some(Citizenship::Foreign);
    if person_duty(citizen_ua, sex, birth, || ages_of_day(demo, on), on)? != MilitaryDuty::Missing {
        return Ok(());
    }
    let tck = tck(demo)?;
    // saturate: no counter yet: the first person on the database's registration
    let n = demo.get(REGISTRY_NEXT).and_then(Value::as_u64).unwrap_or(1);
    demo.put(REGISTRY_NEXT, n + 1)?;
    let m = MilitaryRow::F;
    let military = Body::new()
        .set(m.from, on)
        .set(m.category, MilitaryCategory::Liable)
        .set(m.staff_kind, StaffKind::Soldier)
        .set(m.rank, "солдат".to_string())
        .set(m.vos, "100915".to_string())
        .set(m.registry_number, format!("{n:012}"))
        .set(m.vod_kind, VodKind::Electronic)
        .set(m.tck, Ref::new(tck))
        .into_row();
    row.insert(MILITARY.into(), Value::Array(vec![Value::Object(military)]));
    Ok(())
}

/// [`MilitaryAges`] of `on`, read once for the day.
fn ages_of_day(demo: &mut Demo<'_, '_>, on: NaiveDate) -> Result<MilitaryAges> {
    if let Some(cached) = demo.get(AGES_OF_DAY) {
        let (day, ages): (NaiveDate, MilitaryAges) = serde_json::from_value(cached.clone())?;
        if day == on {
            return Ok(ages);
        }
    }
    let ages = MilitaryAges::on(&demo.ctx.read(), on)?;
    demo.put(AGES_OF_DAY, (on, ages))?;
    Ok(ages)
}

/// Sends the notice to the ТЦК for the orders not yet notified, on `date`, the day of the order
/// (the deadline is seven days, абз. 5 п. 34). Does nothing if no order needs one (the pending
/// orders are read once, when the notice is filled).
pub(crate) fn notify_tck(demo: &mut Demo<'_, '_>, date: NaiveDate) -> Result<()> {
    let org = demo.org;
    // The database's ТЦК comes with the first person on the registration: without it nobody is
    // registered and no order needs a notice.
    let Some(tck) = demo.find_ref(TCK_ROLE) else {
        return Ok(());
    };
    let mut notice = demo
        .ctx
        .new_document_on(TCK_NOTICE, &org, None, Some(date))?;
    let n = TckNoticeHeader::F;
    notice.header.write(n.tck, Ref::new(tck));
    notice.header.write(n.sent_on, date);
    notice.header.write(n.method, TckMethod::Cabinet);
    tck_notice::fill(&demo.ctx.read(), &mut notice, None, None)?;
    if notice.rows(T_ROWS).is_empty() {
        return Ok(());
    }
    demo.ctx.save_document(notice, true)?;
    Ok(())
}

/// The database's ТЦК (the card holds fictional data), created by the first part that needs it.
fn tck(demo: &mut Demo<'_, '_>) -> Result<Id> {
    if let Some(id) = demo.find_ref(TCK_ROLE) {
        return Ok(id);
    }
    let data = Body::new()
        .set(TckData::F.kind, TckKind::Tck)
        .set(TckData::F.region, "м. Київ".to_string())
        .into_row();
    let id = save_card_of(
        demo,
        TCK,
        None,
        None,
        "Голосіївський РТЦК та СП м. Києва",
        &data,
    )?;
    demo.set_ref(TCK_ROLE, id);
    Ok(id)
}
