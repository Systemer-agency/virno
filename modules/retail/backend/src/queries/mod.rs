//! Reads shared by several places of the module: the balances of `retail.stock` ([`stock`]),
//! the accounting price of goods in a store ([`prices`]), the reads of the average markup
//! percentage ([`markup`]) and the month-end markup calculation of a scope ([`month_markup`]).

pub mod markup;
pub mod month_markup;
pub mod prices;
pub mod stock;
