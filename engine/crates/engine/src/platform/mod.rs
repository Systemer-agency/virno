//! The accounting platform, which holds everything that applies to any chart of accounts and any
//! country: metadata, catalogs and documents, the posting transaction, the ledger (accounts,
//! entries, registers, information records, parameters), integrity rules, closing, reports, print,
//! the JSON-RPC API, audit and users. It does not reference [`crate::accounting`];
//! `cargo xtask check-deps layers` enforces this.
// Two bool parameters, or more than three bool fields, are a closed enum or an
// exception declared at its place (`#[expect(…, reason)]`)
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]

pub mod access;
pub mod acting;
#[expect(
    clippy::struct_excessive_bools,
    reason = "analytics/ is converted in a later step"
)]
pub mod analytics;
pub mod api;
pub mod app;
pub mod artifacts;
pub mod attachments;
pub mod audit;
pub mod base_meta;
pub mod carry;
pub mod catalog;
pub mod change_feed;
pub mod closing;
pub mod ctx;
pub mod declare;
pub mod demo;
pub mod document;
pub mod encoding;
pub mod error;
pub mod explain;
pub mod extension;
pub mod extension_module;
pub mod help_pages;
pub mod integrity;
pub mod ledger;
pub mod links;
pub mod manifest;
pub mod marks;
pub mod memo;
pub mod meta;
pub mod modules_seen;
pub mod notice;
pub mod notices;
pub mod policy;
pub mod ports;
pub mod prefs;
pub mod presence;
pub mod print;
pub mod queries;
pub mod reference;
pub mod report;
pub mod review;
pub mod schema;
pub mod settings;
pub mod setup;
pub mod sql;
pub mod stamp;
pub mod steps;
pub mod storage;
pub mod text_list;
pub mod token_life;
pub mod trial;
pub mod typed;
pub mod users;
pub mod verdict;
pub(crate) mod withdraw;
pub mod write_guard;
pub mod writers;
pub mod zip;
