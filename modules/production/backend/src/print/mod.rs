//! Print forms of the module. A form lives in the folder of its document
//! (`documents/<code>/print/`) or report (`reports/<code>/print/`) and is registered there; this
//! folder holds only what several forms share ([`common`]). The list of the forms is in the README
//! of the crate.
//!
//! The standard forms М-8 / М-11 lost force on 22.10.2021 (наказ Держстату від 22.10.2021 № 266):
//! the forms are approved by the enterprise's accounting policy and carry the mandatory details of
//! Art. 9 of Law 996-XIV and п. 2.3 of Положення № 88 (наказ Мінфіну від 24.05.1995 № 88): the name
//! of the document, the date, the enterprise, the content and extent of the operation with units,
//! the positions and names of the responsible persons and their signatures. The material
//! requisition keeps the structure of the former М-11.

pub(crate) mod common;
