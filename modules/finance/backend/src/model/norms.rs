//! The module's legal norms: their typed keys and [`NORM_DEFS`]. Built-in versions are in the data
//! file `norms/finance.yaml`. The ПДФО rates on dividends are declared next to the code that reads
//! them (`crate::queries::dividends`).

use engine::norms::keys::{Norm, NormSwitch, def};
use engine::norms::{NormDef, NormGroup, NormKind::Integer as KI, in_group};

/// The upper bound, in months, of the «до одного року» band in the finance lease disclosure
/// (НП(С)БО 14 розд. V п. 1 пп. 2).
pub const LEASE_BAND_SHORT_MONTHS: Norm<u32> = Norm::months(def(
    "finance.lease_band_short_months",
    "Розкриття фінансової оренди: межа строку «до одного року», місяців",
    KI,
    None,
));
/// The upper bound, in months, of the «від одного до п'яти років» band in the finance lease
/// disclosure (НП(С)БО 14 розд. V п. 1 пп. 2); later payments are «більше п'яти років».
pub const LEASE_BAND_LONG_MONTHS: Norm<u32> = Norm::months(def(
    "finance.lease_band_long_months",
    "Розкриття фінансової оренди: межа строку «від одного до п'яти років», місяців",
    KI,
    None,
));

/// Whether the lessee's initial direct costs increase the value of a finance lease asset (НП(С)БО
/// 14 розд. II п. 1 абз. 2, ред. наказу Мінфіну № 468, з 07.02.2023; before that the standard says
/// nothing).
pub const LEASE_INITIAL_DIRECT_COSTS_IN_ASSET: NormSwitch = NormSwitch::new(def(
    "finance.lease_initial_direct_costs_in_asset",
    "Фінансова оренда: первісні прямі витрати орендаря збільшують вартість визнаного активу (НП(С)БО 14 розд. II п. 1)",
    KI,
    None,
));

/// The norms of the module declared here, in the group «Фінанси» (`m.norms`).
pub const NORM_DEFS: &[NormDef] = &in_group(
    NormGroup::Finance,
    [
        LEASE_BAND_SHORT_MONTHS.def(),
        LEASE_BAND_LONG_MONTHS.def(),
        LEASE_INITIAL_DIRECT_COSTS_IN_ASSET.def(),
    ],
);
