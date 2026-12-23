//! The platform's JSON-RPC methods as use cases, one per file, grouped by namespace: `system.*`
//! (with `rpc.discover` and the discovery levels `api.*`), `meta.*`, `catalog.*`, `doc.*`,
//! `report.*`, `period.*`, `norms.*`, `referenceData.*`, `settings.*`, `rates.*`, `ui.*`, `user.*`,
//! `audit.*`, `engine.*`, `attachment.*`, `changes.*`, `access.*`, `notices.*`. Every group has its
//! `register`; the accounting core registers the groups of both layers in the order of
//! `rpc.discover` (`crate::accounting::usecases::register`).

pub mod access;
pub mod api;
pub mod attachment;
pub mod audit;
pub mod catalog;
pub mod changes;
pub mod doc;
pub mod engine;
pub mod links;
pub mod meta;
pub mod norms;
pub mod notices;
pub mod period;
pub mod rates;
pub mod reference;
pub mod report;
pub mod review;
pub mod settings;
pub mod system;
pub mod ui;
pub mod user;
