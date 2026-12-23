//! Accounts of the module (Інструкція до Плану рахунків, наказ Мінфіну від 30.11.1999 № 291):
//! constants of the core chart (`engine::acc`), so a code that is not an account of the chart does
//! not compile.

use engine::acc;

/// Expense accounts of fuel (П(С)БО 16, пп. 11–20): 23 — виробництво, 91 — загальновиробничі,
/// 92 — адміністративні, 93 — збут.
pub const EXPENSE_ACCOUNTS: &[&str] = &[
    acc::PRODUCTION.code(),
    acc::OVERHEADS.code(),
    acc::ADMINISTRATIVE_EXPENSES.code(),
    acc::SELLING_EXPENSES.code(),
];

/// The default expense account of a vehicle and a waybill (92, administrative).
pub const DEFAULT_EXPENSE_ACCOUNT: acc::AnyAccount = acc::ADMINISTRATIVE_EXPENSES.any();
