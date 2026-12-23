//! The module's account (Інструкція № 291, наказ Мінфіну від 30.11.1999 № 291).
//!
//! 023 «Матеріальні цінності на відповідальному зберіганні», a sub-account of the off-balance
//! account 02 «Активи на відповідальному зберіганні», holds values that the enterprise does not own
//! but temporarily keeps, at the prices of the contracts and of the acceptance acts. Class 0
//! accounts use the simple system (a one-sided entry). The core chart gives the account the
//! subconto `item`, `counterparty` and the quantity (`engine/src/accounting/chart/chart291.rs`): a
//! module uses the account as the chart provides it and never rewrites the subconto of a core
//! account.
//!
//! The account is a typed constant of the chart (`engine::acc`), and its type carries the kinds of
//! its analytics, `ChartAccount<(Option<Item>, Option<Counterparty>)>`. So an entry side built with
//! `CUSTODY.with((Some(item), Some(owner)))` cannot put the owner where the item belongs, and a
//! mistyped number does not compile.

/// «Матеріальні цінності на відповідальному зберіганні».
pub use engine::acc::VALUABLES_IN_CUSTODY as CUSTODY;
