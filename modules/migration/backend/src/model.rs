//! The values of the migration (the anti-corruption layer between the BAS / 1С files and the
//! program's model): what a dictionary value (`dict/values.yaml`) means for our catalogs, the
//! levels of an ОСВ, the indicators, an amount in a currency not yet known. Each is a type: a
//! dictionary code is parsed into it when the dictionaries load, and a code that is none of its
//! values is a startup error ([`crate::check`]), not a value that silently means nothing.

use std::fmt;

use engine::accounting::assets::FixedAsset;
use engine::core_catalogs::IncomeItem;
use engine::kinds::{
    BankAccount, CashDesk, Contract, Counterparty, Division, Employee, ExpenseItem, Item, Tax,
    Warehouse,
};
use engine::typed::Kind;
use kernel::{Amount, CurAmount, Currency};

/// «Юр./фіз. особа» of a counterparty in a list of BAS (`legal_kinds`): the program infers the
/// kind of the card ([`crate::run::counterparty_kind`]) from it and from the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegalKind {
    /// «Юридична особа».
    Legal,
    /// «Фізична особа»: a ФОП or an individual, told apart by the code and the name.
    Person,
}

impl LegalKind {
    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "LEGAL" => Some(LegalKind::Legal),
            "PERSON" => Some(LegalKind::Person),
            _ => None,
        }
    }
}

/// BAS «Вид договору» (`contract_kinds`): one of our contract kinds, or a commission contract,
/// which has no kind of its own in the program («Інший» with a warning).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContractKindValue {
    /// «З покупцем».
    Sale,
    /// «З постачальником».
    Purchase,
    /// «Інший».
    Other,
    /// «З комісіонером», «з комітентом» (перевірити перелік видів BAS).
    Commission,
}

impl ContractKindValue {
    /// The kinds that are kinds of our contracts.
    pub const KINDS: &'static [ContractKindValue] = &[
        ContractKindValue::Sale,
        ContractKindValue::Purchase,
        ContractKindValue::Other,
    ];

    pub fn parse(code: &str) -> Option<Self> {
        match code {
            "commission" => Some(ContractKindValue::Commission),
            c => Self::KINDS.iter().copied().find(|k| k.contract_kind() == c),
        }
    }

    /// The code of our contract kind (`contract.kind`, from the open register of kinds
    /// `engine::settlements::kinds`): a commission contract is «Інший».
    pub const fn contract_kind(self) -> &'static str {
        match self {
            ContractKindValue::Sale => "SALE",
            ContractKindValue::Purchase => "PURCHASE",
            ContractKindValue::Other | ContractKindValue::Commission => "OTHER",
        }
    }
}

/// BAS «Метод нарахування амортизації» (`asset_methods`): a method of the card of a fixed asset, or
/// a BAS method with no counterpart in the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetMethodValue {
    /// The method's code: a card field that the assets module adds (a separate module, so the codes
    /// are its data, and the card checks them on save).
    Method(String),
    /// «Не нараховувати», «50/50», «100 %» — not supported.
    Unsupported,
}

impl AssetMethodValue {
    pub fn parse(code: &str) -> Option<Self> {
        Some(match code {
            "unsupported" => AssetMethodValue::Unsupported,
            c => AssetMethodValue::Method(c.to_string()),
        })
    }
}

/// A kind of subconto that the migration resolves from a value in a file: the core catalog whose
/// items it finds or creates. The codes are those of the core's marker types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, engine::CodeEnum)]
pub enum SubcontoKind {
    #[value(code = Counterparty::CODE)]
    Counterparty,
    #[value(code = Contract::CODE)]
    Contract,
    #[value(code = Item::CODE)]
    Item,
    #[value(code = Warehouse::CODE)]
    Warehouse,
    #[value(code = FixedAsset::CODE)]
    FixedAsset,
    #[value(code = Employee::CODE)]
    Employee,
    #[value(code = Tax::CODE)]
    Tax,
    #[value(code = BankAccount::CODE)]
    BankAccount,
    #[value(code = CashDesk::CODE)]
    CashDesk,
    #[value(code = ExpenseItem::CODE)]
    ExpenseItem,
    #[value(code = IncomeItem::CODE)]
    IncomeItem,
    #[value(code = Division::CODE)]
    Division,
}

/// What a level of an ОСВ or «Вид субконто N» of the flat table means (`subconto_kinds`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    /// One of our subconto kinds.
    Kind(SubcontoKind),
    /// The value is the row currency.
    Currency,
    /// Stock batches: merged.
    Batch,
    /// Not transferred, its amounts are summed.
    Drop,
    /// Not transferred, with a warning («Документи розрахунків»).
    DropWarn,
}

/// The codes of [`Level`] (`sheets[].levels`, the keys of `subconto_kinds`): a kind of subconto by
/// the code of its catalog, and marks for the levels that are not one (the codes are declared here
/// once; [`Level::code`] and [`Level::parse`] go through them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, engine::CodeEnum)]
pub enum LevelCode {
    #[value(code = SubcontoKind::Counterparty.code())]
    Counterparty,
    #[value(code = SubcontoKind::Contract.code())]
    Contract,
    #[value(code = SubcontoKind::Item.code())]
    Item,
    #[value(code = SubcontoKind::Warehouse.code())]
    Warehouse,
    #[value(code = SubcontoKind::FixedAsset.code())]
    FixedAsset,
    #[value(code = SubcontoKind::Employee.code())]
    Employee,
    #[value(code = SubcontoKind::Tax.code())]
    Tax,
    #[value(code = SubcontoKind::BankAccount.code())]
    BankAccount,
    #[value(code = SubcontoKind::CashDesk.code())]
    CashDesk,
    #[value(code = SubcontoKind::ExpenseItem.code())]
    ExpenseItem,
    #[value(code = SubcontoKind::IncomeItem.code())]
    IncomeItem,
    #[value(code = SubcontoKind::Division.code())]
    Division,
    #[value(code = "currency")]
    Currency,
    #[value(code = "batch")]
    Batch,
    #[value(code = "drop")]
    Drop,
    #[value(code = "drop_warn")]
    DropWarn,
}

impl LevelCode {
    /// The level of the code.
    pub fn level(self) -> Level {
        match self {
            LevelCode::Counterparty => Level::Kind(SubcontoKind::Counterparty),
            LevelCode::Contract => Level::Kind(SubcontoKind::Contract),
            LevelCode::Item => Level::Kind(SubcontoKind::Item),
            LevelCode::Warehouse => Level::Kind(SubcontoKind::Warehouse),
            LevelCode::FixedAsset => Level::Kind(SubcontoKind::FixedAsset),
            LevelCode::Employee => Level::Kind(SubcontoKind::Employee),
            LevelCode::Tax => Level::Kind(SubcontoKind::Tax),
            LevelCode::BankAccount => Level::Kind(SubcontoKind::BankAccount),
            LevelCode::CashDesk => Level::Kind(SubcontoKind::CashDesk),
            LevelCode::ExpenseItem => Level::Kind(SubcontoKind::ExpenseItem),
            LevelCode::IncomeItem => Level::Kind(SubcontoKind::IncomeItem),
            LevelCode::Division => Level::Kind(SubcontoKind::Division),
            LevelCode::Currency => Level::Currency,
            LevelCode::Batch => Level::Batch,
            LevelCode::Drop => Level::Drop,
            LevelCode::DropWarn => Level::DropWarn,
        }
    }
}

impl Level {
    /// The level's code as a [`LevelCode`].
    pub fn level_code(self) -> LevelCode {
        match self {
            Level::Kind(k) => match k {
                SubcontoKind::Counterparty => LevelCode::Counterparty,
                SubcontoKind::Contract => LevelCode::Contract,
                SubcontoKind::Item => LevelCode::Item,
                SubcontoKind::Warehouse => LevelCode::Warehouse,
                SubcontoKind::FixedAsset => LevelCode::FixedAsset,
                SubcontoKind::Employee => LevelCode::Employee,
                SubcontoKind::Tax => LevelCode::Tax,
                SubcontoKind::BankAccount => LevelCode::BankAccount,
                SubcontoKind::CashDesk => LevelCode::CashDesk,
                SubcontoKind::ExpenseItem => LevelCode::ExpenseItem,
                SubcontoKind::IncomeItem => LevelCode::IncomeItem,
                SubcontoKind::Division => LevelCode::Division,
            },
            Level::Currency => LevelCode::Currency,
            Level::Batch => LevelCode::Batch,
            Level::Drop => LevelCode::Drop,
            Level::DropWarn => LevelCode::DropWarn,
        }
    }

    /// The code of the level (`sheets[].levels`, the keys of `subconto_kinds`).
    pub fn code(self) -> &'static str {
        self.level_code().code()
    }

    pub fn parse(code: &str) -> Option<Self> {
        LevelCode::parse(code).map(LevelCode::level)
    }
}

/// «Показники» of an ОСВ (`indicators`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Indicator {
    /// «БО»: the amounts in hryvnias.
    Amount,
    /// «Кіл.»: the quantity.
    Qty,
    /// «Вал.»: the amount in the row currency.
    CurAmount,
    /// The tax indicators of old configurations: not transferred.
    Ignore,
}

impl Indicator {
    pub fn code(self) -> &'static str {
        match self {
            Indicator::Amount => "amount",
            Indicator::Qty => "qty",
            Indicator::CurAmount => "curAmount",
            Indicator::Ignore => "ignore",
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        [
            Indicator::Amount,
            Indicator::Qty,
            Indicator::CurAmount,
            Indicator::Ignore,
        ]
        .into_iter()
        .find(|i| i.code() == code)
    }
}

/// The amount in a currency as a file gives it, before the row currency is known (it may come from
/// a column, a level of the ОСВ or the indicator «Вал. USD»). It becomes an amount in a currency
/// only with that currency ([`FileCurAmount::in_currency`]) and is never added to hryvnias.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct FileCurAmount(Amount);

impl FileCurAmount {
    /// A cell's amount; zero means the file gives none.
    pub fn of(amount: Amount) -> Option<Self> {
        (!amount.is_zero()).then_some(FileCurAmount(amount))
    }

    /// The amount in the row currency.
    pub fn in_currency(self, currency: Currency) -> CurAmount {
        CurAmount::new(self.0, currency)
    }
}

impl fmt::Display for FileCurAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
