//! The section «Статистика» on the cards of the core catalogs (the extensions `Of<K>`): the fields
//! that the form № 1-підприємництво reads ([`crate::queries::survey::attrs`]), at the end of each
//! card, without behavior.

use engine::assets::card::FixedAsset;
use engine::core_catalogs::Item;
use engine::extension::{Extension, Of};
use engine::kinds::{Contract, Employee, ExpenseItem};
use engine::typed::NoTables;

use crate::queries::survey::attrs::{
    ContractStat, EmployeeStat, ExpenseItemStat, FixedAssetStat, ItemStat,
};

impl Extension for ItemStat {
    type On = Of<Item>;
    type Fields = Self;
    type Tables = NoTables;
}

impl Extension for ContractStat {
    type On = Of<Contract>;
    type Fields = Self;
    type Tables = NoTables;
}

impl Extension for EmployeeStat {
    type On = Of<Employee>;
    type Fields = Self;
    type Tables = NoTables;
}

impl Extension for ExpenseItemStat {
    type On = Of<ExpenseItem>;
    type Fields = Self;
    type Tables = NoTables;
}

impl Extension for FixedAssetStat {
    type On = Of<FixedAsset>;
    type Fields = Self;
    type Tables = NoTables;
}
