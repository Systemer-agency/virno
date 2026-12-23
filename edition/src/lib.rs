//! The chekchek Community edition: the list of its modules ([`EDITION`]) and the `ledgerd` binary
//! (`src/main.rs`), which passes the list to the server. This is the only place that names the
//! modules. The engine does not know any of them: `server` registers the engine platform and
//! whatever edition it is given (`server::Composition::of`).
//!
//! The library contains only the list and uses engine types alone (`module_host::edition`), not the
//! server. Engine tests can therefore take it as a dev-dependency without linking a second copy of
//! the server into their unit tests.
//!
//! **Order.** Modules are listed in dependency order, given by `order` in each module.toml (the
//! list is written by `cargo xtask modules sync`): Retail after Inventory, because `retail.markup`
//! must see the `inventory.costing` movements; Fop after Payroll; Fuel after Inventory (the cost of
//! fuel in the tank) and Payroll (drivers); Consignment after Inventory (which values its register)
//! and Vat; every module before Closing. Statements come right before Closing, which keeps the
//! order of reports, methods, print forms and DPS forms that the snapshot pins. A platform crate of
//! another edition (the Enterprise report builder) comes right after the engine platform
//! (`server::Composition::with_platform`). Every registry of the application follows this order
//! (`meta.*`, `rpc.discover`), so moving a module changes the snapshots. A regulated module of
//! another edition registers right before Closing ([`Edition::regulated_before`]).
//!
//! **Demo and migration** (`mod-demo`, `mod-migration`) belong to the edition, not to the engine:
//! demo databases and the import from BAS are features of this build.
#![forbid(unsafe_code)]

use module_host::edition::{Edition, Entry, Registration};

/// Module code of the month closing. A regulated module of another edition registers right before
/// it.
const CLOSING: &str = "closing";

include!("modules_generated.rs");

/// The Community edition: what `ledgerd` of the open build registers after the platform of the
/// engine (`server::Composition::of(&EDITION)`).
pub const EDITION: Edition = Edition {
    entries: MODULES,
    regulated_before: Some(CLOSING),
};
