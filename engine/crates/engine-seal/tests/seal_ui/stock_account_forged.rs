//! Only the rule of an item's accounts (`engine::stock::item_accounts`, `StockAccounts::of`: the
//! kind of the item, the accounting policy, the item's own `stockAccount`) makes the stock account
//! of an item. A module does not keep a «typical» 281 beside the rule
//! (`DEFAULT_STOCK_ACCOUNT = "281"`).
use engine::stock::StockAccount;

fn forge() -> StockAccount {
    StockAccount(engine::acc::GOODS_IN_WAREHOUSE.account())
}

fn main() {
    let _ = forge;
}
