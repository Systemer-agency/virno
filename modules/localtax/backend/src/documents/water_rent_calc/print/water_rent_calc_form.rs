//! «Розрахунок рентної плати за спеціальне використання води» — the print form of
//! `localtax.water_rent_calc`: a primary document with the mandatory details of ст. 9 Закону
//! № 996-XIV and the lines of додаток 5 до J0800108 with the entries of the document.

use engine::prelude::*;
use engine::typed::{FieldSet, Ref};
use print::data::{self, Col, Frame, Table};
use print::{format, words};

use crate::documents::water_rent_calc::calc::{water_calc, water_pricing};
use crate::documents::water_rent_calc::{WATER_DOC, WaterRentHeader};
use crate::domain::units::CubicMeters;
use crate::domain::water::WaterCoefficient;
use crate::model::catalogs::water_source::PermitKind;
use crate::model::catalogs::{WaterSource, WaterSourceData};
use crate::print::common::{CalcFormData, TEMPLATE, entries, quarter_text, signatures};

pub const WATER_FORM: &str = "localtax.water_rent_calc_form";

pub struct WaterForm;

impl PrintForm for WaterForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(WATER_FORM, "Розрахунок рентної плати за воду")
            .document(WATER_DOC)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal("розрахунок друкується з документа"));
        };
        let title = "Розрахунок рентної плати за спеціальне використання води";
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = WaterRentHeader::read_draft(&doc.header).strict()?;
        let source = match h.water_source.map(|r: Ref<WaterSource>| r.id()) {
            Some(id) => ctx.catalog_item(&id)?,
            None => {
                return Err(Error::field(
                    WaterRentHeader::F.water_source.name(),
                    "Не вказано водний об'єкт",
                ));
            }
        };
        let card = source.data_draft::<WaterSourceData>().strict()?;
        let Some(calc) = water_calc(ctx, doc)? else {
            let reason = match water_pricing(ctx, &source, doc.date)? {
                Err(reason) => reason,
                Ok(_) => "немає даних для розрахунку".to_string(),
            };
            return Err(Error::business(format!(
                "Розрахунок не надрукувати: {reason}"
            )));
        };
        let coefficient = |which: WaterCoefficient| match calc.pricing.coefficient {
            Some((k, value)) if k == which => format::decimal(value.decimal(), 0, 3),
            Some(_) | None => String::new(),
        };
        let m3 = |v: CubicMeters| format!("{} м³", format::decimal(v.value().decimal(), 0, 3));
        let mut t = Table::new(vec![
            Col::center("Рядок"),
            Col::text("Показник", 3),
            Col::number("Значення"),
        ])
        .numbers();
        let limit = calc
            .limit
            .map(m3)
            .unwrap_or_else(|| "не встановлено".into());
        let rows: Vec<(&str, &str, String)> = vec![
            (
                "6",
                "Код водного об'єкта (додаток 16)",
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                card.water_body_code.clone().unwrap_or_default(),
            ),
            ("7", "Установлений річний ліміт використання води", limit),
            ("8", "Обсяг з початку року", m3(calc.cumulative)),
            ("8.1", "у межах ліміту", m3(calc.within)),
            ("8.2", "понад ліміт", m3(calc.over)),
            (
                "9",
                "Ставка рентної плати, грн (ст. 255 ПКУ)",
                format::decimal(calc.pricing.rate.value().decimal(), 2, 4),
            ),
            (
                "10.1",
                "Коефіцієнт для ТЕС з прямоточною системою (п. 255.6 ПКУ)",
                coefficient(WaterCoefficient::Thermal),
            ),
            (
                "10.2",
                "Коефіцієнт для житлово-комунальних підприємств (п. 255.7 ПКУ)",
                coefficient(WaterCoefficient::Housing),
            ),
            (
                "10.3",
                "Без засобів вимірювальної техніки (пп. 255.11.10 ПКУ)",
                coefficient(WaterCoefficient::NoMeter),
            ),
            (
                "10.4",
                "Коефіцієнт понад ліміт (пп. 255.11.13 ПКУ)",
                if calc.over.is_zero() {
                    String::new()
                } else {
                    format::decimal(calc.multiplier.decimal(), 0, 2)
                },
            ),
            (
                "V",
                "Одиниця ставки, м³ (примітка 16 до додатка 5)",
                calc.pricing.divisor.to_string(),
            ),
            (
                "11",
                "Рентна плата з початку року",
                format::amount(calc.cumulative_amount),
            ),
            (
                "12",
                "Рентна плата за попередній період",
                format::amount(calc.previous_amount),
            ),
            ("13", "Рентна плата за квартал", format::amount(calc.amount)),
        ];
        for (n, label, value) in rows {
            t.row(vec![n.to_string(), label.to_string(), value]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let data = CalcFormData {
            frame: Frame::document(ctx, doc, title),
            org,
            title,
            number: doc.number.clone(),
            date: format::date_long(doc.date),
            subtitle: format!(
                "{} (ПКУ ст. 255; додаток 5 до декларації J0800108)",
                quarter_text(doc)
            ),
            info: vec![
                ["Водний об'єкт".into(), source.name.clone()],
                [
                    match card.permit_kind {
                        Some(PermitKind::IntegratedEnvironmental) => {
                            "Інтегрований довкіллєвий дозвіл".into()
                        }
                        Some(PermitKind::SpecialWaterUse) | None => {
                            "Дозвіл на спеціальне водокористування".into()
                        }
                    },
                    format!(
                        "№ {} від {}",
                        // saturate: a blank text field of a draft prints blank, to be filled in by hand
                        card.permit_number.unwrap_or_default(),
                        // saturate: a blank date in a draft prints blank
                        card.permit_date.map(format::date).unwrap_or_default()
                    ),
                ],
                [
                    "Забрано води за квартал".into(),
                    // saturate: a blank field of a draft prints as zero, as the form shows it
                    m3(h.volume.unwrap_or_default()),
                ],
            ],
            lines: t.to_json(),
            totals: vec![
                [
                    "У межах ліміту (витрати)".into(),
                    format::amount(calc.within_amount),
                ],
                ["Понад ліміт".into(), format::amount(calc.over_amount)],
                ["Усього за квартал".into(), format::amount(calc.amount)],
            ],
            words: words::words_uah(calc.amount),
            notes: vec![
                "Рентна плата в межах ліміту — у складі витрат, понад ліміт — з прибутку, що залишається в розпорядженні (пп. 255.11.20 ПКУ)".into(),
            ],
            entries: entries(ctx, doc)?,
            signatures: signatures(ctx, doc)?,
        };
        data::source(TEMPLATE, &data, data::document_file_name(title, doc))
    }
}
