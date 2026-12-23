//! The methods of the accounting core as use cases: `org.*`, `policy.*`, `rates.import`,
//! `report.keyBalance.list`, `settlements.*`, `setup.*`. [`register`] registers them together with
//! the use cases of the platform ([`crate::platform::api::rpc::usecases`]) in the order of
//! `rpc.discover`.

pub mod analytics;
pub mod audit;
pub mod costs;
pub mod diia_city;
pub mod ledger;
pub mod numbering;
pub mod org;
pub mod policy;
pub mod rates;
pub mod report;
pub mod settlements;
pub mod setup;

use crate::app::CoreBuilder;
use crate::platform::api::rpc::usecases as platform;

/// Registers the use cases of both layers, a group at a time, in the order of `rpc.discover`
/// (part of the client contract).
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    platform::system::register(app);
    platform::meta::register(app);
    platform::catalog::register(app);
    diia_city::register(app);
    analytics::register(app);
    ledger::register(app);
    costs::register(app);
    platform::doc::register(app);
    platform::attachment::register(app);
    platform::report::register(app);
    // «Ключові залишки» (`report.keyBalance.list`) right after `report.run`, where it stood
    report::register(app);
    platform::period::register(app);
    platform::norms::register(app);
    platform::reference::register(app);
    platform::settings::register(app);
    platform::rates::register(app);
    policy::register(app);
    org::register(app);
    platform::ui::register(app);
    // The saved report variants (`report.variant.*`) keep their place after `ui.*`. The
    // `reportBuilder.*` methods that precede them are registered by the crate report-builder.
    platform::report::register_variants(app);
    setup::register(app);
    platform::user::register(app);
    platform::audit::register(app);
    // `audit.stats.get` reads the norm for the retention period, so it belongs to this layer and is
    // registered at its place.
    audit::register(app);
    platform::audit::register_after_stats(app);
    platform::engine::register(app);
    settlements::register(app);
    // The change feed and the presence of the stateless server come after every older group,
    // because the order of `rpc.discover` is part of the contract.
    platform::changes::register(app);
    crate::platform::presence::register(app);
    // The roles of the database and of its users come after every older group.
    platform::access::register(app);
    // «Перевірка обліку» comes after every older group.
    platform::review::register(app);
    // Document numbering by year comes after every older group.
    numbering::register(app);
    // The notice catalogue comes after every older group.
    platform::notices::register(app);
    // НБУ rates from a file come after every older group.
    rates::register(app);
    // «Пов'язані документи» comes after every older group; it is a separate namespace of the core.
    platform::links::register(app);
}
