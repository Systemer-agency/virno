//! Resolves subconto values in balance rows to database objects: first among the objects this run
//! created or matched, then in the database. Missing objects are created if `createMissing` allows
//! it, except fixed assets and employees, whose cards need data.

use std::collections::HashMap;

use engine::acc;
use engine::accounting::assets::{FixedAsset, FixedAssetData};
use engine::accounting::cash::{BankAccountData, BankAccountKind, CashDeskData};
use engine::accounting::people::EmployeeData;
use engine::core_catalogs::{
    ContractData, CounterpartyData, CounterpartyKind, Item, ItemData, ItemKind, Warehouse,
    WarehouseData, WarehouseKind,
};
use engine::kinds::{
    BankAccount, CashDesk, Contract, Counterparty, Currency as CurrencyCard, Employee, Tax,
};
use engine::prelude::*;

use crate::report::MigrationNotice as N;
use engine::typed::{CatalogKind, FieldId, Kind, Ref, TypedRow};
use kernel::{Edrpou, Iban, Rnokpp};

use super::Run;
use super::catalog::Desired;
use super::lists::{counterparty_kind, cp_key};
use crate::dict::{dict, normalize_name};
use crate::model::ContractKindValue;
use crate::read::values;
use crate::report::{Issue, Place};

pub type Res<T> = std::result::Result<T, Issue>;

/// An employee's «Вид зайнятості», a field that the payroll module adds to the card (`MAIN` or
/// blank means the main job).
const EMPLOYMENT_TYPE: &str = "employmentType";

/// The kind of a contract created for an account.
pub fn contract_kind_for(account: &str) -> ContractKindValue {
    if account.starts_with(engine::acc::CUSTOMERS.code())
        || [acc::ADVANCES_RECEIVED.code(), acc::TAX_LIABILITIES.code()].contains(&account)
    {
        ContractKindValue::Sale
    } else if account.starts_with(engine::acc::SUPPLIERS_GROUP.code())
        || [acc::ADVANCES_ISSUED.code(), acc::TAX_CREDIT.code()].contains(&account)
    {
        ContractKindValue::Purchase
    } else {
        ContractKindValue::Other
    }
}

/// The currency of a bank account or a cash desk. A blank currency means the hryvnia, like the card
/// «UAH» (the national currency, НП(С)БО 21 п. 4; Інструкція № 291 — 301, 311 are in it). `None` if
/// the reference is not a currency in the database; a damaged reference is an error of the field.
fn holder_currency(
    data: &Row,
    field: FieldId<Ref<CurrencyCard>, impl Sized>,
    currencies: &HashMap<Id, kernel::Currency>,
) -> Result<Option<kernel::Currency>> {
    if data.blank_at(field) {
        return Ok(Some(kernel::Currency::UAH));
    }
    Ok(ref_of(data, field)?.and_then(|id| currencies.get(&id).copied()))
}

/// A field of a card as text (`""` if blank), for matching. A damaged value is an error of the
/// field, not a card that does not match.
fn text_of(data: &Row, field: FieldId<String, impl Sized>) -> Result<String> {
    data.read_or_default(field)
}

/// The id in a reference field of a card (`None` if blank; a damaged value is an error of the
/// field).
fn ref_of<K: CatalogKind>(data: &Row, field: FieldId<Ref<K>, impl Sized>) -> Result<Option<Id>> {
    Ok(data.read(field)?.map(|r| r.id()))
}

/// Context of a balance row for the resolution of its values.
pub struct RowCtx<'a> {
    pub place: &'a Place,
    /// Our account.
    pub account: &'a str,
    pub currency: Option<Id>,
}

impl Run<'_> {
    fn not_found(&self, p: &Place, what: &str, value: &str) -> Issue {
        p.at(
            "not_found",
            format!("{what} «{value}» не знайдено (створення відсутніх елементів вимкнено)"),
        )
    }

    pub(super) fn ref_counterparty(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        rc: &RowCtx<'_>,
        value: &str,
    ) -> Result<Res<Id>> {
        let compact: String = value.chars().filter(|c| !c.is_whitespace()).collect();
        let code = (compact.chars().all(|c| c.is_ascii_digit())
            && [Edrpou::LEN, Rnokpp::LEN].contains(&compact.len()))
        .then_some(compact.as_str());
        let key = cp_key(code, None, value);
        match self.find_counterparty(&ctx.read(), code, None, value, &key)? {
            Ok(Some((id, _))) => return Ok(Ok(id)),
            Ok(None) => {}
            Err(_) => {
                return Ok(Err(rc.place.at(
                    "ambiguous_name",
                    format!(
                        "у базі кілька контрагентів «{value}» — вкажіть код ЄДРПОУ замість назви"
                    ),
                )));
            }
        }
        if !self.req.options.create_missing {
            return Ok(Err(self.not_found(rc.place, "контрагента", value)));
        }
        let nonresident = dict().nonresident_accounts.iter().any(|a| a == rc.account);
        let kind = counterparty_kind(code, None, nonresident, value, None);
        let mut d = Desired::named(value);
        d.by_default(CounterpartyData::F.kind, kind);
        d.set_opt(CounterpartyData::F.edrpou, code.map(str::to_string));
        let id = match self.create_ref(ctx, Counterparty::CODE, rc.place, value, d) {
            Ok(id) => id,
            Err(e) => return Ok(Err(e)),
        };
        if code.is_none() && kind != CounterpartyKind::Nonresident {
            let mut w = rc.place.notice_at(
                N::CreatedWithoutCode,
                format!("контрагента «{value}» створено без коду ЄДРПОУ — заповніть його в картці"),
            );
            w.account = Some(rc.account.to_string());
            self.report.notice(w);
        }
        self.set_link(ctx, Counterparty::CODE, &key, id)?;
        Ok(Ok(id))
    }

    pub(super) fn ref_contract(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        rc: &RowCtx<'_>,
        cp: &Id,
        value: Option<&str>,
    ) -> Result<Res<Id>> {
        let kind = contract_kind_for(rc.account);
        // A row without a contract goes to the «Основний договір» of BAS. In hryvnias, this is the
        // program's main contract, with the flag by which documents without a contract find it. A
        // row in a foreign currency gets its own contract in that currency without the flag,
        // because the main contract is in hryvnias only (Закон № 996-XIV ст. 9 ч. 3).
        let foreign_code = match rc.currency {
            Some(c) => ctx
                .read()
                .catalog_item_opt(&c)?
                .map(|i| i.code)
                .filter(|code| engine::fx::is_foreign(code)),
            None => None,
        };
        let main = value.is_none()
            && foreign_code.is_none()
            && matches!(kind, ContractKindValue::Sale | ContractKindValue::Purchase);
        let (name, default) = match (value, &foreign_code) {
            (Some(v), _) => (v.to_string(), false),
            (None, Some(code)) => (format!("Основний договір ({code})"), true),
            (None, None) => ("Основний договір".to_string(), true),
        };
        let f = ContractData::F;
        let key = format!("contract:{cp}:{}", normalize_name(&name));
        let found = if main {
            // A damaged card is the error of its field, not a card that does not match.
            self.find_by(&ctx.read(), Contract::CODE, |c| {
                Ok(engine::settlements::main_contract::is_main(c)?
                    && ref_of(&c.data, f.counterparty)? == Some(*cp)
                    && text_of(&c.data, f.kind)? == kind.contract_kind())
            })?
            .first()
            .copied()
        } else if default {
            let n = normalize_name(&name);
            self.find_by(&ctx.read(), Contract::CODE, |c| {
                Ok(ref_of(&c.data, f.counterparty)? == Some(*cp)
                    && crate::dict::norm(&c.name) == n
                    && text_of(&c.data, f.kind)? == kind.contract_kind()
                    && !engine::settlements::main_contract::is_main(c)?)
            })?
            .first()
            .copied()
        } else {
            self.find_contract(&ctx.read(), cp, &name, None, None, &key)?
                .map(|f| f.0)
        };
        if let Some(id) = found {
            return Ok(Ok(id));
        }
        if !default && !self.req.options.create_missing {
            return Ok(Err(self.not_found(rc.place, "договір", &name)));
        }
        let mut d = Desired::named(name.clone());
        d.set(f.counterparty, Ref::new(*cp));
        d.set(f.kind, kind.contract_kind().to_string());
        d.set_opt(f.currency, rc.currency.map(Ref::new));
        if main {
            d.set(f.main, true);
        }
        // A contract with a nonresident buyer has no default «Ціни» mode: it gets «Експорт»,
        // flagged for confirmation, as in `contract_row`.
        if kind == ContractKindValue::Sale && super::lists::is_nonresident_cp(ctx, cp)? {
            d.set(f.vat_mode, engine::core_catalogs::ContractVatMode::Export);
            d.set(f.vat_mode_confirmed, false);
        }
        let id = match self.create_ref(ctx, Contract::CODE, rc.place, &name, d) {
            Ok(id) => id,
            Err(e) => return Ok(Err(e)),
        };
        if default {
            let cp_name = self
                .get(Counterparty::CODE, cp)
                .map(|c| c.name.clone())
                // saturate: a counterparty without a name shows blank
                .unwrap_or_default();
            let mut w = rc.place.notice_at(
                N::ContractDefault,
                format!(
                    "договір не вказано — для «{cp_name}» створено «{name}» ({})",
                    match kind {
                        ContractKindValue::Sale => "з покупцем",
                        ContractKindValue::Purchase => "з постачальником",
                        ContractKindValue::Other | ContractKindValue::Commission => "інший",
                    }
                ),
            );
            w.account = Some(rc.account.to_string());
            self.report.notice(w);
        } else {
            self.set_link(ctx, Contract::CODE, &key, id)?;
        }
        Ok(Ok(id))
    }

    pub(super) fn ref_item(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        rc: &RowCtx<'_>,
        value: &str,
    ) -> Result<Res<Id>> {
        let key = format!("name:{}", normalize_name(value));
        let rctx = ctx.read();
        if let Some(id) = self.linked(&rctx, Item::CODE, &key)? {
            return Ok(Ok(id));
        }
        let by_name = self.by_name(&rctx, Item::CODE, value)?;
        let by_sku = self.find_by(&rctx, Item::CODE, |i| {
            Ok(text_of(&i.data, ItemData::F.sku)? == value)
        })?;
        match (by_name.as_slice(), by_sku.as_slice()) {
            ([one], _) | ([], [one]) => return Ok(Ok(*one)),
            ([], []) => {}
            _ => {
                return Ok(Err(rc.place.at(
                    "ambiguous_name",
                    format!("у базі кілька позицій номенклатури «{value}» — вкажіть артикул"),
                )));
            }
        }
        if !self.req.options.create_missing {
            return Ok(Err(self.not_found(rc.place, "номенклатуру", value)));
        }
        // The synthetic account determines the kind of stock (Інструкція № 291: 20 — сировина й
        // матеріали, 22 — МШП, 25 — напівфабрикати, 26 — готова продукція, 27 — продукція
        // сільськогосподарського виробництва, 28 — товари).
        let a = rc.account;
        let kind = if a.starts_with("20") {
            ItemKind::Material
        } else if a.starts_with("22") {
            ItemKind::LowValue
        } else if a.starts_with("25") {
            ItemKind::Semi
        } else if a.starts_with("26") || a.starts_with("27") {
            ItemKind::Product
        } else {
            ItemKind::Goods
        };
        let mut d = Desired::named(value);
        d.by_default(ItemData::F.kind, kind);
        match self.create_ref(ctx, Item::CODE, rc.place, value, d) {
            Ok(id) => {
                self.set_link(ctx, Item::CODE, &key, id)?;
                Ok(Ok(id))
            }
            Err(e) => Ok(Err(e)),
        }
    }

    pub(super) fn ref_warehouse(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        rc: &RowCtx<'_>,
        value: &str,
    ) -> Result<Res<Id>> {
        let key = format!("name:{}", normalize_name(value));
        if let Some((id, _)) =
            self.find_by_name_or_link(&ctx.read(), Warehouse::CODE, value, &key)?
        {
            return Ok(Ok(id));
        }
        if !self.req.options.create_missing {
            return Ok(Err(self.not_found(rc.place, "склад", value)));
        }
        let mut d = Desired::named(value);
        d.by_default(
            WarehouseData::F.kind,
            if rc.account == acc::GOODS_IN_RETAIL.code() {
                WarehouseKind::Retail
            } else {
                WarehouseKind::Wholesale
            },
        );
        match self.create_ref(ctx, Warehouse::CODE, rc.place, value, d) {
            Ok(id) => {
                self.set_link(ctx, Warehouse::CODE, &key, id)?;
                Ok(Ok(id))
            }
            Err(e) => Ok(Err(e)),
        }
    }

    pub(super) fn ref_asset(
        &mut self,
        ctx: &ReadCtx<'_>,
        rc: &RowCtx<'_>,
        value: &str,
    ) -> Result<Res<Id>> {
        let v = value.trim();
        let by_inv = self.find_by(ctx, FixedAsset::CODE, |a| {
            Ok(text_of(&a.data, FixedAssetData::F.inventory_number)?.trim() == v)
        })?;
        if let Some(id) = by_inv.first() {
            return Ok(Ok(*id));
        }
        match self.by_name(ctx, FixedAsset::CODE, v)?.as_slice() {
            [one] => Ok(Ok(*one)),
            [] => Ok(Err(rc.place.at(
                "asset_card_missing",
                format!("необоротний актив «{v}» не знайдено ні в довіднику, ні в списку ОЗ — додайте файл зі списком ОЗ (дата введення, строк, метод)"),
            ))),
            _ => Ok(Err(rc.place.at(
                "ambiguous_name",
                format!("у базі кілька необоротних активів «{v}» — вкажіть інвентарний номер"),
            ))),
        }
    }

    pub(super) fn ref_employee(
        &mut self,
        ctx: &ReadCtx<'_>,
        rc: &RowCtx<'_>,
        value: &str,
    ) -> Result<Res<Id>> {
        let v = value.trim();
        let by_code = self.find(ctx, Employee::CODE, |e| e.code == v)?;
        if let Some(id) = by_code.first() {
            return Ok(Ok(*id));
        }
        let by_rnokpp = self.find_by(ctx, Employee::CODE, |e| {
            Ok(text_of(&e.data, EmployeeData::F.rnokpp)? == v)
        })?;
        if let Some(id) = by_rnokpp.first() {
            return Ok(Ok(*id));
        }
        match self.by_name(ctx, Employee::CODE, v)?.as_slice() {
            [one] => Ok(Ok(*one)),
            [] => Ok(Err(rc.place.at(
                "not_found",
                format!("працівника «{v}» не знайдено — додайте файл зі списком працівників (табельний номер, ПІБ, РНОКПП)"),
            ))),
            many => {
                // If one person has several records (the main job and a combined one), takes the
                // main one.
                let mut main: Vec<Id> = Vec::new();
                for id in many {
                    if let Some(e) = self.get(Employee::CODE, id)
                        && matches!(
                            e.data.text_of(EMPLOYMENT_TYPE, "Вид зайнятості")?.as_str(),
                            "" | "MAIN"
                        )
                    {
                        main.push(*id);
                    }
                }
                match main.as_slice() {
                    [one] => Ok(Ok(*one)),
                    _ => Ok(Err(rc.place.at(
                        "ambiguous_name",
                        format!("у базі кілька працівників «{v}» — вкажіть табельний номер"),
                    ))),
                }
            }
        }
    }

    pub(super) fn ref_bank_account(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        rc: &RowCtx<'_>,
        value: Option<&str>,
    ) -> Result<Res<Id>> {
        let f = BankAccountData::F;
        let Some(value) = value else {
            // The account in the currency of the row (one rule with the cash desks:
            // `holder_currency`).
            let currencies = self.currency_codes(&ctx.read())?;
            let wanted = self.currency_of(rc.currency.as_ref());
            let candidates = self.find_by(&ctx.read(), BankAccount::CODE, |b| {
                Ok(holder_currency(&b.data, f.currency, &currencies)? == Some(wanted))
            })?;
            return Ok(match candidates.as_slice() {
                [one] => Ok(*one),
                [] => Err(rc.place.at(
                    "not_found",
                    "не вказано банківський рахунок — укажіть IBAN в аналітиці",
                )),
                _ => {
                    let what = if wanted.is_uah() {
                        "гривневих банківських рахунків".to_string()
                    } else {
                        format!("банківських рахунків у {wanted}")
                    };
                    let mut e = rc.place.at(
                        "bank_account_ambiguous",
                        format!("в організації кілька {what} — укажіть IBAN рахунку в аналітиці"),
                    );
                    e.account = Some(rc.account.to_string());
                    Err(e)
                }
            });
        };
        // Takes a Ukrainian IBAN from the text of the subconto, otherwise the whole value if the
        // single IBAN policy accepts it (a foreign account).
        let iban = values::iban(value).or_else(|| {
            Iban::parse(&kernel::requisites::normalize_iban(value))
                // saturate: a text that is not an IBAN is none: the line is reported
                .ok()
                .map(|i| i.as_str().to_string())
        });
        let Some(iban) = iban else {
            // by the account name
            if let [one] = self
                .by_name(&ctx.read(), BankAccount::CODE, value)?
                .as_slice()
            {
                return Ok(Ok(*one));
            }
            return Ok(Err(rc.place.at(
                "iban_invalid",
                format!("некоректний IBAN «{value}» (перевірте довжину і контрольні цифри)"),
            )));
        };
        let found = self.find_by(&ctx.read(), BankAccount::CODE, |b| {
            Ok(kernel::requisites::normalize_iban(&text_of(&b.data, f.iban)?) == iban)
        })?;
        if let Some(id) = found.first() {
            return Ok(Ok(*id));
        }
        let Ok(parsed) = Iban::parse(&iban) else {
            // saturate: an IBAN without a problem has none
            let problem = kernel::requisites::iban_problem(&iban).unwrap_or_default();
            return Ok(Err(rc.place.at("iban_invalid", problem)));
        };
        if !self.req.options.create_missing {
            return Ok(Err(self.not_found(rc.place, "банківський рахунок", value)));
        }
        let iso = self.currency_code(rc.currency.as_ref());
        let name = format!("Рахунок {iso} *{}", values::last_four(parsed.as_str()));
        let mut d = Desired::named(name.clone());
        d.set(f.iban, iban.clone());
        d.set_opt(f.currency, rc.currency.map(Ref::new));
        d.by_default(f.kind, BankAccountKind::Current);
        match self.create_ref(ctx, BankAccount::CODE, rc.place, value, d) {
            Ok(id) => {
                let mut w = rc.place.notice_at(N::BankAccountCreated,
                    format!("рахунок {iban} не знайдено серед рахунків організації — створено «{name}»; заповніть банк у картці"),
                );
                w.account = Some(rc.account.to_string());
                self.report.notice(w);
                self.set_link(ctx, BankAccount::CODE, &format!("iban:{iban}"), id)?;
                Ok(Ok(id))
            }
            Err(e) => Ok(Err(e)),
        }
    }

    /// The cash desk of a row.
    pub(super) fn ref_cash_desk(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        rc: &RowCtx<'_>,
        value: Option<&str>,
    ) -> Result<Res<Id>> {
        if let Some(v) = value {
            if let [one] = self.by_name(&ctx.read(), CashDesk::CODE, v)?.as_slice() {
                return Ok(Ok(*one));
            }
            if !self.req.options.create_missing {
                return Ok(Err(self.not_found(rc.place, "касу", v)));
            }
            return self.new_cash_desk(ctx, rc, v);
        }
        let currencies = self.currency_codes(&ctx.read())?;
        let wanted = self.currency_of(rc.currency.as_ref());
        let candidates = self.find_by(&ctx.read(), CashDesk::CODE, |c| {
            Ok(holder_currency(&c.data, CashDeskData::F.currency, &currencies)? == Some(wanted))
        })?;
        match candidates.as_slice() {
            [one] => Ok(Ok(*one)),
            [] => {
                let name = match rc.currency {
                    Some(_) => format!(
                        "Валютна каса ({})",
                        self.currency_code(rc.currency.as_ref())
                    ),
                    None => "Основна каса".to_string(),
                };
                let r = self.new_cash_desk(ctx, rc, &name)?;
                if r.is_ok() {
                    let mut w = rc.place.notice_at(
                        N::CashDeskDefault,
                        format!("каси для залишку готівки не знайдено — створено «{name}»"),
                    );
                    w.account = Some(rc.account.to_string());
                    self.report.notice(w);
                }
                Ok(r)
            }
            _ => Ok(Err(rc.place.at(
                "cash_desk_ambiguous",
                "в організації кілька кас — укажіть касу в аналітиці",
            ))),
        }
    }

    fn new_cash_desk(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        rc: &RowCtx<'_>,
        name: &str,
    ) -> Result<Res<Id>> {
        let mut d = Desired::named(name);
        d.set_opt(CashDeskData::F.currency, rc.currency.map(Ref::new));
        Ok(self.create_ref(ctx, CashDesk::CODE, rc.place, name, d))
    }

    /// Maps each currency card in the database to its ISO code.
    fn currency_codes(&mut self, ctx: &ReadCtx<'_>) -> Result<HashMap<Id, kernel::Currency>> {
        Ok(self
            .items(ctx, CurrencyCard::CODE)?
            .iter()
            .filter_map(|c| {
                kernel::Currency::parse(&c.code)
                    // saturate: a currency card whose code is not a currency counts as none
                    .ok()
                    .map(|code| (c.id, code))
            })
            .collect())
    }

    /// The tax catalog item of a tax code.
    pub(super) fn ref_tax(&mut self, ctx: &ReadCtx<'_>, code: &str) -> Result<Option<Id>> {
        Ok(self
            .find(ctx, Tax::CODE, |t| t.code == code)?
            .first()
            .copied())
    }

    /// A catalog item by name or code (expense and income items, divisions, cash flow items).
    pub(super) fn ref_plain(
        &mut self,
        ctx: &ReadCtx<'_>,
        ty: &str,
        value: &str,
    ) -> Result<Option<Id>> {
        if let [one] = self.by_name(ctx, ty, value)?.as_slice() {
            return Ok(Some(*one));
        }
        Ok(self.find(ctx, ty, |i| i.code == value)?.first().copied())
    }
}
