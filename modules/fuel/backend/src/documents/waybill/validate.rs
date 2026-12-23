//! The checks of «Подорожній лист»: the errors that stop the posting and the warnings shown with
//! the form (the odometer chain, the VAT of a consumption above the norm).

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldId, TypedRow};
use kernel::Percent;

use super::calc::{Calc, compute};
use super::meta::{OverNormReason, RefuelLine, RouteLine, T, Waybill, WaybillHeader};
use crate::domain::coefficients::{self, CoefficientCode};
use crate::domain::norms::{self, Km, Segment, Tkm};
use crate::model::catalogs::FuelPlace;
use crate::model::catalogs::fuel_card::card_of;
use crate::model::catalogs::warehouse::fuel_place_of;
use crate::model::policy::WriteoffMethod;
use crate::model::tank;
use crate::queries::waybills::vehicle_waybills;
use crate::rules::notices::FuelNotice;

fn route_path<V>(i: usize, f: FieldId<V, impl Sized>) -> String {
    format!("{}[{i}].{}", T.routes.name(), f.name())
}

fn refuel_path<V>(i: usize, f: FieldId<V, impl Sized>) -> String {
    format!("{}[{i}].{}", T.refuels.name(), f.name())
}

/// Litres in a message: «10,00».
fn l(q: Qty) -> String {
    norms::litres(q)
}

/// The errors of a waybill (`engine::typed::DocInvariants`): the computation of the
/// waybill ([`compute`]) and every check of it ([`check`]).
impl DocInvariants for Waybill {
    type Reading = DocDraft<Waybill>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // A malformed value is the error of its field (the checks read the fields strictly).
        doc.strict_problems()?;
        let c = compute(ctx, &doc.doc)?;
        check(ctx, doc, &c, errors)
    }
}

/// The warnings of a waybill (`DocumentType::check`, `Phase::Edit`): an unaccounted mileage between
/// waybills, an odometer above the next waybill, a consumption above the norm without the VAT.
pub(super) fn warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = WaybillHeader::F;
    let c = compute(ctx, doc)?;
    let mut out = Vec::new();
    if let (Some(out_odo), Some((prev_in, prev))) =
        (doc.header.read(f.odometer_out)?, &c.odometer_prev)
        && out_odo > *prev_in
    {
        let at = match prev {
            Some(p) => format!(
                "при поверненні в попередньому листі {} від {} — {}",
                p.number,
                kernel::format_date_ua(p.date),
                norms::plain(*prev_in)
            ),
            None => format!("на початок обліку — {}", norms::plain(*prev_in)),
        };
        out.push(
            Notice::new(
                FuelNotice::OdometerGap,
                format!(
                    "Пробіг між листами не облікований: {at}, при виїзді — {} (розрив {} км)",
                    norms::plain(out_odo),
                    norms::plain(prev_in.distance_to(out_odo))
                ),
            )
            .at(f.odometer_out.name()),
        );
    }
    if let (Some(inn), Some(next)) = (doc.header.read(f.odometer_in)?, &c.next)
        && let Some(next_out) = next.header.read(f.odometer_out)?
        && inn > next_out
    {
        out.push(
            Notice::new(
                FuelNotice::OdometerAboveNext,
                format!(
                    "Наступний лист {} від {} починається з {}: перевірте одометр",
                    next.number,
                    kernel::format_date_ua(next.date),
                    norms::plain(next_out)
                ),
            )
            .at(f.odometer_in.name()),
        );
    }
    if over_norm_without_vat(doc, c.over)? && ctx.is_vat_payer(&doc.org, doc.date)? {
        out.push(
            Notice::new(
                FuelNotice::OverNormNoVat,
                format!(
                    "Перевитрату палива {} л понад норму ДПС вважає використанням не в господарській діяльності (п. 198.5 ПКУ): без ПЗ з ПДВ можливе донарахування. Обґрунтуйте перевитрату наказом або позначте «Нараховувати ПЗ з ПДВ»",
                    l(c.over)
                ),
            )
            .at(f.conditional_supply.name()),
        );
    }
    Ok(out)
}

/// Whether the fuel `over` the norm of the waybill `doc` goes without the conditional supply of
/// VAT: it is positive, the reason is not «Обґрунтована» and «Нараховувати ПЗ з ПДВ» is off
/// (п. 198.5 ПКУ). This is one predicate for the warning of the waybill and for the closing check;
/// whether the organization pays VAT is for the caller to check. A blank reason means none, a blank
/// flag means off; a damaged value is an error of its field.
pub(crate) fn over_norm_without_vat(doc: &Document, over: Qty) -> Result<bool> {
    let f = WaybillHeader::F;
    let reason = doc.header.read(f.over_norm_reason)?;
    Ok(over.is_positive()
        && reason != Some(OverNormReason::Justified)
        && !doc.header.read_or_default(f.conditional_supply)?)
}

/// Every check of a waybill.
pub fn check(
    ctx: &dyn engine::PostingReads,
    doc: &DocDraft<Waybill>,
    c: &Calc,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = WaybillHeader::F;
    let h = &doc.header;
    let (date, org) = (doc.doc.date, &doc.doc.org);
    let vehicle_name = c
        .vehicle
        .as_ref()
        .map(|v| v.item.name.clone())
        // saturate: a vehicle without a name shows blank
        .unwrap_or_default();
    if let Some(v) = &c.vehicle {
        if c.tank.is_none() {
            errors.push(FieldError::new(
                f.vehicle.name(),
                format!(
                    "У картці ТЗ «{}» не вказано бак: створіть бак командою картки «{}» або оберіть склад виду «Бак ТЗ»",
                    v.item.name,
                    crate::usecases::CREATE_TANK
                ),
            ));
        }
        if c.fuel.is_none() {
            errors.push(FieldError::new(
                f.vehicle.name(),
                format!("У картці ТЗ «{}» не вказано пальне", v.item.name),
            ));
        }
        if c.norms.is_none() {
            errors.push(FieldError::new(
                f.vehicle.name(),
                format!(
                    "Немає норми витрати палива для «{}» на {}: проведіть наказ про норми витрат палива",
                    v.item.name,
                    kernel::format_date_ua(date)
                ),
            ));
        }
    }
    if let Some(to) = h.date_to
        && to < date
    {
        errors.push(FieldError::new(
            f.date_to.name(),
            "Дата повернення раніше за дату виїзду",
        ));
    }
    // odometer
    let (out, inn) = (h.odometer_out, h.odometer_in);
    if let (Some(o), Some(i)) = (out, inn)
        && i < o
    {
        errors.push(FieldError::new(
            f.odometer_in.name(),
            format!(
                "Показник одометра при поверненні ({}) менший за показник при виїзді ({})",
                norms::plain(i),
                norms::plain(o)
            ),
        ));
    }
    if let (Some(o), Some((prev_in, Some(prev)))) = (out, &c.odometer_prev)
        && o < *prev_in
    {
        errors.push(FieldError::new(
            f.odometer_out.name(),
            format!(
                "Показник при виїзді ({}) менший за показник при поверненні в попередньому листі {} від {} ({})",
                norms::plain(o),
                prev.number,
                kernel::format_date_ua(prev.date),
                norms::plain(*prev_in)
            ),
        ));
    }
    // routes
    let r = RouteLine::F;
    let routes = &doc.tables.routes;
    if routes.is_empty() {
        errors.push(FieldError::new(
            T.routes.name(),
            "Додайте хоча б одну ділянку маршруту",
        ));
    }
    // saturate: a vehicle without norms has none in force: the check reports the missing order
    let in_force = c.norms.as_ref().map(|n| n.on(date)).unwrap_or_default();
    for (i, row) in routes.iter().enumerate() {
        let msg = |m: &str| format!("Маршрут, рядок {}: {m}", i + 1);
        if !row.km.is_some_and(Km::is_positive) {
            errors.push(FieldError::new(
                route_path(i, r.km),
                msg("пробіг має бути більшим за нуль"),
            ));
        }
        if row.tkm.is_some_and(Tkm::is_negative) {
            errors.push(FieldError::new(
                route_path(i, r.tkm),
                msg("транспортна робота не може бути від'ємною"),
            ));
        }
        let extra = row.extra_code;
        if let Some(code) = extra
            && let Some(n) = &c.norms
            && !n.has_code(code)
        {
            errors.push(FieldError::new(
                route_path(i, r.extra_code),
                msg(&format!(
                    "коефіцієнта «{}» немає в наказі про норми {}: він має бути в наказі",
                    code.kind().label,
                    n.order_number
                )),
            ));
        }
        if let Some(kind) = row.kind {
            let seg = Segment {
                kind,
                km: Km::from_int(1),
                tkm: Tkm::ZERO,
                extra,
            };
            let codes: Vec<CoefficientCode> = in_force
                .iter()
                .filter(|cf| {
                    norms::segment_percent(std::slice::from_ref(cf), &seg) != Percent::ZERO
                        || extra == Some(cf.code)
                })
                .map(|cf| cf.code)
                .collect();
            if let Some((a, b, norm)) = coefficients::conflict(&codes) {
                errors.push(FieldError::new(
                    route_path(i, r.extra_code),
                    msg(&format!(
                        "коефіцієнти «{}» і «{}» не застосовуються одночасно (МР {norm})",
                        a.kind().label,
                        b.kind().label
                    )),
                ));
            }
        }
    }
    if let Some(m) = c.mileage
        && !m.is_negative()
        && !routes.is_empty()
        && c.km != m
    {
        errors.push(FieldError::new(
            T.routes.name(),
            format!(
                "Сума кілометрів маршруту ({} км) не дорівнює пробігу за одометром ({} км)",
                norms::plain(c.km),
                norms::plain(m)
            ),
        ));
    }
    // refuels
    let rf = RefuelLine::F;
    for (i, row) in doc.tables.refuels.iter().enumerate() {
        let msg = |m: &str| format!("Заправки, рядок {}: {m}", i + 1);
        if let Some(src) = row.source
            && let Some(w) = ctx.catalog_item_opt(&src.id())?
        {
            let place = fuel_place_of(&w)?;
            match place {
                Some(FuelPlace::Tank) => {
                    let owner = tank::tank_owner(ctx, org, src, None)?;
                    let text = match owner {
                        Some(o) if Some(src) != c.tank => format!(
                            "«{}» — бак іншого транспортного засобу («{}»); заправляють зі складу ПММ, талонів або паливної картки",
                            w.name, o.name
                        ),
                        _ => format!(
                            "«{}» — бак, а не джерело заправки; заправляють зі складу ПММ, талонів або паливної картки",
                            w.name
                        ),
                    };
                    errors.push(FieldError::new(refuel_path(i, rf.source), msg(&text)));
                }
                Some(p) if p.is_refuel_source() => {}
                Some(_) | None => errors.push(FieldError::new(
                    refuel_path(i, rf.source),
                    msg(&format!("«{}» — не склад ПММ, не талони і не літрова паливна картка: у картці складу вкажіть вид місця зберігання пального", w.name)),
                )),
            }
        }
        if let (Some(item), Some(fuel)) = (row.item, c.fuel)
            && item != fuel
        {
            errors.push(FieldError::new(
                refuel_path(i, rf.item),
                msg(&format!(
                    "у рядку «{}», а пальне ТЗ — {}",
                    ctx.repr(&item.id().to_string())?,
                    ctx.repr(&fuel.id().to_string())?
                )),
            ));
        }
        // saturate: a blank field of a draft is zero here; the check reports the blank field itself
        let q = row.qty.unwrap_or(Qty::ZERO);
        if !q.is_positive() {
            errors.push(FieldError::new(
                refuel_path(i, rf.qty),
                msg("кількість має бути більшою за нуль"),
            ));
        } else if let Some(cap) = c.vehicle.as_ref().and_then(|v| v.capacity)
            && q > cap
        {
            errors.push(FieldError::new(
                refuel_path(i, rf.qty),
                msg(&format!(
                    "заправка {} л більша за місткість бака ({} л)",
                    l(q),
                    norms::plain(cap)
                )),
            ));
        }
        if let Some(card) = row.fuel_card
            && let Some(cd) = ctx.catalog_item_opt(&card.id())?
        {
            let data = card_of(&cd)?;
            if data.blocked == Some(true) {
                errors.push(FieldError::new(
                    refuel_path(i, rf.fuel_card),
                    msg(&format!("картку «{}» заблоковано", cd.name)),
                ));
            }
            if let Some(to) = data.valid_to
                && to < date
            {
                errors.push(FieldError::new(
                    refuel_path(i, rf.fuel_card),
                    msg(&format!(
                        "строк дії картки «{}» закінчився {}",
                        cd.name,
                        kernel::format_date_ua(to)
                    )),
                ));
            }
        }
    }
    // fuel left on return
    match c.policy.writeoff_method {
        WriteoffMethod::Actual => match h.fuel_in {
            None => errors.push(FieldError::new(
                f.fuel_in.name(),
                "Не заповнено поле «Залишок при поверненні, л»",
            )),
            Some(left) => {
                let available = c.fuel_out + c.refuel_qty;
                if left.is_negative() {
                    errors.push(FieldError::new(
                        f.fuel_in.name(),
                        "Залишок при поверненні не може бути від'ємним",
                    ));
                } else if c.tank.is_some() && left > available {
                    errors.push(FieldError::new(
                        f.fuel_in.name(),
                        format!(
                            "Залишок при поверненні ({} л) більший, ніж було в баку з заправками ({} л)",
                            l(left),
                            l(available)
                        ),
                    ));
                }
                if let Some(cap) = c.vehicle.as_ref().and_then(|v| v.capacity)
                    && left > cap
                {
                    errors.push(FieldError::new(
                        f.fuel_in.name(),
                        format!(
                            "Залишок при поверненні ({} л) більший за місткість бака ({} л)",
                            l(left),
                            norms::plain(cap)
                        ),
                    ));
                }
            }
        },
        WriteoffMethod::Basis => {
            if c.fuel_in.is_some_and(Qty::is_negative) {
                errors.push(FieldError::new(
                    f.fuel_in.name(),
                    format!(
                        "За нормою в баку не вистачає пального: було {} л, норма {} л",
                        l(c.fuel_out + c.refuel_qty),
                        l(c.norm_qty)
                    ),
                ));
            }
        }
    }
    // equipment and heater
    let equipment = h.equipment_hours.is_some_and(|d| d.is_positive());
    let heater = h.heater_hours.is_some_and(|d| d.is_positive());
    if let Some(n) = &c.norms {
        if equipment && n.norm.equipment.is_none_or(|e| e.is_zero()) {
            errors.push(FieldError::new(
                f.equipment_hours.name(),
                format!("Для «{vehicle_name}» у наказі {} немає норми на роботу спеціального обладнання (Hоб): доповніть наказ або приберіть години", n.order_number),
            ));
        }
        if heater && n.norm.heater.is_none_or(|e| e.is_zero()) {
            errors.push(FieldError::new(
                f.heater_hours.name(),
                format!(
                    "Для «{vehicle_name}» у наказі {} немає норми автономного обігрівача (Hон)",
                    n.order_number
                ),
            ));
        }
    }
    // KТ is a share of the heater's power: above zero and at most 100 % (МР п. 1.8).
    if heater
        && h.heater_percent
            .is_none_or(|p| p <= Percent::ZERO || p > Percent::HUNDRED)
    {
        errors.push(FieldError::new(
            f.heater_percent.name(),
            "Вкажіть потужність обігрівача KТ від 1 до 100 % (МР п. 1.8)",
        ));
    }
    // The platform checks the cost address: the choice of its parts and the values beyond its
    // account. The checks here are those of a consumption above the norm.
    let reason = h.over_norm_reason;
    if c.over.is_positive() {
        if reason == Some(OverNormReason::Justified) && h.over_norm_basis.is_none() {
            errors.push(FieldError::new(
                f.over_norm_basis.name(),
                "Вкажіть підставу обґрунтування перевитрати: службова записка, наказ керівника",
            ));
        }
        if reason == Some(OverNormReason::Driver) && h.culpable_person.is_none() {
            errors.push(FieldError::new(
                f.culpable_person.name(),
                "Вкажіть винну особу, яка відшкодовує перевитрату палива",
            ));
        }
    }
    if h.culpable_person.is_some() && reason != Some(OverNormReason::Driver) {
        errors.push(FieldError::new(
            f.culpable_person.name(),
            "Винну особу вказують лише для перевитрати за рахунок водія",
        ));
    }
    if h.recovery_amount.is_some_and(|a| a.is_negative()) {
        errors.push(FieldError::new(
            f.recovery_amount.name(),
            "Сума до відшкодування не може бути від'ємною",
        ));
    }
    if h.conditional_supply == Some(true) && !ctx.is_vat_payer(org, date)? {
        errors.push(FieldError::new(
            f.conditional_supply.name(),
            "Організація не є платником ПДВ: податкові зобов'язання за п. 198.5 ПКУ не нараховуються",
        ));
    }
    // Overlapping waybills of the vehicle.
    if let Some(v) = h.vehicle {
        // saturate: a blank return date is the date of the waybill (a one-day trip)
        let to = h.date_to.unwrap_or(date);
        for other in vehicle_waybills(ctx, org, v, Some(AnyDocRef(doc.doc.id)))? {
            // saturate: a blank return date is the date of the waybill (a one-day trip)
            let o_to = other.header.read(f.date_to)?.unwrap_or(other.date);
            let overlaps = (date < o_to && other.date < to)
                || (date == other.date && (to > date || o_to > other.date));
            if overlaps {
                errors.push(FieldError::new(
                    "date",
                    format!(
                        "Лист перетинається з {} ({} – {}) того самого ТЗ",
                        other.number,
                        kernel::format_date_ua(other.date),
                        kernel::format_date_ua(o_to)
                    ),
                ));
                break;
            }
        }
    }
    Ok(())
}
