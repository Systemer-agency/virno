//! Document `hr.tck_notice` («Повідомлення до ТЦК»): notices to the ТЦК about hiring and dismissing
//! persons on military registration.
//!
//! Порядок військового обліку, постанова КМУ від 30.12.2022 № 1487 (ред. постанови № 812 від
//! 10.06.2026, zakon.rada.gov.ua/laws/show/1487-2022-п). Under п. 34 абз. 5 the employer notifies
//! the ТЦК within 7 days of the order on hire or dismissal (додаток 4 у ред. постанови № 1644; no
//! paper copy is needed when it goes through Дія or the cabinet). Under п. 34 абз. 14 changes of
//! the name, passport, place of residence, place of work and position are entered in the lists
//! within 5 days and notified «щомісяця до 5 числа» (transfers to another position; changes of the
//! name, passport and addresses, dated by the table «Зміни облікових даних» of the person card).
//! The program keeps the records and the deadlines; the submission itself happens outside it.

pub mod model;
pub mod print {
    pub mod tck_notice_print;
}

pub use model::{TckEvent, TckMethod, TckNoticeHeader, TckNoticeRow, TckNoticeTables, TckTerm};

use crate::hr::rules::notices::HrDocNotice as N;
use chrono::{Datelike, Months, NaiveDate};
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, FieldSet, InfoRecordValue, Ref, TypedRow};
use kernel::OnDate;

use crate::domain::text::fmt_date;
use crate::hr::documents::common::{PersonFields, TermsFields};
use crate::hr::documents::dismissal::DismissalHeader;
use crate::hr::documents::hire::HireHeader;
use crate::hr::documents::hr_transfer::HrTransferHeader;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::person::{
    DataChangeKind, DataChangeRowDraft, MilitaryCategory, MilitaryRowDraft, data_changes,
    military_row_on,
};
use crate::hr::model::norms;
use crate::hr::queries::employment::{Timeline, doc_types};
use crate::hr::registers::hr_tck_notices::{
    CHANGE_NOTICE_REGISTER, NOTICE_REGISTER, TckChangeNoticeRecord, TckNoticeRecord,
};
use crate::hr::registers::{DocId, info_write};

pub const TCK_NOTICE: &str = "hr.tck_notice";
pub const T_ROWS: &str = TckNoticeTables::F.rows.name();
pub const FILL: &str = "hr.tckNotice.fill";
/// The label of [`FILL`]: the messages that send the accountant to it name it by this constant.
pub const FILL_LABEL: &str = "Заповнити";

pub const METHODS: &[(&str, &str)] = &[
    ("DIIA", "Через Дію"),
    ("CABINET", "Через кабінет посадової особи"),
    ("IN_PERSON", "Особисто"),
    ("MAIL", "Поштою"),
];

pub const EVENTS: &[(&str, &str)] = &[
    ("HIRE", "Прийняття"),
    ("DISMISSAL", "Звільнення"),
    ("TRANSFER", "Переведення на іншу посаду"),
    ("DATA_CHANGE", "Зміна облікових даних"),
];

/// The event of a hire, dismissal or transfer order. Any other type counts as a transfer, since
/// pending orders are only of these three types.
pub fn event_of(d: &Document) -> TckEvent {
    match d.doc_type.as_str() {
        doc_types::HIRE => TckEvent::Hire,
        doc_types::DISMISSAL => TckEvent::Dismissal,
        _ => TckEvent::Transfer,
    }
}

/// What a row of the notice is about: a personnel order (hire, dismissal, transfer) or a dated
/// change of the registration data on the person card (`person.dataChanges`, абз. 14 п. 34 Порядку
/// № 1487). Each is a record in its own register with typed dimensions (`hr.tck_notices`: the
/// order; `hr.tck_change_notices`: the person, the date and the kind), with no identifier packed
/// into a text key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeSource {
    Order(Id),
    Change {
        person: Id,
        from: NaiveDate,
        kind: DataChangeKind,
    },
}

impl NoticeSource {
    /// The record that the notice `notice`, sent on `sent_on`, posts to the register of the source,
    /// from `period`.
    fn record(
        &self,
        org: Id,
        period: NaiveDate,
        notice: Option<DocId>,
        sent_on: Option<NaiveDate>,
    ) -> InfoWrite {
        match *self {
            NoticeSource::Order(order) => info_write(
                &TckNoticeRecord {
                    order: DocId(order),
                    notice,
                    sent_on,
                },
                org,
                period,
            ),
            NoticeSource::Change { person, from, kind } => info_write(
                &TckChangeNoticeRecord {
                    person: Ref::new(person),
                    from,
                    kind: kind.code().to_string(),
                    notice,
                    sent_on,
                },
                org,
                period,
            ),
        }
    }

    /// The register of the source and the dimensions of its key, as its record writes them.
    fn key(&self, org: Id) -> (String, Vec<String>) {
        // The period and the value take no part in the key.
        let r = self.record(org, NaiveDate::MIN, None, None);
        (r.register, r.dims)
    }

    /// The source of a stored record of `hr.tck_notices` or `hr.tck_change_notices`.
    fn of_record(r: &engine::info::InfoRecord) -> Result<Self> {
        if r.register == NOTICE_REGISTER {
            return Ok(NoticeSource::Order(
                TckNoticeRecord::from_record(r)?.order.0,
            ));
        }
        let t = TckChangeNoticeRecord::from_record(r)?;
        Ok(NoticeSource::Change {
            person: t.person.id(),
            from: t.from,
            kind: DataChangeKind::parse(&t.kind).ok_or_else(|| {
                Error::internal(format!(
                    "{CHANGE_NOTICE_REGISTER}: невідомий вид зміни «{}»",
                    t.kind
                ))
            })?,
        })
    }
}

/// The last day to send a «щомісяця до 5 числа» notice (абз. 14 п. 34 Порядку № 1487) about a
/// change dated `on`: the 4th of the next month. The Порядок does not say whether the 5th is within
/// the term, so the reminder takes the cautious reading. `None` if абз. 14 п. 34 is not in force on
/// the date (it applies from 05.01.2023; `hr.tck_monthly_notice_day_before` is «не діє» before
/// that), so there is no deadline to remind of.
fn monthly_deadline(ctx: &dyn engine::BoundedReads, on: NaiveDate) -> Result<Option<NaiveDate>> {
    // «до 5 числа» (hr.tck_monthly_notice_day_before): the last day is the day before
    let before = norms::keys::TCK_MONTHLY_NOTICE_DAY_BEFORE.on(ctx, on)?;
    Ok(deadline_by_term(TckTerm::Monthly, on, 0, before))
}

/// The last day of the notice about `event` dated `on` ([`TckEvent::term`]). `days` is the number
/// of days from абз. 5; `day_before` is «до N числа» from абз. 14 (`None`: not in force on the
/// date, so no deadline).
fn deadline_by_term(
    term: TckTerm,
    on: NaiveDate,
    days: i64,
    day_before: Option<u32>,
) -> Option<NaiveDate> {
    match term {
        TckTerm::Days => Some(kernel::dates::add_days(on, days)),
        TckTerm::Monthly => {
            // saturate: calendar arithmetic on a date the program accepts
            // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
            let next = on.with_day(1).unwrap_or(on) + Months::new(1);
            // saturate: calendar arithmetic on a date the program accepts
            // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
            day_before.map(|b| next.with_day(b.saturating_sub(1)).unwrap_or(next))
        }
    }
}

/// The last day of the notice about `event` of the date `on` (п. 34 Порядку № 1487, by
/// [`TckEvent::term`]).
pub fn event_deadline(
    ctx: &dyn engine::BoundedReads,
    event: TckEvent,
    on: NaiveDate,
) -> Result<Option<NaiveDate>> {
    match event.term() {
        TckTerm::Monthly => monthly_deadline(ctx, on),
        TckTerm::Days => {
            let days = norms::keys::TCK_NOTICE_DAYS.on(ctx, on)?.get();
            Ok(deadline_by_term(TckTerm::Days, on, days, None))
        }
    }
}

/// How messages describe a monthly deadline.
fn monthly_rule(deadline: NaiveDate) -> String {
    format!(
        "щомісяця до 5 числа, абз. 14 п. 34 Порядку № 1487; останній день — {}",
        fmt_date(deadline)
    )
}

/// The deadline for the notice about an order. For a hire or dismissal it is 7 days from the order
/// (`hr.tck_notice_days`, абз. 5 п. 34 Порядку № 1487); for a change of position it is «щомісяця до
/// 5 числа» of the next month (абз. 14 п. 34, [`monthly_deadline`]).
pub fn notice_deadline(ctx: &dyn engine::BoundedReads, d: &Document) -> Result<Option<NaiveDate>> {
    event_deadline(ctx, event_of(d), d.date)
}

/// The legal basis of the deadline, for messages.
fn deadline_rule(ctx: &dyn engine::BoundedReads, d: &Document) -> Result<String> {
    Ok(if event_of(d).term() == TckTerm::Monthly {
        monthly_rule(notice_deadline(ctx, d)?.ok_or_else(|| {
            Error::internal(
                "строк повідомлення ТЦК про переведення: норма абз. 14 п. 34 Порядку № 1487 на дату наказу не діє",
            )
        })?)
    } else {
        format!(
            "{}, абз. 5 п. 34 Порядку № 1487",
            kernel::words::counted(
                norms::keys::TCK_NOTICE_DAYS
                    .on(ctx, d.date)?
                    .get()
                    .unsigned_abs(),
                ["день", "дні", "днів"]
            )
        )
    })
}

/// A change of the registration data in words: «зміна облікових даних (<what>) від <date>».
pub fn change_text(from: NaiveDate, kind: DataChangeKind, with_kind: bool) -> String {
    if with_kind {
        format!(
            "зміна облікових даних ({}) від {}",
            kind.label().to_lowercase(),
            fmt_date(from)
        )
    } else {
        format!("зміна облікових даних від {}", fmt_date(from))
    }
}

/// The «Зміни облікових даних» row on the person card that a source refers to.
pub fn change_row(
    person: &CatalogItem,
    from: NaiveDate,
    kind: DataChangeKind,
) -> Result<Option<DataChangeRowDraft>> {
    Ok(data_changes(person)?
        .into_iter()
        .find(|r| r.from == Some(from) && r.kind == Some(kind)))
}

pub(crate) fn person_of(ctx: &dyn engine::BoundedReads, emp: &Employee) -> Result<CatalogItem> {
    emp.person_card(ctx)
}

/// The event date of a hire, dismissal or transfer document: the start of work, the last working
/// day or the date of the transfer.
pub fn event_date(d: &Document) -> Result<Option<NaiveDate>> {
    match event_of(d) {
        TckEvent::Hire => d.header.read(HireHeader::F.start_date),
        TckEvent::Dismissal => d.header.read(DismissalHeader::F.dismissal_date),
        TckEvent::Transfer => d.header.read(HrTransferHeader::F.effective_date),
        // This is not an order event: `event_of` never returns it.
        TckEvent::DataChange => Ok(None),
    }
}

/// Whether a transfer order changes the employee's position, that is, the «посада» in the military
/// registration data (абз. 14 п. 34): the position in the order differs from the one in force the
/// day before.
fn changes_position(
    ctx: &dyn engine::BoundedReads,
    d: &Document,
    emp: &Employee,
    on: NaiveDate,
) -> Result<bool> {
    let Some(new) = d.header.read(TermsFields::F.position)?.map(|r| r.id()) else {
        return Ok(false);
    };
    let tl = Timeline::load(ctx, &d.org, emp)?;
    let before = on
        .pred_opt()
        .and_then(|b| tl.terms_on(b).map(OnDate::into_value))
        .and_then(|t| t.position)
        .or(emp.position);
    Ok(before != Some(new))
}

/// An event to notify the ТЦК of: an order or a change of the card, its employee and the
/// registration row in force on the date of the event.
#[derive(Debug, Clone)]
pub struct Pending {
    pub source: NoticeSource,
    pub event: TckEvent,
    /// The order (`None` for a change of the card).
    pub order: Option<Document>,
    pub employee: Employee,
    pub military: MilitaryRowDraft,
    /// The date of the order or of the change: the filters of «Заповнити» and of the month.
    pub date: NaiveDate,
    /// The last day of the notice (`None` if no norm is in force on the date).
    pub deadline: Option<NaiveDate>,
}

impl Pending {
    /// Whether the notice is due «щомісяця до 5 числа» (абз. 14 п. 34 Порядку № 1487): true for a
    /// change of position or of the card data, not for a hire or dismissal (7 days, абз. 5).
    pub fn monthly(&self) -> bool {
        self.event.term() == TckTerm::Monthly
    }

    /// The event for the messages: «за наказом N від D» or «зміна облікових даних (…) від D».
    pub fn what(&self) -> String {
        match (&self.order, self.source) {
            (Some(d), _) => format!("за наказом {} від {}", d.number, fmt_date(d.date)),
            (None, NoticeSource::Change { from, kind, .. }) => change_text(from, kind, true),
            (None, NoticeSource::Order(_)) => String::new(),
        }
    }

    /// The event for a column of a report: «N від D» or «зміна облікових даних від D».
    pub fn reference(&self) -> String {
        match (&self.order, self.source) {
            (Some(d), _) => format!("{} від {}", d.number, fmt_date(d.date)),
            (None, NoticeSource::Change { from, kind, .. }) => change_text(from, kind, false),
            (None, NoticeSource::Order(_)) => String::new(),
        }
    }
}

/// The sources with a posted notice in the organization (but the notice `exclude`): the orders
/// of `hr.tck_notices` and the changes of `hr.tck_change_notices`.
fn noticed(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    exclude: Option<Ref<TckNotice>>,
) -> Result<Vec<NoticeSource>> {
    let mut out = Vec::new();
    for register in [NOTICE_REGISTER, CHANGE_NOTICE_REGISTER] {
        for r in ctx.info_history(register, Some(org), &[])? {
            if exclude.is_none_or(|x| r.recorder != Some(x.id())) {
                out.push(NoticeSource::of_record(&r)?);
            }
        }
    }
    Ok(out)
}

/// Returns posted hires, dismissals and transfers to another position of persons on registration
/// that have no posted notice, then the changes of the name, passport and addresses
/// (`person.dataChanges`) of persons on registration who were employed on the date of the change.
pub fn pending(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    exclude: Option<Ref<TckNotice>>,
) -> Result<Vec<Pending>> {
    let noticed = noticed(ctx, org, exclude)?;
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(ORDERS.iter().map(|t| (*t).to_string()).collect()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs {
        if noticed.contains(&NoticeSource::Order(d.id)) {
            continue;
        }
        if let Some(p) = order_pending(ctx, d)? {
            out.push(p);
        }
    }
    out.extend(pending_changes(ctx, org, |source| {
        Ok(noticed.contains(source))
    })?);
    Ok(out)
}

/// The order types whose posting may require a notice to the ТЦК.
const ORDERS: &[&str] = &[doc_types::HIRE, doc_types::DISMISSAL, doc_types::TRANSFER];

/// The event of a posted hire, dismissal or transfer order `d` that must be reported to the ТЦК,
/// regardless of the notices: on the event date the employee's person is on military registration
/// and liable (a transfer counts only if it changes the position). `None` if there is no event.
fn order_pending(ctx: &dyn engine::BoundedReads, d: Document) -> Result<Option<Pending>> {
    let (Some(e), Some(date)) = (d.header.read(PersonFields::F.employee)?, event_date(&d)?) else {
        return Ok(None);
    };
    let Ok(emp) = Employee::load(ctx, &e.id()) else {
        return Ok(None);
    };
    if d.doc_type == doc_types::TRANSFER && !changes_position(ctx, &d, &emp, date)? {
        return Ok(None);
    }
    let person = person_of(ctx, &emp)?;
    let Some(m) = military_row_on(&person, date)? else {
        return Ok(None);
    };
    if !m.category.is_some_and(MilitaryCategory::is_liable) {
        return Ok(None);
    }
    Ok(Some(Pending {
        source: NoticeSource::Order(d.id),
        event: event_of(&d),
        deadline: notice_deadline(ctx, &d)?,
        date: d.date,
        order: Some(d),
        employee: emp,
        military: m,
    }))
}

/// Whether a notice about `source` is posted (reads one key of its register, so the read is
/// bounded).
fn is_noticed(ctx: &dyn engine::BoundedReads, org: &Id, source: &NoticeSource) -> Result<bool> {
    let (register, dims) = source.key(*org);
    let dims: Vec<&str> = dims.iter().map(String::as_str).collect();
    Ok(!ctx.info_history(&register, Some(org), &dims)?.is_empty())
}

/// The mark «повідомлення до ТЦК не подано» on a posted hire, dismissal or transfer order
/// (`engine::marks`): the order's event requires a notice ([`order_pending`]) and no notice covers
/// it. The indicator «Повідомлення до ТЦК» reads the organization's marked orders by the key of the
/// mark instead of every order in the history, since an order without a notice stays overdue
/// however old it is. The mark follows the order itself, the notices (their rows name the orders),
/// the employee's other orders and salary changes (they write the personnel terms by which a
/// transfer judges the position before it) and the employee and person cards (the registration
/// data).
pub static PENDING: engine::marks::DocMark = engine::marks::DocMark {
    code: "hr.tck_notice_pending",
    types: ORDERS,
    document_sources: &[
        TCK_NOTICE,
        crate::hr::documents::salary_change::SALARY_CHANGE,
    ],
    card_sources: &[engine::people::EMPLOYEE, engine::people::PERSON],
    own_movements: false,
    rule: |ctx, d| {
        Ok(!is_noticed(ctx, &d.org, &NoticeSource::Order(d.id))?
            && order_pending(ctx, d.clone())?.is_some())
    },
    of_document: |ctx, d| {
        if d.doc_type == TCK_NOTICE {
            let mut out = Vec::new();
            for r in d.rows(T_ROWS) {
                if let Some(NoticeSource::Order(id)) = TckNoticeRow::source_of(r)? {
                    out.push(id);
                }
            }
            return Ok(out);
        }
        // A salary change writes the terms of its employees (with the position in force on its
        // date) into the personnel terms register, and a transfer is judged against that position.
        if d.doc_type == crate::hr::documents::salary_change::SALARY_CHANGE {
            let mut out = Vec::new();
            let f = crate::hr::documents::salary_change::SalaryChangeRow::F;
            for r in d.rows(crate::hr::documents::salary_change::T_ROWS) {
                if let Some(e) = r.read(f.employee)? {
                    out.extend(orders_of(ctx, &d.org, e)?);
                }
            }
            return Ok(out);
        }
        match d.header.read(PersonFields::F.employee)? {
            Some(e) => orders_of(ctx, &d.org, e),
            None => Ok(Vec::new()),
        }
    },
    of_card: |ctx, item| {
        if item.catalog_type == engine::people::EMPLOYEE {
            return match item.org {
                Some(org) => orders_of(ctx, &org, Ref::new(item.id)),
                None => Ok(Vec::new()),
            };
        }
        // A person card: the orders of all the person's employee records, in every organization
        // (this runs when a card is written, not when a form is read).
        let mut out = Vec::new();
        for e in ctx.catalog_items(engine::people::EMPLOYEE, None)? {
            if Employee::from_item(&e)?.person.id() == item.id
                && let Some(org) = e.org
            {
                out.extend(orders_of(ctx, &org, Ref::new(e.id))?);
            }
        }
        Ok(out)
    },
};

/// An employee's orders: the recorders of the records on the employee's timeline (one key of the
/// personnel terms register).
fn orders_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    employee: Ref<engine::kinds::Employee>,
) -> Result<Vec<Id>> {
    Ok(ctx
        .info_history(
            crate::hr::registers::payroll_hr::HR_REGISTER,
            Some(org),
            &[&employee.to_string()],
        )?
        .into_iter()
        .filter_map(|r| r.recorder)
        .collect())
}

/// Like [`pending`], but uses the marks (for the indicator «Повідомлення до ТЦК»): the
/// organization's marked orders ([`PENDING`]) plus the changes to the registration data of employed
/// persons, each looked up by its key among the notices.
pub fn pending_marked(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<Pending>> {
    let mut out = Vec::new();
    for id in engine::marks::marked(ctx, &PENDING, org)? {
        if let Some(d) = ctx.document_opt(&id)?
            && let Some(p) = order_pending(ctx, d)?
        {
            out.push(p);
        }
    }
    out.extend(pending_changes(ctx, org, |source| {
        is_noticed(ctx, org, source)
    })?);
    Ok(out)
}

/// Changes to the registration data of persons employed by the organization (абз. 14 п. 34 Порядку
/// № 1487): rows of «Зміни облікових даних» on the person card without a posted notice, where the
/// person is on registration and employed (not under a civil contract) on the date of the change.
/// One event per person, however many employee records they have.
fn pending_changes(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    noticed: impl Fn(&NoticeSource) -> Result<bool>,
) -> Result<Vec<Pending>> {
    let mut out: Vec<Pending> = Vec::new();
    for emp in Employee::list(ctx, org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        let pid = emp.person.id();
        let person = person_of(ctx, &emp)?;
        let changes = data_changes(&person)?;
        if changes.is_empty() {
            continue;
        }
        let tl = Timeline::load(ctx, org, &emp)?;
        for c in changes {
            let (Some(from), Some(kind)) = (c.from, c.kind) else {
                continue;
            };
            let source = NoticeSource::Change {
                person: pid,
                from,
                kind,
            };
            // A person with several employee records (main and combined) gets one event.
            if out.iter().any(|p| p.source == source)
                || noticed(&source)?
                || !tl.is_employed_on(from)
            {
                continue;
            }
            let Some(m) = military_row_on(&person, from)? else {
                continue;
            };
            if m.category.is_some_and(MilitaryCategory::is_liable) {
                out.push(Pending {
                    source,
                    event: TckEvent::DataChange,
                    order: None,
                    employee: emp.clone(),
                    military: m,
                    date: from,
                    deadline: event_deadline(ctx, TckEvent::DataChange, from)?,
                });
            }
        }
    }
    out.sort_by_key(|p| p.date);
    Ok(out)
}

engine::document_kind!(
    pub TckNotice = TCK_NOTICE
);

impl DocumentType for TckNotice {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(TCK_NOTICE, "Повідомлення до ТЦК", "Повідомлення до ТЦК")
            .number_prefix("ТЦК-")
            .fields(TckNoticeHeader::field_metas())
            .tables_of::<TckNoticeTables>()
            .command(
                DocumentCommand::new(FILL, FILL_LABEL)
                    .hint("Проведені прийняття, звільнення й переведення на іншу посаду військовозобов'язаних, призовників і резервістів, а також зміни їхніх облікових даних з картки фізичної особи, — без повідомлення")
                    .needs(&[TckNoticeHeader::F.tck.name()]),
            )
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = TckNoticeRow::F;
        for r in doc.rows_mut(T_ROWS) {
            r.unset(f.snapshot);
            let (Some(e), Some(src)) = (r.read(f.employee)?, TckNoticeRow::source_of(r)?) else {
                continue;
            };
            let Ok(emp) = Employee::load(ctx, &e.id()) else {
                continue;
            };
            // Takes the date of the event and the basis for the snapshot.
            let (date, basis) = match src {
                NoticeSource::Order(id) => {
                    let Ok(d) = ctx.document(&id) else { continue };
                    let Some(date) = event_date(&d)? else {
                        continue;
                    };
                    (date, format!("наказ {} від {}", d.number, fmt_date(d.date)))
                }
                NoticeSource::Change { from, kind, .. } => (from, change_text(from, kind, true)),
            };
            if let Some(m) = military_row_on(&person_of(ctx, &emp)?, date)? {
                // saturate: an optional value that was not entered means none (0 / empty), as the
                // form shows it
                let text = |v: &Option<String>| v.clone().unwrap_or_default();
                r.write(
                    f.snapshot,
                    format!(
                        "{}; звання: {}; ВОС: {}; Реєстр: {}; {basis}",
                        // saturate: text for the user: a missing value shows as empty text
                        m.category.map_or("", |c| c.label()),
                        text(&m.rank),
                        text(&m.vos),
                        text(&m.registry_number),
                    ),
                );
            }
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = TckNoticeHeader::read(&doc.header)?;
        let mut set = MovementSet::new();
        for r in doc.rows(T_ROWS) {
            // The order or the change of the row: required by the form.
            let src = TckNoticeRow::source_of(r)?.ok_or_else(|| {
                Error::field(
                    TckNoticeRow::F.order.name(),
                    format!("Не заповнено ні «Наказ», ні «Зміна облікових даних»: заповніть рядок командою «{FILL_LABEL}»"),
                )
            })?;
            set.info(src.record(doc.org, doc.date, Some(DocId(doc.id)), h.sent_on));
        }
        Ok(set)
    }

    /// Sent later than the deadline of the order or of the change ([`notice_deadline`],
    /// [`monthly_deadline`], п. 34 Порядку № 1487).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let sent = doc
            .header
            .read(TckNoticeHeader::F.sent_on)?
            // saturate: a blank value means it was not entered (none / 0 / empty), as the form
            // shows it
            .unwrap_or(doc.date);
        for (i, r) in doc.rows(T_ROWS).iter().enumerate() {
            let Some(src) = TckNoticeRow::source_of(r)? else {
                continue;
            };
            let field = format!("{T_ROWS}[{i}].{}", TckNoticeRow::source_field(r));
            match src {
                NoticeSource::Order(id) => {
                    let Ok(d) = ctx.document(&id) else { continue };
                    let Some(deadline) = notice_deadline(ctx, &d)? else {
                        continue;
                    };
                    if sent > deadline {
                        out.notice(Notice::on(N::TckNoticeLate, FieldError::new(
                            field,
                            format!(
                                "Повідомлення із запізненням: за наказом {} від {} строк — до {} ({})",
                                d.number,
                                fmt_date(d.date),
                                fmt_date(deadline),
                                deadline_rule(ctx, &d)?
                            ),
                        )));
                    }
                }
                NoticeSource::Change { from, kind, .. } => {
                    let Some(deadline) = event_deadline(ctx, TckEvent::DataChange, from)? else {
                        continue;
                    };
                    if sent > deadline {
                        out.notice(Notice::on(
                            N::TckNoticeLate,
                            FieldError::new(
                                field,
                                format!(
                                    "Повідомлення із запізненням: {}, строк — до {} ({})",
                                    change_text(from, kind, false),
                                    fmt_date(deadline),
                                    monthly_rule(deadline)
                                ),
                            ),
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// `hr.tckNotice.fill`: the pending orders and changes of the registration data of the header's
/// ТЦК.
pub fn fill(
    ctx: &ReadCtx<'_>,
    doc: &mut Document,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<()> {
    let f = TckNoticeRow::F;
    let tck = doc.header.read(TckNoticeHeader::F.tck)?.map(|r| r.id());
    let mut rows = Vec::new();
    for p in pending(ctx, &doc.org, Some(Ref::new(doc.id)))? {
        if from.is_some_and(|f| p.date < f) || to.is_some_and(|t| p.date > t) {
            continue;
        }
        if tck.is_some() && p.military.tck.is_some_and(|t| Some(t.id()) != tck) {
            continue;
        }
        let mut r = Row::new();
        r.write(f.employee, Ref::new(p.employee.id));
        r.write(f.event, p.event);
        TckNoticeRow::write_source(&mut r, &p.source);
        rows.push(r);
    }
    doc.tables.insert(T_ROWS.into(), rows);
    Ok(())
}

/// Invariants of the notice to the ТЦК (`engine::typed::DocInvariants`): every row is an order or a
/// change that still needs a notice, it is of the employee of the row, and that employee is
/// registered with the ТЦК of the notice. The notice is read as a draft; a malformed value is an
/// error on its field and stops the document's own checks.
impl DocInvariants for TckNotice {
    type Reading = DocDraft<TckNotice>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (rows, f) = (TckNoticeTables::F.rows, TckNoticeRow::F);
        let tck = doc.header.tck.map(|r| r.id());
        let open = pending(ctx, &doc.doc.org, Some(Ref::new(doc.doc.id)))?;
        for (i, r) in doc.tables.rows.iter().enumerate() {
            let src = match (&r.order, r.change_person, r.change_from, r.change_kind) {
                (Some(o), ..) => NoticeSource::Order(o.id()),
                (None, Some(person), Some(from), Some(kind)) => NoticeSource::Change {
                    person: person.id(),
                    from,
                    kind,
                },
                (None, None, None, None) => continue,
                (None, ..) => {
                    errors.push(rows.row_error(
                        i,
                        f.change_kind,
                        format!(
                            "не розпізнано зміну облікових даних: заповніть рядок командою «{FILL_LABEL}»"
                        ),
                    ));
                    continue;
                }
            };
            let Some(p) = open.iter().find(|p| p.source == src) else {
                let text = match src {
                    NoticeSource::Order(_) => {
                        "на цей наказ уже є проведене повідомлення, наказ не проведено або особа не перебуває на військовому обліку на дату події (заповніть картку фізичної особи)"
                    }
                    NoticeSource::Change { .. } => {
                        "на цю зміну облікових даних уже є проведене повідомлення, її немає в таблиці «Зміни облікових даних» картки фізичної особи, або на дату зміни особа не перебуває на військовому обліку чи не працює в організації"
                    }
                };
                match src {
                    NoticeSource::Order(_) => errors.push(rows.row_error(i, f.order, text)),
                    NoticeSource::Change { .. } => {
                        errors.push(rows.row_error(i, f.change_kind, text))
                    }
                }
                continue;
            };
            let emp = &p.employee;
            let same_person = match src {
                NoticeSource::Order(_) => r.employee.map(|r| r.id()) == Some(emp.id),
                // Any employee record of the person in the change will do.
                NoticeSource::Change { person, .. } => match r.employee {
                    Some(e) => Employee::load(ctx, &e.id())?.person.id() == person,
                    None => false,
                },
            };
            if !same_person {
                errors.push(rows.row_error(
                    i,
                    f.employee,
                    match &p.order {
                        Some(d) => format!("наказ {} оформлено на іншого працівника", d.number),
                        None => format!("{} стосується іншої особи", p.reference()),
                    },
                ));
            }
            if let (Some(t), Some(own)) = (tck, p.military.tck.map(|r| r.id()))
                && own != t
            {
                errors.push(rows.row_error(
                    i,
                    f.employee,
                    format!("«{}» перебуває на обліку в іншому ТЦК — одне повідомлення надсилають одному органу", emp.name),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document_mark(&PENDING);
    m.document(TckNotice)
        .place("hr", 80)
        .print(print::tck_notice_print::TckNoticePrint)
        .typed::<TckNotice>()
        .invariants();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// For every event in [`EVENTS`], the label «після безпечного дня» ([`Pending::monthly`]) and
    /// the deadline ([`event_deadline`]) read the same [`TckEvent::term`]: a monthly event is due
    /// on the 4th of the next month, a «days» event N days after the order.
    #[test]
    fn the_term_of_an_event_drives_its_deadline() {
        let on = NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
        let mut monthly = Vec::new();
        for (code, _) in EVENTS {
            let event = TckEvent::parse(code).expect("подія з EVENTS");
            let term = event.term();
            let due = deadline_by_term(term, on, 7, Some(5));
            match term {
                TckTerm::Monthly => {
                    monthly.push(*code);
                    assert_eq!(due, NaiveDate::from_ymd_opt(2026, 12, 4), "{code}");
                }
                TckTerm::Days => assert_eq!(due, NaiveDate::from_ymd_opt(2026, 11, 23), "{code}"),
            }
        }
        // Under абз. 14 п. 34, «місце роботи і посада» (переведення) and card changes are reported
        // monthly.
        assert_eq!(monthly, ["TRANSFER", "DATA_CHANGE"]);
        // If абз. 14 is not in force on the date, there is no deadline.
        assert_eq!(deadline_by_term(TckTerm::Monthly, on, 7, None), None);
    }

    #[test]
    fn the_key_of_a_source_is_typed() {
        let (person, order) = (Id::new(), Id::new());
        let from = NaiveDate::from_ymd_opt(2026, 11, 12).unwrap();
        let org = Id::new();
        assert_eq!(
            NoticeSource::Order(order).key(org),
            (NOTICE_REGISTER.to_string(), vec![order.to_string()])
        );
        assert_eq!(
            NoticeSource::Change {
                person,
                from,
                kind: DataChangeKind::Passport
            }
            .key(org),
            (
                CHANGE_NOTICE_REGISTER.to_string(),
                vec![person.to_string(), "2026-11-12".into(), "PASSPORT".into()]
            )
        );
    }
}
