//! «Довідка-розрахунок розподілу додаткових витрат на придбання»: the print form of «Додаткові
//! витрати на придбання» (`trade.additional_costs`), the internal primary document that distributes
//! the costs of a purchase between the goods of the receipts. The original document is the
//! supplier's (an act, an invoice, an insurance policy) or the correction sheet of a customs
//! declaration, and the form names it as the basis.
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title, number and date; the buyer (the
//! organization) and the supplier with their codes; the content of the operation (the basis, the
//! distribution method, and the goods of every receipt with the unit, quantity, amount, weight and
//! share of the costs); the totals and the amount in words; the positions and names of the
//! responsible persons with places to sign.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Col, Frame, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::additional_costs::{
    AdditionalCostsHeader, AdditionalCostsTables, AdditionalCostsTotals, Allocation, CostKind,
};
use crate::documents::codes::ADDITIONAL_COSTS;

/// Code of the form.
pub const ADDITIONAL_COSTS_ALLOCATION: &str = "trade.additional_costs_allocation";

const TEMPLATE: &str = include_str!("../../../../templates/additional_costs_allocation.typ");

/// «Довідка-розрахунок розподілу додаткових витрат на придбання».
pub struct AllocationNote;

/// The data of the form (`templates/additional_costs_allocation.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NoteData<'a> {
    frame: Frame,
    title: &'static str,
    subtitle: &'static str,
    number: &'a str,
    date: String,
    org: &'a Party,
    counterparty: &'a Party,
    info: Vec<[String; 2]>,
    lines: Table,
    totals: Vec<[String; 2]>,
    words: String,
    signatures: Vec<Value>,
    comment: &'a str,
}

/// Formats an amount; a blank one (a share not distributed yet) prints as «0,00».
fn amount_text(v: Option<Amount>) -> String {
    match v {
        Some(a) => format::amount(a),
        None => format::amount(Amount::ZERO),
    }
}

/// Formats a quantity or a weight; a blank one gives an empty cell.
fn qty_text(v: Option<Qty>) -> String {
    match v {
        Some(q) => format::qty(q),
        None => String::new(),
    }
}

impl PrintForm for AllocationNote {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            ADDITIONAL_COSTS_ALLOCATION,
            "Довідка-розрахунок розподілу додаткових витрат на придбання",
        )
        .document(ADDITIONAL_COSTS)
        .default_form()
        .primary_document()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Довідка-розрахунок розподілу додаткових витрат» друкується з документа",
            ));
        };
        let f = AdditionalCostsHeader::F;
        let h = AdditionalCostsHeader::read_draft(&doc.header).strict()?;
        let title = "Довідка-розрахунок розподілу додаткових витрат на придбання";
        let org = ctx.organization(&doc.org, doc.date)?;
        let Some(cp_ref) = h.counterparty else {
            return Err(Error::field(f.counterparty.name(), "Оберіть постачальника"));
        };
        let cp = ctx.party(&cp_ref.id(), doc.date)?;
        // A blank kind means the field's default value, «Послуги».
        let kind = match h.kind {
            Some(k) => k,
            None => CostKind::Services,
        };
        let basis = match kind {
            CostKind::Customs => match h.declaration_number.as_deref().map(str::trim) {
                Some(n) if !n.is_empty() => format!("аркуш коригування до митної декларації № {n}"),
                _ => "—".to_string(),
            },
            CostKind::Services => match (h.supplier_number, h.supplier_date) {
                (Some(n), Some(d)) if !n.trim().is_empty() => {
                    format!("№ {} від {}", n.trim(), format::date(d))
                }
                (Some(n), None) if !n.trim().is_empty() => format!("№ {}", n.trim()),
                _ => "—".to_string(),
            },
        };
        let subtitle = match kind {
            CostKind::Services => "Транспортно-заготівельні витрати",
            CostKind::Customs => "Доплата митних платежів за аркушем коригування митної декларації",
        };
        let method = match h.allocation {
            // A blank method means the field's default value, «За сумою».
            Some(Allocation::ByAmount) | None => "пропорційно вартості товарів",
            Some(Allocation::ByQty) => "пропорційно кількості товарів",
            Some(Allocation::ByWeight) => "пропорційно вазі товарів",
        };
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Надходження", 2),
            Col::text("Товар", 3),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Вартість, грн"),
            Col::number("Вага, кг"),
            Col::number("Витрати, грн"),
        ]);
        let rows = doc.table_draft(AdditionalCostsTables::F.goods).strict()?;
        for (i, r) in rows.iter().enumerate() {
            let (name, unit) = crate::print::common::item_name_unit(ctx, r.item.map(|it| it.id()))?;
            let receipt = match r.receipt {
                Some(rc) => crate::print::common::document_reference(ctx, &rc.id())?,
                None => String::new(),
            };
            table.row(vec![
                (i + 1).to_string(),
                receipt,
                name,
                unit,
                qty_text(r.qty),
                amount_text(r.received),
                qty_text(r.weight),
                amount_text(r.cost_share),
            ]);
        }
        table.fit_width(data::PORTRAIT_WIDTH_MM);
        let t = AdditionalCostsTotals::read_draft(&doc.totals).strict()?;
        let total = match t.total {
            Some(a) => a,
            None => Amount::ZERO,
        };
        let data = NoteData {
            frame: Frame::document(ctx, doc, title),
            title,
            subtitle,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            counterparty: &cp,
            info: vec![
                ["Документ постачальника (підстава)".to_string(), basis],
                ["Спосіб розподілу".to_string(), method.to_string()],
                [
                    "Норма".to_string(),
                    "НП(С)БО 9 «Запаси», п. 9 (первісна вартість запасів)".to_string(),
                ],
            ],
            lines: table,
            totals: vec![
                ["Витрати без ПДВ".to_string(), amount_text(t.amount)],
                ["ПДВ".to_string(), amount_text(h.vat)],
                ["Разом з ПДВ".to_string(), format::amount(total)],
            ],
            words: words::words_uah(total),
            signatures: vec![
                data::signature(
                    "Головний бухгалтер",
                    "",
                    &engine::kernel::SignatoryName::BLANK,
                ),
                data::signature(
                    "Відповідальна особа",
                    "",
                    &engine::kernel::SignatoryName::BLANK,
                ),
            ],
            comment: &doc.comment,
        };
        data::source(TEMPLATE, &data, data::document_file_name(title, doc))
    }
}
