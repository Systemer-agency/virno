//! Integration tests of the engine, one module per area, in one binary: each separate test binary
//! links the crate and all its dependencies again (link time and disk).
//!
//! ```text
//! cargo nextest run -p engine --test it -E 'test(/^ledger::/)'   # the tests of one module
//! cargo test -p engine --test it -- ledger::                     # the same without nextest
//! ```

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::as_conversions,
    clippy::wildcard_enum_match_arm,
    clippy::string_slice,
    clippy::let_underscore_must_use,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

mod absent_module;
mod access_catalog;
mod access_store;
mod analytics_format;
mod analytics_reading;
mod analytics_resolve;
mod artifacts;
mod audit;
mod audit_migration;
mod authorship;
mod base_date;
mod base_meta;
mod base_side;
mod basis_deal;
mod book_columns;
mod calc_reads;
mod cap_ref_ambiguity;
mod card_unreadable_values;
mod catalogs;
mod change_feed;
mod chart_sync;
mod choice;
mod choice_meta;
mod closing_core;
mod computation;
mod core_model;
mod cost_columns;
mod data_model;
mod declare_errors;
mod derived_tx;
mod doc_list_sorting;
mod doc_owner_reads;
mod document_keys;
mod document_marks;
mod explain;
mod extension_hooks;
mod extension_rows;
mod extensions;
mod guide_example;
mod guide_snippets;
mod integrity;
mod integrity_core_rules;
mod integrity_covers;
mod integrity_failing_rule;
mod integrity_framework;
mod integrity_guarantees;
mod integrity_mirrors;
mod integrity_norm_gaps;
mod integrity_rules;
mod integrity_stock_rules;
mod integrity_templates;
mod integrity_zero_by_key;
mod invariants;
mod journal_order;
mod keyed_refs;
mod ledger;
mod lifecycle;
mod module_builder;
mod module_derived_tables;
mod module_facilities;
mod module_norms;
mod module_settings;
mod module_tables;
mod narrow_contexts;
mod own_tables;
mod owner_hooks;
mod owner_reads;
mod points;
mod policy_order;
mod post_perf;
mod print_registry;
mod rates;
mod read_only_windows;
mod read_snapshot;
mod registers;
mod report_variants;
mod repost_cutoff;
mod repost_primary;
mod review;
mod rpc;
mod seeders_by_module;
mod steps;
mod trial_reclose;
mod typed;
mod typed_aggregates;
mod typed_currency;
mod typed_guarantees;
mod typed_parties;
mod typed_reports;
mod undeclared_writes;
mod usecases;
mod workspace;
mod write_guard;
