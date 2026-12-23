//! The tables of the module: ERPN statuses (the state «не подано» that the posting of a tax invoice
//! or an adjustment writes; then the receipts of the simulator or M.E.Doc), their history, the
//! payer data table, the settings of the VAT return of a period (budget refund) and the opening
//! registration amount ΣНакл of the wizard (п. 200¹.3 ПКУ, [`crate::sea`]). The date of the
//! registration as a VAT payer (ΣОвердрафт of a payer registered less than 12 reporting months,
//! п. 200¹.3 ПКУ) is not here: the tax status of the core holds it. The base schema is
//! `vat_e9_001`, generated from the declarations.

use engine::Migration;

use crate::invoices::registers::erpn::ErpnStored;
use crate::invoices::registers::erpn::data_table::DataCodeKind;

pub const MIGRATIONS: &[Migration] = &[Migration::base(
    "vat_e9_001",
    engine::platform::schema::SNAPSHOT,
    TABLES,
    "",
)];

/// The module's tables: every table that its migrations create.
pub const TABLES: &[engine::storage::Table] = &[
    DATA_TABLE_CODES,
    DATA_TABLES,
    ERPN_LOG_ENTRIES,
    ERPN_STATUSES,
    RETURN_SETTINGS,
    SEA_OPENINGS,
];
/// A table of the module `vat`.
pub const DATA_TABLE_CODES: engine::storage::Table = engine::table! {
    tier: Primary, owner: vat, entity: data_table_codes,
    columns: {
        org_id: Text [references(pri_core_catalog_items(id))],
        kind: Text [open_codes(DataCodeKind)],
        code: Text,
    },
    primary_key: [org_id, kind, code],
};
/// A table of the module `vat`.
pub const DATA_TABLES: engine::storage::Table = engine::table! {
    tier: Primary, owner: vat, entity: data_tables,
    columns: {
        org_id: Text [pk references(pri_core_catalog_items(id))],
        updated_at: Text,
    },
};
/// A table of the module `vat`.
pub const ERPN_LOG_ENTRIES: engine::storage::Table = engine::table! {
    tier: Primary, owner: vat, entity: erpn_log_entries,
    columns: {
        id: Integer [pk],
        doc_id: Text [references(pri_core_documents(id))],
        on_date: Text,
        action: Text,
        status: Text,
        reason: Text [default("")],
        created_at: Text,
    },
    indexes: [
        ix("doc", &["doc_id", "id"]),
    ],
};
/// A table of the module `vat`.
pub const ERPN_STATUSES: engine::storage::Table = engine::table! {
    tier: Primary, owner: vat, entity: erpn_statuses,
    columns: {
        doc_id: Text [pk references(pri_core_documents(id))],
        org_id: Text,
        status: Text [open_codes(ErpnStored)],
        reason: Text [default("")],
        submitted_at: Text [null],
        registered_at: Text [null],
        reg_number: Text [null],
        explanation: Text [null],
        snapshot: Text [null],
        updated_at: Text,
    },
    // The posting writes «не подано» (nothing submitted yet: no date, no snapshot, no response from
    // the register); a submission fills them in.
    constraints: [
        check("status <> 'NOT_SUBMITTED' OR (submitted_at IS NULL AND snapshot IS NULL AND reason = '' AND registered_at IS NULL AND reg_number IS NULL AND explanation IS NULL)"),
        check("(status <> 'REGISTERED' AND status <> 'SUSPENDED' AND status <> 'REJECTED' AND status <> 'AWAITING_BUYER') OR (submitted_at IS NOT NULL AND snapshot IS NOT NULL)"),
    ],
    indexes: [
        ix("org", &["org_id", "status"]),
        // The documents registered in a period (the decreasing adjustments of a VAT return by the
        // date of their registration).
        ix("registered", &["org_id", "registered_at"]),
    ],
};
/// A table of the module `vat`.
pub const RETURN_SETTINGS: engine::storage::Table = engine::table! {
    tier: Primary, owner: vat, entity: return_settings,
    columns: {
        org_id: Text [references(pri_core_catalog_items(id))],
        period: Text,
        body: Text,
        updated_at: Text,
    },
    primary_key: [org_id, period],
};
/// A table of the module `vat`.
pub const SEA_OPENINGS: engine::storage::Table = engine::table! {
    tier: Primary, owner: vat, entity: sea_openings,
    columns: {
        org_id: Text [pk references(pri_core_catalog_items(id))],
        on_date: Text,
        amount: BigInt,
    },
};

/// The tables whose rows are inputs of the closing: the opening ΣНакл of the wizard, written only
/// through `WriteCtx::write_own`, which applies the period lock of the core. The date of the
/// registration as a VAT payer is a fact of the core «Податковий статус», a dated document under
/// the same lock.
pub const DATED: &[engine::storage::DatedTable] = &[DATED_SEA_OPENINGS];
/// [`SEA_OPENINGS`], dated by the day of the opening balances.
pub const DATED_SEA_OPENINGS: engine::storage::DatedTable =
    engine::storage::DatedTable::new(SEA_OPENINGS);
