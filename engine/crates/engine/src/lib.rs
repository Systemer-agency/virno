//! Accounting engine core.
//!
//! The engine provides everything modules build on. It is one crate with two layers:
//!
//! * [`platform`]: the accounting platform, free of Ukrainian law. It contains the registry
//!   ([`app`]), metadata ([`meta`]: fields, choice, field states, actions, relations, validation,
//!   the sections framework, information register metadata), catalogs ([`catalog`]), documents and
//!   posting ([`document`]), the ledger ([`platform::ledger`]: chart model, GL, registers,
//!   information records, parameters, calculators, negative balance control), the integrity
//!   framework ([`platform::integrity`]), closing steps, module policy options ([`policy_checks`]),
//!   the report framework with saved variants and the read API for the report builder (the crate
//!   `report-builder`), print forms, the JSON-RPC API and use cases ([`rpc`], [`usecase`]), audit,
//!   users, preferences, the wizard framework and the platform schema;
//! * [`accounting`]: the Ukrainian accounting core on top of the platform. It contains the chart of
//!   accounts of Наказ 291, the core catalogs ([`core_catalogs`]), the shared registers and their
//!   rules, the core documents ([`core_docs`]), the accounting policy, the norms of Ukrainian
//!   legislation and the production calendar, the tax profile ([`diia_city`]), checks of details
//!   (codes, IBAN), the basic GL reports and the registers of Наказ 356, the standard sections, the
//!   core wizard steps, the ordering rules of the closing, its use cases and the `testing` harness
//!   (test builds only: the feature `test-stubs`).
//!
//! `platform` does not reference `accounting` (checked by `cargo xtask check-deps layers`; the
//! remaining references are listed in `engine/xtask/allow/layers.txt`). The crate root holds only
//! re-exports: the flat module paths (`engine::core_catalogs`, `engine::registers`, …) are aliases,
//! and a module split between the layers has a root file of `pub use` lines (`access`, `accounts`,
//! `closing`, `info`, `invariants`, `params`, `print`, `registers`, `report`, `sections`, `setup`).
//! [`EngineModule`] (`accounting::engine_module`) registers both layers in one order.
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules: the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

// The derives of `engine-macros` name the engine `::engine`, inside the engine as well.
extern crate self as engine;

pub mod accounting;
pub mod platform;

// Modules split between the layers: root files of `pub use` lines.
pub mod access;
pub mod accounts;
pub mod closing;
pub mod info;
pub mod invariants;
pub mod norms;
pub mod notice;
pub mod policy_checks;

/// The typed sections of the accounting policy: `#[derive(PolicySection)]` and the only reader,
/// `AccountingPolicy::section::<T>()`.
pub mod policy {
    pub use crate::platform::policy::section::{
        OptionClass, OptionUse, PolicySection, RetiredValue, group_meta, is_group, read_group,
        write_group,
    };
    pub use engine_macros::PolicySection;
}
pub mod print;
pub mod registers;
pub mod report;
pub mod sections;
pub mod setup;

// The other module paths of the flat engine as aliases of their homes in the two layers.
pub use accounting::catalogs as core_catalogs;
pub use accounting::docs as core_docs;
pub use accounting::docs::{opening, register_side};
pub use accounting::profile_flags;
pub use accounting::tax_profile::diia_city;
/// The test harness: only with the test features (`accounting::testing`).
#[cfg(any(test, feature = "test-stubs"))]
pub use accounting::testing;
pub use accounting::{
    accountable, assets, caps, cash, costs, finance_hooks, format, fx, kinds, movable_sale, people,
    ports, print_party, requisites, seeding, settlements, stock, tax_profile, vat, year_frame,
};
pub use engine_macros::CodeEnum;
/// The [`input!`] step that runs before `livr::schema!` (`{"one_of": Enum}`).
#[doc(hidden)]
pub use engine_macros::input_schema as __input_schema;
pub use platform::api::{rpc, usecase};
pub use platform::document::{self, posting};
pub use platform::ledger::{calc, gl};
pub use platform::links;
pub(crate) use platform::meta::validation;
pub use platform::meta::{self, actions, choice, field_states, fields, info_meta, relations};
pub use platform::prefs as ui_prefs;
pub use platform::{
    analytics, app, artifacts, attachments, audit, catalog, ctx, demo, error, explain, extension,
    review, settings, storage, typed, users, verdict,
};
/// One declaration of a list of codes: `engine::codes::CodeEnum`, derived with
/// `#[derive(CodeEnum)]` or `#[derive(FieldEnum)]`.
pub use store::codes;
/// The declaration of a table: `engine::table!{ tier: Primary, owner: vat, entity: x }`.
pub use store::table;

pub use accounting::caps::Cap;
pub use accounting::chart::acc;
pub use accounting::engine_module::EngineModule;
pub use accounting::norms::calendar;
pub use accounting::policy::{
    AccountingPolicy, InventoryMethod, PolicyCheckRequest, PolicyReadExt, PolicyWriteExt,
    PostingPolicyExt,
};
pub use accounting::print_party::Party;
pub use accounting::print_party::PrintPartyExt;
pub use accounting::tax_profile::diia_city::{DiiaCityReadExt, DiiaCityWriteExt};
pub use accounting::tax_profile::{DiiaCity, TaxProfile, TaxProfileReadExt, TaxRegime, TaxSystem};
pub use kernel;
pub use platform::api::interactive::InteractiveReads;
pub use platform::api::rpc::RpcOutput;
pub use platform::app::{
    App, AppBuilder, CatalogExtension, CatalogValidateHook, ClosingStepInfo, Module, ModuleBuilder,
    ModuleInfo, NegativeFloor, NegativeScope, PlatformModule, RpcHandler, RpcMethod, SubcontoKind,
    SubcontoMode,
};
pub use platform::audit::AuditEntry;
pub use platform::catalog::{
    CardChecks, CardView, CatalogFilter, CatalogItem, CatalogItemInput, CatalogType, LinkedCard,
    Names,
};
pub use platform::closing::{
    ClosingStep, Diagnostic, DiagnosticColumn, DiagnosticTable, Link, Severity, StepCtx,
    StepOutcome, StepScope, TrialTx,
};
pub use platform::ctx::{Actor, Change, ChangeAuthor, ReadCtx, WriteCtx};
pub use platform::document::posting::{BoundedReads, PostingCtx, PostingReads, RepostResult};
pub use platform::document::{
    BusinessState, CostingRequest, DocChecks, DocFilter, DocStatus, DocView, Document,
    DocumentType, InfoWrite, MovementSet, StoredCostingRequest, stored_amount, stored_id,
    stored_subconto,
};
pub use platform::error::{
    AuthErrorKind, Error, FieldError, Result, Shortage, ShortageDocument, unless_refused,
};
pub use platform::integrity::{
    Allow, Area, Basis, CheckCtx, Cost, DateRange, EntryPolicy, Finding, Gate, Invariant,
    InvariantExt, InvariantKind, LedgerGroup, LedgerMatch, Level, Measure, Mirror, MirrorGroup,
    Outcome, PeriodKey, PeriodOperation, Place, RecorderData, RuleDecl, RuleMeta, RuleScope, Side,
    SideInput, SideNotice, SideProblem, SideRules, Violation, mirror,
};
pub use platform::ledger::accounts::{Account, AccountKind, Chart};
pub use platform::ledger::calc::{Calculator, DimKey, Reads, Span, Writes};
pub use platform::ledger::derived::DerivedTx;
pub use platform::ledger::gl::{
    AccBalanceRow, AccTurnoverRow, AccountQuery, CorrDetailRow, CorrQuery, CorrRow, EntryQuery,
    GlEntry, SECOND_SUBCONTO_KEYED, StoredGlEntry, Subconto, SubcontoKey, THIRD_SUBCONTO_KEYED,
};
pub use platform::ledger::negative::NegativeSpan;
pub use platform::ledger::norms::{BasisKind, NormVersion};
pub use platform::ledger::registers::{
    DimFilter, DimFormat, Exclude, MovementQuery, Periodicity, Recorder, RegKey, RegMovement,
    RegRow, RegisterDef, RegisterKind, ResValue, ResourceKind, StoredMovement, TurnoverRow,
};
pub use platform::ledger::saldo::ReadSnapshot;
pub use platform::ledger::source::MovementSource;
pub use platform::manifest::{Applicability, Applied, NotApplicable};
pub use platform::manifest::{
    Manifest, ModuleId, ModuleTier, ObjectKind, module_label_problem, module_line_problem,
};
pub use platform::marks;
pub use platform::meta::base_date::{BaseDate, BaseDateKind, WorkCalendar};
pub use platform::meta::base_side::{BaseSide, BaseSideNone};
pub use platform::meta::capabilities::Capability;
pub use platform::meta::choice::{
    ChoiceApplied, ChoiceForm, ChoiceHolds, ChoicePredicate, ChoiceRequest, CorePredicate,
    ListConds,
};
pub use platform::meta::fields::{Fields, Row};
pub use platform::meta::info_meta::{InfoRegisterDef, Overlap};
pub use platform::meta::sections::{
    AccountingArea, FlagSource, OrgProfile, ProcessorMeta, ProfileFacts, ProfileFlag, SectionMeta,
    Visibility,
};
pub use platform::meta::{
    CatalogCommand, CatalogTypeMeta, ChoiceContextKey, ChoiceParam, ChoiceSource, DocumentCommand,
    DocumentTypeMeta, EnumSource, EnumValue, FieldCheck, FieldConstraints, FieldKind, FieldMeta,
    FieldRole, FieldSemantic, FillFrom, Placement, RefKind, ReportMeta, TableMeta, TotalMeta,
    TypeMovements, ValueOutcome,
};
pub use platform::policy::{
    ClauseRef, DescribeValue, KeyShape, NoteTone, NumberedOption, Policy, PolicyClause,
    PolicyIssues, PolicyKey, PolicyOption, PolicyOrderSection, PolicyStatement, ProfileDefault,
    StatementKind, ValueNote,
};
pub use platform::ports::PortProvider;
pub use platform::print::{
    PrintCtx, PrintEntry, PrintForm, PrintFormMeta, PrintFormRef, PrintInput, PrintLanguage,
    PrintLanguageRef, PrintSource, PrintTarget,
};
pub use platform::report::{Column, Drill, Report, ReportResult, ReportRow, RowStyle};
pub use platform::setup::{OpeningAccountOffer, SetupDraft, SetupState, SetupStep};
pub use platform::stamp::Stamp;
pub use platform::verdict::document::DocJudgement;
pub use store::Migration;

/// Everything a module usually needs: `use engine::prelude::*;`.
pub mod prelude {
    pub use crate::{
        AccBalanceRow, AccTurnoverRow, Account, AccountKind, AccountQuery, AccountingArea,
        AccountingPolicy, App, AppBuilder, BaseDate, BaseSide, BaseSideNone, BasisKind,
        BoundedReads, BusinessState, Calculator, Cap, Capability, CardChecks, CardView,
        CatalogCommand, CatalogItem, CatalogItemInput, CatalogType, CatalogTypeMeta, Change, Chart,
        ChoiceContextKey, ChoiceParam, ChoicePredicate, ClosingStep, Column, CorrDetailRow,
        CorrQuery, CorrRow, CostingRequest, DerivedTx, Diagnostic, DiagnosticTable, DimFilter,
        DimFormat, DimKey, DocChecks, DocFilter, DocStatus, DocView, Document, DocumentCommand,
        DocumentType, DocumentTypeMeta, Drill, EntryQuery, Error, Exclude, FieldCheck, FieldError,
        FieldKind, FieldMeta, FieldRole, FieldSemantic, Fields, GlEntry, InfoWrite,
        InteractiveReads, InventoryMethod, Link, Manifest, Migration, Module, ModuleBuilder,
        ModuleId, MovementQuery, MovementSet, MovementSource, NegativeSpan, NormVersion,
        NumberedOption, Party, Periodicity, Placement, PolicyOrderSection, PostingCtx,
        PostingReads, PrintCtx, PrintEntry, PrintForm, PrintFormMeta, PrintInput, PrintLanguage,
        PrintSource, PrintTarget, ProcessorMeta, ProfileFlag, ReadCtx, Reads, Recorder, RegKey,
        RegMovement, RegRow, RegisterDef, Report, ReportMeta, ReportResult, ReportRow,
        ResourceKind, Result, Row, RowStyle, SectionMeta, SetupDraft, SetupState, SetupStep,
        Severity, StepCtx, StepOutcome, StepScope, StoredCostingRequest, StoredGlEntry,
        StoredMovement, SubcontoKey, TableMeta, TurnoverRow, ValueOutcome, Visibility, WriteCtx,
        Writes, stored_amount,
    };
    // The tables of a module: the date a write changes from (`WriteCtx::write_own`).
    pub use crate::platform::ledger::writer::{ChangeFrom, OwnConn};
    // Extension traits of the accounting core on the platform contexts (`ctx.policy(…)`,
    // `ctx.organization(…)`, …).
    pub use crate::settlements::SettlementsReadExt;
    // `ctx.movement_turnovers(…)`: the turnovers that are movements, without 00
    pub use crate::year_frame::MovementReads;
    pub use crate::{
        DiiaCityReadExt, DiiaCityWriteExt, PolicyReadExt, PolicyWriteExt, PostingPolicyExt,
        PrintPartyExt, TaxProfileReadExt,
    };
    pub use kernel::{Amount, Date, Decimal, Id, Moment, MomentBound, Period, Price, Qty, Rate};
    pub use serde_json::{Value, json};
    // Use cases (the API layer).
    pub use crate::usecase::{
        AuditPolicy, Command, DocReceipt, Fast, InputCtx, NoInput, Query, SlowOnLargeData, Valid,
        Validate, WriteEffect,
    };
    pub use crate::{Actor, AuditEntry};
}
