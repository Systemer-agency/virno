//! Accounts of the module (Інструкція до Плану рахунків, наказ МФУ від 30.11.1999 № 291): the
//! typed constants of the chart (`engine::acc`).

use engine::acc;

/// The expense account of a tax by default: 92 «Адміністративні витрати».
pub use engine::acc::ADMINISTRATIVE_EXPENSES as DEFAULT_EXPENSE;
/// The rent for water above the limit, paid from the profit that remains at the disposal of the
/// payer (пп. 255.11.20 ПКУ): 949 «Інші витрати операційної діяльності» by default.
pub use engine::acc::OTHER_OPERATING_EXPENSE_ITEMS as OVER_LIMIT;
/// 641 «Розрахунки за податками», subconto «Податок» (the core catalog `tax`).
pub use engine::acc::TAXES;

/// The expense accounts of a tax on an object (П(С)БО 16 «Витрати»): 23, 91, 92, 93, 94.
pub const EXPENSE_ACCOUNTS: &[&str] = &[
    acc::PRODUCTION.code(),
    acc::OVERHEADS.code(),
    acc::ADMINISTRATIVE_EXPENSES.code(),
    acc::SELLING_EXPENSES.code(),
    acc::OTHER_OPERATING_EXPENSES.code(),
];

/// The accounts the closing step posts to: the expense accounts and 641.
pub const POSTS_TO: &[&str] = &[
    acc::PRODUCTION.code(),
    acc::OVERHEADS.code(),
    acc::ADMINISTRATIVE_EXPENSES.code(),
    acc::SELLING_EXPENSES.code(),
    acc::OTHER_OPERATING_EXPENSES.code(),
    acc::TAXES.code(),
];
