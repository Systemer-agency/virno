//! Tax calendar of a legal entity's local taxes: the deadlines of a year's returns and payments,
//! with the amounts accrued, paid and due.
//!
//! Deadlines come from the norms of the module and of the core, read on the date of the obligation:
//! * annual returns J0602008, J0302108, J0303604: 20 February of the year (п. 286.2, пп. 266.7.5,
//!   267.6.4 ПКУ; the norm `localtax.annual_declaration_deadline`); a deadline on a day off moves
//!   to the next working day (п. 49.20);
//! * a new plot or contract: the 20th day of the month after the month of the change (п. 286.4;
//!   `localtax.new_object_declaration_days`); a new object of real estate: 30 calendar days from
//!   the date the right of ownership arose (пп. 266.7.5 абз. 2;
//!   `localtax.new_property_declaration_days`); a car bought during the year: «протягом місяця з
//!   дня виникнення права власності» (пп. 267.6.4), that is the same day of the next month
//!   (unverified);
//! * the land payment: 30 calendar days after the last day of the month (п. 287.3;
//!   `localtax.land_payment_days`);
//! * the property tax and the transport tax: «до 30 числа» of the month after the quarter
//!   (пп. 266.10.1 «б», 267.8.1 «б»; `localtax.quarter_advance_day_before`), that is the 29th (ЗІР
//!   106.08 № 35784);
//! * the environmental tax and the water rent: the return within 40 days after the quarter
//!   (пп. 49.18.2, п. 250.2, 257.5), moved off a day off; the payment within 10 days after the
//!   filing deadline (п. 250.2, 257.5, п. 57.1), by the core's single rule
//!   [`engine::calendar::NormCalendar::declaration_deadlines`], the same as in `fop.calendar.get`
//!   and the tax on withdrawn capital. By default the 10 days count from the unmoved 40th day, as
//!   in the official calendar of the DPS (I кв. 2026: 10.05 → 20.05.2026); with the policy option
//!   `tax.paymentDueFromMovedDeadline` they count from the moved day (21.05.2026).
//!
//! While абз. 13 п. 57.1 ПКУ is in force (from 23.05.2020; the core switch
//! `tax_payment_weekend_shift`), a payment deadline that falls on a day off moves to the next
//! operational day («Якщо граничний строк сплати податкового зобов'язання припадає на вихідний або
//! святковий день, останнім днем сплати … вважається операційний день, що настає за вихідним або
//! святковим днем»); `weekend` marks such a deadline.
//!
//! Paid amounts go to the obligations of the same tax (and community) in the order of their
//! deadlines: the oldest debt is paid first.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, NaiveDate};
use engine::calendar::{FilingPeriod, NormCalendar};
use engine::prelude::*;
use kernel::{Year, dates};
use schemars::JsonSchema;
use serde::Serialize;

use engine::acc;
use engine::kinds::Tax;
use engine::typed::{Kind, Ref};

use super::communities::Communities;
use super::{land, property, transport};
use crate::model::catalogs::{EmissionSource, TerritorialCommunity, WaterSource};
use crate::model::norms::{
    ANNUAL_DECLARATION_DEADLINE, LAND_PAYMENT_DAYS, NEW_OBJECT_DECLARATION_DAYS,
    NEW_PROPERTY_DECLARATION_DAYS, PROPERTY_TRANSPORT_DECLARATION_DEADLINE,
    QUARTER_ADVANCE_DAY_BEFORE,
};
use crate::model::objects::{self, LandKind};
use crate::model::taxes::LocalTax;
use crate::regforms::{j0302006, j0302108, j0303604, j0602008, j0800108};
use crate::registers::localtax_settlements::{self as settlements, LocalTaxSettlement};

/// Day `day` of the month `period`. `code` names the norm that gives the day, for the error about a
/// day the month does not have.
fn day_of(period: Period, day: u32, code: &str) -> Result<NaiveDate> {
    let first = period.first_day();
    NaiveDate::from_ymd_opt(first.year(), first.month(), day).ok_or_else(|| {
        Error::internal(format!(
            "норма «{code}»: числа {day} немає в місяці {}",
            period.label_ua()
        ))
    })
}

/// The annual deadline of the norm `key` ([`ANNUAL_DECLARATION_DEADLINE`] of the land,
/// [`PROPERTY_TRANSPORT_DECLARATION_DEADLINE`] of the property and transport taxes) in force on
/// 1 January of `year` (`ММ-ДД` → the day of `year`).
fn annual_deadline(
    ctx: &ReadCtx<'_>,
    key: engine::norms::Norm<String>,
    year: Year,
) -> Result<NaiveDate> {
    month_day_of(key.code(), &key.on(ctx, year.first_day())?, year)
}

/// The day `ММ-ДД` of the norm `code` in `year`.
fn month_day_of(code: &str, text: &str, year: Year) -> Result<NaiveDate> {
    text.trim()
        .split_once('-')
        .and_then(|(m, d)| NaiveDate::from_ymd_opt(year.get(), m.parse().ok()?, d.parse().ok()?))
        .ok_or_else(|| {
            Error::internal(format!(
                "норма «{code}» має значення «{text}» замість дня року ММ-ДД"
            ))
        })
}

/// The quarters of `year`: the number, the first and the last month.
pub(crate) fn quarters(year: Year) -> impl Iterator<Item = (u32, Period, Period)> {
    year.first_period()
        .through(year.last_period())
        .step_by(3)
        .map(|start| (start.quarter(), start, start.quarter_end()))
}

/// The nominal last day of the quarterly advance of the property and transport taxes for the
/// quarter ending with `end`: «до 30 числа місяця, що настає за звітним кварталом» (пп. 266.10.1
/// «б», 267.8.1 «б» ПКУ), that is the 29th (ЗІР 106.08 № 35784), before `NormCalendar::payment_due`
/// moves it off a day off. `None` if not in force (before 2015).
pub fn quarter_advance_nominal(ctx: &dyn PostingReads, end: Period) -> Result<Option<NaiveDate>> {
    let next = end.next();
    let Some(day) = QUARTER_ADVANCE_DAY_BEFORE.on(ctx, next.first_day())? else {
        return Ok(None);
    };
    let until = day_of(next, day, QUARTER_ADVANCE_DAY_BEFORE.code())?;
    // With «до 30 числа», the last day is the 29th.
    Ok(Some(dates::prev_day(until)))
}

/// The nominal last day of the land payment for the month `p` — «протягом 30 календарних днів,
/// що настають за останнім календарним днем податкового (звітного) місяця» (п. 287.3 ПКУ, the
/// norm `localtax.land_payment_days`), before it is moved off a day off
/// (`NormCalendar::payment_due`).
pub fn land_payment_nominal(ctx: &dyn PostingReads, p: Period) -> Result<NaiveDate> {
    let days = LAND_PAYMENT_DAYS.on(ctx, p.last_day())?;
    Ok(dates::add_days(p.last_day(), days.get()))
}

/// The last days of payment of the months January–December of `year` of the land payment
/// ([`land_payment_nominal`] moved off a day off, абз. 13 п. 57.1 ПКУ).
pub fn land_payment_dues(
    ctx: &dyn PostingReads,
    cal: &NormCalendar,
    year: Year,
) -> Result<[NaiveDate; 12]> {
    let mut dues = [year.first_day(); 12];
    for (due, p) in dues
        .iter_mut()
        .zip(year.first_period().through(year.last_period()))
    {
        *due = cal.payment_due(land_payment_nominal(ctx, p)?);
    }
    Ok(dues)
}

/// The payment deadlines of the quarterly advances I–IV of `year` of the property and transport
/// taxes: [`quarter_advance_nominal`] moved off a day off (абз. 13 п. 57.1 ПКУ). `None` if not in
/// force.
pub fn quarter_advance_dues(
    ctx: &dyn PostingReads,
    cal: &NormCalendar,
    year: Year,
) -> Result<[Option<NaiveDate>; 4]> {
    let mut dues = [None; 4];
    for (due, (_, _, end)) in dues.iter_mut().zip(quarters(year)) {
        *due = quarter_advance_nominal(ctx, end)?.map(|n| cal.payment_due(n));
    }
    Ok(dues)
}

/// The same day of the next month, or its last day if that month is shorter.
fn next_month_same_day(d: NaiveDate) -> NaiveDate {
    // The day cut to the end of a shorter month.
    dates::add_months(d, 1)
}

/// A breakdown of an obligation by community.
#[derive(Debug, Clone, Serialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LocalTaxCommunityPart")]
pub struct CommunityPart {
    pub community: Id,
    pub name: String,
    pub accrued: Amount,
    pub paid: Amount,
    pub balance: Amount,
}

/// The kind of a row of the calendar: `DECLARATION` (a declaration to file) or `PAYMENT` (a
/// payment of a tax).
#[derive(Debug, Clone, Copy, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "LocalTaxObligationKind")]
pub enum ObligationKind {
    Declaration,
    Payment,
}

/// A calendar row's state: `DONE` (filed, that is the form has an exported or accepted package, or
/// paid in full), `DUE` (the deadline has not passed) or `OVERDUE`.
#[derive(Debug, Clone, Copy, Serialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "LocalTaxObligationStatus")]
pub enum Status {
    Done,
    Due,
    Overdue,
}

/// A row of the calendar.
#[derive(Debug, Clone, Serialize, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LocalTaxObligation")]
pub struct Obligation {
    /// `declaration:<форма>:<період>[:<дата події>]` or `payment:<код податку>:<період>`.
    pub key: String,
    /// `DECLARATION` or `PAYMENT`.
    pub kind: ObligationKind,
    pub tax: String,
    pub tax_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    /// `2026`, `2026-Q1`, `2026-01`.
    pub period: String,
    pub label: String,
    /// The last day (moved off a day off).
    pub due: NaiveDate,
    /// The day by the norm before moving.
    pub due_nominal: NaiveDate,
    /// The deadline by the norm falls on a day off.
    pub weekend: bool,
    pub due_note: String,
    pub accrued: Amount,
    pub paid: Amount,
    pub balance: Amount,
    /// `DONE`, `DUE`, `OVERDUE`.
    pub status: Status,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub communities: Vec<CommunityPart>,
}

fn quarter_key(year: Year, q: u32) -> String {
    format!("{year}-Q{q}")
}

/// Accruals and payments of a tax for one budget (a community, or the payer for the
/// environmental tax and the water rent) by date.
#[derive(Default, Debug, Clone)]
struct Flow {
    accruals: Vec<(NaiveDate, Amount)>,
    payments: Vec<(NaiveDate, Amount)>,
}

/// The budget of a flow: the community of a local tax, none for the taxes paid by the payer.
type Budget = Option<Ref<TerritorialCommunity>>;

/// Money flows by (tax, community).
fn flows(ctx: &ReadCtx<'_>, org: &Id) -> Result<BTreeMap<(LocalTax, Budget), Flow>> {
    let mut out: BTreeMap<(LocalTax, Budget), Flow> = BTreeMap::new();
    let mut code_of: BTreeMap<String, LocalTax> = BTreeMap::new();
    for t in LocalTax::ALL {
        if let Some(item) = ctx.catalog_by_code(Tax::CODE, t.code())? {
            code_of.insert(item.id.to_string(), t);
        }
    }
    // Local taxes: the register of settlements by community.
    let f = LocalTaxSettlement::F;
    for m in ctx.movements(&MovementQuery::new(settlements::REGISTER, *org))? {
        let (Some(tax), Some(c)) = (m.row.dim(f.tax.name()), m.row.ref_id(f.community)?) else {
            continue;
        };
        let Some(code) = code_of.get(tax) else {
            continue;
        };
        let flow = out.entry((*code, Some(Ref::new(c)))).or_default();
        let a = m.row.amount(f.amount.name())?;
        if m.sign > 0 {
            flow.accruals.push((m.moment.date, a));
        } else {
            flow.payments.push((m.moment.date, a));
        }
    }
    // The environmental tax and the water rent are read from account 641 by the subconto «Податок».
    // The program reads the entries of each such tax by its subconto (indexes
    // `led_core_gl_entries__ix_dr_sub`, `led_core_gl_entries__ix_cr_sub`), not every entry of 641
    // (ПДФО, ВЗ, ПДВ: 27 тис. рядків на демо-базі виробництва). An entry of two of these taxes is
    // read once.
    let mut entries: BTreeMap<i64, StoredGlEntry> = BTreeMap::new();
    for (id, code) in &code_of {
        if code.local() {
            continue;
        }
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            account: Some(acc::TAXES.code().into()),
            sub_filter: [Some(id.clone()), None, None],
            ..Default::default()
        })? {
            entries.insert(e.id, e);
        }
    }
    for e in entries.into_values() {
        let g = &e.entry;
        let (credit, sub) = if acc::TAXES.is(&g.cr) {
            (true, g.cr_sub[0].clone())
        } else if acc::TAXES.is(&g.dr) {
            (false, g.dr_sub[0].clone())
        } else {
            continue;
        };
        let Some(code) = sub.and_then(|s| code_of.get(&s).copied()) else {
            continue;
        };
        // The local taxes are kept by community above; the rest are paid by the payer.
        if code.local() {
            continue;
        }
        let flow = out.entry((code, None)).or_default();
        if credit {
            flow.accruals.push((e.moment.date, g.amount));
        } else {
            flow.payments.push((e.moment.date, g.amount));
        }
    }
    Ok(out)
}

/// A payment obligation before the allocation of the payments.
struct Pay {
    tax: LocalTax,
    period: String,
    label: String,
    from: NaiveDate,
    to: NaiveDate,
    nominal: NaiveDate,
    note: &'static str,
}

/// The organization's calendar for `year`.
pub fn calendar(ctx: &ReadCtx<'_>, org: &Id, year: Year) -> Result<Vec<Obligation>> {
    let today = ctx.today();
    let mut rows: Vec<Obligation> = Vec::new();
    // The declarations of new objects: the key of the row and the day the right arose.
    let mut events: HashMap<String, NaiveDate> = HashMap::new();
    let mut pays: Vec<Pay> = Vec::new();
    let mut communities = Communities::default();
    let cal = NormCalendar::load(ctx)?;
    let land_day = annual_deadline(ctx, ANNUAL_DECLARATION_DEADLINE, year)?;
    // The returns of the property and transport taxes are «не діє» before 01.01.2015: the program
    // computes neither tax then, so there is no return.
    let pt_day = match PROPERTY_TRANSPORT_DECLARATION_DEADLINE.on(ctx, year.first_day())? {
        Some(text) => Some(month_day_of(
            PROPERTY_TRANSPORT_DECLARATION_DEADLINE.code(),
            &text,
            year,
        )?),
        None => None,
    };
    let day_text = |d: NaiveDate| kernel::format_date_ua(d);
    let declaration =
        |form: &str, tax: LocalTax, label: &str, period: String, nominal: NaiveDate, note: &str| {
            let due = cal.next_working_day(nominal);
            Obligation {
                key: format!("declaration:{form}:{period}"),
                kind: ObligationKind::Declaration,
                tax: tax.code().to_string(),
                tax_label: tax.label().to_string(),
                form: Some(form.to_string()),
                period,
                label: label.to_string(),
                due,
                due_nominal: nominal,
                weekend: due != nominal,
                due_note: note.to_string(),
                accrued: Amount::ZERO,
                paid: Amount::ZERO,
                balance: Amount::ZERO,
                status: Status::Due,
                communities: Vec::new(),
            }
        };
    // --- land payment
    let plots = objects::plots(ctx, org)?;
    let mut land_kinds: Vec<LandKind> = Vec::new();
    for p in &plots {
        let c = communities.get(ctx, p.community)?.clone();
        let Ok(Some(y)) = land::plot_year(ctx, p, &c, year)? else {
            continue;
        };
        if !land_kinds.contains(&y.kind) {
            land_kinds.push(y.kind);
        }
        if year.contains(p.right_date) && p.right_date > year.first_day() {
            let next = Period::of(p.right_date).next();
            let days = NEW_OBJECT_DECLARATION_DAYS.on(ctx, p.right_date)?;
            let nominal = day_of(next, days, NEW_OBJECT_DECLARATION_DAYS.code())?;
            let mut o = declaration(
                j0602008::FORM,
                y.kind.tax(),
                &format!("Декларація з плати за землю: нова ділянка «{}»", p.name),
                year.to_string(),
                nominal,
                "п. 286.4 ПКУ: протягом 20 календарних днів місяця, що настає за місяцем, у якому виникло право",
            );
            o.key = format!("declaration:{}:{year}:{}", j0602008::FORM, p.right_date);
            events.insert(o.key.clone(), p.right_date);
            rows.push(o);
        }
    }
    if !land_kinds.is_empty() {
        rows.push(declaration(
            j0602008::FORM,
            land_kinds[0].tax(),
            "Декларація з плати за землю на рік",
            year.to_string(),
            land_day,
            &format!(
                "п. 286.2 ПКУ: щороку не пізніше {}; п. 49.20 — перенесення з вихідного",
                day_text(land_day)
            ),
        ));
        for kind in &land_kinds {
            for p in year.first_period().through(year.last_period()) {
                let m = p.month();
                let nominal = land_payment_nominal(ctx, p)?;
                pays.push(Pay {
                    tax: kind.tax(),
                    period: format!("{year}-{m:02}"),
                    label: format!("{} за {}", kind.tax().label(), p.label_ua()),
                    from: p.first_day(),
                    to: p.last_day(),
                    nominal,
                    note: "п. 287.3 ПКУ: протягом 30 календарних днів, що настають за останнім днем місяця",
                });
            }
        }
    }
    // --- property tax and transport tax: quarterly advance payments
    let mut quarterly: Vec<LocalTax> = Vec::new();
    let estates = objects::estates(ctx, org)?;
    let mut any_estate = false;
    for e in &estates {
        let c = communities.get(ctx, e.community)?.clone();
        if let Ok(Some(_)) = property::estate_year(ctx, e, &c, year)? {
            any_estate = true;
            if !quarterly.contains(&e.tax()) {
                quarterly.push(e.tax());
            }
            if year.contains(e.owned_from)
                && e.owned_from > year.first_day()
                // «не діє» before 01.01.2015: no event of an object of those years
                && let Some(days) = NEW_PROPERTY_DECLARATION_DAYS.on(ctx, e.owned_from)?
            {
                let mut o = declaration(
                    j0302108::FORM,
                    e.tax(),
                    &format!(
                        "Декларація з податку на нерухоме майно: новий об'єкт «{}»",
                        e.name
                    ),
                    year.to_string(),
                    dates::add_days(e.owned_from, days.get()),
                    "пп. 266.7.5 ПКУ: протягом 30 календарних днів з дня виникнення права власності",
                );
                o.key = format!("declaration:{}:{year}:{}", j0302108::FORM, e.owned_from);
                events.insert(o.key.clone(), e.owned_from);
                rows.push(o);
            }
        }
    }
    if any_estate && let Some(pt_day) = pt_day {
        rows.push(declaration(
            j0302108::FORM,
            LocalTax::PropertyNonResidential,
            "Декларація з податку на нерухоме майно на рік",
            year.to_string(),
            pt_day,
            &format!(
                "пп. 266.7.5 ПКУ: останній день подання — {}; п. 49.20 — перенесення з вихідного",
                day_text(pt_day)
            ),
        ));
    }
    let mut any_car = false;
    for car in objects::cars(ctx, org)? {
        if transport::car_year(ctx, &car, year)?.is_none() {
            continue;
        }
        any_car = true;
        if year.contains(car.registered_on) && car.registered_on > year.first_day() {
            let mut o = declaration(
                j0303604::FORM,
                LocalTax::Transport,
                &format!(
                    "Декларація з транспортного податку: автомобіль «{}»",
                    car.name
                ),
                year.to_string(),
                next_month_same_day(car.registered_on),
                "пп. 267.6.4 ПКУ: протягом місяця з дня виникнення права власності (тлумачення ще звіряємо)",
            );
            o.key = format!(
                "declaration:{}:{year}:{}",
                j0303604::FORM,
                car.registered_on
            );
            events.insert(o.key.clone(), car.registered_on);
            rows.push(o);
        }
    }
    if any_car {
        quarterly.push(LocalTax::Transport);
    }
    if any_car && let Some(pt_day) = pt_day {
        rows.push(declaration(
            j0303604::FORM,
            LocalTax::Transport,
            "Декларація з транспортного податку на рік",
            year.to_string(),
            pt_day,
            &format!(
                "пп. 267.6.4 ПКУ: останній день подання — {}; п. 49.20 — перенесення з вихідного",
                day_text(pt_day)
            ),
        ));
    }
    for tax in &quarterly {
        for (q, start, end) in quarters(year) {
            // «не діє» before 01.01.2015: no advance of a quarter of those years
            let Some(nominal) = quarter_advance_nominal(ctx, end)? else {
                continue;
            };
            pays.push(Pay {
                tax: *tax,
                period: quarter_key(year, q),
                label: format!("{} за {q} квартал {year} р.", tax.label()),
                from: start.first_day(),
                to: end.last_day(),
                nominal,
                note: "пп. 266.10.1 «б», 267.8.1 «б» ПКУ: до 30 числа місяця, що настає за кварталом — останній день 29-те (ЗІР 106.08 № 35784)",
            });
        }
    }
    // --- the environmental tax and the water rent: quarterly declarations
    let quarter_forms = [
        (
            EmissionSource::CODE,
            j0302006::FORM,
            LocalTax::Eco,
            "Декларація екологічного податку",
            "п. 250.2 ПКУ",
        ),
        (
            WaterSource::CODE,
            j0800108::FORM,
            LocalTax::WaterRent,
            "Декларація з рентної плати",
            "п. 257.5 ПКУ",
        ),
    ];
    let count = engine::calendar::PaymentCount::of_policy(&ctx.policy(org, year.last_day())?)?;
    for (catalog, form, tax, title, norm) in quarter_forms {
        if ctx.catalog_items(catalog, Some(org))?.is_empty() {
            continue;
        }
        for (q, start, end) in quarters(year) {
            let nominal = cal.filing_deadline(FilingPeriod::Quarter, end.last_day())?;
            let mut d = declaration(
                form,
                tax,
                &format!("{title} за {q} квартал {year} р."),
                quarter_key(year, q),
                nominal,
                &format!(
                    "пп. 49.18.2, {norm}: протягом 40 календарних днів після кварталу; п. 49.20 — перенесення з вихідного"
                ),
            );
            let deadlines = cal.filing_deadlines(nominal, count)?;
            d.status = Status::Due;
            rows.push(d);
            pays.push(Pay {
                tax,
                period: quarter_key(year, q),
                label: format!("{} за {q} квартал {year} р.", tax.label()),
                from: start.first_day(),
                to: end.last_day(),
                nominal: deadlines.pay_nominal,
                note: match (tax == LocalTax::Eco, count) {
                    (true, engine::calendar::PaymentCount::FromUnmoved) => {
                        "п. 250.2, п. 57.1 ПКУ: протягом 10 календарних днів після граничного строку подання декларації — від 40-го дня, як у податковому календарі ДПС"
                    }
                    (true, engine::calendar::PaymentCount::FromMoved) => {
                        "п. 250.2, п. 57.1 ПКУ: протягом 10 календарних днів після граничного строку подання декларації — від перенесеного з вихідного дня (п. 49.20; облікова політика)"
                    }
                    (false, engine::calendar::PaymentCount::FromUnmoved) => {
                        "п. 257.5, п. 57.1 ПКУ: протягом 10 календарних днів після граничного строку подання декларації — від 40-го дня, як у податковому календарі ДПС"
                    }
                    (false, engine::calendar::PaymentCount::FromMoved) => {
                        "п. 257.5, п. 57.1 ПКУ: протягом 10 календарних днів після граничного строку подання декларації — від перенесеного з вихідного дня (п. 49.20; облікова політика)"
                    }
                },
            });
        }
    }
    // --- amounts: accruals of the period, payments allocated by deadlines
    let money = flows(ctx, org)?;
    let mut names: BTreeMap<Id, String> = BTreeMap::new();
    let mut by_tax: BTreeMap<LocalTax, Vec<usize>> = BTreeMap::new();
    for (i, p) in pays.iter().enumerate() {
        by_tax.entry(p.tax).or_default().push(i);
    }
    let mut payment_rows: Vec<Obligation> = pays
        .iter()
        .map(|p| {
            let due = cal.payment_due(p.nominal);
            Obligation {
                key: format!("payment:{}:{}", p.tax.code(), p.period),
                kind: ObligationKind::Payment,
                tax: p.tax.code().to_string(),
                tax_label: p.tax.label().to_string(),
                form: None,
                period: p.period.clone(),
                label: p.label.clone(),
                due,
                due_nominal: p.nominal,
                weekend: due != p.nominal,
                due_note: format!(
                    "{}; п. 57.1 ПКУ — строк сплати, що припадає на вихідний, переноситься на наступний операційний день",
                    p.note
                ),
                accrued: Amount::ZERO,
                paid: Amount::ZERO,
                balance: Amount::ZERO,
                status: Status::Due,
                communities: Vec::new(),
            }
        })
        .collect();
    // The environmental tax on CO₂, the discharges, the waste and the radioactive waste go with the
    // environmental tax of the quarter (one declaration J0302006).
    for ((tax, community), flow) in &money {
        let code = match tax {
            LocalTax::EcoCo2
            | LocalTax::EcoDischarge
            | LocalTax::EcoWaste
            | LocalTax::EcoRadioactive => LocalTax::Eco,
            LocalTax::LandTax
            | LocalTax::LandRent
            | LocalTax::PropertyResidential
            | LocalTax::PropertyNonResidential
            | LocalTax::Transport
            | LocalTax::Eco
            | LocalTax::WaterRent => *tax,
        };
        let Some(idx) = by_tax.get(&code) else {
            continue;
        };
        let mut parts: Vec<(usize, Amount, Amount)> = idx
            .iter()
            .map(|i| {
                let p = &pays[*i];
                let accrued = flow
                    .accruals
                    .iter()
                    .filter(|(d, _)| *d >= p.from && *d <= p.to)
                    .fold(Amount::ZERO, |a, (_, v)| a + *v);
                (*i, accrued, Amount::ZERO)
            })
            .collect();
        // The oldest debt first: payments fill the accrued obligations in the order of deadlines.
        let jan1 = year.first_day();
        let sum = |v: &[(NaiveDate, Amount)], before: bool| {
            v.iter()
                .filter(|(d, _)| (*d < jan1) == before)
                .fold(Amount::ZERO, |a, (_, x)| a + *x)
        };
        // The year's payments first cover the debt left from previous years.
        let opening = (sum(&flow.accruals, true) - sum(&flow.payments, true)).max_of(Amount::ZERO);
        let mut pool = (sum(&flow.payments, false) - opening).max_of(Amount::ZERO);
        for part in parts.iter_mut() {
            let take = part.1.min_of(pool);
            if take.is_positive() {
                part.2 = take;
                pool -= take;
            }
        }
        for (i, accrued, paid) in parts {
            let row = &mut payment_rows[i];
            row.accrued += accrued;
            row.paid += paid;
            if let Some(c) = community.as_ref().map(|c| c.id()) {
                if accrued.is_zero() && paid.is_zero() {
                    continue;
                }
                let name = match names.get(&c) {
                    Some(n) => n.clone(),
                    None => {
                        let n = ctx
                            .catalog_item_opt(&c)?
                            .map(|i| i.name)
                            // saturate: a tax without a name is shown blank
                            .unwrap_or_default();
                        names.insert(c, n.clone());
                        n
                    }
                };
                row.communities.push(CommunityPart {
                    community: c,
                    name,
                    accrued,
                    paid,
                    balance: accrued - paid,
                });
            }
        }
    }
    for r in &mut payment_rows {
        r.balance = r.accrued - r.paid;
        r.status = if r.accrued.is_positive() && !r.balance.is_positive() {
            Status::Done
        } else if today > r.due && r.balance.is_positive() {
            Status::Overdue
        } else {
            Status::Due
        };
    }
    // Returns are given to the DPS once the submission journal has the report exported or filed, by
    // its filing state (`regforms::filing`: a receipt, or the accountant's mark in the reporting
    // calendar or the grid, counts too).
    let book = regforms::filing::book(ctx, org)?;
    for r in &mut rows {
        // The row periods are the module's own keys (`quarter_key`, the year).
        let period = if r.period.contains('Q') {
            regforms::ReportPeriod::parse(&r.period).map_err(|e| {
                Error::internal(format!(
                    "календар місцевих податків: період «{}»: {e}",
                    r.period
                ))
            })?
        } else {
            regforms::ReportPeriod::year(year)
        };
        let done = match r.form.as_deref() {
            Some(form) => {
                let filing = book.state(form, &period, None);
                // A declaration of an object of the middle of the year is another filing than the
                // annual one: only a file or a mark since the day of the right can hold it.
                let since = |day: Option<NaiveDate>| {
                    events
                        .get(&r.key)
                        .is_none_or(|event| day.is_some_and(|d| d >= *event))
                };
                match filing.state() {
                    regforms::filing::FilingKind::Filed => {
                        since(filing.filed_on().max(filing.exported_on()))
                    }
                    regforms::filing::FilingKind::Exported => since(filing.exported_on()),
                    regforms::filing::FilingKind::NotFiled
                    | regforms::filing::FilingKind::BeforeStart
                    | regforms::filing::FilingKind::Rejected => false,
                }
            }
            None => false,
        };
        r.status = if done {
            Status::Done
        } else if today > r.due {
            Status::Overdue
        } else {
            Status::Due
        };
    }
    rows.extend(payment_rows);
    rows.sort_by(|a, b| a.due.cmp(&b.due).then(a.key.cmp(&b.key)));
    Ok(rows)
}
