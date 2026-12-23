//! «Запаси» — the stock service of the accounting core (service `stock`): what every module that
//! receives, moves or issues goods shares, in one place.
//!
//! * [`register`] — the register `stock` at cost (warehouse × item × batch; quantity, amount);
//! * [`key`] — [`StockKey`], the key the costing method is applied to;
//! * [`movement`] — [`StockMove`], a receipt or an issue of `stock`;
//! * [`accounts`] — the accounts of an item by its kind ([`item_accounts`], [`StockAccounts`]);
//! * [`batch_split`] — a change of the cost of a receipt split into the stock left and the goods
//!   gone (НП(С)БО 9 п. 9: «Коригування надходження», ТЗВ ручною операцією);
//! * [`card`] — the drill to «Картка складського обліку» that its module gives
//!   ([`inventory.stock_card`]);
//! * [`inventory.costing`] — the costing protocol: [`CostingRequest`] and its attributes, the
//!   calculator code [`COSTING`], the port [`CostingProvider`] and the shared cost estimate of
//!   document rows [`estimate_issues`];
//! * [`retail`] — shops at sale prices (282/285) and their port [`RetailPricing`];
//! * [`valued`] — the valued registers ([`ValuedRegister`]): `stock` and the registers of modules
//!   whose issues the same provider values ([`ValuedLayout`]);
//! * [`valuation`] — what a document asks to value at any valued register: [`Valuation`]
//!   (`set.value(chart, v)`, [`ValueExt`]) over [`StockPlace`] and [`GlSide`];
//! * [`target`] — the place of a valued register in the protocol, typed: the attributes of a
//!   transfer and of a receipt valued by issues ([`PlaceAttr`]) and their reading
//!   ([`cost_target`]);
//! * [`rules`] — the rules of every valued register: `engine.batch_nonnegative`,
//!   `engine.costing_requests_valued`;
//! * [`vat_parts`] — the parts of the stock of an item by the input VAT of its purchase under the
//!   weighted average cost ([`StockParts`], [`VatCreditPart`]): which units an untaxed use of
//!   п. 198.5 ПКУ takes;
//! * [`store`] — the valuation storage the provider reads: the stored movements of a key, the rows
//!   it derived per request line, the orphans, the keys ([`Layouts`] of the valued registers).
//!
//! The costing engine itself (FIFO / average, checkpoints, propagation of transfers) is the
//! provider of the protocol, a module (`mod-inventory`): it keeps its algorithm and policy and
//! reads the tables of the core only through [`store`]; the other modules talk to it only through
//! these types and ports.

pub mod accounts;
pub mod batch_split;
pub mod card;
pub mod costing;
pub mod key;
pub mod movement;
pub mod register;
pub mod retail;
pub mod rules;
pub mod store;
pub mod target;
pub mod valuation;
pub mod valued;
pub mod vat_parts;

pub use crate::platform::document::Loc;
pub use accounts::{
    DEFAULT_STOCK, IncomeAccount, ItemAccounts, ItemAccountsOptions, StockAccount, StockAccounts,
    goods_accounts, item_accounts, kind_accounts,
};
pub use card::{CardDrill, StockCard, StockCardDrill, stock_card};
pub use costing::{
    ADJUSTS_RECORDER, ARRIVED, Arrived, BATCH, COSTING, COSTING_CLOSED, COVER_COST, COVER_OF,
    COVER_TO, COVER_UNITS, CR_SUB, CostingProvider, CostingRequest, CoverCost, DR_CURRENCY,
    Estimated, NEGATIVE_COVER_WARNING, OFF_BALANCE, OpenShortage, PROVISIONAL, RETURN_OF, REVALUE,
    STORNO, StoredCostingRequest, TRANSFER_TO, WRITEDOWN, Writedown, chain_attrs, estimate_issues,
    negative_cover_row_warnings, negative_cover_warnings, open_shortages, stock_moment,
    with_off_balance,
};
pub use key::StockKey;
pub use movement::StockMove;
pub use register::{MovesStock, STOCK};
pub use retail::{
    MARKUP, RETAIL_GOODS, RetailPricing, SaleStore, ShopLine, StoreReceipt, StoreReceiptDoc,
    store_receipt_doc,
};
pub use store::{EntryRow, Layouts, MovRow, lot_attrs, stock_subs};
pub use target::{
    CostTarget, FIXED, FixedAttr, FixedSpec, LessAttr, LessSpec, PlaceAttr, ReceiveAttr,
    ReceiveSpec, cost_target, place_key,
};
pub use valuation::{GlSide, Input, LESS, Less, RECEIVE_AS, StockPlace, Valuation, ValueExt};
pub use valued::{
    STOCK_VALUED, ValuedLayout, ValuedRegister, ValuedRegisters, valued_register, valued_registers,
};
pub use vat_parts::{IssueKind, Pool, PoolGoods, StockParts, Taken, VatCreditPart};
