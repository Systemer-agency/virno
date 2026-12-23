//! The module rules that belong to no single area: the catalogue of the module's notices. The rules
//! of the books stay in their areas (`vat_return/rules.rs`, `control/rules/`).

pub mod notices;

pub use notices::{VatNotice, VatReturnNotice, VatRunNotice};
