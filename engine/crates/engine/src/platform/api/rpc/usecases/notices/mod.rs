//! `notices.*` — the catalogue of the program's notices: `notices.list`. It is a separate namespace
//! rather than part of `meta.*`: `api.module {code: "meta", detail: FULL}` is at its size budget
//! (`server/tests/api_docs.rs` `discovery_fits_the_budgets`), and the catalogue is a separate
//! surface that grows with the program.

mod list;

pub use list::{NoticesList, NoticesListInput};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(NoticesList);
}
