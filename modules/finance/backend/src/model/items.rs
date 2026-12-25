//! Catalog items the module posts with: the expense items of the interest and of loan fees, the
//! income item of the interest received; seeded by the module ([`crate::setup::seed`]) unless
//! another module did.

/// «Відсотки за кредитами і позиками» (951 — кредит банку, 952 — позика не від банку;
/// П(С)БО 31 — фінансові витрати).
pub const INTEREST_ITEM: &str = "interest";
/// «Відсотки за фінансовою орендою» (952; рядок 550 форми № 5).
pub const LEASE_INTEREST_ITEM: &str = "lease_interest";
/// «Комісії за кредитами» (952 «Інші фінансові витрати»).
pub const LOAN_FEES_ITEM: &str = "loan_fees";
/// «Відсотки одержані» (732, a bank deposit — 733; П(С)БО 15 п. 20).
pub const INTEREST_INCOME_ITEM: &str = "interest";
