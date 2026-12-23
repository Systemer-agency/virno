//! Document `hr.military_reconciliation` «Звіряння військового обліку»: the reconciliation of the
//! personal military registration with the ТЦК, with its discrepancies.
//!
//! Порядок військового обліку, постанова КМУ від 30.12.2022 № 1487 (ред. постанови № 812,
//! zakon.rada.gov.ua/laws/show/1487-2022-п): п. 34: the employer keeps the lists, reconciles them
//! «не рідше одного разу на рік» and keeps «журнал обліку результатів перевірки»; п. 45: the
//! reconciliation with the ТЦК follows a schedule; п. 46: for employees registered with a ТЦК of
//! another territory, «не пізніше 1 грудня поточного року», and the extract is returned the next
//! day marked «звірено»; додаток 9: the journal (5 columns). The program does not submit anything
//! through Дія: the dates and numbers are entered by hand.

pub mod model;

pub use model::{
    DiscrepancyRow, MilitaryReconciliationHeader, MilitaryReconciliationTables, ReconciliationKind,
};

use chrono::Datelike;
use engine::document::Phase;
use engine::prelude::*;

use crate::hr::rules::notices::HrDocNotice as N;
use engine::notice::Notice;
use engine::typed::{DocDraft, DocInvariants, FieldSet, Ref, TypedRow};

use crate::domain::text::fmt_date;
use crate::hr::model::catalogs::person::{MilitaryCategory, MilitaryRow, VodKind};
use crate::hr::queries::military::registered_on;

pub const MILITARY_RECONCILIATION: &str = "hr.military_reconciliation";
pub const T_DISCREPANCIES: &str = MilitaryReconciliationTables::F.discrepancies.name();
pub const FILL: &str = "hr.militaryReconciliation.fill";
pub const RECONCILIATION_KINDS: &[(&str, &str)] = &[
    (
        "INTERNAL",
        "Перевірка за військово-обліковими документами (внутрішня)",
    ),
    ("TCK", "Звіряння з ТЦК та СП"),
    ("ELECTRONIC", "Електронне звіряння через Дію (додаток 28-1)"),
];

engine::document_kind!(
    /// «Звіряння військового обліку».
    pub MilitaryReconciliation = MILITARY_RECONCILIATION
);

impl DocumentType for MilitaryReconciliation {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            MILITARY_RECONCILIATION,
            "Звіряння військового обліку",
            "Звіряння військового обліку",
        )
        .number_prefix("ЗВО-")
        .printable()
        .fields(MilitaryReconciliationHeader::field_metas())
        .tables_of::<MilitaryReconciliationTables>()
        .command(
            DocumentCommand::new(FILL, "Заповнити")
                .hint("Особи на військовому обліку без ВОД, з ВОД старше року, без номера в Реєстрі, ТЦК або ВОС")
                .needs(&[MilitaryReconciliationHeader::F.kind.name()]),
        )
    }

    fn check(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let (h, f) = (MilitaryReconciliationHeader::F, DiscrepancyRow::F);
        for (i, r) in doc.rows(T_DISCREPANCIES).iter().enumerate() {
            if !r.read(f.fixed)?.is_some_and(|b| b) && doc.header.read(h.fixed_on)?.is_some() {
                out.notice(Notice::on(
                    N::MilitaryReconciliationNotFixed,
                    FieldError::new(
                        format!("{T_DISCREPANCIES}[{i}].{}", f.fixed.name()),
                        "Дату усунення недоліків внесено, а розбіжність не позначено виправленою",
                    ),
                ));
            }
        }
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // No movements: the control and the journal read the posted documents.
        Ok(MovementSet::new())
    }
}

/// `hr.militaryReconciliation.fill`: fills in the discrepancies the program sees in the cards of
/// the persons on military registration who work on the document date (for `tck` / `electronic`,
/// those of the header's ТЦК). `inSource` is left for the user.
pub fn fill(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let (h, f) = (MilitaryReconciliationHeader::F, DiscrepancyRow::F);
    let internal = doc.header.read(h.kind)? == Some(ReconciliationKind::Internal);
    let tck = doc.header.read(h.tck)?.map(|r| r.id());
    // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
    // cannot fail; the fallback is never taken
    let year_ago = doc.date.with_year(doc.date.year() - 1).unwrap_or(doc.date);
    let mut rows = Vec::new();
    for (emp, m) in registered_on(ctx, &doc.org, doc.date)? {
        // The row of «Військовий облік» on the card (a draft: every field may be blank).
        // saturate(input): `fill` reads the input of a form, a card or a draft before it is saved;
        // the generic check of the save names a malformed field
        let m = MilitaryRow::read_draft(&m).value;
        // saturate: text for the user: a missing value shows as empty text
        let blank = |v: &Option<String>| v.as_deref().unwrap_or_default().is_empty();
        let own_tck = m.tck.map(|r| r.id());
        if !internal && tck.is_some() && own_tck.is_some() && own_tck != tck {
            continue;
        }
        let mut add = |field: &str, in_list: String| {
            let mut r = Row::new();
            r.write(f.employee, Ref::new(emp.id));
            r.write(f.field, field.to_string());
            r.write(f.in_list, in_list);
            r.write(f.fixed, false);
            rows.push(r);
        };
        let electronic = m.vod_kind == Some(VodKind::Electronic);
        match m.vod_date {
            None if !electronic && blank(&m.vod_number) => {
                add("Військово-обліковий документ", "немає".into())
            }
            Some(d) if d < year_ago => add(
                "Військово-обліковий документ",
                format!("від {} — старше року", fmt_date(d)),
            ),
            _ => {}
        }
        if blank(&m.registry_number) {
            add("Номер облікового запису в Реєстрі", "немає".into());
        }
        if own_tck.is_none() {
            add("ТЦК та СП", "не вказано".into());
        }
        if m.category != Some(MilitaryCategory::Conscript) && blank(&m.vos) {
            add("ВОС", "не вказано".into());
        }
    }
    doc.tables.insert(T_DISCREPANCIES.into(), rows);
    Ok(())
}

/// The invariants of the reconciliation (`engine::typed::DocInvariants`): the ТЦК of a
/// reconciliation with it, the dates of the stamp and of the fix not before the reconciliation.
impl DocInvariants for MilitaryReconciliation {
    type Reading = DocDraft<MilitaryReconciliation>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (f, h, date) = (MilitaryReconciliationHeader::F, &doc.header, doc.doc.date);
        // A malformed date is the error of its field, as the strict reads were.
        doc.strict_fields(&[f.stamped_on.erased(), f.fixed_on.erased()], &[])?;
        // A malformed kind counts as none; a malformed ТЦК does not count as blank.
        if h.kind.is_some_and(ReconciliationKind::with_tck)
            && h.tck.is_none()
            && !doc.malformed(f.tck)
        {
            errors.push(f.tck.error("Вкажіть ТЦК та СП, з яким проведено звіряння"));
        }
        if let Some(s) = h.stamped_on
            && s < date
        {
            errors.push(
                f.stamped_on.error(
                    "Витяг з позначкою «звірено» не може бути отримано раніше дати звіряння",
                ),
            );
        }
        if let Some(fixed) = h.fixed_on
            && fixed < date
        {
            errors.push(
                f.fixed_on
                    .error("Недоліки не можуть бути усунені раніше дати перевірки"),
            );
        }
        Ok(())
    }
}

/// Registers the document type.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(MilitaryReconciliation)
        .place("hr", 81)
        .typed::<MilitaryReconciliation>()
        .invariants();
}
