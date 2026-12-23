//! Print forms of «Подорожній лист»: the form of a car or bus ([`fuel.waybill_car`], the default)
//! and the landscape form of a truck, dump truck or special vehicle ([`fuel.waybill_truck`]); both
//! are built by one function from the waybill and the vehicle card, the truck form with the cargo,
//! t·km and the work of the equipment. The data of the template is a structure ([`WaybillPrint`]).
//!
//! There are no standard forms of waybills any more (the forms of the order Мінтрансу і Мінстату
//! від 29.12.1995 № 488/346 and form № 3 of the order Держкомстату від 17.02.1998 № 74 were
//! cancelled by the orders від 10.12.2013 № 1005/1454 and Держстату від 19.03.2013 № 95), so the
//! forms are the enterprise's own, with the mandatory details of a primary document (Закон
//! № 996-XIV, ст. 9: the title, the date and number, the enterprise, the content and volume of the
//! operation with units, the persons responsible with their signatures) and the structure of the
//! former forms.

pub mod waybill_car;
pub mod waybill_truck;

use engine::Party;
use engine::core_catalogs::{VehicleData, VehicleType};
use engine::prelude::*;
use engine::typed::{FieldSet, Kind, TypedRow};
use print::data::{self, Col, Frame, Signature, Table};
use print::format;
use serde::Serialize;

use crate::documents::waybill::meta::{OverNormReason, T, WaybillHeader};
use crate::domain::norms::{self, Part};
use crate::model::catalogs::VehicleFuelData;
use crate::model::catalogs::fuel_card::card_of;
use crate::print::common::{litres, litres_opt, name, plain};

const WAYBILL_TEMPLATE: &str = include_str!("../../../../templates/waybill.typ");

/// Whether a vehicle prints on the truck form.
fn is_truck_type(t: Option<VehicleType>) -> bool {
    match t {
        Some(VehicleType::Truck | VehicleType::DumpTruck | VehicleType::Special) => true,
        Some(VehicleType::Car | VehicleType::Bus) | None => false,
    }
}

/// Whether a waybill prints on the truck form.
fn is_truck(ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
    // A draft without a vehicle prints the car form.
    let t = match doc.header.read(WaybillHeader::F.vehicle)? {
        Some(v) => match ctx.catalog_item_opt(&v.id())? {
            Some(i) => i.data_draft::<VehicleData>().strict()?.vehicle_type,
            None => None,
        },
        None => None,
    };
    Ok(is_truck_type(t))
}

/// The data of the template `waybill.typ`.
#[derive(Serialize)]
struct WaybillPrint {
    frame: Frame,
    title: &'static str,
    number: String,
    date: String,
    org: Party,
    /// `[label, value]` of the vehicle.
    vehicle: [(&'static str, String); 6],
    /// `[label, value]` of the driver and the norms.
    driver: [(&'static str, String); 4],
    motion: Table,
    fuel: Table,
    /// `null` without refuels.
    refuels: Option<Table>,
    routes: Table,
    calc: Table,
    /// `[label, value]` pairs of the truck's work (the truck form only).
    equipment: Vec<(&'static str, String)>,
    account: String,
    #[serde(rename = "overNorm")]
    over_norm: String,
    temperature: String,
    marks: [&'static str; 2],
    signatures: Vec<Signature>,
    landscape: bool,
    comment: String,
}

/// The data of the form of a car (`truck = false`) or of a truck.
fn build_waybill(ctx: &PrintCtx<'_>, doc: &Document, truck: bool) -> Result<PrintSource> {
    let title = if truck {
        "Подорожній лист вантажного автомобіля"
    } else {
        "Подорожній лист службового легкового автомобіля"
    };
    let f = WaybillHeader::F;
    let h = WaybillHeader::read_draft(&doc.header).strict()?;
    let org = ctx.organization(&doc.org, doc.date)?;
    let vehicle = match h.vehicle {
        Some(v) => ctx.catalog_item_opt(&v.id())?,
        None => None,
    };
    // saturate: a blank text field of a draft prints blank, to be filled in by hand
    let vd = vehicle.as_ref().map(|v| v.data.clone()).unwrap_or_default();
    let card = VehicleData::read_draft(&vd).strict()?;
    let fuel_card = VehicleFuelData::read_draft(&vd).strict()?;
    let driver_id = h.driver.map(|d| d.id());
    let driver = name(ctx, driver_id)?;
    let tab_number = match driver_id {
        Some(d) => ctx
            .catalog_item_opt(&d)?
            .map(|e| e.code)
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            .unwrap_or_default(),
        None => String::new(),
    };
    // saturate: a blank return date is the date of the waybill (a one-day trip)
    let date_to = h.date_to.unwrap_or(doc.date);
    let period = if date_to == doc.date {
        format::date(doc.date)
    } else {
        format::date_range(doc.date, date_to)
    };
    let vehicle_type = card
        .vehicle_type
        .map(|t| t.label().to_string())
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        .unwrap_or_default();
    let formula = norms::Formula::of_vehicle_type(card.vehicle_type);
    // motion
    let mut motion = Table::new(vec![
        Col::text("Показник", 2),
        Col::center("Виїзд"),
        Col::center("Повернення"),
        Col::center("Пробіг, км"),
    ])
    .size(75);
    motion.row(vec![
        "Дата і час".into(),
        format!(
            "{} {}",
            format::date(doc.date),
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            h.time_out.clone().unwrap_or_default()
        )
        .trim()
        .to_string(),
        format!(
            "{} {}",
            format::date(date_to),
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            h.time_in.clone().unwrap_or_default()
        )
        .trim()
        .to_string(),
        String::new(),
    ]);
    motion.row(vec![
        "Показник одометра, км".into(),
        plain(h.odometer_out),
        plain(h.odometer_in),
        plain(h.mileage),
    ]);
    // The truck form is landscape: motion and fuel side by side.
    let half = data::LANDSCAPE_WIDTH_MM / 2 - 5;
    motion.fit_width(if truck { half } else { data::PORTRAIT_WIDTH_MM });
    // fuel
    // saturate: a blank field of a draft prints as zero, as the form shows it
    let over = h.over_norm_qty.unwrap_or(Qty::ZERO);
    // saturate: a blank field of a draft prints as zero, as the form shows it
    let economy = h.economy_qty.unwrap_or(Qty::ZERO);
    let mut fuel = Table::new(vec![
        Col::text("Пальне", 1),
        Col::number("Залишок при виїзді"),
        Col::number("Заправлено"),
        // term-exception: pry-zakrytti: a column of the official form, line 12 «Залишок: … при
        // поверненні» of the standard form № 3 of the waybill (наказ Держкомстату № 74, z0149-98;
        // verified)
        Col::number("Залишок при поверненні"),
        Col::number("За нормою"),
        Col::number("Фактично"),
        Col::number(if economy.is_positive() {
            "Економія"
        } else {
            "Перевитрата"
        }),
    ])
    .size(75);
    fuel.row(vec![
        name(ctx, h.fuel_item.map(|i| i.id()))?,
        litres_opt(h.fuel_out),
        litres_opt(h.refuel_qty),
        litres_opt(h.fuel_in),
        litres_opt(h.norm_qty),
        litres_opt(h.actual_qty),
        litres(if economy.is_positive() { economy } else { over }),
    ]);
    fuel.fit_width(if truck { half } else { data::PORTRAIT_WIDTH_MM });
    // refuels
    let mut refuels = Table::new(vec![
        Col::center("№"),
        Col::text("Джерело заправки", 2),
        Col::number("Кількість, л"),
        Col::text("Талони / картка", 2),
    ])
    .size(75);
    let refuel_rows = doc.table_draft(T.refuels).strict()?;
    for (i, r) in refuel_rows.iter().enumerate() {
        let mut marks = Vec::new();
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let coupons = r.coupon_numbers.clone().unwrap_or_default();
        if !coupons.trim().is_empty() {
            marks.push(format!("талони {}", coupons.trim()));
        }
        if let Some(card) = r.fuel_card
            && let Some(c) = ctx.catalog_item_opt(&card.id())?
        {
            marks.push(format!(
                "картка …{}",
                card_of(&c)?
                    .number
                    // saturate: a blank text field of a draft prints blank, to be filled in by hand
                    .unwrap_or_default()
                    .trim_start_matches('…')
            ));
        }
        refuels.row(vec![
            (i + 1).to_string(),
            name(ctx, r.source.map(|s| s.id()))?,
            // saturate: a blank field of a draft prints as zero, as the form shows it
            litres(r.qty.unwrap_or(Qty::ZERO)),
            marks.join("; "),
        ]);
    }
    refuels.fit_width(if truck { half } else { data::PORTRAIT_WIDTH_MM });
    // route
    let mut cols = vec![
        Col::center("№"),
        Col::short("Вид ділянки"),
        Col::text("Маршрут", 3),
    ];
    if truck {
        cols.push(Col::text("Вантаж", 2));
    }
    cols.push(Col::number("Км"));
    if truck {
        cols.push(Col::number("Ткм"));
    }
    cols.push(Col::text("Коефіцієнт ділянки", 2));
    let mut routes = Table::new(cols).size(75);
    for (i, r) in doc.table_draft(T.routes).strict()?.iter().enumerate() {
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let kind = r.kind.map(|k| k.print_label()).unwrap_or("");
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let extra = r.extra_code.map(|c| c.title()).unwrap_or_default();
        let mut cells = vec![
            (i + 1).to_string(),
            kind.to_string(),
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            r.description.clone().unwrap_or_default(),
        ];
        if truck {
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            cells.push(r.cargo.clone().unwrap_or_default());
        }
        cells.push(plain(r.km));
        if truck {
            cells.push(plain(r.tkm));
        }
        cells.push(extra);
        routes.row(cells);
    }
    routes.fit_width(if truck {
        data::LANDSCAPE_WIDTH_MM
    } else {
        data::PORTRAIT_WIDTH_MM
    });
    // the norm
    let mut calc = Table::new(vec![
        Col::short("Складова"),
        Col::number("K, %"),
        Col::text("Розрахунок, л", 4),
    ])
    .size(75);
    for r in doc.table_draft(T.norm_calc).strict()? {
        let part = match r.part {
            Some(Part::Equipment) => "Спецобладнання".to_string(),
            Some(Part::Heater) => "Обігрівач".to_string(),
            Some(Part::Route) | None => r
                .kind
                .map(|k| k.print_label().to_string())
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                .unwrap_or_default(),
        };
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        calc.row(vec![part, plain(r.percent), r.formula.unwrap_or_default()]);
    }
    calc.bold_row(vec![
        "Разом за нормою".into(),
        String::new(),
        litres_opt(h.norm_qty),
    ]);
    calc.fit_width(if truck {
        data::LANDSCAPE_WIDTH_MM
    } else {
        data::PORTRAIT_WIDTH_MM
    });
    let order = match h.vehicle {
        Some(v) => crate::model::norms_in_force::norms_on(ctx, &doc.org, v, doc.date)?
            .map(|n| {
                // A truck with a trailer: the norm of the road train the calculation applies and
                // its parts from the order (МР п. 4.4; Закон № 996-XIV ст. 9 ч. 2).
                let road_train = match (n.norm.trailer_mass, n.norm.trailer_norm) {
                    (Some(m), Some(g))
                        if formula == norms::Formula::Transport && n.norm.trailer().is_some() =>
                    {
                        format!(
                            "; причіп: Gпр {} т, Hg {} л/100 ткм; {}",
                            norms::plain(m),
                            norms::norm_text(g),
                            norms::road_train_text(n.norm.base, m, g)
                        )
                    }
                    _ => String::new(),
                };
                format!(
                    "наказ {} (базова норма {} л/100 км{road_train})",
                    n.order_number,
                    norms::norm_text(n.norm.base)
                )
            })
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            .unwrap_or_default(),
        None => String::new(),
    };
    let account = {
        let address = h.expense.as_ref();
        // saturate: a draft without an address prints a blank account
        let a = address.map_or("", |a| a.account.code()).to_string();
        let item = name(
            ctx,
            address.and_then(|a| a.analytics.get(engine::kinds::ExpenseItem::CODE)),
        )?;
        if item.is_empty() {
            a
        } else {
            format!("{a}, {item}")
        }
    };
    let over_text = if over.is_positive() {
        let reason = match h.over_norm_reason {
            Some(OverNormReason::Justified) => "обґрунтовано наказом — витрати діяльності",
            Some(OverNormReason::Driver) => "за рахунок водія (винна особа)",
            Some(OverNormReason::Unjustified) | None => "не обґрунтовано — інші витрати",
        };
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let basis = h.over_norm_basis.clone().unwrap_or_default();
        let mut t = format!("{} л — {reason}", litres(over));
        if !basis.trim().is_empty() {
            t.push_str(&format!(" ({})", basis.trim()));
        }
        if h.conditional_supply == Some(true) {
            t.push_str("; ПЗ з ПДВ (п. 198.5 ПКУ)");
        }
        t
    } else {
        String::new()
    };
    let mut equipment = Vec::new();
    if truck {
        for (label, v) in [
            (f.equipment_hours.label(), plain(h.equipment_hours)),
            (f.heater_hours.label(), plain(h.heater_hours)),
            (f.tkm.label(), plain(h.tkm)),
        ] {
            if !v.is_empty() && v != "0" {
                equipment.push((label, v));
            }
        }
    }
    let signatures = vec![
        Signature::new(
            "Видав (диспетчер, механік)",
            "",
            &engine::kernel::SignatoryName::BLANK,
        ),
        Signature::new("Водій", "", &engine::kernel::SignatoryName::of(&driver)),
        Signature::new(
            "Прийняв (механік)",
            "",
            &engine::kernel::SignatoryName::BLANK,
        ),
        Signature::new("Бухгалтер", "", &org.accountant_name),
    ];
    // saturate: a blank text field of a draft prints blank, to be filled in by hand
    let reg_number = card.reg_number.clone().unwrap_or_default();
    let data = WaybillPrint {
        frame: Frame::document(ctx, doc, title).landscape(truck),
        title,
        number: doc.number.clone(),
        date: format::date_long(doc.date),
        vehicle: [
            (
                "Транспортний засіб",
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                vehicle.as_ref().map(|v| v.name.clone()).unwrap_or_default(),
            ),
            (
                "Марка, модель",
                engine::core_catalogs::vehicle_model_line(&vd)?,
            ),
            ("Державний номер", reg_number),
            ("Тип", vehicle_type),
            (
                "Пальне",
                card.fuel_type
                    .map(|t| t.label().to_string())
                    // saturate: a blank text field of a draft prints blank, to be filled in by hand
                    .unwrap_or_default(),
            ),
            (
                "Підстава користування",
                fuel_card
                    .ownership
                    .map(|o| o.label().to_string())
                    // saturate: a blank text field of a draft prints blank, to be filled in by hand
                    .unwrap_or_default(),
            ),
        ],
        driver: [
            ("Водій", driver),
            ("Табельний номер", tab_number),
            ("Період дії листа", period),
            ("Норми", order),
        ],
        org,
        motion,
        fuel,
        refuels: (!refuel_rows.is_empty()).then_some(refuels),
        routes,
        calc,
        equipment,
        account,
        over_norm: over_text,
        temperature: plain(h.temperature),
        marks: [
            "Технічно справний, виїзд дозволено",
            "Передрейсовий медичний огляд пройшов, до роботи допущений",
        ],
        signatures,
        landscape: truck,
        comment: doc.comment.clone(),
    };
    data::source(
        WAYBILL_TEMPLATE,
        &data,
        data::document_file_name("Подорожній лист", doc),
    )
}
