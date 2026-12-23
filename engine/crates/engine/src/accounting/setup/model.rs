//! The balance rows of the draft of `org.create` as structs (typed documents): the wizard tabs
//! «Гроші», «Покупці» / «Постачальники», «Запаси», «Зарплата» and «Інші залишки»
//! (`draft.balances.<tab>[i]`, the client's JSON). A row is read with the same lenient rules as the
//! fields of a document (`engine::typed`: a blank value is absent, an amount is a number or a
//! string with a comma). The check of the draft ([`super::draft`]) reports a value that does not
//! parse with its own texts, and the balances step ([`super::balances`]) reads the rows it has
//! validated.
//!
//! The parts that are a reference *or* a new card named inline (`counterparty`, `item`, `employee`:
//! an id or `{name, …}`), the bank account (its number in `bankAccounts`, an id or an IBAN) and the
//! flag `vatRegistered` (three states: absent, `true`, `false`; a JSON boolean only) stay JSON,
//! because they are not one value of a field. The warehouse of a «Запаси» row is a reference to the
//! catalog of the «Запаси» service and is read by its name until its marker type exists.

use kernel::{Amount, CurAmount, Qty};
use serde_json::Value;

use crate::error::Result;
use crate::kinds::{CashDesk, Contract};
use crate::meta::{FieldKind, FieldMeta};
use crate::typed::{
    CurrencyField, CurrencyOf, CurrencySource, DocFields, FieldEnum, FieldId, FieldValue, Ref,
};

/// The currency of a wizard row as the client names it: a letter code (`"USD"`) or an id of the
/// «Валюти» catalog (the balances step finds the card, `balances::row_currency`). The row's
/// currency amounts are in this currency ([`CurrencyField::CodeOrCurrency`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct CurrencyGiven(String);

impl CurrencyGiven {
    /// The text as given.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FieldValue for CurrencyGiven {
    const KINDS: &'static [FieldKind] = <String as FieldValue>::KINDS;
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        <String as FieldValue>::field_meta(name, label)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(<String as FieldValue>::read_value(key, v)?.map(CurrencyGiven))
    }
    fn write_value(&self) -> Value {
        Value::String(self.0.clone())
    }
}

impl<O> CurrencyOf for FieldId<CurrencyGiven, O> {
    fn currency_source(self) -> CurrencySource {
        CurrencySource {
            key: self.name(),
            field: CurrencyField::CodeOrCurrency,
        }
    }
}

/// What a row of «Гроші» holds: the cash desk or a bank account (the `kind` of the register
/// `cash`, [`crate::accounting::cash::HolderKind`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashHolder {
    #[value(code = "CASH", label = "Каса")]
    Cash,
    #[value(code = "BANK", label = "Банківський рахунок")]
    Bank,
}

/// A row of «Гроші».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CashBalance {
    #[field(label = "Вид")]
    pub kind: Option<CashHolder>,
    /// In hryvnias; blank for a currency row, meaning the equivalent at the НБУ rate on the opening
    /// date.
    #[field(label = "Сума")]
    pub amount: Option<Amount>,
    /// In the account currency.
    #[field(label = "Сума у валюті", currency_of = Self::F.currency)]
    pub cur_amount: Option<CurAmount>,
    /// A code (`"USD"`) or the id of the catalog «Валюти».
    #[field(label = "Валюта")]
    pub currency: Option<CurrencyGiven>,
    #[field(label = "Каса")]
    pub cash_desk: Option<Ref<CashDesk>>,
    #[field(label = "Рахунок")]
    pub account: Option<String>,
}

/// The VAT regime of the supplies of a «Покупці» / «Постачальники» row, so that a row can say «без
/// ПДВ» or «звільнено»; otherwise an empty «ПДВ з авансу» of an exempt course would become advance
/// × 20/120. It determines the VAT of the debt and of the advance when it is not entered, and the
/// mode of the contract the wizard creates.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VatRegime {
    /// Taxed supplies: the VAT of the debt and of the advance at the basic rate (ПКУ п. 193.1);
    /// the contract «Ціни включають ПДВ».
    #[value(code = "WITH_VAT", label = "З ПДВ")]
    WithVat,
    /// Supplies exempt from VAT (ст. 197 ПКУ): the VAT is 0. The contract keeps the prices by the
    /// rates of the items («Звільнено»), so an advance is a first event without VAT (п. 187.1 «а»,
    /// 201.7 ПКУ).
    #[value(code = "EXEMPT", label = "Звільнено від ПДВ")]
    Exempt,
    /// No VAT under the contract: the contract «Без ПДВ», its payments are not a first event.
    #[value(code = "WITHOUT_VAT", label = "Без ПДВ")]
    WithoutVat,
}

/// The component name of [`VatRegime`] (the `vatRegime` of a draft row).
pub const VAT_REGIME_COMPONENT: &str = "SetupVatRegime";

/// The schema of the `vatRegime` of a draft row (`OrgSetupDraft`): the codes and names of the type
/// that reads the row, so one type serves both the schema and the reading (`x-enumLabels`, the
/// client's enum generator).
impl schemars::JsonSchema for VatRegime {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        VAT_REGIME_COMPONENT.into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        crate::usecase::labelled_codes_schema(Self::options())
    }
}

impl VatRegime {
    /// Whether the supplies of the row bear VAT (the default VAT of the row is not 0).
    pub fn taxed(regime: Option<Self>) -> bool {
        matches!(regime, None | Some(VatRegime::WithVat))
    }
}

/// A row of «Покупці» or «Постачальники».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SettlementBalance {
    /// Blank means with VAT (for a VAT payer).
    #[field(label = "ПДВ")]
    pub vat_regime: Option<VatRegime>,
    /// An existing contract with the row's counterparty; blank means the main contract the wizard
    /// creates.
    #[field(label = "Договір")]
    pub contract: Option<Ref<Contract>>,
    #[field(label = "Заборгованість")]
    pub debt: Option<Amount>,
    /// The VAT inside the debt.
    #[field(label = "У т. ч. ПДВ")]
    pub debt_vat: Option<Amount>,
    #[field(label = "Аванс")]
    pub advance: Option<Amount>,
    #[field(label = "ПДВ з авансу")]
    pub advance_vat: Option<Amount>,
    /// The tax invoice on a buyer's advance drawn up in the previous program: its
    /// rate, number and date go to the row of «Введення залишків» (`SettlementLine`).
    #[field(label = "Ставка ПДВ авансу")]
    pub advance_vat_rate: Option<crate::vat::VatRate>,
    #[field(label = "Номер ПН на аванс")]
    pub advance_invoice_number: Option<String>,
    #[field(label = "Дата ПН на аванс")]
    pub advance_invoice_date: Option<kernel::Date>,
    /// The debt in the currency of the contract (never the advance).
    #[field(label = "Борг у валюті", currency_of = Self::F.currency)]
    pub cur_amount: Option<CurAmount>,
    /// A code (`"USD"`) or the id of the catalog «Валюти».
    #[field(label = "Валюта")]
    pub currency: Option<CurrencyGiven>,
}

/// A row of «Запаси».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StockBalance {
    #[field(label = "Кількість")]
    pub qty: Option<Qty>,
    #[field(label = "Сума")]
    pub amount: Option<Amount>,
    #[field(label = "Рахунок")]
    pub account: Option<String>,
}

/// A row of «Зарплата».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PayrollBalance {
    /// A debt (positive) or an overpayment (negative).
    #[field(label = "Сума")]
    pub amount: Option<Amount>,
    /// Blank means 661.
    #[field(label = "Рахунок")]
    pub account: Option<String>,
}

/// A row of «Інші залишки».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AccountBalance {
    #[field(label = "Рахунок")]
    pub account: Option<String>,
    #[field(label = "Дебет")]
    pub dr: Option<Amount>,
    #[field(label = "Кредит")]
    pub cr: Option<Amount>,
}
