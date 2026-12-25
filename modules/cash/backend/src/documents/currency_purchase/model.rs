//! «Купівля валюти» as a structure: the debited hryvnia account, the credited currency account, the
//! currency amount in the currency of that account, the bank's commercial rate and the amounts at
//! the НБУ rate.

use engine::core_catalogs::IncomeItem;
use engine::kinds::{BankAccount, ExpenseItem};
use engine::prelude::*;
use engine::typed::{DocFields, Ref};
use kernel::CurAmount;

use crate::documents::currency_exchange::{currency_account_choices, uah_account_choices};

engine::document_kind!(
    /// «Купівля валюти».
    pub CurrencyPurchase = "cash.currency_purchase"
);
engine::typed_document!(CurrencyPurchase => header = CurrencyPurchaseHeader);

/// The header of «Купівля валюти».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CurrencyPurchaseHeader {
    #[field(key, label = "Рахунок списання (гривня)", meta = uah_account_choices)]
    pub bank_account: Ref<BankAccount>,
    #[field(label = "Валютний рахунок зарахування", meta = currency_account_choices)]
    pub currency_account: Ref<BankAccount>,
    /// In the currency of the currency account; if blank, derived from the hryvnia amount and the
    /// commercial rate (`currency_exchange::currency_amount`).
    #[field(label = "Сума валюти", facet = "Сума", currency_of = Self::F.currency_account)]
    pub currency_amount: CurAmount,
    #[field(
        label = "Курс купівлі (комерційний)",
        hint = "Курс банку, за яким списано гривню",
        facet = "Сума"
    )]
    pub commercial_rate: Rate,
    #[field(
        label = "Сума списання, грн",
        hint = "Розраховується: сума валюти × курс купівлі",
        facet = "Сума"
    )]
    pub uah_amount: Option<Amount>,
    #[field(
        label = "Курс НБУ",
        read_only,
        hint = "Курс НБУ валюти на дату зарахування валюти",
        facet = "Сума"
    )]
    pub nbu_rate: Option<Rate>,
    #[field(
        label = "Гривневий еквівалент за курсом НБУ",
        read_only,
        hint = "Рахується: сума валюти × курс НБУ",
        facet = "Сума"
    )]
    pub nbu_amount: Option<Amount>,
    #[field(
        label = "Різниця від купівлі",
        read_only,
        hint = "Рахується: сума списання мінус гривневий еквівалент за курсом НБУ. Додатна — витрати (Дт 942), від'ємна — дохід від купівлі валюти (Кт 711)",
        facet = "Сума"
    )]
    pub difference: Option<Amount>,
    #[field(label = "Комісія банку, грн", facet = "Сума")]
    pub commission: Option<Amount>,
    /// The day the bank credited the currency when it is not the day of the debit; until then the
    /// hryvnias are on 333 (`currency_exchange::Settlement`).
    #[field(
        label = "Дата зарахування",
        hint = "Порожньо — того самого дня, що й списання гривні. Інша дата: до неї гривня — в дорозі (рахунок 333), валюта й результат купівлі — за курсом НБУ дати зарахування",
        facet = "Строки"
    )]
    pub settlement_date: Option<Date>,
    #[field(
        label = "Кошти ще не зараховано",
        hint = "Проводиться лише списання гривні (Дт 333 Кт 311). Коли банк зарахує валюту, зніміть позначку і вкажіть дату зарахування",
        facet = "Строки"
    )]
    pub in_transit: bool,
    /// The day the bank withheld its commission: a fact of its document, never derived from the
    /// total debited.
    #[field(
        label = "Дата утримання комісії",
        hint = "За документом банку, коли гривню списано й валюту зараховано різними днями. День списання гривні — Дт 92 Кт 311; пізніший день — із суми в дорозі, Дт 92 Кт 333",
        facet = "Строки"
    )]
    pub commission_charge_date: Option<Date>,
    #[field(label = "Стаття витрат (різниця)", facet = "Облік")]
    pub expense_item: Option<Ref<ExpenseItem>>,
    #[field(label = "Стаття доходів (різниця)", facet = "Облік")]
    pub income_item: Option<Ref<IncomeItem>>,
    #[field(label = "Стаття витрат (комісія)", facet = "Облік")]
    pub fee_expense_item: Option<Ref<ExpenseItem>>,
    #[field(label = "Призначення платежу", ctor = text, facet = "Платіжна інструкція")]
    pub purpose: Option<String>,
    /// A service key of the statement import (it guards against loading a line twice).
    #[field(
        key,
        label = "Ключ імпорту виписки",
        read_only,
        computed,
        hint = "Заповнюється під час імпорту банківської виписки; захищає від повторного завантаження рядка",
        facet = "Платіжна інструкція"
    )]
    pub import_key: Option<String>,
}
