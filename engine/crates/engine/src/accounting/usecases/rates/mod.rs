//! `rates.import`: the official НБУ rates from a file (the accounting layer reads the НБУ formats,
//! `crate::accounting::fx::nbu_file`); the other `rates.*` methods belong to the platform
//! (`crate::platform::api::rpc::usecases::rates`).

mod import;

pub use import::{CurrencyImport, RatesImport, RatesImportInput, RatesImported};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(RatesImport);
}
