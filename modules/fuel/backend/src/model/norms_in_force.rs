//! The norms of a vehicle in force on a date: the typed read of the information register
//! `fuel.norms` [vehicle] that «Наказ про норми витрат палива» writes (from its date, a row
//! of a vehicle replaces the whole set of norms and coefficients of that vehicle).

use engine::core_catalogs::Vehicle;
use engine::prelude::*;
use engine::typed::{InfoRecordValue, Ref};
use kernel::Percent;

use crate::domain::coefficients::CoefficientCode;
use crate::domain::norms::{Coefficient, VehicleNorm};
use crate::registers::fuel_norms::{NormsRecord, REGISTER, stored_coefficients};

/// The norms of a vehicle in force on a date.
#[derive(Debug, Clone, PartialEq)]
pub struct NormsInForce {
    pub order: Option<Id>,
    pub order_number: String,
    pub norm: VehicleNorm,
    /// Every coefficient of the vehicle in the order (with its season).
    pub coefficients: Vec<Coefficient>,
}

impl NormsInForce {
    /// Coefficients in force on `date`.
    pub fn on(&self, date: Date) -> Vec<Coefficient> {
        self.coefficients
            .iter()
            .filter(|c| c.in_force(date))
            .cloned()
            .collect()
    }

    /// Whether the order lists a coefficient code at all.
    pub fn has_code(&self, code: CoefficientCode) -> bool {
        self.coefficients.iter().any(|c| c.code == code)
    }
}

/// The norms of `vehicle` in force on `date` (the latest order up to that date).
pub fn norms_on(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    vehicle: Ref<Vehicle>,
    date: Date,
) -> Result<Option<NormsInForce>> {
    let Some(rec) = ctx.slice_last(REGISTER, Some(org), date, &[&vehicle.to_string()])? else {
        return Ok(None);
    };
    let r = NormsRecord::from_record(&rec)?;
    let norm = VehicleNorm {
        // saturate: a blank base norm in a stored record counts as none; the order rejects a blank
        // one
        base: r.base_norm.unwrap_or_default(),
        transport: r.transport_norm,
        transport_outside: r.transport_norm_outside,
        trailer_mass: r.trailer_mass,
        trailer_norm: r.trailer_norm,
        equipment: r.equipment_norm,
        heater: r.heater_norm,
    };
    // A code the program does not know (a record of another edition) acts on no segment. A percent
    // that cannot be read is an error (the order writes a number), and no percent means 0 %.
    let mut coefficients = Vec::new();
    for c in stored_coefficients(&rec.value)? {
        let Some(code) = CoefficientCode::parse(&c.code) else {
            continue;
        };
        let percent = match c.percent.filter(|p| !p.trim().is_empty()) {
            Some(p) => p.trim().parse::<Percent>().map_err(|_| {
                Error::internal(format!(
                    "Норми витрати палива: відсоток коефіцієнта «{}» — «{p}», а не число",
                    c.code
                ))
            })?,
            None => Percent::default(),
        };
        coefficients.push(Coefficient {
            code,
            percent,
            from: c.date_from,
            to: c.date_to,
        });
    }
    Ok(Some(NormsInForce {
        order: rec.recorder,
        // saturate: a blank number of the order shows blank
        order_number: r.order_number.unwrap_or_default(),
        norm,
        coefficients,
    }))
}
