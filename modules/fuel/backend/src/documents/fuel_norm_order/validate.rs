//! The checks of «Наказ про норми витрат палива»: the errors of the rows (one row of norms per
//! vehicle, a positive base norm, the seasons of the coefficients) and the warnings for values
//! outside the recommendations of the МР. The order is written anyway, because the МР are a
//! recommendation and the values are set by the order of the enterprise (п. 3.5.8).

use engine::core_catalogs::{VehicleData, VehicleFuel, VehicleType};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, FieldId};

use super::{CoefficientLine, FuelNormOrder, NormLine, T};
use crate::domain::coefficients::CoefficientCode;
use crate::domain::norms::{self, Number};
use crate::model::catalogs::fuel_coefficient_kind;
use crate::model::norms::HwLimit;
use crate::rules::notices::FuelNotice;

/// The path of a field of a row of the norms.
fn norm_path<V>(i: usize, f: FieldId<V, impl Sized>) -> String {
    format!("{}[{i}].{}", T.norms.name(), f.name())
}

/// The path of a field of a row of the coefficients.
fn coefficient_path<V>(i: usize, f: FieldId<V, impl Sized>) -> String {
    format!("{}[{i}].{}", T.coefficients.name(), f.name())
}

/// Whether a norm is negative.
fn negative(v: Option<impl Number>) -> bool {
    v.is_some_and(|d| d.decimal().is_sign_negative() && !d.decimal().is_zero())
}

/// The errors of an order (`engine::typed::DocInvariants`): one row of norms per vehicle, a
/// positive base norm, no negative norms, coefficients only for the vehicles of the order and with
/// valid terms, and a basis for «Інший».
impl DocInvariants for FuelNormOrder {
    type Reading = DocDraft<FuelNormOrder>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let norms = &doc.tables.norms;
        let n = NormLine::F;
        if norms.is_empty() {
            errors.push(FieldError::new(
                T.norms.name(),
                "Додайте хоча б один рядок норм транспортного засобу",
            ));
        }
        let mut seen: Vec<(Id, usize)> = Vec::new();
        for (i, row) in norms.iter().enumerate() {
            let msg = |m: &str| format!("Норми, рядок {}: {m}", i + 1);
            if let Some(v) = row.vehicle.map(|v| v.id()) {
                if let Some((_, first)) = seen.iter().find(|(id, _)| *id == v) {
                    errors.push(FieldError::new(
                        norm_path(i, n.vehicle),
                        msg(&format!(
                            "ТЗ «{}» уже є в наказі (рядок {}); один ТЗ — один рядок норм",
                            ctx.repr(&v.to_string())?,
                            first + 1
                        )),
                    ));
                } else {
                    seen.push((v, i));
                }
            }
            if !row.base_norm.is_some_and(|d| d.is_positive()) {
                errors.push(FieldError::new(
                    norm_path(i, n.base_norm),
                    msg("базова лінійна норма Hs має бути більшою за нуль"),
                ));
            }
            for (negative, path) in [
                (negative(row.transport_norm), norm_path(i, n.transport_norm)),
                (
                    negative(row.transport_norm_outside),
                    norm_path(i, n.transport_norm_outside),
                ),
                (negative(row.trailer_mass), norm_path(i, n.trailer_mass)),
                (negative(row.trailer_norm), norm_path(i, n.trailer_norm)),
                (negative(row.equipment_norm), norm_path(i, n.equipment_norm)),
                (negative(row.heater_norm), norm_path(i, n.heater_norm)),
            ] {
                if negative {
                    errors.push(FieldError::new(path, msg("норма не може бути від'ємною")));
                }
            }
        }
        let c = CoefficientLine::F;
        for (i, row) in doc.tables.coefficients.iter().enumerate() {
            let msg = |m: &str| format!("Коефіцієнти, рядок {}: {m}", i + 1);
            if let Some(v) = row.vehicle.map(|v| v.id())
                && !seen.iter().any(|(id, _)| *id == v)
            {
                errors.push(FieldError::new(
                    coefficient_path(i, c.vehicle),
                    msg(&format!(
                        "ТЗ «{}» немає в таблиці норм цього наказу",
                        ctx.repr(&v.to_string())?
                    )),
                ));
            }
            if let (Some(from), Some(to)) = (row.date_from, row.date_to)
                && to < from
            {
                errors.push(FieldError::new(
                    coefficient_path(i, c.date_to),
                    msg(&format!(
                        "дата закінчення дії ({}) раніше за дату початку ({})",
                        kernel::format_date_ua(to),
                        kernel::format_date_ua(from)
                    )),
                ));
            }
            if row.code == Some(CoefficientCode::Other) && row.comment.is_none() {
                errors.push(FieldError::new(
                    coefficient_path(i, c.comment),
                    msg("для коефіцієнта «Інший» вкажіть обґрунтування"),
                ));
            }
        }
        Ok(())
    }
}

/// A vehicle from the rows of the norms, with its type and fuel.
struct VehicleOfOrder {
    id: Id,
    vehicle_type: Option<VehicleType>,
    fuel: Option<VehicleFuel>,
}

/// The warnings of an order (`DocumentType::check`, `Phase::Edit`): coefficients outside the recommended
/// limits, a norm of transport work above the limit of the МР.
pub(super) fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let norms = doc.table_draft(T.norms).value;
    let types: Vec<VehicleOfOrder> = norms
        .iter()
        .filter_map(|r| r.vehicle)
        .map(|v| -> Result<VehicleOfOrder> {
            let card = ctx
                .catalog_item_opt(&v.id())?
                // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
                // check on save reports a malformed field
                .map(|i| i.data_draft::<VehicleData>().value)
                // saturate: a vehicle that is not found has neither a type nor a fuel to warn about
                .unwrap_or_default();
            Ok(VehicleOfOrder {
                id: v.id(),
                vehicle_type: card.vehicle_type,
                fuel: card.fuel_type,
            })
        })
        .collect::<Result<_>>()?;
    let c = CoefficientLine::F;
    for (i, row) in doc.table_draft(T.coefficients).strict()?.iter().enumerate() {
        let (Some(code), Some(percent)) = (row.code, row.percent) else {
            continue;
        };
        let kind = code.kind();
        let vehicle_types: Vec<Option<VehicleType>> = match row.vehicle.map(|v| v.id()) {
            Some(v) => types
                .iter()
                .filter(|t| t.id == v)
                .map(|t| t.vehicle_type)
                .collect(),
            None => types.iter().map(|t| t.vehicle_type).collect(),
        };
        let vehicle_types = if vehicle_types.is_empty() {
            vec![None]
        } else {
            vehicle_types
        };
        for t in vehicle_types {
            let limits = fuel_coefficient_kind::limits(ctx, code, t, doc.date)?;
            if limits.excludes(percent) {
                out.push(Notice::on(FuelNotice::CoefficientOutside, FieldError::new(
                    coefficient_path(i, c.percent),
                    format!(
                        "Коефіцієнти, рядок {}: «{}» {} % поза рекомендованими межами (МР {}: {}). Наказ записано: МР рекомендаційні, значення встановлює наказ підприємства (п. 3.5.8)",
                        i + 1,
                        kind.label,
                        norms::plain(percent),
                        kind.norm,
                        limits.text
                    ),
                )));
                break;
            }
        }
    }
    let date = doc.date;
    let n = NormLine::F;
    for (i, row) in doc.table_draft(T.norms).strict()?.iter().enumerate() {
        let Some(v) = row.vehicle.map(|v| v.id()) else {
            continue;
        };
        let Some(fuel) = types.iter().find(|t| t.id == v).and_then(|t| t.fuel) else {
            continue;
        };
        for (hw, outside, field, what) in [
            (row.transport_norm, false, n.transport_norm, "у місті"),
            (
                row.transport_norm_outside,
                true,
                n.transport_norm_outside,
                "за межами міста",
            ),
        ] {
            // Nothing is checked when there is no limit on the date (gas, electricity;
            // 02.11–16.11.2023 — no document).
            let (Some(hw), Some(max)) = (hw, HwLimit::check_on(fuel, outside, ctx, date)?) else {
                continue;
            };
            if hw > max.value {
                out.push(Notice::on(
                    FuelNotice::TransportNormAboveLimit,
                    FieldError::new(
                        norm_path(i, field),
                        format!(
                            "Норми, рядок {}: Hw {} л/100 ткм {what} більша за граничну {} ({})",
                            i + 1,
                            norms::plain(hw),
                            norms::plain(max.value),
                            max.source.text()
                        ),
                    ),
                ));
            }
        }
    }
    Ok(out)
}
