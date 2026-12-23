//! «Акт списання паливно-мастильних матеріалів» (`fuel.writeoff_act`, the default form of the act):
//! the posted waybills grouped by vehicle and fuel, the amounts within and above the norm, the
//! commission and the approval of the head (Закон № 996-XIV, ст. 9; Положення № 88, п. 2.1, 2.3).
//! The data of the template is a structure ([`ActPrint`]).

use engine::Party;
use engine::core_catalogs::VehicleData;
use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Col, Frame, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::fuel_writeoff_act::{self as act, ActHeader, ActLine, ActTables, T};
use crate::domain::norms::{self, Km};
use crate::print::common::{document, litres, name, plain};

pub const ACT: &str = "fuel.writeoff_act";

const ACT_TEMPLATE: &str = include_str!("../../../../templates/fuel_writeoff_act.typ");

/// «Затверджую»: the position and the name of the head.
#[derive(Serialize)]
struct Approve {
    position: String,
    name: engine::kernel::SignatoryName,
}

/// The data of the template `fuel_writeoff_act.typ`.
#[derive(Serialize)]
struct ActPrint {
    frame: Frame,
    title: &'static str,
    number: String,
    date: String,
    org: Party,
    approve: Approve,
    period: String,
    vehicle: String,
    commission: String,
    opening: &'static str,
    lines: Table,
    /// `[label, amount]`.
    totals: [(&'static str, String); 2],
    words: String,
    /// The commission (`print::commission::signatures`).
    signatures: Vec<Value>,
    comment: String,
}

/// «Акт списання паливно-мастильних матеріалів».
pub struct WriteoffActForm;

impl PrintForm for WriteoffActForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ACT, "Акт списання паливно-мастильних матеріалів")
            .document(act::DOC_TYPE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Акт списання паливно-мастильних матеріалів";
        let doc = document(input, title)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let (from, to) = act::period(doc)?;
        let header = ActHeader::read_draft(&doc.header).strict()?;
        let mut table = Table::new(vec![
            Col::text("ТЗ, пальне / подорожній лист", 3),
            Col::center("Дата"),
            Col::text("Водій", 2),
            Col::number("Км"),
            Col::number("Норма, л"),
            Col::number("Факт, л"),
            Col::number("Понад норму, л"),
            Col::number("Сума, грн"),
            Col::center("Дт рахунку"),
        ])
        .size(75);
        // Vehicle and fuel → lines.
        let rows = doc.table_draft(T.lines).strict()?;
        type Line = <ActLine as FieldSet>::Draft;
        let mut groups: Vec<((String, String), Vec<&Line>)> = Vec::new();
        for r in &rows {
            let key = (
                name(ctx, r.vehicle.map(|v| v.id()))?,
                name(ctx, r.item.map(|i| i.id()))?,
            );
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, v)) => v.push(r),
                None => groups.push((key, vec![r])),
            }
        }
        let mut total = Amount::ZERO;
        let mut over_total = Amount::ZERO;
        for ((vehicle, item), rows) in &groups {
            let card = match rows.first().and_then(|r| r.vehicle) {
                Some(v) => ctx.catalog_item_opt(&v.id())?,
                None => None,
            };
            let reg = match card {
                Some(v) => v.data_draft::<VehicleData>().strict()?.reg_number,
                None => None,
            }
            // saturate: a vehicle without its registration number is printed blank
            .unwrap_or_default();
            let (mut km, mut norm, mut actual, mut over, mut amount) =
                (Km::ZERO, Qty::ZERO, Qty::ZERO, Qty::ZERO, Amount::ZERO);
            let mut lines = Vec::new();
            for r in rows {
                let number = match r.waybill {
                    Some(w) => ctx
                        .document_opt(&w.id())?
                        .map(|d| d.number)
                        // saturate: a waybill that is not found (deleted) prints no number
                        .unwrap_or_default(),
                    None => String::new(),
                };
                // saturate: a blank field of a draft prints as zero, as the form shows it
                let qty = |q: Option<Qty>| q.unwrap_or(Qty::ZERO);
                // saturate: a blank field of a draft prints as zero, as the form shows it
                let sum = |a: Option<Amount>| a.unwrap_or(Amount::ZERO);
                // saturate: a blank field of a draft prints as zero, as the form shows it
                km += r.km.unwrap_or_default();
                norm += qty(r.norm_qty);
                actual += qty(r.actual_qty);
                over += qty(r.over_norm_qty);
                amount += sum(r.amount);
                over_total += sum(r.over_norm_amount);
                lines.push(vec![
                    format!("Подорожній лист {number}"),
                    // saturate: a blank date in a draft prints blank
                    r.date.map(format::date).unwrap_or_default(),
                    name(ctx, r.driver.map(|d| d.id()))?,
                    plain(r.km),
                    litres(qty(r.norm_qty)),
                    litres(qty(r.actual_qty)),
                    litres(qty(r.over_norm_qty)),
                    format::amount(sum(r.amount)),
                    // saturate: a blank text field of a draft prints blank, to be filled in by hand
                    r.account.clone().unwrap_or_default(),
                ]);
            }
            total += amount;
            let head = if reg.is_empty() || vehicle.contains(&reg) {
                format!("{vehicle}, {item}")
            } else {
                format!("{vehicle} ({reg}), {item}")
            };
            table.level_row(
                0,
                true,
                vec![
                    head,
                    String::new(),
                    String::new(),
                    norms::plain(km),
                    litres(norm),
                    litres(actual),
                    litres(over),
                    format::amount(amount),
                    String::new(),
                ],
            );
            for l in lines {
                table.level_row(1, false, l);
            }
        }
        table.fit_width(data::LANDSCAPE_WIDTH_MM);
        let members =
            print::commission::members_of(ctx, &doc.table(ActTables::F.commission)?, doc.date)?;
        // The line «Комісія» of the form: the members as the signatures name them.
        let commission = members
            .iter()
            .map(print::commission::Member::text)
            .collect::<Vec<_>>()
            .join(", ");
        let signatures = print::commission::signatures(&members);
        // The approver of the act is shown with the position on the date of the act and the name
        // from the person card; without an approver it is the head of the organization from its
        // card.
        let approve = match engine::people::signatory_of(ctx, header.approved_by, doc.date)? {
            Some(p) => Approve {
                name: p.signature(),
                position: p.position,
            },
            None => Approve {
                position: data::head_position(&org).to_string(),
                name: org.director_name.clone(),
            },
        };
        let data = ActPrint {
            frame: Frame::document(ctx, doc, title).landscape(true),
            title,
            number: doc.number.clone(),
            date: format::date_long(doc.date),
            approve,
            period: format::date_range(from, to),
            vehicle: name(ctx, header.vehicle.map(|v| v.id()))?,
            commission,
            opening: "Комісія перевірила подорожні листи за період і встановила, що паливно-мастильні матеріали, наведені нижче, використано на господарські потреби підприємства і підлягають списанню.",
            lines: table,
            totals: [
                ("Усього списано", format::amount(total)),
                ("у тому числі понад норму", format::amount(over_total)),
            ],
            words: words::words_uah(total),
            signatures,
            comment: doc.comment.clone(),
            org,
        };
        data::source(ACT_TEMPLATE, &data, data::document_file_name(title, doc))
    }
}
