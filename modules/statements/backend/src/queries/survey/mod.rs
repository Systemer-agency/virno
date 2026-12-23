//! № 1-підприємництво (річна) «Структурне обстеження підприємства» (Держстат; наказ від 20.06.2025
//! № 96 — звіт за 2025 рік, наказ від 13.08.2026 № 202 — з звіту за 2026 рік; строк — не пізніше 28
//! лютого): the report `statements.enterprise_survey` with the codes of the rows and columns of the
//! form for manual transfer (no XML). The help is the statistics section in `engine/docs/help/`;
//! accounting scenarios prove them.
//!
//! * [`edition`] — the editions of the form as data with the years they apply to, and the deadline;
//! * [`nace`] — the Держстат table КВЕД-2010 → NACE 2.1-UA (section XI of № 202);
//! * [`attrs`] — the statistical attributes of the core catalogs (КВЕД of the revenue and costs,
//!   ОНП-2020 of the costs, the kinds of the expense items and assets);
//! * [`compute`] — the exact values from the general ledger and the personnel records (the port
//!   `engine::ports::Staffing`); [`rounding`] — the presented values by algorithm R of the kernel
//!   with the controls of the form; [`form`] — the values of the form by the codes of its rows and
//!   columns ([`form::survey_values`]), from which the report [`crate::reports::enterprise_survey`]
//!   and the XML of the electronic form are built.

pub mod attrs;
pub mod compute;
pub mod edition;
pub mod form;
pub mod nace;
pub mod rounding;
pub mod workers;
