//! «База ЄСВ за себе» (ЄБ-): the base that the entrepreneur chooses for each month (ч. 1 ст. 7
//! Закону № 2464-VI: from the minimum wage to 20 minimum wages).

use engine::app::{ItemRef, Menu};
use engine::prelude::*;
use engine::typed::{
    AnyDocRef, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, Kind, TypedRow,
};

use crate::model::rates::EsvRates;
use crate::model::visibility::for_fop;
use crate::registers::fop_esv_base::EsvBaseRecord;

engine::document_kind!(
    /// «База ЄСВ за себе».
    pub EsvBase = "fop.esv_base"
);
engine::typed_document!(EsvBase => header = engine::typed::NoFields, tables = EsvBaseTables, totals = EsvBaseTotals);

/// A month of the chosen base.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EsvBaseLine {
    #[field(label = "Місяць")]
    pub period: Period,
    #[field(label = "База нарахування, грн")]
    pub base: Amount,
    #[field(label = "ЄСВ 22 %, грн", read_only, default)]
    pub esv: Amount,
}

/// The table parts of «База ЄСВ за себе».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct EsvBaseTables {
    #[table(label = "Місяці")]
    pub months: Vec<EsvBaseLine>,
}

/// The totals: the contribution of the months, the main total that the generic print form names.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct EsvBaseTotals {
    #[field(label = "ЄСВ за себе до сплати", default)]
    pub total: Amount,
}

pub struct EsvBaseDoc;

impl DocumentType for EsvBaseDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(EsvBase::CODE, "База ЄСВ за себе", "Бази ЄСВ за себе")
            .number_prefix("ЄБ-")
            .tables_of::<EsvBaseTables>()
            .totals_of::<EsvBaseTotals>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let mut total = Amount::ZERO;
        let line = EsvBaseLine::F;
        let months = EsvBaseTables::F.months.name();
        for row in doc.tables.get_mut(months).into_iter().flatten() {
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            let base = row.read(line.base)?.unwrap_or_default();
            // The form recalculates a draft: a month not chosen yet, or without the parameters of
            // its year, shows 0, and the invariants refuse to post it with the parameter's error
            // (the same text, with the other row errors). A damaged month is the error of its
            // field.
            let esv = match row.read(line.period)? {
                Some(p) => engine::unless_refused(EsvRates::load(ctx, p))?
                    .map(|r| r.of(base))
                    // saturate: a month without the parameters of its year shows 0; the invariants refuse it with the error of the parameter (the comment above)
                    .unwrap_or_default(),
                None => Amount::ZERO,
            };
            row.write(line.esv, esv);
            total += esv;
        }
        doc.totals.write(EsvBaseTotals::F.total, total);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        for row in doc.table_draft(EsvBaseTables::F.months).strict()? {
            let Some(p) = row.period else {
                continue;
            };
            let record = EsvBaseRecord {
                month: p,
                doc: AnyDocRef(doc.id),
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                base: Some(row.base.unwrap_or_default()),
            };
            set.info(crate::registers::info_write(
                &record,
                doc.org,
                p.first_day(),
            ));
        }
        Ok(set)
    }
}

/// The structural invariants of «База ЄСВ за себе» (`engine::typed::DocInvariants`): the months,
/// and a base for each month between the minimum wage and 20 minimum wages. The pipeline runs them
/// on posting with the generic checks, all errors at once (1001).
impl DocInvariants for EsvBase {
    type Reading = DocDraft<EsvBase>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        e: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let months = EsvBaseTables::F.months;
        let rows = &doc.tables.months;
        if rows.is_empty() {
            e.push(FieldError::new(months.name(), "Вкажіть місяці і базу ЄСВ"));
        }
        for (i, row) in rows.iter().enumerate() {
            let Some(p) = row.period else {
                continue;
            };
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let base = row.base.unwrap_or_default();
            let r = EsvRates::load(ctx, p)?;
            if base < r.min_wage || base > r.max_base {
                e.push(months.row_error(
                    i,
                    EsvBaseLine::F.base,
                    format!(
                        "база за {} має бути від {} до {} грн — від мінімальної заробітної плати до 20 її розмірів (ч. 1 ст. 7 Закону № 2464-VI)",
                        p.label_ua(),
                        kernel::format_amount_ua(r.min_wage),
                        kernel::format_amount_ua(r.max_base)
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type with its invariants.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(EsvBaseDoc).typed::<EsvBase>().invariants();
    m.menu(Menu::place(
        ItemRef::of::<EsvBase>(),
        Placement::new("main", "documents", 64)
            .label("База ЄСВ за себе")
            .visible(for_fop()),
    ));
}
