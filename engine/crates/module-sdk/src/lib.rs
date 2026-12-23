//! `module-sdk`: the published contract of an over-ledger module, that is, a module that reads the
//! books but never writes them.
//!
//! Such a module (management accounting: projects, budgets, …) reads the books and the core
//! catalogs, stores its own data and may prepare a draft document for the accountant, but it
//! **never writes to the ledger** and takes no part in the closing. It depends on this crate alone
//! (`cargo xtask check-deps`, tier `extension`), and this crate does not depend on the engine, so
//! `ReadCtx`, `WriteCtx` and the other internal types of the core are out of the module's reach by
//! construction.
//!
//! The surface:
//!
//! * [`version`]: the contract version ([`version::SDK_VERSION`]) and the version a module requires
//!   ([`sdk_requirement!`]). A module that needs another major version does not compile;
//! * [`code`]: the codes of the module and its objects (`<module>.<snake_case>`, methods
//!   `<module>.camelName`). Each can only be obtained through its parser;
//! * [`decl`]: what a module declares, as data: analytic types, catalogs, its own registers,
//!   reports, methods, menu sections, help pages;
//! * [`host`]: what module code may ask of the core. This is a closed list of named calls, each of
//!   which is the input of a public JSON-RPC method and runs with the user's rights
//!   ([`host::ReadHost`], [`host::Host`]);
//! * [`query`]: reads the books (`ledger.query.run`) by the codes of analytic types; the internal
//!   key of a dimension set is not part of the contract;
//! * [`report`]: the table that a module's report returns;
//! * [`registrar`]: [`registrar::ExtensionModule`] and [`registrar::ExtensionRegistrar`], what a
//!   module can register. There is no posting, closing step, accounting policy, rule over entries
//!   or movement in a core register (`tests/extension_ui/`).
//!
//! **WASM readiness.** Every data type of the contract is `Serialize + Deserialize` and has a JSON
//! Schema (`tests/surface.rs`). The code of a module consists only of its handlers
//! ([`registrar::ReportHandler`], [`registrar::QueryMethod`], [`registrar::CommandMethod`]), which
//! take a host and data and return data.
#![forbid(unsafe_code)]

pub mod code;
pub mod decl;
pub mod error;
pub mod host;
pub mod query;
pub mod registrar;
pub mod report;
pub mod version;

/// The values of the shared kernel a module works with: money, quantities, identifiers. A
/// module names them through this crate, not through `kernel`.
pub use kernel::{Amount, Id, Qty};

/// The date of the contract (`chrono::NaiveDate`) and its parts (`Datelike`: the year, the month,
/// the day): a module names them through this crate.
pub use chrono::{Datelike, NaiveDate};

pub use error::SdkError;
pub use registrar::{ExtensionModule, ExtensionRegistrar};
pub use version::{SDK_VERSION, SdkRequirement, SdkVersion};
