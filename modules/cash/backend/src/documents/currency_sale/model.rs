//! «Продаж валюти» as a structure: the debited currency account, the credited hryvnia account, the
//! currency amount in the currency of that account, the bank's commercial rate and the amounts at
//! the НБУ rate.

use engine::core_catalogs::IncomeItem;
use engine::kinds::{BankAccount, ExpenseItem};
use engine::prelude::*;
use engine::typed::{DocFields, Ref};
use kernel::CurAmount;

use crate::documents::currency_exchange::{currency_account_choices, uah_account_choices};

engine::document_kind!(
    /// «Продаж валюти».
    pub CurrencySale = "cash.currency_sale"
);
engine::typed_document!(CurrencySale => header = CurrencySaleHeader);

/// The header of «Продаж валюти».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CurrencySaleHeader {
    #[field(label = "Валютний рахунок списання", meta = currency_account_choices)]
    pub currency_account: Ref<BankAccount>,
    #[field(label = "Рахунок зарахування (гривня)", meta = uah_account_choices)]
    pub bank_account: Ref<BankAccount>,
    /// In the currency of the currency account; if blank, derived from the hryvnia amount and the
    /// commercial rate (`currency_exchange::currency_amount`).
    #[field(label = "Сума валюти", facet = "Сума", currency_of = Self::F.currency_account)]
    pub currency_amount: CurAmount,
    #[field(
        label = "Курс продажу (комерційний)",
        hint = "Курс банку, за яким зараховано гривню",
        facet = "Сума"
    )]
    pub commercial_rate: Rate,
    #[field(
        label = "Сума зарахування, грн",
        hint = "Розраховується: сума валюти × курс продажу",
        facet = "Сума"
    )]
    pub uah_amount: Option<Amount>,
    #[field(
        label = "Курс НБУ",
        read_only,
        hint = "Курс НБУ валюти на дату документа",
        facet = "Сума"
    )]
    pub nbu_rate: Option<Rate>,
    #[field(
        label = "Балансова вартість за курсом НБУ",
        read_only,
        hint = "Рахується: сума валюти × курс НБУ",
        facet = "Сума"
    )]
    pub nbu_amount: Option<Amount>,
    #[field(
        label = "Результат від продажу",
        read_only,
        hint = "Рахується: сума зарахування мінус балансова вартість; додатна — дохід (Кт 711), від'ємна — витрати (Дт 942)",
        facet = "Сума"
    )]
    pub difference: Option<Amount>,
    #[field(label = "Комісія банку, грн", facet = "Сума")]
    pub commission: Option<Amount>,
    #[field(label = "Стаття доходів (продаж валюти)", facet = "Облік")]
    pub income_item: Option<Ref<IncomeItem>>,
    #[field(label = "Стаття витрат (від'ємна різниця)", facet = "Облік")]
    pub expense_item: Option<Ref<ExpenseItem>>,
    #[field(label = "Стаття витрат (комісія)", facet = "Облік")]
    pub fee_expense_item: Option<Ref<ExpenseItem>>,
    #[field(label = "Призначення платежу", ctor = text, facet = "Платіжна інструкція")]
    pub purpose: Option<String>,
}
