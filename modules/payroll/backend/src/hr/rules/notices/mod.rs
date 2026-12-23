//! The catalogue of the «Кадри» notices (framework: `engine::notice`), registered by
//! `crate::model::register`, grouped by part of the area: the closing checks ([`closing`]), the
//! documents ([`documents`]) and the reports ([`reports`]). The codes are in the namespace of the
//! area (`hr.<name>`); the codes of the closing keep their names under the prefix (`staff_over` →
//! `hr.staff_over`).

pub mod cards;
pub mod closing;
pub mod documents;
pub mod reports;

pub use cards::HrCardNotice;
pub use closing::HrClosingNotice;
pub use documents::HrDocNotice;
pub use reports::HrReportNotice;
