//! The core document «Податковий статус» for every organization: the system, the group and the
//! rate, the VAT status with its registration date, and the large taxpayer, from the date of the
//! document. Posting writes the dated register `tax_status`; there are no ledger entries. The
//! register is the only source of the tax status on a date: the timeline [`timeline`] and the
//! status on a date [`status_on`] read it, and the profile on a date ([`super::profile_on`]), the
//! tax profile of the postings ([`super::TaxProfileReadExt`]) and the card on today
//! ([`super::card`]) read those.
//!
//! The module `fop` keeps the part of a single tax payer (the rate of the groups 1–2 and the
//! decision of the council, the exemptions from ЄСВ, the military service, the territories, the
//! kinds of activity) as its extension of the document through the capability [`TAX_STATUS_CAP`].
//!
//! The combination rules are the profile rules of every surface ([`super::ProfileRules`]): a change
//! of the group or the rate from the first day of a quarter, by the difference with the status in
//! force (пп. 298.1.5, п. 298.6 ПКУ); the VAT status of the 3rd group with its rate (п. 293.3), but
//! 3 % without the VAT to the end of the quarter in which the VAT registration is cancelled (пп. 5
//! п. 293.8: a warning with the day of the application, which the form shows: [`header_warnings`]);
//! no rate 3 % from the state registration (пп. 298.1.2 абз. 2, пп. 4 п. 293.8); a legal entity
//! without the groups 1–2 (п. 291.4); and the lower bound of the accounting.

pub mod doc;
pub mod model;

use chrono::NaiveDate;
use kernel::{Id, OnDate, Timeline};

pub use model::{
    Group, StatusReason, System, TaxStatus, TaxStatusHeader, ThirdGroupRate, VatPeriodChoice,
};

use super::rules::{OrgTax, ProfileDraft, ProfileField, ProfileNorms, ProfileRules};
use crate::accounting::catalogs::{OrgKind, OrgTaxSystem};
use crate::error::{Error, FieldError, Result};
use crate::notice::Notice;
use crate::platform::meta::capabilities::Capability;
use crate::posting::PostingReads;
use crate::typed::TypedRow;
use crate::typed::{AnyDocRef, InfoRecordValue, Kind, RegisterRecord};

/// The code of the document «Податковий статус».
pub const TAX_STATUS_CODE: &str = "tax_status";

/// The capability of the document «Податковий статус»: the target for extensions of the modules
/// that keep a part of the status (`mod-fop` keeps the part of a single tax payer).
pub const TAX_STATUS_CAP: Capability = Capability::new("TAX_STATUS");

crate::cap_kind!(
    /// A document with [`TAX_STATUS_CAP`]: an extension reads its core header.
    pub TaxStatusDocs = TAX_STATUS_CAP, view = TaxStatusHeader
);

/// A status record: dims `[document]`; the value is the header of the document.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "tax_status",
    label = "Податковий статус",
    info, overlap = exclusive, class = closing_input,
    org_scoped
)]
pub struct TaxStatusRecord {
    #[dim(label = "Документ")]
    pub doc: AnyDocRef,
    #[value(flatten)]
    pub header: TaxStatusHeader,
}

/// The status in one record of the timeline: the header of the document, in force from its date.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusVersion {
    /// The document «Податковий статус».
    pub doc: Id,
    pub reason: StatusReason,
    /// The tax profile (the kind of the card with the system, the group, the rate and the VAT).
    pub tax: OrgTax,
    /// The date of the registration as a VAT payer (`None` if not given or not a payer).
    pub vat_registered_on: Option<NaiveDate>,
    pub large_taxpayer: bool,
    pub registration_date: Option<NaiveDate>,
    pub termination_date: Option<NaiveDate>,
    /// The VAT reporting period (`None` if not a VAT payer). Only a ФОП may have a quarter
    /// ([`super::vat_period::VatPeriod::of`], п. 202.3 ПКУ).
    pub vat_period: Option<super::vat_period::VatPeriod>,
    /// The date of the application choosing the VAT period that the document states.
    pub vat_period_applied_on: Option<NaiveDate>,
}

impl StatusVersion {
    /// The version for a stored record of an organization of `kind`, in force from `from` after the
    /// version `previous`. A combination that the rules reject (never posted this way) is an
    /// internal error naming the document. The rate 3 % without the VAT counts from the day of the
    /// cancellation in force before it, else from its own date: the posting checked the transition
    /// ([`super::ProfileRules`]), and unposting a status of 3 % later does not undo the record.
    fn of(
        kind: OrgKind,
        from: NaiveDate,
        previous: Option<OrgTax>,
        rec: TaxStatusRecord,
    ) -> Result<Self> {
        let h = rec.header;
        let system = org_tax_system(h.system, h.group).ok_or_else(|| {
            Error::internal(format!(
                "«Податковий статус» {}: спрощена система без групи",
                rec.doc.0
            ))
        })?;
        let since = super::rules::vat_cancelled_since(previous, Some(from)).or(Some(from));
        let tax = OrgTax::of_parts(
            kind,
            system,
            h.rate.map(ThirdGroupRate::rate3),
            h.vat_payer,
            since,
        )
        .map_err(|p| {
            Error::internal(format!(
                "«Податковий статус» {}: {}",
                rec.doc.0,
                p.into_iter()
                    .map(|p| p.message)
                    .collect::<Vec<_>>()
                    .join("; ")
            ))
        })?;
        let vat_period = super::vat_period::VatPeriod::of(tax, h.vat_period)
            .map_err(|p| Error::internal(format!("«Податковий статус» {}: {p}", rec.doc.0)))?;
        Ok(StatusVersion {
            doc: rec.doc.0,
            reason: h.reason,
            tax,
            vat_registered_on: h.vat_registered_on,
            large_taxpayer: h.large_taxpayer,
            registration_date: h.registration_date,
            termination_date: h.termination_date,
            vat_period,
            vat_period_applied_on: h.vat_period_applied_on,
        })
    }

    /// Whether the version is in force on `date`: not before the state registration it records,
    /// not after the termination.
    pub(super) fn covers(&self, date: NaiveDate) -> bool {
        self.registration_date.is_none_or(|r| date >= r)
            && self.termination_date.is_none_or(|t| date <= t)
    }
}

/// The system of the card list for a status (`None` for the single tax without a group).
pub fn org_tax_system(system: System, group: Option<Group>) -> Option<OrgTaxSystem> {
    match (system, group) {
        (System::General, _) => Some(OrgTaxSystem::General),
        (System::Single, Some(Group::G1)) => Some(OrgTaxSystem::Single1),
        (System::Single, Some(Group::G2)) => Some(OrgTaxSystem::Single2),
        (System::Single, Some(Group::G3)) => Some(OrgTaxSystem::Single3),
        (System::Single, None) => None,
    }
}

/// The kind of the organization (`organization.kind` has no history).
fn kind_of(ctx: &dyn crate::posting::BoundedReads, org: &Id) -> Result<OrgKind> {
    let item = ctx.catalog_item_of(<crate::kinds::Organization as Kind>::CODE, org)?;
    OrgKind::of(&item)
}

/// The status timeline of `org`. `exclude` leaves out the record of one document, for checking that
/// document. Of two documents of one day, the later one (UUIDv7) is in force.
pub fn timeline_excluding(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    exclude: Option<crate::typed::Ref<crate::accounting::tax_profile::status_doc::TaxStatus>>,
) -> Result<Timeline<StatusVersion>> {
    let exclude = exclude.map(|r| r.id());
    let exclude = exclude.as_ref();
    let kind = kind_of(ctx, org)?;
    // Ordered by the period, then by the document id.
    let mut versions: Vec<(NaiveDate, StatusVersion)> = Vec::new();
    for r in ctx.info_history(TaxStatusRecord::CODE, Some(org), &[])? {
        let rec = TaxStatusRecord::from_record(&r)?;
        if exclude == Some(&rec.doc.0) {
            continue;
        }
        // The version in force before this record; for a record of the same day as the last one, it
        // is the one before that.
        let same_day = versions.last().is_some_and(|(d, _)| *d == r.period);
        let previous = versions
            .iter()
            .rev()
            .nth(usize::from(same_day))
            .map(|(_, v)| v.tax);
        let v = StatusVersion::of(kind, r.period, previous, rec)?;
        match versions.last_mut() {
            Some((d, last)) if *d == r.period => *last = v,
            _ => versions.push((r.period, v)),
        }
    }
    Timeline::new(versions).map_err(|e| Error::internal(e.to_string()))
}

/// The status timeline of `org`.
pub fn timeline(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
) -> Result<Timeline<StatusVersion>> {
    timeline_excluding(ctx, org, None)
}

/// The status of `org` in force on `date`: `None` before the first record, before the state
/// registration and after the termination.
pub fn status_on(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Option<OnDate<StatusVersion>>> {
    let t = timeline(ctx, org)?;
    Ok(t.on(date)
        .filter(|v| v.value().covers(date))
        .map(OnDate::cloned))
}

/// The date of the registration as a VAT payer of `org` in force on `date`, and its only source
/// (the СЕА ПДВ reads it, п. 200¹.3 ПКУ). The status on `date` must be that of a VAT payer. In the
/// run of payer statuses that leads to it, it is the latest date the documents give, else the date
/// of the first status of the run if that is «Реєстрація платником ПДВ» (ст. 183 ПКУ: a payer from
/// the date of the registration; unverified: the item). `None` if there is no payer on `date`, or
/// the payer dates from before the accounting and the date is not given.
pub fn vat_registered_on(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Option<NaiveDate>> {
    Ok(registered_in(&timeline(ctx, org)?, date))
}

/// [`vat_registered_on`] over a timeline read once (the readers of the VAT period read it once per
/// call).
pub(crate) fn registered_in(t: &Timeline<StatusVersion>, date: NaiveDate) -> Option<NaiveDate> {
    let mut run: Option<(NaiveDate, &StatusVersion)> = None;
    let mut given: Option<NaiveDate> = None;
    for (from, v) in t.versions().take_while(|(from, _)| *from <= date) {
        if v.tax.vat_payer() {
            if run.is_none() {
                run = Some((from, v));
                given = None;
            }
            given = v.vat_registered_on.or(given);
        } else {
            run = None;
            given = None;
        }
    }
    let (from, first) = run?;
    if !first.covers(date) {
        return None;
    }
    given.or((first.reason == StatusReason::VatRegistration).then_some(from))
}

/// A status of 3 % without the VAT that is still in force past the end of its window: the payer had
/// to move to 5 % or to the general system from `five_from` (пп. 5 п. 293.8 ПКУ), but the books
/// keep 3 %. The status document allows it with a warning (a late application leaves 3 % in the
/// register), and the return and the closing of a period that reaches past that day warn again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverdueRate3 {
    /// The document «Податковий статус» in force.
    pub doc: Id,
    /// The first day no VAT payer at 3 %.
    pub since: NaiveDate,
    /// The first day of 5 % by the law.
    pub five_from: NaiveDate,
    /// The first day of the period the status is in force past `five_from`.
    pub on: NaiveDate,
}

/// The first status of 3 % without the VAT that is in force past its window on a day of
/// `from..=to`. `None` if there is none; before the norm for the application term there is no
/// window, so none either.
pub fn overdue_rate3(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Option<OverdueRate3>> {
    let t = timeline(ctx, org)?;
    let versions: Vec<(NaiveDate, &StatusVersion)> = t.versions().collect();
    for (i, (start, v)) in versions.iter().enumerate() {
        let Some(since) = v
            .tax
            .single3()
            .and_then(super::rules::Single3::vat_cancelled_since)
        else {
            continue;
        };
        let Some(days) = ProfileNorms::application_days(ctx, Some(v.tax), since)? else {
            continue;
        };
        let five_from = super::rules::VatCancelWindow::of(since, days).five_from;
        // The version is in force to the day before the next one, to its termination, within the
        // period.
        let mut end = to;
        if let Some((next, _)) = versions.get(i + 1) {
            end = end.min(kernel::dates::prev_day(*next));
        }
        if let Some(terminated) = v.termination_date {
            end = end.min(terminated);
        }
        let on = (*start).max(five_from).max(from);
        if on <= end {
            return Ok(Some(OverdueRate3 {
                doc: v.doc,
                since,
                five_from,
                on,
            }));
        }
    }
    Ok(None)
}

impl OverdueRate3 {
    /// The notice of the closing and of the declaration (`engine.rate3_overdue`).
    pub fn notice(&self, ctx: &dyn crate::posting::BoundedReads) -> Result<crate::notice::Notice> {
        Ok(crate::notice::Notice::new(
            crate::notice::EngineRecordNotice::Rate3Overdue,
            self.message(ctx)?,
        ))
    }

    /// The warning, with the title of the status document.
    fn message(&self, ctx: &dyn crate::posting::BoundedReads) -> Result<String> {
        let title = ctx.document_title(&self.doc)?.ok_or_else(|| {
            Error::internal(format!("«Податковий статус» {} не знайдено", self.doc))
        })?;
        let ua = kernel::format_date_ua;
        Ok(format!(
            "{title}: ставка 3 % без реєстрації платника ПДВ (не платник з {}) діє і з {} — з {} платник зобов'язаний був перейти на ставку 5 % або відмовитися від спрощеної системи (пп. 5 п. 293.8 ПКУ). Єдиний податок за 3 % — лише якщо так записано в реєстрі платників єдиного податку (заяву подано із запізненням); інакше оформіть «Податковий статус» з {}",
            ua(self.since),
            ua(self.on),
            ua(self.five_from),
            ua(self.five_from),
        ))
    }
}

/// Whether `org` is a large taxpayer for the reporting period that ends on `period_end` (a fact of
/// the status, not an option of the accounting policy). It comes from the status in force on the
/// last day of the period (пп. 14.1.24 ПКУ: the DPS sets the large taxpayers of the year by its
/// list; unverified: whether the day the status is acquired within a period matters). With no
/// status on that day, it is not a large taxpayer.
pub fn large_taxpayer_on(ctx: &dyn PostingReads, org: &Id, period_end: NaiveDate) -> Result<bool> {
    Ok(status_on(ctx, org, period_end)?.is_some_and(|v| v.value().large_taxpayer))
}

/// What the header of a status document asks to record, as input to the profile rules (`None` while
/// the single tax has no group): the kind and the employees from the card, the status of a Дія Сіті
/// resident on the date, the status in force before the document (excluding `doc`), and the state
/// registration from its reason. The rejections of posting ([`check_header`]) and the warnings of
/// the form ([`header_warnings`]) read it the same way.
fn profile_draft(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    doc: crate::typed::Ref<crate::accounting::tax_profile::status_doc::TaxStatus>,
    date: NaiveDate,
    h: &<TaxStatusHeader as crate::typed::FieldSet>::Draft,
) -> Result<Option<ProfileDraft>> {
    let doc = &doc.id();
    // saturate: a field of the draft that is not filled in yet takes the document's default
    let Some(sys) = org_tax_system(h.system.unwrap_or(System::General), h.group) else {
        return Ok(None);
    };
    let card = ctx.catalog_item_of(<crate::kinds::Organization as Kind>::CODE, org)?;
    let timeline = timeline_excluding(ctx, org, Some(crate::typed::Ref::new(*doc)))?;
    let before: Option<&StatusVersion> = timeline.on(date).map(|v| *v.value());
    let previous = before.map(|v| v.tax);
    // The status of a Дія Сіті resident on the date (no single tax of a resident from the quarter
    // after the acquisition).
    let diia = super::diia_city::DiiaCityReadExt::diia_city_status(ctx, org, date)?
        .map(|(_, s)| s)
        .filter(|s| s.resident)
        .map(|s| super::rules::DiiaDraft {
            status_date: s.status_date,
            special: s.profit_regime == crate::diia_city::ProfitRegime::Special,
        });
    Ok(Some(ProfileDraft {
        kind: OrgKind::of(&card)?,
        system: sys,
        rate: h.rate.map(ThirdGroupRate::rate3),
        // saturate: a field of the draft that is not filled in yet takes the document's default
        vat_payer: h.vat_payer.unwrap_or(false),
        // The flag as stored (on save, a blank one is filled according to the kind).
        has_employees: card
            .data
            .read_or_default(crate::core_catalogs::OrganizationData::F.has_employees)?,
        diia,
        date: Some(date),
        previous,
        // A state registration status: the newly created person (пп. 298.1.2 абз. 2, пп. 4 п. 293.8
        // ПКУ).
        at_state_registration: h.reason == Some(StatusReason::Registration),
        // A mandatory transition: a payer of the groups 1–2 forced out by sanctions leaves the
        // single tax on the first day of a month (пп. 8 п. 299.10 ПКУ).
        forced_transition: h.reason == Some(StatusReason::ForcedTransition),
        // The state registration from the previous status (a newly created ФОП of the groups 1–2 is
        // on the general system to the end of the registration month, пп. 298.1.2 абз. 1).
        previous_registered_on: before.and_then(|v| v.registration_date),
    }))
}

/// The header field that a problem of the rules names (`system` for the general system).
fn header_field(field: ProfileField, system: System) -> &'static str {
    let f = TaxStatusHeader::F;
    match field {
        ProfileField::Date => "date",
        ProfileField::Rate => f.rate.name(),
        ProfileField::VatPayer => f.vat_payer.name(),
        ProfileField::TaxSystem
        | ProfileField::Kind
        | ProfileField::HasEmployees
        | ProfileField::DiiaResident
        | ProfileField::DiiaStatusDate
        | ProfileField::DiiaSpecialFrom
        | ProfileField::Kveds => {
            if system == System::General {
                f.system.name()
            } else {
                f.group.name()
            }
        }
    }
}

/// The profile rule warnings on the header of a status document (the form shows the rate 3 % after
/// the cancellation of the VAT with the day of the application, and the single tax of a Дія Сіті
/// resident). Of the norms, the warnings read only the term of the application (a bounded read of a
/// form); the others only decide rejections.
pub fn header_warnings(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    doc: crate::typed::Ref<crate::accounting::tax_profile::status_doc::TaxStatus>,
    date: NaiveDate,
    h: &<TaxStatusHeader as crate::typed::FieldSet>::Draft,
) -> Result<Vec<Notice>> {
    let doc = &doc.id();
    let Some(draft) = profile_draft(ctx, org, crate::typed::Ref::new(*doc), date, h)? else {
        return Ok(Vec::new());
    };
    // saturate: a field of the draft that is not filled in yet takes the document's default
    let system = h.system.unwrap_or(System::General);
    let norms = ProfileNorms {
        // The term of the application for the cancellation (the window of 3 % after it); the other
        // norms only decide rejections.
        application_days: ProfileNorms::application_days(ctx, draft.previous, date)?,
        ..ProfileNorms::default()
    };
    let verdict = ProfileRules::check(&draft, &norms);
    let mut out: Vec<Notice> = Vec::new();
    for p in verdict.warnings() {
        for field in &p.fields {
            let name = header_field(*field, system);
            if !out
                .iter()
                .any(|x| x.field() == Some(name) && x.message() == p.message)
            {
                out.extend(p.notice(name));
            }
        }
    }
    Ok(out)
}

/// Checks a status document against the profile rules and reports rejections by the fields of the
/// header (`date` is the date of the document).
pub fn check_header(
    ctx: &dyn PostingReads,
    org: &Id,
    doc: crate::typed::Ref<crate::accounting::tax_profile::status_doc::TaxStatus>,
    date: NaiveDate,
    h: &<TaxStatusHeader as crate::typed::FieldSet>::Draft,
    e: &mut Vec<FieldError>,
) -> Result<()> {
    let doc = &doc.id();
    let f = TaxStatusHeader::F;
    // The window of the martial law rate on the date of the document comes from the norm of the
    // module that keeps the rates (closed without it), read the same way as on every surface.
    let base = ProfileNorms {
        martial_rate_open: ProfileNorms::martial_rate_open(ctx, date)?,
        floors: Some(super::rules::AccountingFloors::load(ctx)?),
        application_days: None,
    };
    // saturate: a field of the draft that is not filled in yet takes the document's default
    let system = h.system.unwrap_or(System::General);
    if system == System::Single && h.group.is_none() {
        e.push(FieldError::new(
            f.group.name(),
            "Оберіть групу єдиного податку",
        ));
    }
    if h.group == Some(Group::G3) && system == System::Single && h.rate.is_none() {
        e.push(FieldError::new(
            f.rate.name(),
            "Оберіть ставку групи 3: 3 % або 5 %",
        ));
    }
    let draft = profile_draft(ctx, org, crate::typed::Ref::new(*doc), date, h)?;
    if let Some(draft) = &draft {
        // The term of the application for the cancellation that the profile continues or enters.
        let norms = ProfileNorms {
            application_days: ProfileNorms::application_days(ctx, draft.previous, date)?,
            ..base
        };
        let verdict = ProfileRules::check(draft, &norms);
        for p in verdict.errors() {
            for field in &p.fields {
                let name = header_field(*field, system);
                if !e.iter().any(|x| x.field == name && x.message == p.message) {
                    e.push(FieldError::new(name, p.message.clone()));
                }
            }
        }
    }
    match h.reason {
        Some(StatusReason::Registration) if h.registration_date.is_none() => {
            e.push(FieldError::new(
                f.registration_date.name(),
                "Вкажіть дату державної реєстрації",
            ))
        }
        Some(StatusReason::Termination) if h.termination_date.is_none() => e.push(FieldError::new(
            f.termination_date.name(),
            "Вкажіть дату державної реєстрації припинення",
        )),
        // saturate: a field of the draft that is not filled in yet takes the document's default
        Some(StatusReason::VatRegistration) if !h.vat_payer.unwrap_or(false) => {
            e.push(FieldError::new(
                f.vat_payer.name(),
                "Підстава «Реєстрація платником ПДВ»: позначте «Платник ПДВ»",
            ))
        }
        // saturate: a field of the draft that is not filled in yet takes the document's default
        Some(StatusReason::VatCancellation) if h.vat_payer.unwrap_or(false) => {
            e.push(FieldError::new(
                f.vat_payer.name(),
                "Підстава «Анулювання реєстрації платника ПДВ»: зніміть «Платник ПДВ»",
            ))
        }
        Some(
            StatusReason::Initial
            | StatusReason::Registration
            | StatusReason::SystemChange
            | StatusReason::GroupChange
            | StatusReason::RateChange
            | StatusReason::VatRegistration
            | StatusReason::VatCancellation
            | StatusReason::LargeTaxpayer
            | StatusReason::ForcedTransition
            | StatusReason::Termination
            | StatusReason::ExemptionChange
            | StatusReason::KvedChange
            | StatusReason::VatPeriodChange,
        )
        | None => {}
    }
    if let (Some(r), Some(StatusReason::Registration)) = (h.registration_date, h.reason)
        && r < date
    {
        e.push(FieldError::new(
            f.registration_date.name(),
            "Дата реєстрації не може бути ранішою за дату документа: статус діє з дати документа",
        ));
    }
    if let Some(on) = h.vat_registered_on
        && h.reason == Some(StatusReason::VatRegistration)
        && on != date
    {
        // ст. 183 ПКУ: a payer from the date of the registration, so the status of the registration
        // takes effect on that date (unverified: the item).
        e.push(FieldError::new(
            f.vat_registered_on.name(),
            "Статус «Реєстрація платником ПДВ» діє з дати реєстрації: дата документа і дата реєстрації мають збігатися",
        ));
    }
    // The kind of the organization comes from the draft of the profile, or from its card while the
    // single tax has no group yet.
    let kind = match &draft {
        Some(d) => d.kind,
        None => {
            OrgKind::of(&ctx.catalog_item_of(<crate::kinds::Organization as Kind>::CODE, org)?)?
        }
    };
    // The VAT reporting period (п. 202.3 ПКУ).
    super::vat_period::check_header(ctx, org, crate::typed::Ref::new(*doc), kind, date, h, e)
}
