//! The core document type «Податковий статус» (ПС-). A draft continues the status in force with
//! what the modules add to it; posting writes the record of the register `tax_status`; and the
//! clients are told to read the organization again (its card and profile show the status on today).

use crate::InteractiveReads;
use crate::ctx::WriteCtx;
use crate::document::{Document, DocumentType, Event, MovementSet};
use crate::error::Result;
use crate::meta::DocumentTypeMeta;
use crate::posting::PostingCtx;
use crate::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, Kind, TypedRow};

use super::model::{Group, StatusReason, System, TaxStatus, TaxStatusHeader, ThirdGroupRate};
use super::{TAX_STATUS_CAP, TaxStatusRecord, check_header, header_warnings, timeline};
use crate::accounting::tax_profile::rules::{FopTax, LegalTax, OrgTax, Rate3};
use crate::document::{DocChecks, Phase};

pub struct TaxStatusDoc;

impl DocumentType for TaxStatusDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(TaxStatus::CODE, "Податковий статус", "Податкові статуси")
            .number_prefix("ПС-")
            .capability(TAX_STATUS_CAP)
            .header_of::<TaxStatusHeader>()
    }

    /// The next status continues the one in force.
    fn new_draft(
        &self,
        ctx: &dyn InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        let f = TaxStatusHeader::F;
        let t = timeline(ctx, &doc.org)?;
        let Some((_, last)) = t.versions().last() else {
            return Ok(());
        };
        doc.header.write(f.reason, StatusReason::VatRegistration);
        let (system, group, rate) = parts_of(last.tax);
        doc.header.write(f.system, system);
        if let Some(g) = group {
            doc.header.write(f.group, g);
        }
        if let Some(r) = rate {
            doc.header.write(f.rate, r);
        }
        doc.header.insert(
            f.vat_payer.name().into(),
            serde_json::json!(last.tax.vat_payer()),
        );
        doc.header.insert(
            f.large_taxpayer.name().into(),
            serde_json::json!(last.large_taxpayer),
        );
        if let Some(on) = last.vat_registered_on {
            doc.header.write(f.vat_registered_on, on);
        }
        // The period continues until it is changed (п. 202.3 ПКУ); the application belongs to the
        // change.
        if let Some(p) = last.vat_period {
            doc.header.write(
                f.vat_period,
                match p {
                    crate::accounting::tax_profile::VatPeriod::Month => {
                        super::model::VatPeriodChoice::Month
                    }
                    crate::accounting::tax_profile::VatPeriod::Quarter(_) => {
                        super::model::VatPeriodChoice::Quarter
                    }
                },
            );
        }
        continue_module_parts(ctx, doc, &last.doc)
    }

    /// Shows the profile rule warnings in the form (the rate 3 % after the cancellation of the VAT:
    /// the day of the application and the first day of 5 %, пп. 5 п. 293.8 ПКУ).
    fn check(
        &self,
        r: &dyn crate::posting::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Edit || !out.shows_warnings() {
            return Ok(());
        }
        // A malformed field is reported by its own check; the warnings read only the well-formed
        // fields.
        let mut malformed = Vec::new();
        let h = TaxStatusHeader::read_draft_from(&doc.header, &mut malformed);
        out.notices(header_warnings(
            r,
            &doc.org,
            crate::typed::Ref::new(doc.id),
            doc.date,
            &h,
        )?);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let record = TaxStatusRecord {
            doc: AnyDocRef(doc.id),
            header: TaxStatusHeader::read(&doc.header)?,
        };
        let mut set = MovementSet::new();
        set.info(crate::InfoWrite {
            register: TaxStatusRecord::CODE.to_string(),
            org: Some(doc.org),
            period: doc.date,
            dims: crate::typed::InfoRecordValue::dims(&record)
                .into_iter()
                .flatten()
                .collect(),
            value: crate::typed::InfoRecordValue::value(&record),
        });
        Ok(set)
    }

    /// Every transition changes the card and the profile computed from the status, so the clients
    /// are told to read the organization again.
    fn after(&self, tx: &mut WriteCtx<'_>, doc: &Document, event: Event) -> Result<()> {
        match event {
            Event::Posted | Event::Unposted | Event::Deleted => {
                tx.notify(crate::audit::AuditEntity::Catalog, doc.org, "CHANGED");
            }
            Event::Created => {}
        }
        Ok(())
    }
}

/// The header fields of a profile.
pub fn parts_of(tax: OrgTax) -> (System, Option<Group>, Option<ThirdGroupRate>) {
    let rate = |r: Rate3| match r {
        Rate3::Vat3 => ThirdGroupRate::Three,
        Rate3::NoVat5 => ThirdGroupRate::Five,
        Rate3::Martial2 => ThirdGroupRate::Two,
    };
    match tax {
        OrgTax::Legal(LegalTax::General { .. }) | OrgTax::Fop(FopTax::General { .. }) => {
            (System::General, None, None)
        }
        OrgTax::Fop(FopTax::Single1) => (System::Single, Some(Group::G1), None),
        OrgTax::Fop(FopTax::Single2) => (System::Single, Some(Group::G2), None),
        OrgTax::Legal(LegalTax::Single3(s)) | OrgTax::Fop(FopTax::Single3(s)) => {
            (System::Single, Some(Group::G3), Some(rate(s.rate())))
        }
    }
}

/// Carries what the modules add to the document (the exemption from ЄСВ, the military service, the
/// rate of the local council, the kinds of activity) over from the status in force `last`, as the
/// core's fields are carried over. A new status is a whole record, so a field left blank in it
/// reads as «no exemption» from its date, and without this a ФОП exempt from ЄСВ за себе (ч. 4
/// ст. 4 Закону № 2464-VI) would be charged it after a status about something else.
fn continue_module_parts(
    ctx: &dyn InteractiveReads,
    doc: &mut Document,
    last: &kernel::Id,
) -> Result<()> {
    let (Some(last), Some(meta)) = (
        ctx.document_opt(last)?,
        ctx.app().document_meta(TaxStatus::CODE),
    ) else {
        return Ok(());
    };
    let own = TaxStatusHeader::field_metas();
    let added = meta
        .fields
        .iter()
        .filter(|f| own.iter().all(|o| o.name != f.name));
    for f in added {
        if let Some(value) = last.header.get(&f.name).filter(|v| !v.is_null()) {
            doc.header.insert(f.name.clone(), value.clone());
        }
    }
    // The core document has no tables, so every table belongs to a module.
    for t in &meta.tables {
        if let Some(rows) = last.tables.get(&t.name) {
            doc.tables.insert(t.name.clone(), rows.clone());
        }
    }
    Ok(())
}

/// The structural invariants of «Податковий статус»: the rules of the profile and the dates of the
/// state registration and of the registration as a VAT payer. The martial law rate is a norm of the
/// `fop` module, so its extension checks the window.
impl DocInvariants for TaxStatus {
    type Reading = DocDraft<TaxStatus>;

    fn check_reads(
        doc: &Self::Reading,
        r: &dyn crate::posting::PostingReads,
        e: &mut Vec<crate::error::FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        check_header(
            r,
            &doc.doc.org,
            crate::typed::Ref::new(doc.doc.id),
            doc.doc.date,
            &doc.header,
            e,
        )
    }
}

/// Registers the document type with its invariants and the register.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.register(<TaxStatusRecord as crate::typed::InfoRecordValue>::info_def());
    app.document(TaxStatusDoc).typed::<TaxStatus>().invariants();
    // Every organization keeps its tax status, so the document has its place among the documents of
    // the main section, for every profile.
    app.menu(crate::app::Menu::place(
        crate::app::ItemRef::of::<TaxStatus>(),
        crate::meta::Placement::new("main", "documents", 60).label("Податковий статус"),
    ));
}
