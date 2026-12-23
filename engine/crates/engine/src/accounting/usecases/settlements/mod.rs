//! `settlements.*`: the core's settlements with counterparties (the prefix `settlements` belongs to
//! the core).

mod balance_list;

pub use balance_list::{BalanceListInput, SettlementsBalanceList};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(SettlementsBalanceList);
}
