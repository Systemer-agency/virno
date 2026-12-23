//! The model of the demo ERPN simulator ([`super::simulator`]). It is the program's own model, not
//! a legal norm: the Порядок зупинення реєстрації ПН/РК (ПКМУ № 1165) has neither «3 months» nor
//! «1,5 × the average amount of a tax invoice» (its п. 2-1 monitors 12 periods with Pмакс = Pнайб ×
//! 1,4, and the 1,5 in п. 1 of додаток 3 concerns the volume of purchases). The simulator stands in
//! for the ERPN in the demo and the tests, so its thresholds are not in the norm catalog but here,
//! next to it, as constants of a demo model.

use kernel::Percent;

use crate::domain::rules::SimulatorRules;

/// The simulator's simplified model (from the spec of the «ПДВ» module): a tax invoice above 150 %
/// (1,5 ×) of the average of the previous 3 months is suspicious. The ratio is a typed percent, not
/// a bare decimal (`no_string_fields`).
pub fn simulator_model() -> SimulatorRules {
    SimulatorRules {
        ratio: Percent::from_int(150),
        months: 3,
    }
}
