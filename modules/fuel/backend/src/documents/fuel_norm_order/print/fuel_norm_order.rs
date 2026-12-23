//! «Норми витрат палива (додаток до наказу)» (`fuel.norm_order`, the default form of the order):
//! the norms of the vehicles and the correction coefficients with their terms, signed by the head.
//! The data of the template is a structure ([`OrderPrint`]).
//!
//! When the order has a trailer, the table shows the trailer mass Gпр, its norm Hg and the road
//! train norm Hsап = Hs + Hg × Gпр: the order approves every part of the norm that the waybills
//! apply (МР п. 3.5.8, п. 4.4; Закон № 996-XIV ст. 9 ч. 2).

use engine::Party;
use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Col, Frame, Signature, Table};
use print::format;
use serde::Serialize;

use crate::documents::fuel_norm_order::{NormOrderHeader, T};
use crate::domain::norms::{self, trailer_part};
use crate::print::common::{document, name, plain};

pub const NORM_ORDER: &str = "fuel.norm_order";

const ORDER_TEMPLATE: &str = include_str!("../../../../templates/fuel_norm_order.typ");

/// The data of the template `fuel_norm_order.typ`.
#[derive(Serialize)]
struct OrderPrint {
    frame: Frame,
    title: &'static str,
    subtitle: String,
    number: String,
    date: String,
    org: Party,
    basis: String,
    norms: Table,
    /// `null` without coefficients.
    coefficients: Option<Table>,
    note: &'static str,
    signatures: [Signature; 1],
}

/// «Додаток до наказу про норми витрат палива».
pub struct NormOrderForm;

impl PrintForm for NormOrderForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(NORM_ORDER, "Норми витрат палива (додаток до наказу)")
            .document(crate::documents::fuel_norm_order::DOC_TYPE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Норми витрат палива транспортних засобів";
        let doc = document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let header = NormOrderHeader::read_draft(&doc.header).strict()?;
        let rows = doc.table_draft(T.norms).strict()?;
        // Trailer columns appear only when the order has a trailer.
        let trailers = rows
            .iter()
            .any(|r| trailer_part(r.trailer_mass, r.trailer_norm).is_some());
        let mut cols = vec![
            Col::center("№"),
            Col::text("Транспортний засіб", 3),
            Col::number("Hs, л/100 км"),
            Col::number("Hw, л/100 ткм"),
            Col::number("Hw за містом"),
        ];
        if trailers {
            cols.extend([
                Col::number("Gпр, т"),
                Col::number("Hg, л/100 ткм"),
                Col::number("Hsап, л/100 км"),
            ]);
        }
        cols.extend([
            Col::number("Hоб, л/год"),
            Col::number("Hон, л/год"),
            Col::text("Джерело норми", 2),
        ]);
        let mut norms_t = Table::new(cols).size(75);
        for (i, r) in rows.iter().enumerate() {
            let mut cells = vec![
                (i + 1).to_string(),
                name(ctx, r.vehicle.map(|v| v.id()))?,
                plain(r.base_norm),
                plain(r.transport_norm),
                plain(r.transport_norm_outside),
            ];
            if trailers {
                // Hsап = Hs + Hg × Gпр (МР п. 4.4). Without Hs or without the trailer part the cell
                // stays blank, because Hsап is not Hg × Gпр.
                let road_train = match (r.base_norm, trailer_part(r.trailer_mass, r.trailer_norm)) {
                    (Some(hs), Some(t)) => norms::norm_text(hs + t),
                    _ => String::new(),
                };
                cells.extend([plain(r.trailer_mass), plain(r.trailer_norm), road_train]);
            }
            cells.extend([
                plain(r.equipment_norm),
                plain(r.heater_norm),
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                r.norm_source.clone().unwrap_or_default(),
            ]);
            norms_t.row(cells);
        }
        norms_t.fit_width(data::PORTRAIT_WIDTH_MM);
        let mut coef = Table::new(vec![
            Col::text("Транспортний засіб", 2),
            Col::text("Коефіцієнт (пункт МР)", 3),
            Col::number("%"),
            Col::center("Діє з"),
            Col::center("Діє по"),
            Col::text("Обґрунтування", 2),
        ])
        .size(75);
        let coefficients = doc.table_draft(T.coefficients).strict()?;
        for r in &coefficients {
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            let k = r.code.map(|c| c.title()).unwrap_or_default();
            let vehicle = match r.vehicle {
                Some(v) => name(ctx, Some(v.id()))?,
                None => "Усі ТЗ наказу".into(),
            };
            coef.row(vec![
                vehicle,
                k,
                plain(r.percent),
                // saturate: a blank date in a draft prints blank
                r.date_from.map(format::date).unwrap_or_default(),
                // saturate: a blank date in a draft prints blank
                r.date_to.map(format::date).unwrap_or_default(),
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                r.comment.clone().unwrap_or_default(),
            ]);
        }
        coef.fit_width(data::PORTRAIT_WIDTH_MM);
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let order = header.order_number.unwrap_or_default();
        // The approver of the order is shown with the position on the date of the order and the
        // name from the person card; without an approver it is the head of the organization from
        // its card.
        let signature = match engine::people::signatory_of(ctx, header.approved_by, doc.date)? {
            Some(p) => Signature::of("Керівник", Some(&p)),
            None => Signature::new("Керівник", data::head_position(&org), &org.director_name),
        };
        let data = OrderPrint {
            frame: Frame::document(ctx, doc, title),
            title,
            subtitle: format!(
                "Додаток до наказу{} від {}; діють з {}",
                if order.trim().is_empty() {
                    String::new()
                } else {
                    format!(" № {}", order.trim())
                },
                format::date(doc.date),
                format::date(doc.date)
            ),
            number: doc.number.clone(),
            date: format::date_long(doc.date),
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            basis: header.basis.unwrap_or_default(),
            norms: norms_t,
            coefficients: (!coefficients.is_empty()).then_some(coef),
            note: if trailers {
                "Норми встановлено наказом підприємства за Методичними рекомендаціями з нормування витрат палива (ДП «ДержавтотрансНДІпроект», ред. 1 від 17.11.2023, рекомендаційні; п. 3.5.8). Норма автопоїзда Hsап = Hs + Hg × Gпр (п. 4.4). Сумарний коефіцієнт ділянки — сума надбавок і знижок (п. 3.3)"
            } else {
                "Норми встановлено наказом підприємства за Методичними рекомендаціями з нормування витрат палива (ДП «ДержавтотрансНДІпроект», ред. 1 від 17.11.2023, рекомендаційні; п. 3.5.8). Сумарний коефіцієнт ділянки — сума надбавок і знижок (п. 3.3)"
            },
            signatures: [signature],
            org,
        };
        data::source(
            ORDER_TEMPLATE,
            &data,
            data::document_file_name("Норми витрат палива", doc),
        )
    }
}
