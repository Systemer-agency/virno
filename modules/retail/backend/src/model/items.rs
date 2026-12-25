//! The expense, income and cash flow items the module posts to: seeded by the module
//! ([`crate::setup::seed`]) or by the core.

/// Expense item of the natural loss within the norms (947).
pub const NATURAL_LOSS_ITEM: &str = engine::seeding::NATURAL_LOSS_ITEM;
/// Expense item of the markdown below cost (946, П(С)БО 9 п. 25, 28; seeded by the core).
pub const WRITEDOWN_ITEM: &str = engine::seeding::INVENTORY_WRITEDOWN_ITEM;
/// Expense item of the acquiring fee (92).
pub const ACQUIRING_FEE_ITEM: &str = "acquiring_fee";
/// Expense item of the fee a payment agent or a delivery service withholds (93: «комісійні
/// винагороди … торговим агентам», «інші витрати, пов'язані зі збутом», П(С)БО 16 п. 19).
pub const PAYMENT_AGENT_FEE_ITEM: &str = "payment_agent_fee";
/// Expense item of shortages (947, seeded by the engine).
pub const SHORTAGE_ITEM: &str = "shortage";
/// The income item for the recovery of losses (716). Its code belongs to the core, and
/// mod-inventory seeds it too.
pub const RECOVERY_ITEM: &str = engine::seeding::LOSS_RECOVERY_ITEM;
/// Expense and income item of the rounding of cash in the checks (949, 719).
pub const CASH_ROUNDING_ITEM: &str = "cash_rounding";
/// Income item of surpluses (719, seeded by the engine).
pub const SURPLUS_ITEM: &str = "surplus";
/// Cash flow item of the revenue (Ф3 line 3000).
pub const CUSTOMER_RECEIPTS: &str = "customer_receipts";
