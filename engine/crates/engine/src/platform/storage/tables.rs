//! The tables of the core: every table the engine and `store` keep in a database, one declaration
//! each ([`store::table!`]). A declaration holds the columns, constraints, indexes, mutability,
//! writer and retention of its table. The base schema of the core is generated from the
//! declarations ([`crate::platform::schema`]), and so are the guard triggers ([`super::guards`]);
//! no `CREATE TABLE` of the core is written by hand. The SQL of the engine names these tables;
//! `cargo xtask table-names` reads the declarations, and the schema test compares them with
//! `sqlite_master`.

use engine_macros::Aggregate;
use store::table;
use store::table::Table;

use crate::platform::attachments::OwnerKind;
use crate::platform::catalog::CatalogVersionAction;
use crate::platform::closing::ClosingState;
use crate::platform::ctx::ActorKind;
use crate::platform::document::{DocStatus, DocVersionAction};
use crate::platform::explain::{ItemState, Origin as ExplainOrigin, SetState};
use crate::platform::ledger::accounts::AccountKind;
use crate::platform::ledger::norms::{BasisKind, Origin as NormOrigin};
use crate::platform::report::variants::{VariantAction, VariantKind};
use crate::platform::users::{TokenAccess, UserKind};

pub use store::table::tables::{MIGRATIONS, SEEDERS};

/// The versions of the derived data of a database: [`super::tiers::DRV_META`].
pub use super::tiers::DRV_META;

/// GL turnovers by account and month. The key of a fold is its primary key (organization, account,
/// then month), so the months of an account form one range of the index
/// ([`super::tiers::core::GL_TOTALS`]).
#[derive(Aggregate)]
#[aggregate(
    const GL_TOTALS = table! { tier: Derived, owner: core, entity: gl_totals, writer: Derived },
    books = gl,
)]
pub struct GlTotalsRow {
    #[key]
    pub org_id: String,
    #[key]
    pub account: String,
    #[key]
    pub period: String,
    #[fold(sum)]
    pub dr_amount: i64,
    #[fold(sum)]
    pub cr_amount: i64,
    #[fold(sum)]
    pub dr_qty: i64,
    #[fold(sum)]
    pub cr_qty: i64,
}

/// GL turnovers by account and first subconto: the turnovers of one object of an account (a fixed
/// asset, a counterparty, an employee), read by its key and a range of months. Sides without a
/// first subconto are kept under the empty one.
#[derive(Aggregate)]
#[aggregate(
    const GL_SUB1_TOTALS = table! { tier: Derived, owner: core, entity: gl_sub1_totals, writer: Derived },
    books = gl,
)]
pub struct GlSub1TotalsRow {
    #[key]
    pub org_id: String,
    #[key]
    pub account: String,
    #[key]
    pub sub1: String,
    #[key]
    pub period: String,
    #[fold(sum)]
    pub dr_amount: i64,
    #[fold(sum)]
    pub cr_amount: i64,
    #[fold(sum)]
    pub dr_qty: i64,
    #[fold(sum)]
    pub cr_qty: i64,
}

/// GL turnovers by the analytics R (the member `BY_ANALYTICS` of the family): by account, cost
/// object, set of dimensions and month, for the sides that carry a cost object or a set, plus the
/// internal turnovers of an allocation. Those are kept apart (`alloc_dr, alloc_cr`), so a report
/// can leave them out without reading the entries. The months of one cost object of an account form
/// one range of the index (the work in progress of 23 «from the start», step 41); a report by an
/// analytics type reads rows for a month's combinations, not the entries.
#[derive(Aggregate)]
#[aggregate(
    const GL_ANALYTICS_TOTALS = table! { tier: Derived, owner: core, entity: gl_analytics_totals, writer: Derived },
    books = gl,
)]
pub struct GlAnalyticsTotalsRow {
    #[key]
    pub org_id: String,
    #[key]
    pub account: String,
    #[key]
    pub carrier: String,
    #[key]
    pub dims: String,
    #[key]
    pub period: String,
    #[fold(sum)]
    pub dr_amount: i64,
    #[fold(sum)]
    pub cr_amount: i64,
    #[fold(sum)]
    pub dr_qty: i64,
    #[fold(sum)]
    pub cr_qty: i64,
    #[fold(sum)]
    pub alloc_dr: i64,
    #[fold(sum)]
    pub alloc_cr: i64,
}

/// The GL balance by account: the accounts with a balance.
#[derive(Aggregate)]
#[aggregate(
    const GL_BALANCES = table! { tier: Derived, owner: core, entity: gl_balances, writer: Derived },
    books = gl,
)]
pub struct GlBalanceRow {
    #[key]
    pub org_id: String,
    #[key]
    pub account: String,
    #[fold(sum)]
    pub net_amount: i64,
    #[fold(sum)]
    pub net_qty: i64,
}

/// GL turnovers by account, month and corresponding account: the figures of an income statement for
/// whole months, with the closing entries against 79 distinguished by their corresponding account.
/// The months of a year of an account form one range of the index (the month comes before the
/// corresponding account).
#[derive(Aggregate)]
#[aggregate(
    const GL_CORR_TOTALS = table! { tier: Derived, owner: core, entity: gl_corr_totals, writer: Derived },
    books = gl,
)]
pub struct GlCorrTotalsRow {
    #[key]
    pub org_id: String,
    #[key]
    pub account: String,
    #[key]
    pub period: String,
    #[key]
    pub corr: String,
    #[fold(sum)]
    pub dr_amount: i64,
    #[fold(sum)]
    pub cr_amount: i64,
    #[fold(sum)]
    pub dr_qty: i64,
    #[fold(sum)]
    pub cr_qty: i64,
}

/// The GL balance by the full detail of the books (account, three subconto and currency), as an
/// account balance expands it (`gl.rs::balance_rows`): the open keys of an account, of one object
/// of it or of any narrowing of its analytics.
#[derive(Aggregate)]
#[aggregate(
    const GL_DETAIL_BALANCES = table! { tier: Derived, owner: core, entity: gl_detail_balances, writer: Derived },
    books = gl,
)]
pub struct GlDetailBalanceRow {
    #[key]
    pub org_id: String,
    #[key]
    pub account: String,
    #[key]
    pub sub1: String,
    #[key]
    pub sub2: String,
    #[key]
    pub sub3: String,
    #[key]
    pub currency: String,
    #[fold(sum)]
    pub net_amount: i64,
    #[fold(sum)]
    pub net_qty: i64,
    #[fold(sum)]
    pub net_cur: i64,
}

/// The balance «now» of the accountable persons (`accounting::accountable::BALANCES`): those with a
/// debt or an overspending on 372.
#[derive(Aggregate)]
#[aggregate(
    const ACCOUNTABLE_BALANCES = table! { tier: Derived, owner: core, entity: accountable_balances, writer: Derived },
    books = reg,
    // The code of the register `accountable` (`accounting::accountable::REGISTER`). The platform
    // names no accounting area, so a test of that module keeps the two equal.
    register = "accountable",
)]
pub struct AccountableBalanceRow {
    #[key]
    pub org_id: String,
    #[key]
    pub d1: String,
    #[fold(sum)]
    pub r1: i64,
}

/// The documents of an organization by type: a fold of the documents
/// (`ledger::totals::DocCountsBy`) that gives the exact total of the journal without a condition.
pub const DOC_COUNTS: Table = table! {
    tier: Derived, owner: core, entity: doc_counts,
    columns: {
        org_id: Text,
        type: Text,
        docs: BigInt [default(0)],
        deleted: BigInt [default(0)],
    },
    primary_key: [org_id, type],
    without_rowid: true,
    writer: Derived,
};

/// The document marks of the modules, by their key ([`crate::platform::marks`]): the documents for
/// which the rule of a mark holds, read by mark and organization.
pub const DOCUMENT_MARKS: Table = table! {
    tier: Derived, owner: core, entity: document_marks,
    columns: {
        mark: Text,
        doc_id: Text,
        org_id: Text,
    },
    primary_key: [mark, doc_id],
    without_rowid: true,
    indexes: [
        ix("org", &["mark", "org_id"]),
    ],
    writer: Derived,
};

/// The net resources of every register by every dimension and month (`drv_core_reg_totals`); the
/// columns are those of the movements (test
/// `the_fold_of_the_register_totals_follows_the_movements`).
#[derive(Aggregate)]
#[aggregate(
    const REG_TOTALS = table! { tier: Derived, owner: core, entity: reg_totals, writer: Derived },
    books = reg,
)]
pub struct RegTotalsRow {
    #[key]
    pub register: String,
    #[key]
    pub org_id: String,
    #[key]
    pub d1: String,
    #[key]
    pub d2: String,
    #[key]
    pub d3: String,
    #[key]
    pub d4: String,
    #[key]
    pub d5: String,
    #[key]
    pub d6: String,
    #[key]
    pub period: String,
    #[fold(sum)]
    pub r1: i64,
    #[fold(sum)]
    pub r2: i64,
    #[fold(sum)]
    pub r3: i64,
    #[fold(sum)]
    pub r4: i64,
}

/// The owner index of subordinate catalog items ([`crate::platform::catalog::owners`]): one row per
/// item whose type declares an owner and whose owner field names one (`type` is the code of the
/// catalog). «The items of an owner» is a read by the key `(owner_id, type)`.
pub const CATALOG_OWNERS: Table = table! {
    tier: Derived, owner: core, entity: catalog_owners,
    columns: {
        item_id: Text [pk],
        owner_id: Text,
        type: Text,
    },
    without_rowid: true,
    indexes: [
        ix("owner", &["owner_id", "type"]),
    ],
    writer: Derived,
};

/// The searched texts of the cards ([`crate::platform::catalog::texts`]): one row per card (its
/// code, its name and the `searchBy` details of its type, one per line), folded by the rule that
/// every search uses (`kernel::search::fold`), and their text search indexes (FTS5,
/// `store::table::TextSearch`: substrings of 3 or more characters, prefixes of words of 1–2). So
/// «банк» finds «ПриватБанк» through an index, not a scan of the cards. `rid` is the rowid the
/// indexes refer to.
pub const CARD_TEXTS: Table = table! {
    tier: Derived, owner: core, entity: card_texts,
    columns: {
        rid: Integer [pk],
        card_id: Text,
        type: Text,
        code: Text,
        name: Text,
        extra: Text,
    },
    indexes: [
        ix("card", &["card_id"]),
    ],
    text_search: [code, name, extra],
    writer: Derived,
};

/// The references of the documents by their key ([`crate::platform::document::keys`]): one row per
/// catalog item that a party field (`party = 1`) or a keyed field (`party = 0`) of a document
/// names, and one per document that a link field or the base «на підставі» names (`party = 0`,
/// `platform::links::index`). A row has the date and the sequence of the document (`field` is the
/// path of the field, empty for the base) and the role of a party (`role` is its code, `''` if
/// there is none or the party is read through another document). These are the search keys of form
/// B and of the parties.
pub const DOCUMENT_REFS: Table = table! {
    tier: Derived, owner: core, entity: document_refs,
    columns: {
        item_id: Text,
        org_id: Text,
        type: Text,
        date: Text,
        seq: Integer,
        doc_id: Text,
        field: Text,
        party: Integer [check("party IN (0, 1)")],
        role: Text,
    },
    primary_key: [item_id, org_id, type, date, seq, doc_id, field, role],
    without_rowid: true,
    indexes: [
        ix("doc", &["doc_id"]),
        // «the documents of the organization with any party of the role» (`doc.list {partyRole}`)
        ix("role", &["org_id", "role", "type"]),
    ],
    writer: Derived,
};

/// The search keys of document rows that are not references (form B,
/// [`crate::platform::document::keys::KEYS`]): one row per distinct value of a key of a row
/// (`#[field(key)]` on a table field: a date, a month, a code; `field` is the path
/// `<table>.<field>`) of a document, with the date and the sequence of the document. «The business
/// trips whose travellers return on or after a day» is a range of the key
/// `(org_id, type, field, value)`.
pub const DOCUMENT_KEYS: Table = table! {
    tier: Derived, owner: core, entity: document_keys,
    columns: {
        org_id: Text,
        type: Text,
        field: Text,
        value: Text,
        doc_id: Text,
        date: Text,
        seq: Integer,
    },
    primary_key: [org_id, type, field, value, doc_id],
    without_rowid: true,
    indexes: [
        ix("doc", &["doc_id"]),
    ],
    writer: Derived,
};

/// the costing requests for the stock a document writes off
pub const COSTING_REQUESTS: Table = table! {
    tier: Ledger, owner: core, entity: costing_requests,
    columns: {
        id: Integer [pk],
        recorder_id: Text [references(pri_core_documents(id))],
        line_no: Integer,
        register: Text,
        org_id: Text [references(pri_core_catalog_items(id))],
        date: Text,
        seq: Integer,
        warehouse: Text,
        item: Text,
        qty: BigInt,
        dr_account: Text [references(pri_core_accounts(code))],
        dr_sub1: Text [null],
        dr_sub2: Text [null],
        dr_sub3: Text [null],
        cr_account: Text [references(pri_core_accounts(code))],
        content: Text [default("")],
        attrs: Text [null],
        // The document whose goods a customer return brings back (`attrs.returnOf` of the request,
        // a column with its index).
        return_of: Text [null references(pri_core_documents(id))],
        // The resolved cost object and set of dimensions of the write-off account (Дт 23 [проєкт]
        // Кт 201): the calculator writes them into the entry.
        dr_carrier: Text [null references(pri_core_catalog_items(id))],
        dr_dims: Text [null references(led_core_dim_sets(set_key))],
    },
    indexes: [
        ix("key", &["org_id", "warehouse", "item", "date", "seq"]),
        ix("recorder", &["recorder_id"]),
        ix("return_of", &["return_of"]).partial("return_of IS NOT NULL"),
    ],
    writer: Ledger,
};

/// the pairs «analytic type → value» of a set: one value per type
pub const DIM_SET_ITEMS: Table = table! {
    tier: Ledger, owner: core, entity: dim_set_items,
    columns: {
        set_key: Text [references(led_core_dim_sets(set_key))],
        type: Text,
        value: Text [references(pri_core_catalog_items(id))],
    },
    primary_key: [set_key, type],
    without_rowid: true,
    indexes: [
        ix("value", &["type", "value", "set_key"]),
    ],
    mutability: [AppendOnly],
    refusal: "Набір вимірів не можна змінювати або видаляти",
    writer: Analytics,
};

/// the sets of dimensions. The key is the hash of the pairs, so the same pairs give the same key in
/// any database (`platform::analytics::dim_set`, Rust only). Append-only: the triggers reject
/// updates and deletions, as for led_core_journal.
pub const DIM_SETS: Table = table! {
    tier: Ledger, owner: core, entity: dim_sets,
    columns: {
        set_key: Text [pk],
        pair_count: Integer [check("pair_count >= 1")],
    },
    without_rowid: true,
    mutability: [AppendOnly],
    refusal: "Набір вимірів не можна змінювати або видаляти",
    writer: Analytics,
};

pub const DOC_EXPLANATION_SETS: Table = table! {
    tier: Ledger, owner: core, entity: doc_explanation_sets,
    columns: {
        doc_id: Text [references(pri_core_documents(id))],
        version: Integer,
        calc_version: Integer,
        state: Text [open_codes(SetState)],
        program: Text,
    },
    primary_key: [doc_id, version],
    constraints: [
        foreign_key(&["doc_id", "version"], "pri_core_document_versions", &["doc_id", "version"]),
        check("calc_version <= version"),
        check("state <> 'COMPUTED' OR calc_version = version"),
        check("state <> 'CARRIED' OR calc_version < version"),
    ],
    mutability: [AppendOnly],
    refusal: "Пояснення розрахунку не можна змінювати або видаляти",
    writer: Explain,
};

pub const DOC_EXPLANATIONS: Table = table! {
    tier: Ledger, owner: core, entity: doc_explanations,
    columns: {
        doc_id: Text [references(pri_core_documents(id))],
        version: Integer,
        subject: Text,
        rule: Text,
        origin: Text [open_codes(ExplainOrigin)],
        state: Text [open_codes(ItemState)],
        unit: Text,
        result: Text,
        hash: Text [null references(led_core_explanation_bodies(hash))],
    },
    primary_key: [doc_id, version, subject],
    constraints: [
        check("state <> 'EXPLAINED' OR hash IS NOT NULL"),
        check("state <> 'NOT_REPRODUCED' OR hash IS NULL"),
    ],
    mutability: [AppendOnly],
    refusal: "Пояснення розрахунку не можна змінювати або видаляти",
    writer: Explain,
};

/// the explanations of the calculations stored with the versions of the documents
/// (platform::explain::store): never changed
pub const EXPLANATION_BODIES: Table = table! {
    tier: Ledger, owner: core, entity: explanation_bodies,
    columns: {
        hash: Text [pk],
        body: Text,
    },
    mutability: [AppendOnly],
    refusal: "Пояснення розрахунку не можна змінювати або видаляти",
    writer: Explain,
};

/// the entries of the general ledger; sums and quantities in their smallest units (BIGINT).
/// `origin_*`: the function account of an expense by element written on class 8 (GlEntry::origin);
/// `explain_subject`: the subject an entry is explained by; `*_carrier`: the cost object of a side
/// (only on the accounts 23, 24, 701–704, 901–903; `origin_carrier` is that of the function
/// account: `engine.analytics_ceiling`); `*_dims`: the key of a side's set of dimensions;
/// `entry_kind`: the kind of an entry (`gl::EntryKind`; no CHECK: a new kind is additive).
///
/// The index of one recorder's entries (`<GL_ENTRIES>__ix_recorder`): a read of one recorder's
/// entries names it (`INDEXED BY` in the detail of the ledger, `gl.rs`), so renaming the index
/// requires renaming it in the read too.
pub const GL_ENTRIES_IX_RECORDER: &str = "recorder";
/// The index of the entries by debit account. The query for the earliest date in an organization's
/// books (`WriteCtx::first_movement_date`) names it with `INDEXED BY`, because `dr` and `cr` tie on
/// `org_id = ?`.
pub const GL_ENTRIES_IX_DR: &str = "dr";

pub const GL_ENTRIES: Table = table! {
    tier: Ledger, owner: core, entity: gl_entries,
    columns: {
        id: Integer [pk],
        recorder_id: Text [references(pri_core_documents(id))],
        line_no: Integer,
        source: Text,
        org_id: Text [references(pri_core_catalog_items(id))],
        date: Text,
        seq: Integer,
        dr_account: Text [null references(pri_core_accounts(code))],
        cr_account: Text [null references(pri_core_accounts(code))],
        amount: BigInt,
        dr_sub1: Text [null],
        dr_sub2: Text [null],
        dr_sub3: Text [null],
        cr_sub1: Text [null],
        cr_sub2: Text [null],
        cr_sub3: Text [null],
        dr_qty: BigInt [null],
        cr_qty: BigInt [null],
        dr_currency: Text [null],
        dr_cur_amount: BigInt [null],
        cr_currency: Text [null],
        cr_cur_amount: BigInt [null],
        content: Text [default("")],
        origin_account: Text [null references(pri_core_accounts(code))],
        origin_sub1: Text [null],
        origin_sub2: Text [null],
        origin_sub3: Text [null],
        explain_subject: Text [null],
        dr_carrier: Text [null references(pri_core_catalog_items(id))],
        cr_carrier: Text [null references(pri_core_catalog_items(id))],
        origin_carrier: Text [null references(pri_core_catalog_items(id)) check("origin_carrier IS NULL OR origin_account IS NOT NULL")],
        dr_dims: Text [null references(led_core_dim_sets(set_key))],
        cr_dims: Text [null references(led_core_dim_sets(set_key))],
        origin_dims: Text [null references(led_core_dim_sets(set_key)) check("origin_dims IS NULL OR origin_account IS NOT NULL")],
        entry_kind: Text [null],
        author: Integer [references(sys_core_module_versions(id))],
    },
    indexes: [
        ix(GL_ENTRIES_IX_DR, &["org_id", "dr_account", "date", "seq"]),
        ix("cr", &["org_id", "cr_account", "date", "seq"]),
        ix(GL_ENTRIES_IX_RECORDER, &["recorder_id"]),
        ix("org_recorder", &["org_id", "recorder_id"]),
        ix("dr_sub", &["org_id", "dr_account", "dr_sub1", "date", "seq"]).partial("dr_sub1 IS NOT NULL"),
        ix("cr_sub", &["org_id", "cr_account", "cr_sub1", "date", "seq"]).partial("cr_sub1 IS NOT NULL"),
        // The balance of a store on 282 (subconto «item, warehouse») without the item: for the
        // accounts whose second subconto keys their balance (`gl::SECOND_SUBCONTO_KEYED`), with a
        // partial index on the account for each side, so other entries are not in these indexes.
        ix("dr_sub2", &["org_id", "dr_sub2", "date", "seq"]).partial("dr_account = '282'"),
        ix("cr_sub2", &["org_id", "cr_sub2", "date", "seq"]).partial("cr_account = '282'"),
        // The turnovers and balance of one cost object on 23 (subconto «expense item, division,
        // product»): for the accounts whose third subconto keys them (`gl::THIRD_SUBCONTO_KEYED`).
        ix("dr_sub3", &["org_id", "dr_sub3", "date", "seq"]).partial("dr_account = '23'"),
        ix("cr_sub3", &["org_id", "cr_sub3", "date", "seq"]).partial("cr_account = '23'"),
    ],
    writer: Ledger,
};

/// the rules of the books: the findings recorded without blocking and the rule sets of the closed
/// periods (platform::integrity)
pub const INTEGRITY_FINDINGS: Table = table! {
    tier: Ledger, owner: core, entity: integrity_findings,
    columns: {
        id: Integer [pk],
        rule: Text,
        org_id: Text,
        recorder_id: Text [default("")],
        key: Text [default("null")],
        period: Text [default("")],
        outcome: Text,
        message: Text,
        details: Text [default("{}")],
        cause: Text [null],
        fix: Text [null],
        link: Text [null],
        deadline: Text [null],
        first_seen: Text,
        last_seen: Text,
    },
    indexes: [
        ix("recorder", &["recorder_id", "rule"]),
        ix("org", &["org_id", "period", "rule"]),
    ],
    writer: Integrity,
};

pub const INTEGRITY_RULE_SETS: Table = table! {
    tier: Ledger, owner: core, entity: integrity_rule_sets,
    columns: {
        org_id: Text,
        period: Text,
        hash: Text,
        rules: Text,
        stamped_at: Text,
    },
    primary_key: [org_id, period],
    writer: Integrity,
};

/// the guarantees of the ledger (platform::ledger): the journal of the movements with its hash
/// chain, append-only (Закон № 996-XIV ст. 9 ч. 7), and the monthly totals of the ledger and the
/// registers
pub const JOURNAL: Table = table! {
    tier: Ledger, owner: core, entity: journal,
    columns: {
        id: Integer [pk],
        tx: Integer,
        recorder_id: Text,
        source: Text,
        doc_version: Integer,
        rows_digest: Text,
        prev_hash: Text,
        hash: Text,
        actor: Text,
        at: Text,
    },
    indexes: [
        ix("recorder", &["recorder_id", "source", "id"]),
    ],
    mutability: [AppendOnly],
    refusal: "Журнал рухів не можна змінювати або видаляти",
    writer: Ledger,
};

/// the norms a month used (platform::ledger::norm_usage): one row per code of a norm the posting of
/// a document or a step of the closing read in the month (`YYYY-MM`)
pub const NORM_USAGE: Table = table! {
    tier: Ledger, owner: core, entity: norm_usage,
    columns: {
        org_id: Text [references(pri_core_catalog_items(id))],
        period: Text,
        code: Text,
        read_from: Text [null],
        read_to: Text [null],
    },
    primary_key: [org_id, period, code],
    writer: Ledger,
};

/// the movements of the accumulation registers; the resources r1..r4 are sums or quantities
/// (BIGINT)
pub const REG_MOVEMENTS: Table = table! {
    tier: Ledger, owner: core, entity: reg_movements,
    columns: {
        id: Integer [pk],
        register: Text,
        recorder_id: Text [references(pri_core_documents(id))],
        line_no: Integer,
        source: Text,
        org_id: Text [references(pri_core_catalog_items(id))],
        date: Text,
        seq: Integer,
        sign: Integer [check("sign IN (1, -1)")],
        d1: Text [null],
        d2: Text [null],
        d3: Text [null],
        d4: Text [null],
        d5: Text [null],
        d6: Text [null],
        r1: BigInt [default(0)],
        r2: BigInt [default(0)],
        r3: BigInt [default(0)],
        r4: BigInt [default(0)],
        attrs: Text [null],
        attr_key: Text [null],
        author: Integer [references(sys_core_module_versions(id))],
    },
    indexes: [
        ix("key", &["register", "org_id", "d1", "d2", "d3", "date", "seq"]),
        ix("recorder", &["recorder_id"]),
        ix("org_recorder", &["org_id", "recorder_id"]),
        ix("date", &["register", "org_id", "date", "seq"]),
    ],
    writer: Ledger,
};

pub const ACCESS_ROLE_GRANTS: Table = table! {
    tier: Primary, owner: core, entity: access_role_grants,
    columns: {
        role_id: Text [references(pri_core_access_roles(id))],
        permission: Text,
    },
    primary_key: [role_id, permission],
    writer: Access,
};

pub const ACCESS_ROLE_INCLUDES: Table = table! {
    tier: Primary, owner: core, entity: access_role_includes,
    columns: {
        role_id: Text [references(pri_core_access_roles(id))],
        included: Text,
    },
    primary_key: [role_id, included],
    writer: Access,
};

/// the roles of the database and of its users (platform::access::store): the roles (system ones
/// from the seed and the database's own) with their bricks, included roles and explicit
/// permissions; the roles of each user; and the permissions version `access.version` (a row of
/// `sys_core_base_meta`, raised by the code of every write of the roles, never by a trigger).
/// `code`: unique ASCII; `name_key`: the name trimmed and lowercased by Rust; `system`, `deleted`:
/// 0/1. Only «Система» (the seed) changes the row of a system role; a role is never deleted, only
/// marked. `seed_owner`: the module whose presence a system role depends on (the open version): the
/// core for its open roles («Адміністратор», «Бухгалтер», «Лише перегляд»), the module of the role
/// set (`access::RoleSets`) for the others. A build without that module keeps the role as it is
/// (`access::seed`). NULL means a role of the database, or a system role seeded before this column
/// existed.
pub const ACCESS_ROLES: Table = table! {
    tier: Primary, owner: core, entity: access_roles,
    columns: {
        id: Text [pk],
        code: Text [unique],
        name: Text,
        name_key: Text [unique],
        description: Text [default("")],
        system: Integer [default(0) check("system IN (0, 1)")],
        seed: Text [null],
        seed_owner: Text [null],
        start_section: Text [null],
        deleted: Integer [default(0) check("deleted IN (0, 1)")],
        version: Integer [default(1)],
        created_at: Text,
        created_by: Text,
        updated_at: Text,
        updated_by: Text,
    },
    mutability: [NoDelete],
    refusal: "Роль не видаляють: її позначають на вилучення",
    writer: Access,
};

pub const ACCESS_USER_ROLES: Table = table! {
    tier: Primary, owner: core, entity: access_user_roles,
    columns: {
        user_id: Text [references(pri_core_users(id))],
        role: Text [references(pri_core_access_roles(id))],
        org_id: Text [default("")],
        position: Integer,
    },
    primary_key: [user_id, role, org_id],
    writer: Access,
};

/// the chart of accounts of the database (Наказ 291); the triggers below keep its version
pub const ACCOUNTS: Table = table! {
    tier: Primary, owner: core, entity: accounts,
    columns: {
        code: Text [pk],
        name: Text,
        kind: Text [codes(AccountKind)],
        parent_code: Text [null references(pri_core_accounts(code))],
        quantitative: Integer [default(0) check("quantitative IN (0, 1)")],
        currency: Integer [default(0) check("currency IN (0, 1)")],
        off_balance: Integer [default(0) check("off_balance IN (0, 1)")],
        subconto: Text [default("[]")],
    },
    indexes: [
        ix("parent", &["parent_code"]),
    ],
    writer: Chart,
};

/// The agents' tokens: only the SHA-256 of the secret is kept. A token is never deleted, only
/// revoked.
pub const AGENT_TOKENS: Table = table! {
    tier: Primary, owner: core, entity: agent_tokens,
    columns: {
        id: Text [pk],
        user_id: Text [references(pri_core_users(id))],
        label: Text [default("")],
        secret_hash: Text,
        hint: Text,
        access: Text [open_codes(TokenAccess)],
        created_at: Text,
        created_by: Text,
        last_used_at: Text [null],
        revoked_at: Text [null],
        revoked_by: Text [null],
    },
    indexes: [
        ix("user", &["user_id", "created_at"]),
    ],
    mutability: [NoDelete],
    refusal: "Токен агента не можна видалити — його можна відкликати",
    writer: Access,
};

pub const ATTACHMENT_CONTENTS: Table = table! {
    tier: Primary, owner: core, entity: attachment_contents,
    columns: {
        attachment_id: Text [pk references(pri_core_attachments(id))],
        content: Blob,
    },
    mutability: [AppendOnly],
    refusal: "Збережений файл не змінюється і не видаляється фізично: додайте новий файл або позначте прикріплений на вилучення",
    writer: Attachments,
};

/// the files attached to the documents and the catalog items (platform::attachments):
/// what a file is and its bytes, never deleted physically nor changed
pub const ATTACHMENTS: Table = table! {
    tier: Primary, owner: core, entity: attachments,
    columns: {
        id: Text [pk],
        owner_kind: Text [open_codes(OwnerKind)],
        owner_type: Text,
        owner_id: Text,
        org_id: Text [null references(pri_core_catalog_items(id))],
        file_name: Text,
        mime: Text,
        size: Integer [check("size > 0")],
        sha256: Text,
        created_at: Text,
        created_by: Text [references(pri_core_users(id))],
        deletion_mark: Integer [default(0) check("deletion_mark IN (0, 1)")],
        marked_at: Text [null],
        marked_by: Text [null references(pri_core_users(id))],
    },
    indexes: [
        ix("owner", &["owner_id", "created_at"]),
    ],
    mutability: [NoDelete, Mutable(&["deletion_mark", "marked_at", "marked_by"])],
    refusal: "Збережений файл не змінюється і не видаляється фізично: додайте новий файл або позначте прикріплений на вилучення",
    writer: Attachments,
};

pub const AUDIT_ENTRIES: Table = table! {
    tier: Primary, owner: core, entity: audit_entries,
    columns: {
        id: Integer [pk],
        at: Text,
        action: Text,
        entity: Text,
        entity_id: Text,
        details: Text [default("{}")],
        op_id: Integer [null references(pri_core_audit_operations(id))],
        user_id: Text [null],
        org_id: Text [null],
        object_type: Text [default("")],
        label: Text [default("")],
        version: Integer [null],
        // The date of the books the change concerns (`AuditEntry::on_date`).
        on_date: Text [null],
    },
    indexes: [
        ix("entity", &["entity", "entity_id"]),
        ix("op", &["op_id"]),
        ix("user", &["user_id", "id"]),
        ix("org", &["org_id", "id"]),
        ix("type", &["entity", "object_type", "id"]),
    ],
    mutability: [AppendOnly],
    refusal: "Журнал змін не можна змінювати або видаляти",
    writer: Audit,
};

/// the change journal: an operation may be updated exactly once, to seal it (objects, title,
/// organization, digest and hash); the records and the histories are append-only
pub const AUDIT_OPERATIONS: Table = table! {
    tier: Primary, owner: core, entity: audit_operations,
    columns: {
        id: Integer [pk],
        at: Text,
        user_id: Text [references(pri_core_users(id))],
        user_name: Text,
        session_id: Text [null],
        client: Text [default("")],
        method: Text,
        kind: Text,
        title: Text,
        org_id: Text [null],
        params: Text [default("{}")],
        objects: Integer [default(0)],
        actor_kind: Text [default("PERSON") open_codes(ActorKind)],
        request_id: Text [null],
        prev_hash: Text [null],
        entries_hash: Text [null],
        hash: Text [null],
    },
    indexes: [
        ix("at", &["at"]),
        ix("user", &["user_id", "id"]),
        ix("kind", &["kind", "id"]),
        ix("org", &["org_id", "id"]),
        ix("actor_kind", &["actor_kind", "id"]),
    ],
    mutability: [NoDelete, SetOnce("hash"), Mutable(&["objects", "title", "org_id", "entries_hash"])],
    refusal: "Журнал змін не можна змінювати або видаляти",
    writer: Audit,
};

/// The ЄДРПОУ / РНОКПП code of a counterparty, unique among the counterparties that are not marked
/// for deletion and are not groups. SQLite keeps this partial `UNIQUE` index in the statement of
/// every write of a card (the form, an import, a seeder).
pub const COUNTERPARTY_EDRPOU: store::keys::CardKey =
    store::card_key!("counterparty", "edrpou", groups: false);

/// The РНОКПП of an individual (п. 70.2 ПКУ), unique among the persons not marked for deletion.
pub const PERSON_RNOKPP: store::keys::CardKey = store::card_key!("person", "rnokpp", groups: true);

/// The cash order number that a document of another module holds (`header.cashOrderNumber`, the
/// Z-report of a shop). It is unique within an organization, a year and the kind of the order
/// (`header.cashOrderKind`, which the module writes with the number). Under Положення НБУ № 148,
/// п. 39 розд. IV, the cash book records a receipt under the number of its order.
pub const CASH_ORDER_NUMBER: store::keys::DocKey =
    store::doc_key!("cash_order", kind: "cashOrderKind", number: "cashOrderNumber");

/// The form A keys of the core cards. Their indexes are on [`CATALOG_ITEMS`], and a duplicate is a
/// field error (`crate::error`).
pub const CARD_KEYS: &[store::keys::CardKey] = &[COUNTERPARTY_EDRPOU, PERSON_RNOKPP];

/// the items of every catalog; `data` holds the fields of the card (JSON). A row always has an
/// author: the seed writes as «Система» (WriteCtx of the seeders).
pub const CATALOG_ITEMS: Table = table! {
    tier: Primary, owner: core, entity: catalog_items,
    columns: {
        id: Text [pk],
        type: Text,
        code: Text [default("")],
        name: Text,
        // The sort key of the name in Ukrainian alphabetical order (`catalog::uk_sort_key`, with і,
        // ї, є, ґ). The card writer writes it in the same statement as `name`, so a list by name is
        // a page of the index `ix_name_key`, not a sort of every card of the type by an SQL
        // function.
        name_key: Text [default("")],
        parent_id: Text [null references(pri_core_catalog_items(id))],
        is_group: Integer [default(0) check("is_group IN (0, 1)")],
        org_id: Text [null references(pri_core_catalog_items(id))],
        data: Text [default("{}")],
        deletion_mark: Integer [default(0) check("deletion_mark IN (0, 1)")],
        created_at: Text,
        updated_at: Text,
        version: Integer [default(1)],
        created_by: Text,
        updated_by: Text,
        // The kind of an item within its catalog: the code of the analytic type of an
        // `analytic_object` object, NULL for the other catalogs. It never changes once an entry, a
        // set or a record refers to the object (`engine.analytic_object_subtype_frozen`).
        subtype: Text [null],
    },
    indexes: [
        ix("type", &["type", "org_id", "code"]),
        // A list of a catalog by the name, groups first (`ReadCtx::catalog_list`).
        ix("name_key", &["type", "org_id", "is_group DESC", "name_key", "id"]),
        ix("parent", &["parent_id"]),
        // The analytic objects of a kind. Only their rows have a kind, and a partial index does not
        // compete with `ix_type` for the items of a type in an organization (SQLite breaks such a
        // tie by creation order).
        ix("subtype", &["org_id", "type", "subtype", "code"]).partial("subtype IS NOT NULL"),
        ix("analytic_type_code", &["code"]).unique().partial("type = 'analytic_type'"),
        COUNTERPARTY_EDRPOU.index(),
        PERSON_RNOKPP.index(),
    ],
    writer: Catalog,
};

pub const CATALOG_VERSIONS: Table = table! {
    tier: Primary, owner: core, entity: catalog_versions,
    columns: {
        item_id: Text [references(pri_core_catalog_items(id))],
        version: Integer,
        action: Text [open_codes(CatalogVersionAction)],
        body: Text,
        user_id: Text [null],
        op_id: Integer [null],
        changed_at: Text,
        restored_from: Integer [null],
    },
    primary_key: [item_id, version],
    indexes: [
        ix("op", &["op_id"]),
    ],
    mutability: [AppendOnly],
    refusal: "Історію версій не можна змінювати або видаляти",
    writer: Catalog,
};

/// the closed months of an organization (accounting::closing): the state, the steps, the
/// fingerprint of the inputs, the snapshot of the figures as they were closed (the baseline of the
/// impact report of a re-closing) and `norms`, the stamp of the month by the norms it used: the
/// state of each norm at the end of the month (JSON text parsed by Rust)
pub const CLOSING_PERIODS: Table = table! {
    tier: Primary, owner: core, entity: closing_periods,
    columns: {
        org_id: Text [references(pri_core_catalog_items(id))],
        period: Text,
        state: Text [codes(ClosingState)],
        doc_id: Text [null references(pri_core_documents(id))],
        fingerprint: Text [null],
        steps: Text [default("[]")],
        locked: Integer [default(0) check("locked IN (0, 1)")],
        ran_at: Text,
        snapshot: Text [null],
        norms: Text [null],
        // The versions of the closing steps that closed the month, `{code: version}`.
        versions: Text [null],
        // The trial re-closing that found the closing changed: the state of the inputs it ran at
        // and the causes, as JSON text (`closing::trial`); NULL means not tried.
        trial: Text [null],
        // The digests of the input parts at closing time, as JSON text
        // (`closing::fingerprint::section_digests`); the causes of a re-closing compare them.
        sections: Text [null],
        // The full fingerprint of the inputs (the sets of dimensions, the registers of the class
        // `analytic`; `fingerprint` is the regulated one). If only this one differs, the month
        // needs a re-closing for its analytics only.
        analytics_fingerprint: Text [null],
    },
    primary_key: [org_id, period],
    writer: Closing,
};

/// the counters of the program (the timeline of the documents, the numbers of the operations)
pub const COUNTERS: Table = table! {
    tier: Primary, owner: core, entity: counters,
    columns: {
        name: Text [pk],
        value: Integer,
    },
    writer: Documents,
};

/// the history of the versions of the documents: append-only
pub const DOCUMENT_VERSIONS: Table = table! {
    tier: Primary, owner: core, entity: document_versions,
    columns: {
        doc_id: Text [references(pri_core_documents(id))],
        version: Integer,
        status: Text,
        action: Text [open_codes(DocVersionAction)],
        body: Text,
        changed_at: Text,
        user_id: Text [null],
        op_id: Integer [null],
        same_as: Integer [null],
        restored_from: Integer [null],
        // The deletion mark of the document in this version: a column, not a key of the body (a
        // version that repeats another has an empty body).
        deletion_mark: Integer [default(0) check("deletion_mark IN (0, 1)")],
        // The module of the document type, with the module version, that wrote this version (the
        // authorship of a write, `platform::ledger::writer::author`).
        author: Integer [references(sys_core_module_versions(id))],
    },
    primary_key: [doc_id, version],
    indexes: [
        ix("op", &["op_id"]),
    ],
    mutability: [AppendOnly],
    refusal: "Історію версій не можна змінювати або видаляти",
    writer: Documents,
};

/// the documents; `year` is the calendar year of `date` and part of the number key (a number does
/// not repeat within an organization, a type and a year: `pri_core_documents__ix_number_unique`).
/// The document code writes it together with the date.
pub const DOCUMENTS: Table = table! {
    tier: Primary, owner: core, entity: documents,
    columns: {
        id: Text [pk],
        type: Text,
        org_id: Text [references(pri_core_catalog_items(id))],
        number: Text,
        date: Text,
        seq: Integer,
        status: Text [codes(DocStatus)],
        deletion_mark: Integer [default(0) check("deletion_mark IN (0, 1)")],
        version: Integer,
        body: Text,
        based_on_id: Text [null references(pri_core_documents(id))],
        comment: Text [default("")],
        created_at: Text,
        updated_at: Text,
        created_by: Text,
        updated_by: Text,
        year: Integer,
    },
    indexes: [
        // One index, one purpose: no two indexes may have an equal estimate for one query
        // (`golden_tests::plans`), because the databases have no statistics and SQLite breaks such
        // a tie by the order the indexes were created in. The organization alone serves its dates;
        // the type with the organization serves the type; the number index is the number key, led
        // by the number, so no query by type or organization sees it as a rival of those two.
        ix("org_date", &["org_id", "date", "seq"]),
        ix("type", &["type", "org_id", "date", "seq"]),
        ix("based_on", &["based_on_id"]),
        ix("number_unique", &["number", "org_id", "type", "year"]).unique(),
        CASH_ORDER_NUMBER.index(),
    ],
    mutability: [NoDeleteWhen { column: "status", equals: DocStatus::Posted.code() }],
    refusal: "Проведений документ не можна видалити: виправлення — сторно або позначка на вилучення",
    writer: Documents,
};

/// the records of the information registers; a null organization or dimension is '' in the key. The
/// key includes the recorder: a register whose later document legally supersedes an earlier one
/// keeps both records (`Overlap::SupersededByLater`); an exclusive register rejects a second
/// document under its key (`ledger::info`, 1006 INFO_KEY_TAKEN).
pub const INFO_RECORDS: Table = table! {
    tier: Primary, owner: core, entity: info_records,
    columns: {
        id: Integer [pk],
        register: Text,
        org_id: Text [null],
        period: Text,
        d1: Text [null],
        d2: Text [null],
        d3: Text [null],
        value: Text,
        recorder_id: Text [null],
        author: Integer [references(sys_core_module_versions(id))],
    },
    indexes: [
        ix("key", &["register", "coalesce(org_id, '')", "coalesce(d1, '')", "coalesce(d2, '')", "coalesce(d3, '')", "period", "coalesce(recorder_id, '')"]).unique(),
        // The records of a recorder: deleting them and marking the change they make (registers,
        // organizations, earliest periods: `ledger::info::delete_info_by_recorder`) read from the
        // index alone; without it both read every record (`golden_tests::plans::HOT`).
        ix("recorder", &["recorder_id", "register", "org_id", "period"]),
    ],
    writer: Info,
};

/// the versions of the norms in two layers (platform::ledger::norm_data): `origin` BUILTIN is the
/// program's, written only by the synchronization `engine.norms_sync`, and USER is the
/// accountant's; the basis split into parts (`act`, `act_date`, `article`, `redaction`, `note`),
/// the flag of a withdrawn version and the date of the check against the primary source. The key is
/// the code, «діє з», the layer and the kind of basis. Dates are text `YYYY-MM-DD`; the value is
/// text (a list is JSON text parsed by Rust).
pub const NORM_VERSIONS: Table = table! {
    tier: Primary, owner: core, entity: norm_versions,
    columns: {
        code: Text,
        valid_from: Text,
        origin: Text [open_codes(NormOrigin)],
        status: Text [open_codes(BasisKind)],
        valid_to: Text [null],
        value: Text,
        article: Text [default("")],
        act: Text [default("")],
        act_date: Text [null],
        redaction: Text [null],
        note: Text [default("")],
        verified_on: Text [null],
        withdrawn: Integer [default(0) check("withdrawn IN (0, 1)")],
    },
    primary_key: [code, valid_from, origin, status],
    writer: Norms,
};

/// The reference data sets applied to the database ([`crate::platform::reference`]): for each set,
/// the version of its content, the schema of its rows, the pack it came from, and who applied it
/// and when. They are inputs that the results depend on (`pri`), so a copy of the database keeps
/// them and prints and reports the same without the pack next to it.
pub const REFERENCE_SETS: Table = table! {
    tier: Primary, owner: core, entity: reference_sets,
    columns: {
        code: Text [pk],
        schema: Integer,
        version: Text,
        sha256: Text,
        pack: Text,
        pack_version: Text,
        checked_through: Text,
        signed_by: Text [default("")],
        rows: Integer,
        applied_at: Text,
        applied_by: Text [references(pri_core_users(id))],
    },
    without_rowid: true,
    writer: Reference,
};

/// The rows of the reference data sets stored in a table (`SetTarget::Table`: the accounts of the
/// Treasury, the banks, ПКВ, КВЕД → NACE): each row as the pack holds it, with its key, the dates
/// it is in force, its name and data. Applying a set replaces all its rows together; a set is
/// cumulative, so a closed row stays with its dates.
pub const REFERENCE_ROWS: Table = table! {
    tier: Primary, owner: core, entity: reference_rows,
    columns: {
        set_code: Text,
        key: Text,
        valid_from: Text [default("")],
        valid_to: Text [null],
        name: Text [default("")],
        data: Text [default("{}")],
    },
    primary_key: [set_code, key, valid_from],
    without_rowid: true,
    writer: Reference,
};

pub const NUMBERING: Table = table! {
    tier: Primary, owner: core, entity: numbering,
    columns: {
        org_id: Text,
        doc_type: Text,
        year: Integer,
        last: Integer,
        first_number: Integer [null],
    },
    primary_key: [org_id, doc_type, year],
    writer: Documents,
};

pub const PERIOD_LOCKS: Table = table! {
    tier: Primary, owner: core, entity: period_locks,
    columns: {
        org_id: Text [pk references(pri_core_catalog_items(id))],
        lock_date: Text,
    },
    writer: Closing,
};

pub const REPORT_USER_DEFAULTS: Table = table! {
    tier: Primary, owner: core, entity: report_user_defaults,
    columns: {
        user_id: Text,
        report: Text,
        variant_id: Text [references(pri_core_report_variants(id))],
        updated_at: Text,
    },
    primary_key: [user_id, report],
    writer: Reports,
};

pub const REPORT_VARIANT_VERSIONS: Table = table! {
    tier: Primary, owner: core, entity: report_variant_versions,
    columns: {
        variant_id: Text [references(pri_core_report_variants(id))],
        version: Integer,
        action: Text [open_codes(VariantAction)],
        name: Text,
        spec: Text,
        changed_at: Text,
        changed_by: Text [null],
    },
    primary_key: [variant_id, version],
    mutability: [AppendOnly],
    refusal: "pri_core_report_variant_versions: history of report variants is append-only",
    writer: Reports,
};

/// the saved variants of the reports (`rb_` is their historic prefix): shared variants, their
/// append-only history, the personal default variant
pub const REPORT_VARIANTS: Table = table! {
    tier: Primary, owner: core, entity: report_variants,
    columns: {
        id: Text [pk],
        kind: Text [open_codes(VariantKind)],
        report: Text,
        name: Text,
        description: Text [default("")],
        folder: Text [default("")],
        section: Text [null],
        spec: Text,
        spec_version: Integer,
        template: Text [null],
        version: Integer,
        deletion_mark: Integer [default(0) check("deletion_mark IN (0, 1)")],
        created_at: Text,
        created_by: Text [null],
        updated_at: Text,
        updated_by: Text [null],
    },
    indexes: [
        ix("report", &["report", "deletion_mark"]),
    ],
    writer: Reports,
};

/// the changed values of the program settings (platform::settings): one row per setting and level;
/// `org` is an organization, or '' for the database. A fresh database has no rows and uses the
/// defaults of the declarations.
pub const SETTINGS: Table = table! {
    tier: Primary, owner: core, entity: settings,
    columns: {
        code: Text,
        org: Text [default("")],
        value: Text,
        updated_at: Text,
        updated_by: Text,
    },
    primary_key: [code, org],
    writer: Settings,
};

pub const SETUP_DRAFTS: Table = table! {
    tier: Primary, owner: core, entity: setup_drafts,
    columns: {
        key: Text [pk],
        draft: Text,
        updated_at: Text,
    },
    writer: Settings,
};

pub const USER_PREFS: Table = table! {
    tier: Primary, owner: core, entity: user_prefs,
    columns: {
        user_id: Text [references(pri_core_users(id))],
        key: Text,
        value: Text,
        updated_at: Text,
    },
    primary_key: [user_id, key],
    writer: Settings,
};

/// the users of the database, the login sessions, the journal of operations, the versions of the
/// catalog items and the personal preferences; every database has a row for the user «Система»
pub const USERS: Table = table! {
    tier: Primary, owner: core, entity: users,
    columns: {
        id: Text [pk],
        name: Text,
        name_key: Text,
        kind: Text [open_codes(UserKind)],
        position: Text [default("")],
        password_hash: Text [null],
        disabled: Integer [default(0) check("disabled IN (0, 1)")],
        version: Integer [default(1)],
        created_at: Text,
        created_by: Text [null],
        updated_at: Text,
        last_login_at: Text [null],
        password_change: Integer [default(0) check("password_change IN (0, 1)")],
    },
    indexes: [
        ix("name_key", &["name_key"]).unique(),
    ],
    mutability: [NoDelete],
    refusal: "Користувача не можна видалити — його можна вимкнути",
    writer: Access,
};

/// The results of the calls with a `requestId`.
pub const API_REQUESTS: Table = table! {
    tier: System, owner: core, entity: api_requests,
    columns: {
        user_id: Text [references(pri_core_users(id))],
        request_id: Text,
        method: Text,
        params_hash: Text,
        result: Text,
        created_at: Text,
    },
    primary_key: [user_id, request_id],
    indexes: [
        ix("created", &["created_at"]),
    ],
    writer: Service,
    // The answers kept for a repeated request (`platform::api::rpc::replay`).
    retention: Days { column: "created_at", days: 7 },
};

/// A user's failed logins in a row from one network (`server::auth`). A pause applies to that pair,
/// so a guesser from another network cannot lock the user out.
pub const AUTH_FAILURES: Table = table! {
    tier: System, owner: core, entity: auth_failures,
    columns: {
        user_id: Text [references(pri_core_users(id))],
        network: Text,
        failures: Integer,
        locked_until: Text [null],
        last_failure_at: Text,
    },
    primary_key: [user_id, network],
    writer: Service,
};

pub const AUTH_SESSIONS: Table = table! {
    tier: System, owner: core, entity: auth_sessions,
    columns: {
        id: Text [pk],
        token_hash: Text [unique],
        user_id: Text [references(pri_core_users(id))],
        created_at: Text,
        last_seen_at: Text,
        ended_at: Text [null],
        end_reason: Text [null],
        ended_by: Text [null],
        peer: Text [default("")],
        agent: Text [default("")],
    },
    indexes: [
        ix("user", &["user_id", "created_at"]),
    ],
    writer: Service,
    // The ended sessions (the service task of the server, `server::jobs::maintenance`).
    retention: Days { column: "ended_at", days: 90 },
};

/// The state of a database service task ([`JOBS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum JobState {
    /// Running or waiting for its next step.
    #[value(code = "RUNNING", label = "Виконується")]
    Running,
    /// Stopped by a precondition a write of another broke (the reason is kept).
    #[value(code = "STOPPED", label = "Зупинено")]
    Stopped,
    /// Cancelled by a user or by a program update.
    #[value(code = "CANCELLED", label = "Скасовано")]
    Cancelled,
    /// Done.
    #[value(code = "DONE", label = "Завершено")]
    Done,
}

// The answer of a task (`JobView.state`) names its state by this list: `components.schemas.JobState`,
// the enum of the client (`switch` without `default`).
crate::labelled_codes!(JobState, "JobState");

/// The service tasks of a database (`StepOp`): the authoritative record of their cursor, progress
/// and state, written **in the transaction of the step**. `scope`: the organization and the months
/// the task reserves; `started_by`: the user it runs as (the right is checked before every step);
/// `build_id`, `release`: the build that serialized the input and the cursor (after an update an
/// unfinished task is cancelled). The server's catalog keeps only a hint (`sys_server_jobs`).
pub const JOBS: Table = table! {
    tier: System, owner: core, entity: jobs,
    columns: {
        id: Text [pk],
        method: Text,
        input: Text,
        cursor: Text [null],
        done: Integer [default(0)],
        total: Integer [null],
        state: Text [open_codes(JobState)],
        reason: Text [null],
        scope: Text,
        started_by: Text [references(pri_core_users(id))],
        build_id: Text,
        release: Text,
        created_at: Text,
        updated_at: Text,
    },
    indexes: [
        ix("state", &["state", "created_at"]),
    ],
    writer: Service,
};

pub const BASE_META: Table = table! {
    tier: System, owner: core, entity: base_meta,
    columns: {
        key: Text [pk],
        value: Text,
    },
    writer: Service,
};

/// The change counter of every organization and of the database as a whole (`''`). Every seal that
/// marks a change for it raises it by one; it is never lowered or deleted
/// (`platform::ledger::writer::seal`).
pub const CHANGE_SEQ: Table = table! {
    tier: System, owner: core, entity: change_seq,
    columns: {
        org_id: Text [pk],
        seq: Integer,
    },
    without_rowid: true,
    writer: Service,
};

/// The inputs of closed months as computed now, kept as remembered verdicts (Memo,
/// `platform::verdict`). A row is valid while this build computed it (`build`) and no class of
/// `inputs` has a mark up to the month that is newer than the stamp `seq_org`/`seq_global`; the
/// status of a month compares these inputs with its closing.
pub const CLOSING_VERDICTS: Table = table! {
    tier: Derived, owner: core, entity: closing_verdicts,
    columns: {
        org_id: Text,
        period: Text,
        seq_org: Integer,
        seq_global: Integer,
        // The build of the code that computed it (`platform::verdict::Build`).
        build: Integer,
        // JSON: the classes of the input read (`platform::verdict::Input`)
        inputs: Text,
        regulated: Text,
        full: Text,
        // JSON: the ledger row digests by section (`fingerprint::LedgerDigests`)
        ledger: Text,
        // JSON: `[[catalog, id], …]`, the cards that the entries of the month refer to
        card_refs: Text,
        // JSON: the norms of the month as they are now (`fingerprint::NormPart`), kept with the
        // verdict, so while it holds, the status of a closed month does not read the norms
        norms: Text,
    },
    primary_key: [org_id, period],
    without_rowid: true,
    writer: Derived,
};

/// The judgements of saved document versions, kept as remembered verdicts (Memo,
/// `platform::verdict`): «розрахунок застарів», the refusal of «Заповнити».
pub const DOCUMENT_VERDICTS: Table = table! {
    tier: Derived, owner: core, entity: document_verdicts,
    columns: {
        doc_id: Text [pk],
        doc_version: Integer,
        org_id: Text,
        seq_org: Integer,
        seq_global: Integer,
        // The build of the code that judged it (`platform::verdict::Build`).
        build: Integer,
        inputs: Text,
        // JSON: the judgement (`DocJudgement`)
        result: Text,
    },
    without_rowid: true,
    writer: Derived,
};

/// The remembered reads of what is served ready-made (Memo, `platform::verdict::memo`): the
/// deadlines of a source of the panel, a light review of the panel, a heavy signal of a section,
/// the deadlines for registering tax invoices. One row per organization, kind and slot, valid while
/// this build computed it with the same arguments (`args`: the business date) and no class of
/// `inputs` has a mark newer than the stamp `seq_org`/`seq_global`.
pub const READ_MEMOS: Table = table! {
    tier: Derived, owner: core, entity: read_memos,
    columns: {
        org_id: Text,
        // The kind of the computation (`platform::verdict::memo::MemoKind`).
        kind: Text,
        // JSON: what is computed (the source, the period, the horizon)
        slot: Text,
        // JSON: what can make a stored value of the slot stale (the business date)
        args: Text,
        seq_org: Integer,
        seq_global: Integer,
        // The build of the code that computed it (`platform::verdict::Build`).
        build: Integer,
        // JSON: the classes of the input read (`platform::verdict::Input`)
        inputs: Text,
        // JSON: the value
        result: Text,
    },
    primary_key: [org_id, kind, slot],
    without_rowid: true,
    writer: Derived,
};

/// The change marks: for each organization, class of inputs and month (`YYYY-MM`; `0000-00` means
/// from the beginning), the largest change counter of the class dated up to the end of the month
/// (`platform::ledger::writer::seal`), plus the floor `@floor` of a clearing. Derived: cleared
/// together with the verdicts, never row by row.
pub const CHANGE_MARKS: Table = table! {
    tier: Derived, owner: core, entity: change_marks,
    columns: {
        org_id: Text,
        class: Text,
        period: Text,
        seq: Integer,
    },
    primary_key: [org_id, class, period],
    without_rowid: true,
    writer: Derived,
};

/// for a stateless server: the change feed, who has which object open, the failed logins and the
/// database metadata, that is the generation (a UUID, new for every new, reset, restored or
/// imported database) and the version of the chart of accounts that the triggers on
/// `pri_core_accounts` raise (platform::base_meta). PostgreSQL:
/// `seq BIGINT GENERATED ALWAYS AS IDENTITY`, the generation from `gen_random_uuid()::text`, the
/// three triggers become one PL/pgSQL trigger function.
pub const CHANGE_FEED: Table = table! {
    tier: System, owner: core, entity: change_feed,
    columns: {
        seq: Integer [autoincrement],
        at: Text,
        entity: Text,
        entity_id: Text,
        action: Text,
        user_id: Text [null],
        user_name: Text [null],
        session_id: Text [null],
    },
    writer: Service,
};

/// the database preferences (`ui.prefs.*`) and the drafts of the wizard (platform::prefs)
pub const UI_PREFS: Table = table! {
    tier: System, owner: core, entity: ui_prefs,
    columns: {
        key: Text [pk],
        value: Text,
        updated_at: Text,
    },
    writer: Settings,
};

/// The modules a database has seen ([`crate::platform::modules_seen`]): the code, the tier
/// (`LEDGER`, `EXTENSION`: an open enum, no `CHECK`), the label and when an opening first saw it.
/// The opening routine writes a row for every module of the build. The row of a module absent from
/// a build stays as it was, so the database knows the tier of a migration's owner that this build
/// does not know. In the base schema of epoch 9 (no migration in the window of the epoch).
pub const MODULES: Table = table! {
    tier: System, owner: core, entity: modules,
    columns: {
        code: Text [pk],
        tier: Text,
        label: Text,
        first_seen: Text [default_expr("strftime('%Y-%m-%dT%H:%M:%fZ','now')")],
    },
    writer: Service,
};

/// The versions of the modules that have written to a database (the authorship of a write,
/// [`crate::platform::ledger::writer::author`]): one row per module code and version in a build
/// that opened the database, the core (`engine`) included, with its tier at the time. Every ledger
/// entry, register movement, information register record and document version refers to the row of
/// the module that wrote it (`author`, an integer: a byte or two per row). Only the opening routine
/// writes this table; a row is never changed or deleted, so a movement keeps the version of its
/// author when the build changes.
pub const MODULE_VERSIONS: Table = table! {
    tier: System, owner: core, entity: module_versions,
    columns: {
        id: Integer [pk],
        code: Text,
        version: Text,
        tier: Text,
        first_seen: Text [default_expr("strftime('%Y-%m-%dT%H:%M:%fZ','now')")],
    },
    indexes: [
        ix("code_version", &["code", "version"]).unique(),
    ],
    mutability: [AppendOnly],
    refusal: "Версії модулів, що записували в базу, не змінюються і не видаляються",
    writer: Service,
};

/// Every table of the core, `store` first, as the engine registers them
/// ([`crate::platform::storage`]).
pub const ALL: &[Table] = &[
    MIGRATIONS,
    SEEDERS,
    MODULES,
    MODULE_VERSIONS,
    DRV_META,
    ACCESS_ROLES,
    ACCESS_ROLE_GRANTS,
    ACCESS_ROLE_INCLUDES,
    ACCESS_USER_ROLES,
    ACCOUNTS,
    AGENT_TOKENS,
    API_REQUESTS,
    ATTACHMENTS,
    ATTACHMENT_CONTENTS,
    AUDIT_ENTRIES,
    AUDIT_OPERATIONS,
    AUTH_FAILURES,
    AUTH_SESSIONS,
    BASE_META,
    CATALOG_ITEMS,
    CATALOG_OWNERS,
    CARD_TEXTS,
    CATALOG_VERSIONS,
    CHANGE_FEED,
    CHANGE_MARKS,
    CHANGE_SEQ,
    CLOSING_PERIODS,
    CLOSING_VERDICTS,
    COSTING_REQUESTS,
    COUNTERS,
    DIM_SETS,
    DIM_SET_ITEMS,
    DOCUMENTS,
    DOC_COUNTS,
    DOCUMENT_KEYS,
    DOCUMENT_MARKS,
    DOCUMENT_REFS,
    DOCUMENT_VERDICTS,
    DOCUMENT_VERSIONS,
    DOC_EXPLANATIONS,
    DOC_EXPLANATION_SETS,
    EXPLANATION_BODIES,
    GL_ENTRIES,
    GL_TOTALS,
    GL_SUB1_TOTALS,
    GL_ANALYTICS_TOTALS,
    GL_BALANCES,
    GL_DETAIL_BALANCES,
    GL_CORR_TOTALS,
    ACCOUNTABLE_BALANCES,
    INFO_RECORDS,
    INTEGRITY_FINDINGS,
    INTEGRITY_RULE_SETS,
    JOBS,
    JOURNAL,
    NORM_USAGE,
    NORM_VERSIONS,
    NUMBERING,
    PERIOD_LOCKS,
    READ_MEMOS,
    REFERENCE_ROWS,
    REFERENCE_SETS,
    REG_MOVEMENTS,
    REG_TOTALS,
    REPORT_USER_DEFAULTS,
    REPORT_VARIANTS,
    REPORT_VARIANT_VERSIONS,
    SETTINGS,
    SETUP_DRAFTS,
    UI_PREFS,
    USERS,
    USER_PREFS,
];

/// The tables of the base schema of the core ([`crate::platform::schema::BASE`]): every table of
/// [`ALL`] except the ledgers of `store` (created by `store::migrate` and `App::init`) and the
/// derived data that an opening creates ([`DRV_META`]).
pub const BASE_SCHEMA: &[Table] = &[
    MODULE_VERSIONS,
    CLOSING_VERDICTS,
    DOCUMENT_VERDICTS,
    READ_MEMOS,
    DOCUMENT_MARKS,
    GL_TOTALS,
    GL_SUB1_TOTALS,
    GL_ANALYTICS_TOTALS,
    GL_BALANCES,
    GL_CORR_TOTALS,
    GL_DETAIL_BALANCES,
    ACCOUNTABLE_BALANCES,
    REG_TOTALS,
    CATALOG_OWNERS,
    CARD_TEXTS,
    DOCUMENT_REFS,
    DOCUMENT_KEYS,
    DOC_COUNTS,
    COSTING_REQUESTS,
    DIM_SET_ITEMS,
    DIM_SETS,
    DOC_EXPLANATION_SETS,
    DOC_EXPLANATIONS,
    EXPLANATION_BODIES,
    GL_ENTRIES,
    INTEGRITY_FINDINGS,
    INTEGRITY_RULE_SETS,
    JOBS,
    JOURNAL,
    NORM_USAGE,
    REG_MOVEMENTS,
    ACCESS_ROLE_GRANTS,
    ACCESS_ROLE_INCLUDES,
    ACCESS_ROLES,
    ACCESS_USER_ROLES,
    ACCOUNTS,
    AGENT_TOKENS,
    ATTACHMENT_CONTENTS,
    ATTACHMENTS,
    AUDIT_ENTRIES,
    AUDIT_OPERATIONS,
    CATALOG_ITEMS,
    CATALOG_VERSIONS,
    CLOSING_PERIODS,
    COUNTERS,
    DOCUMENT_VERSIONS,
    DOCUMENTS,
    INFO_RECORDS,
    NORM_VERSIONS,
    NUMBERING,
    PERIOD_LOCKS,
    REFERENCE_ROWS,
    REFERENCE_SETS,
    REPORT_USER_DEFAULTS,
    REPORT_VARIANT_VERSIONS,
    REPORT_VARIANTS,
    SETTINGS,
    SETUP_DRAFTS,
    USER_PREFS,
    USERS,
    API_REQUESTS,
    AUTH_FAILURES,
    AUTH_SESSIONS,
    BASE_META,
    MODULES,
    CHANGE_FEED,
    CHANGE_MARKS,
    CHANGE_SEQ,
    UI_PREFS,
];
