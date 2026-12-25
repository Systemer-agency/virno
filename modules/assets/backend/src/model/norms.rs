//! The legal norms of the module other than those of the tax groups (the cost threshold and the
//! family of the minimum terms, which [`super::groups`] declares): the rules that a law switched on
//! from a certain day. The module declares only the norm; its versions with their dates and grounds
//! are data (`norms/assets.yaml`, `norms.versions.set`).

use engine::norms::keys::def;
use engine::norms::{NormDef, NormGroup, NormKind, NormSwitch};
use engine::prelude::*;

/// The production method of depreciation in tax accounting (ПКУ пп. 138.3.1 абз. 1, пп. 138.3.3
/// абз. 1): until 22.05.2020 the Code allowed the methods of the national standards «крім
/// "виробничого" методу»; Закон № 466-IX struck these words out from 23.05.2020 and exempted the
/// production method from the minimum terms. A switch: no version means «не діє» (forbidden).
pub const TAX_PRODUCTION_METHOD: NormSwitch = NormSwitch::new(
    def(
        "assets.tax_production_method",
        "Виробничий метод амортизації в податковому обліку",
        NormKind::Integer,
        None,
    )
    .group(NormGroup::Assets),
);

/// The non-current assets held for distribution to the owners (НП(С)БО 27 розд. I п. 4, розд. II
/// п. 9 абз. 2 as amended by the Ministry of Finance order № 478, in force from 13.11.2024). A
/// switch: no version means «не діє» (the category did not exist).
pub const HELD_FOR_DISTRIBUTION: NormSwitch = NormSwitch::new(
    def(
        "assets.held_for_distribution",
        "Необоротні активи, утримувані для розподілу між власниками",
        NormKind::Integer,
        None,
    )
    .group(NormGroup::Assets),
);

/// The useful life, the residual value and the method of a fixed asset are reviewed at the end of a
/// reporting year (НП(С)БО 7 п. 25, 28 in the edition of the order of the Ministry of Finance
/// № 148, in force from 29.07.2022). A switch: no version — «не діє» (before it п. 25 and
/// п. 28 named no date). The intangible assets have their own rule, НП(С)БО 8 п. 31, without this
/// switch (the edition of the order № 18 of 12.01.2023 and, unverified, the ones before it).
pub const ESTIMATES_REVIEWED_AT_YEAR_END: NormSwitch = NormSwitch::new(
    def(
        "assets.estimates_reviewed_at_year_end",
        "Перегляд строку, ліквідаційної вартості й методу ОЗ на кінець звітного року",
        NormKind::Integer,
        None,
    )
    .group(NormGroup::Assets),
);

/// The norms of [`self`] (`m.norms`).
pub const NORM_DEFS: &[NormDef] = &[
    TAX_PRODUCTION_METHOD.def(),
    HELD_FOR_DISTRIBUTION.def(),
    ESTIMATES_REVIEWED_AT_YEAR_END.def(),
];

/// Whether the production method may be used for a tax depreciation that starts on `on`
/// ([`TAX_PRODUCTION_METHOD`]).
pub fn tax_production_allowed(ctx: &dyn engine::BoundedReads, on: Date) -> Result<bool> {
    TAX_PRODUCTION_METHOD.in_force(ctx, on)
}

/// The day depreciation by the production method starts for an asset put into use on
/// `commissioned_on`: the day after it (НП(С)БО 7 п. 29 абз. 3 — «з дати, що настає за датою, на
/// яку об'єкт … став придатним для корисного використання»). Tax depreciation follows the national
/// standards (ПКУ пп. 138.3.1 абз. 1), so the switch [`TAX_PRODUCTION_METHOD`] is read on this day.
pub fn production_start(commissioned_on: Date) -> Date {
    kernel::dates::next_day(commissioned_on)
}

/// Why the production method may not be used for a tax depreciation that starts on `start` (in
/// lower case, to follow «Назва: »), or `None` if it may. The day it may be used from is the first
/// version of [`TAX_PRODUCTION_METHOD`] after `start`.
pub fn tax_production_problem(
    ctx: &dyn engine::BoundedReads,
    start: Date,
) -> Result<Option<String>> {
    if tax_production_allowed(ctx, start)? {
        return Ok(None);
    }
    let since = TAX_PRODUCTION_METHOD
        .versions(ctx)?
        .into_iter()
        .filter(|v| v.status.applies() && v.value.trim() == "1" && v.valid_from > start)
        .map(|v| v.valid_from)
        .min();
    Ok(Some(match since {
        Some(from) => format!(
            "виробничий метод у податковому обліку застосовується до амортизації, що починається з {} (пп. 138.3.1 ПКУ)",
            kernel::format_date_ua(from)
        ),
        None => format!(
            "виробничий метод у податковому обліку не застосовується до амортизації, що починається {} (пп. 138.3.1 ПКУ; норма «{}» на цю дату не діє)",
            kernel::format_date_ua(start),
            TAX_PRODUCTION_METHOD.code()
        ),
    }))
}
