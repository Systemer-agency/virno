//! «Акт приймання-передачі цінностей на відповідальне зберігання» (`template.custody_act`), the
//! default print form of «Операція відповідального зберігання»; for a return it is «Акт повернення
//! цінностей з відповідального зберігання». There is no approved standard form for the act: it is a
//! free-form primary document with the mandatory details of ст. 9 ч. 2 Закону № 996-XIV: the title,
//! number and date; the organization (the custodian) and the owner; the content and volume of the
//! operation in units of measure and in money (with the amount in words); the positions and names
//! of the persons responsible, and their signatures. Rust prepares the data,
//! `templates/template_custody_act.typ` lays it out.

use engine::core_catalogs::ItemData;
use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};
use kernel::{Price, Qty};
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::template_operation::{OperationHeader, OperationTables, TEMPLATE_OPERATION};
use crate::domain::{Operation, line_amount};

/// Code of the form.
pub const TEMPLATE_CUSTODY_ACT: &str = "template.custody_act";

const TEMPLATE: &str = include_str!("../../../../templates/template_custody_act.typ");

/// The print form.
pub struct TemplateCustodyAct;

impl PrintForm for TemplateCustodyAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            TEMPLATE_CUSTODY_ACT,
            "Акт приймання-передачі цінностей на відповідальне зберігання",
        )
        .document(TEMPLATE_OPERATION)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "акт друкується з документа «Операція відповідального зберігання»",
            ));
        };
        // A draft prints too (marked «не проведено»): the document is read as a draft.
        let h = OperationHeader::read_draft(&doc.header).strict()?;
        // saturate: a draft without an operation is an acceptance, the field's default
        // (`default_value` of `OperationHeader::kind`)
        let op = h.kind.unwrap_or(Operation::Receipt);
        let title = match op {
            Operation::Receipt => "Акт приймання-передачі цінностей на відповідальне зберігання",
            Operation::Return => "Акт повернення цінностей з відповідального зберігання",
        };
        let read = ctx.read();
        let org = ctx.organization(&doc.org, doc.date)?;
        let owner = match h.counterparty {
            Some(r) => Some(ctx.party(&r.id(), doc.date)?),
            None => None,
        };
        // The place and the person materially responsible for it (the core card `employee`).
        let mut info: Vec<(String, String)> = Vec::new();
        let mut responsible = (String::new(), engine::kernel::SignatoryName::BLANK);
        if let Some(place) = h.place {
            // The typed card of the place: `ctx.load(r)?` returns the item and its data.
            let place = read.load(place)?;
            info.push((
                "Місце зберігання".into(),
                format!("{}, {}", place.item.name, place.data.address),
            ));
            if let Some(employee) = place.data.responsible {
                let employee = read.catalog_item(&employee.id())?;
                responsible = (
                    // saturate: if the card has no position, the print form leaves it blank to be
                    // filled in by hand
                    engine::people::position_of(&read, &employee)?.unwrap_or_default(),
                    engine::kernel::SignatoryName::of(&employee.name),
                );
            }
        }
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування цінностей", 1),
            Col::center("Од."),
            Col::number("Кількість"),
            Col::number("Ціна"),
            Col::number("Сума"),
        ]);
        let names = ctx.names();
        let mut total = Amount::ZERO;
        let lines = doc.table_draft(OperationTables::F.goods).strict()?;
        for (i, l) in lines.iter().enumerate() {
            // saturate: a draft's blank quantity prints as zero, as the form shows it
            let qty = l.qty.unwrap_or(Qty::ZERO);
            // saturate: so does a blank price
            let price = l.price.unwrap_or(Price::ZERO);
            let amount = line_amount(qty, price);
            total += amount;
            let (item, unit) = match l.item {
                Some(r) => {
                    let item = read.catalog_item(&r.id())?;
                    // The unit by the typed field of the item card of the core.
                    let unit = match item.data.read(ItemData::F.unit)? {
                        Some(u) => names.get(&u.id().to_string()),
                        // An item without a unit: the column stays blank to be filled in by hand.
                        None => String::new(),
                    };
                    (item.name, unit)
                }
                None => (String::new(), String::new()),
            };
            t.row(vec![
                (i + 1).to_string(),
                item,
                unit,
                format::qty(qty),
                format::price(price),
                format::amount(amount),
            ]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        // Who hands over and who accepts: the owner and the custodian change places on a return.
        let (position, name) = (responsible.0.as_str(), &responsible.1);
        let signatures = match op {
            Operation::Receipt => json!([
                data::signature(
                    "Здав (поклажодавець)",
                    "",
                    &engine::kernel::SignatoryName::BLANK
                ),
                data::signature("Прийняв (зберігач)", position, name),
            ]),
            Operation::Return => json!([
                data::signature("Повернув (зберігач)", position, name),
                data::signature(
                    "Отримав (поклажодавець)",
                    "",
                    &engine::kernel::SignatoryName::BLANK
                ),
            ]),
        };
        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "number": doc.number,
            "date": format::date_long(doc.date),
            "org": org,
            "owner": owner,
            "info": info,
            "lines": t.to_json(),
            "totals": [["Разом", format::amount(total)]],
            "words": words::words_uah(total),
            "note": "Цінності не є власністю зберігача й обліковуються на позабалансовому субрахунку 023 «Матеріальні цінності на відповідальному зберіганні» за цінами цього акта (Інструкція № 291, рах. 02); зберігач повертає поклажодавцеві ту саму річ (ЦКУ ст. 949).",
            "signatures": signatures,
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
