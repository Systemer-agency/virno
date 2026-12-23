//! Document `hr.disciplinary_removal` «Зняття дисциплінарного стягнення» (ч. 2 ст. 151 КЗпП):
//! removes an action before the end of its year.

pub mod model;
pub mod print {
    pub mod disciplinary_removal_order;
}

pub use model::DisciplinaryRemovalHeader;

use engine::document::BasedOnCheck;
use engine::prelude::*;
use engine::typed::{
    AnyDocRef, DocDraft, DocInvariants, FieldSet, FromBasis, Remainder, Taken, TypedRow,
};

use crate::domain::text::fmt_date;
use crate::hr::documents::disciplinary_action::{
    DISCIPLINARY_ACTION, DisciplinaryAction, DisciplinaryActionHeader, check_employed,
};
use crate::hr::queries::discipline::{DISCIPLINARY_REGISTER, actions, valid_to};

pub const DISCIPLINARY_REMOVAL: &str = "hr.disciplinary_removal";

engine::document_kind!(
    /// «Зняття дисциплінарного стягнення» (ч. 2 ст. 151 КЗпП).
    pub DisciplinaryRemoval = DISCIPLINARY_REMOVAL
);

impl DocumentType for DisciplinaryRemoval {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            DISCIPLINARY_REMOVAL,
            "Зняття дисциплінарного стягнення",
            "Зняття дисциплінарних стягнень",
        )
        .number_prefix("ЗДС-")
        .printable()
        .based_on_optional(&[DISCIPLINARY_ACTION])
        // An action is removed after it was applied (ст. 151 КЗпП).
        .base_date(
            BaseDate::consumes("знімають уже застосоване стягнення (ст. 151 КЗпП)")
                .field(DisciplinaryRemovalHeader::F.action.name())
                .message("Стягнення «{base}» пізніше за наказ про зняття від {date}: {reason}. Оберіть стягнення не пізніше {date} або змініть дату наказу"),
        )
        // The action fills the employee and the field «Стягнення» (`action`), whose choice is
        // checked against the employee.
        .base_side_none("the disciplinary action only fills the employee and the field «Стягнення», whose choice is checked against the employee")
        .fields(DisciplinaryRemovalHeader::field_metas())
    }

    fn based_on_check(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        _src: &Document,
    ) -> Result<BasedOnCheck> {
        Ok(BasedOnCheck::available().needs_post())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let (f, a) = (DisciplinaryRemovalHeader::F, DisciplinaryActionHeader::F);
        doc.header.unset(f.action_info);
        if let Some(r) = doc.header.read(f.action)?
            && let Ok(src) = ctx.document(&r.id())
        {
            let kind = src.header.read(a.kind)?;
            let info = format!(
                "{} від {}: {} — {}",
                src.number,
                fmt_date(src.date),
                // saturate: text for the user: a missing value shows as empty text
                kind.map(|k| k.label()).unwrap_or_default(),
                // saturate: text for the user: a missing value shows as empty text
                src.header.read(a.violation)?.unwrap_or_default()
            );
            doc.header.write(f.action_info, info);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = DisciplinaryRemovalHeader::read(&doc.header)?;
        let (emp, action) = (h.employee.id(), h.action.id());
        let src = ctx.document(&action)?;
        let mut set = MovementSet::new();
        set.info(InfoWrite {
            register: DISCIPLINARY_REGISTER.into(),
            org: Some(doc.org),
            period: doc.date,
            dims: vec![emp.to_string(), action.to_string()],
            value: json!({
                // The action is posted, so its kind is one of the codes.
                "kind": src
                    .header
                    .read(DisciplinaryActionHeader::F.kind)?
                    .map(|k| k.code())
                    // saturate: an optional value that was not entered means none (0 / empty), as
                    // the form shows it
                    .unwrap_or_default(),
                "from": src.date,
                "to": valid_to(ctx, src.date)?,
                "active": false,
                "removedBy": doc.id,
            }),
        });
        Ok(set)
    }
}

/// The invariants of the removal (`engine::typed::DocInvariants`): the employee is employed on the
/// date of the order; the action is a posted action of the employee in force on that date.
impl DocInvariants for DisciplinaryRemoval {
    type Reading = DocDraft<DisciplinaryRemoval>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (f, h, date) = (DisciplinaryRemovalHeader::F, &doc.header, doc.doc.date);
        let emp = check_employed(ctx, &doc.doc, h.employee, errors)?;
        if let (Some(emp), Some(a)) = (emp, h.action.map(|r| r.id())) {
            let all = actions(
                ctx,
                &doc.doc.org,
                Some(emp.reference()),
                Some(AnyDocRef(doc.doc.id)),
            )?;
            match all.iter().find(|s| s.doc == a) {
                None => errors.push(f.action.error(format!(
                    "Стягнення не знайдено серед проведених стягнень «{}»",
                    emp.name
                ))),
                Some(s) if s.date > date => errors.push(f.action.error(format!(
                    "Стягнення {} від {} пізніше за наказ про зняття",
                    s.number,
                    fmt_date(s.date)
                ))),
                Some(s) if !s.active_on(date) => errors.push(f.action.error(match &s.removed {
                    Some((_, n, d)) => format!(
                        "Стягнення {} уже знято наказом {} від {}",
                        s.number,
                        n,
                        fmt_date(*d)
                    ),
                    None => format!(
                        "Строк дії стягнення {} минув {} (ч. 1 ст. 151 КЗпП): знімати нічого",
                        s.number,
                        fmt_date(s.valid_to)
                    ),
                })),
                Some(_) => {}
            }
        }
        Ok(())
    }
}

/// «Зняття дисциплінарного стягнення» на підставі the action: its employee and the reference.
/// The action is read as a draft: a malformed employee is not carried.
impl FromBasis<DisciplinaryAction> for DisciplinaryRemoval {
    fn from_basis(
        basis: &DocDraft<DisciplinaryAction>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = DisciplinaryRemovalHeader::F;
        if let Some(e) = basis.header.employee {
            doc.header.write(f.employee, e);
        }
        doc.header
            .write(f.action, engine::typed::Link::new(basis.doc.id));
        Ok(taken.whole())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DisciplinaryRemoval)
        .place("hr", 86)
        .print(print::disciplinary_removal_order::DisciplinaryRemovalOrder)
        .typed::<DisciplinaryRemoval>()
        .invariants()
        .based_on::<DisciplinaryAction>();
}
