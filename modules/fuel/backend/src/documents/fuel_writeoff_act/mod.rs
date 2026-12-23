//! «Акт списання паливно-мастильних матеріалів» (`fuel.writeoff_act`) — the summary primary
//! document of the fuel written off by the posted waybills of a period (Закон № 996-XIV, ст. 9;
//! Положення № 88, п. 2.1, 2.3). It is approved by the head and signed by a commission. It makes no
//! entries: the waybills make them, so the write-off has one source.
//!
//! The act is a structure: the header [`ActHeader`], the rows of the waybills ([`ActLine`] — the
//! waybill and what the recalculation copies from it) and the totals ([`ActTotals`]).

mod fill;

/// Print forms of the document.
pub mod print {
    pub mod fuel_writeoff_act;
}

pub use fill::fill;

use engine::core_catalogs::Vehicle;
use engine::kinds::{Employee, Item};
use engine::links::Executes;
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, Kind, Link, Ref, TableSet,
    TypedRow,
};

use crate::documents::waybill::{self, Waybill, WaybillHeader};
use crate::domain::norms::Km;
use crate::model::roles;

engine::document_kind!(
    /// «Акт списання паливно-мастильних матеріалів».
    pub FuelWriteoffAct = "fuel.writeoff_act"
);
engine::typed_document!(FuelWriteoffAct => header = ActHeader, tables = ActTables, totals = ActTotals);

/// Code of the document type.
pub const DOC_TYPE: &str = FuelWriteoffAct::CODE;

/// The header of the act.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ActHeader {
    #[field(
        label = "Період з",
        hint = "Порожнє — з першого дня місяця акта; дата акта — кінець періоду"
    )]
    pub period_from: Option<Date>,
    #[field(label = "Транспортний засіб", hint = "Порожнє — усі ТЗ організації")]
    pub vehicle: Option<Ref<Vehicle>>,
    /// Who approves the act: an employee record working on the date of the act; blank means the
    /// head of the organization from its card.
    #[field(
        label = "Затверджую",
        hint = "Працівник, який працює на дату акта; порожньо — керівник з картки організації. Друк бере посаду й ім'я з картки працівника",
        meta = engine::people::signer
    )]
    pub approved_by: Option<Ref<Employee>>,
}

/// A row of the act: a posted waybill of the period and what the recalculation copies from it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ActLine {
    #[field(
        label = "Подорожній лист",
        choice(ChoiceParam::value("$status", json!("POSTED")).message("Лист «{value}» не проведено")),
        choice(
            ChoiceParam::field(WaybillHeader::F.vehicle.name(), ActHeader::F.vehicle.name())
                .message("Лист «{value}» іншого транспортного засобу, ніж в акті")
        )
    )]
    pub waybill: Link<Executes, Waybill>,
    #[field(label = "Дата", read_only)]
    pub date: Option<Date>,
    #[field(label = "ТЗ", read_only)]
    pub vehicle: Option<Ref<Vehicle>>,
    #[field(label = "Водій", read_only, party(role = roles::DRIVER, extra))]
    pub driver: Option<Ref<Employee>>,
    #[field(label = "Пальне", read_only)]
    pub item: Option<Ref<Item>>,
    #[field(label = "Пробіг, км", read_only)]
    pub km: Option<Km>,
    #[field(label = "За нормою, л", read_only)]
    pub norm_qty: Option<Qty>,
    #[field(label = "Фактично, л", read_only)]
    pub actual_qty: Option<Qty>,
    #[field(label = "Перевитрата, л", read_only)]
    pub over_norm_qty: Option<Qty>,
    #[field(label = "Сума, грн", read_only)]
    pub amount: Option<Amount>,
    #[field(label = "У межах норми, грн", read_only)]
    pub norm_amount: Option<Amount>,
    #[field(label = "Понад норму, грн", read_only)]
    pub over_norm_amount: Option<Amount>,
    #[field(label = "Рахунок витрат", read_only)]
    pub account: Option<String>,
}

/// The table parts of the act: the waybills and the commission that signs the act (the
/// employee records of the organization — `engine::people::CommissionMember`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ActTables {
    #[table(label = "Подорожні листи")]
    pub lines: Vec<ActLine>,
    #[table(label = engine::people::COMMISSION_LABEL)]
    pub commission: Vec<engine::people::CommissionMember>,
}

/// The totals of `fill`: the amount written off, its parts within and above the norm.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ActTotals {
    #[field(no_meta, default)]
    pub amount: Amount,
    #[field(label = "У межах норми, грн", default)]
    pub norm_amount: Amount,
    #[field(label = "Понад норму, грн", default)]
    pub over_norm_amount: Amount,
    #[field(no_meta, default)]
    pub total: Amount,
}

/// The identifiers of the table.
pub(crate) const T: <ActTables as TableSet>::Ids = ActTables::F;

/// Table of the waybills of the act.
pub const LINES: &str = T.lines.name();

/// «Акт списання паливно-мастильних матеріалів».
pub struct FuelWriteoffActType;

/// The period of an act: from `periodFrom` (the first day of the month of the act by default)
/// to its date.
pub fn period(doc: &Document) -> Result<(Date, Date)> {
    let from = doc
        .header
        .read(ActHeader::F.period_from)?
        .unwrap_or_else(|| Period::of(doc.date).first_day());
    Ok((from, doc.date))
}

impl DocumentType for FuelWriteoffActType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            DOC_TYPE,
            "Акт списання паливно-мастильних матеріалів",
            "Акти списання ПММ",
        )
        .total_labels(&[
            engine::meta::total_labels::AMOUNT,
            engine::meta::total_labels::TOTAL,
        ])
        .moves(crate::documents::FUEL_MOVES)
        .number_prefix("АСП-")
        .totals_of::<ActTotals>()
        .printable()
        .command(
            DocumentCommand::new(
                crate::usecases::ACT_FILL,
                "Заповнити за подорожніми листами",
            )
            .hint("Додає проведені подорожні листи періоду акта (і обраного ТЗ)"),
        )
        .header_of::<ActHeader>()
        .tables_of::<ActTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = ActLine::F;
        let mut totals = ActTotals {
            amount: Amount::ZERO,
            norm_amount: Amount::ZERO,
            over_norm_amount: Amount::ZERO,
            total: Amount::ZERO,
        };
        for row in doc.rows_mut(T.lines.name()) {
            let Some(id) = row.read(f.waybill)? else {
                continue;
            };
            let Some(w) = ctx.document_opt(&id.id())? else {
                continue;
            };
            if w.doc_type != Waybill::CODE {
                continue;
            }
            let a = waybill::amounts(ctx, &w)?;
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            let h = WaybillHeader::read_draft(&w.header).value;
            row.write(f.date, w.date);
            row.write_opt(f.vehicle, h.vehicle);
            row.write_opt(f.driver, h.driver);
            row.write_opt(f.item, h.fuel_item);
            row.write_opt(f.km, h.mileage);
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            row.write(f.norm_qty, h.norm_qty.unwrap_or(Qty::ZERO));
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            row.write(f.actual_qty, h.actual_qty.unwrap_or(Qty::ZERO));
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            row.write(f.over_norm_qty, h.over_norm_qty.unwrap_or(Qty::ZERO));
            row.write(f.amount, a.total());
            row.write(f.norm_amount, a.norm);
            row.write(f.over_norm_amount, a.over);
            row.write(f.account, a.accounts_text());
            totals.amount += a.total();
            totals.norm_amount += a.norm;
            totals.over_norm_amount += a.over;
        }
        totals.total = totals.amount;
        totals.write(&mut doc.totals);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The entries are those of the waybills.
        Ok(MovementSet::new())
    }
}

/// The checks of the act (`engine::typed::DocInvariants`): the period, the posted
/// waybills of the organization, of the period and of the vehicle, each once.
impl DocInvariants for FuelWriteoffAct {
    type Reading = DocDraft<FuelWriteoffAct>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        // No materially responsible person on the act.
        engine::people::check_commission(
            ActTables::F.commission,
            &doc.tables.commission,
            None,
            errors,
        );
        let (from, to) = period(&doc.doc)?;
        if from > to {
            errors.push(FieldError::new(
                ActHeader::F.period_from.name(),
                "Початок періоду пізніше за дату акта",
            ));
        }
        let rows = &doc.tables.lines;
        if rows.is_empty() {
            errors.push(FieldError::new(
                T.lines.name(),
                "Додайте подорожні листи: «Заповнити за подорожніми листами»",
            ));
        }
        let vehicle = doc.header.vehicle;
        let mut seen: Vec<Id> = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let path = format!("{}[{i}].{}", T.lines.name(), ActLine::F.waybill.name());
            let msg = |m: String| format!("Подорожні листи, рядок {}: {m}", i + 1);
            let Some(id) = r.waybill.map(|w| w.id()) else {
                continue;
            };
            if seen.contains(&id) {
                errors.push(FieldError::new(path, msg("лист уже є в акті".into())));
                continue;
            }
            seen.push(id);
            let Some(w) = ctx.document_opt(&id)? else {
                errors.push(FieldError::new(
                    path,
                    msg("подорожній лист не знайдено".into()),
                ));
                continue;
            };
            if w.doc_type != Waybill::CODE || w.org != doc.doc.org {
                errors.push(FieldError::new(
                    path,
                    msg("це не подорожній лист організації".into()),
                ));
            } else if !w.is_posted() || w.deletion_mark {
                errors.push(FieldError::new(
                    path,
                    msg(format!("лист {} не проведено", w.number)),
                ));
            } else if w.date < from || w.date > to {
                errors.push(FieldError::new(
                    path,
                    msg(format!(
                        "лист {} від {} поза періодом акта",
                        w.number,
                        kernel::format_date_ua(w.date)
                    )),
                ));
            } else if vehicle.is_some() && w.header.read(WaybillHeader::F.vehicle)? != vehicle {
                errors.push(FieldError::new(
                    path,
                    msg(format!("лист {} іншого ТЗ", w.number)),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type (the extension `crate::extensions::vehicle` puts the acts on the
/// vehicle card); its print form is registered by `documents::register`.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(FuelWriteoffActType)
        .place("inventory", 56)
        .typed::<FuelWriteoffAct>()
        .invariants()
        // The act covers the fuel of a month, so the core counts it among the documents that move
        // the stock (Інструкція № 291 субрах. 203; МР № 2 п. 5.3). The entries themselves are those
        // of the waybills.
        .moves_stock()
        // The act writes no entries of its own, so posting it without records is legal:
        // `engine.posted_has_movements`.
        .legal_path("engine.posted_has_movements");
}

/// The acts of a vehicle in the related objects of its card.
pub(crate) fn related() -> engine::meta::RelatedMeta {
    engine::meta::RelatedMeta::document(DOC_TYPE, ActHeader::F.vehicle.name(), "")
}
