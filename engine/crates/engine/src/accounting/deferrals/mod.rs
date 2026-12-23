//! «Розподіл у часі»: the object of a deferred expense or deferred income, the subconto of 39
//! «Витрати майбутніх періодів» and of 69 «Доходи майбутніх періодів».
//!
//! This module holds the part that belongs to the format of epoch 9: the subconto kind and its
//! catalog. An account with entries keeps its subconto kinds (`engine.chart_attributes_frozen`): a
//! kind added after the launch would not reach the databases where 39 and 69 already have entries.
//! So the kind is in the chart of e9, and every entry on these accounts can name its object from
//! the first day. The card of the object (the amount, the start, the months or the end, the method
//! by months or by days, «Адреса витрати»), the schedule and the closing step «Списання ВМП і
//! визнання ДМП» come later: new fields of the card are additive (its data is JSON).
//!
//! Norms: НП(С)БО 16 п. 6, 7: an expense is recognized in the period of the income it serves, and
//! an expense paid ahead is kept as a deferred expense (unverified: the wording of п. 7); НП(С)БО
//! 15 п. 5, 6: income received ahead is deferred income (unverified); НП(С)БО 1: 39 is in line 1170
//! of the balance sheet and 69 in line 1665; the part of 39 beyond 12 months (line 1090) is an open
//! question.

use crate::app::CoreBuilder;
use crate::meta::CatalogTypeMeta;
use crate::platform::meta::sections::Visibility;

/// The code of the catalog of deferral objects (also the subconto kind of 39 and 69).
pub const DEFERRAL: &str = "deferral";

crate::catalog_kind!(
    /// «Об'єкт розподілу в часі»: a deferred expense (39) or a deferred income (69) with its
    /// schedule.
    pub Deferral = DEFERRAL
);

/// Registers the catalog and the subconto kind (after the subconto kinds of the core catalogs,
/// `catalogs::register`).
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.catalog(
        CatalogTypeMeta::of(
            DEFERRAL,
            "Об'єкт розподілу в часі",
            "Об'єкти розподілу в часі",
        )
        // An object in the books of one organization, like a non-current asset: the schedule writes
        // the entries of that organization.
        .org_scoped()
        // 39 and 69 are articles of the balance sheet of a legal entity (НП(С)БО 1)
        .applies(Visibility::legal_entity()),
    );
    // A balance per object: the amount not yet written off or recognized. The mirror «balance of 39
    // / 69 per object = amount − the shares of the schedule» (Т1) is checked against it.
    app.subconto_kind(
        DEFERRAL,
        "Об'єкти розподілу в часі",
        Some(DEFERRAL),
        crate::app::SubcontoMode::BalanceAndTurnover,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::chart::subconto::Analytics;
    use crate::accounting::chart::{ChartAccount, acc};

    /// The kind is on 39 after its expense item and alone on 69, optional on both: entries in older
    /// databases name no object, and a kind can only be appended to an account with entries
    /// (`engine.chart_attributes_frozen`).
    #[test]
    fn the_deferral_is_the_subconto_of_39_and_69() {
        fn kinds<A: Analytics>(_: &ChartAccount<A>) -> &'static [&'static str] {
            A::KINDS
        }
        assert_eq!(kinds(&acc::PREPAID_EXPENSES), ["expense_item", DEFERRAL]);
        assert_eq!(kinds(&acc::DEFERRED_INCOME), [DEFERRAL]);
    }
}
