//! `ledger.*`: public reading of the books, the query plan of the report builder for an external
//! system, a module and an agent.

mod query_run;

pub use query_run::{QueryRun, QueryRunInput, QueryRunOutput};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(QueryRun);
}
