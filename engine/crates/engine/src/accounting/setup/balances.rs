//! Step 60 of `org.create`: the balances of the wizard → rows of the opening document.

use crate::acc;
use kernel::{Amount, CurAmount, Entered, Id, Percent, Qty};
use serde_json::{Map, Value, json};

use super::draft::{balance_table_label, blank_balance};
use super::{cur_in, remap, rows};
use crate::accounting::catalogs::{ContractData, CounterpartyData, ItemData};
use crate::accounting::catalogs::{CounterpartyKind, ItemKind};
use crate::accounting::docs::SettlementLine;
use crate::accounting::people::EmployeeData;
use crate::catalog::{CatalogItem, CatalogItemInput};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::fields::{Fields, Row};
use crate::notice::{EngineRecordNotice, Notice};
use crate::platform::setup::{DraftPlace, OpeningRow, SetupDraft, SetupState, SetupStep};
use crate::typed::TypedRow;

use super::labels;

use super::model::{
    AccountBalance, CashBalance, CashHolder, CurrencyGiven, PayrollBalance, SettlementBalance,
    StockBalance, VatRegime,
};

/// The foreign currency of a balances row, read once from the «Валюти» catalog: the card (`id`)
/// goes into the rows and the contract, the ISO code (`code`) into the НБУ rate and the contract
/// name. Hryvnia is `None`, never a `RowCurrency`.
#[derive(Debug, Clone, Copy)]
struct RowCurrency {
    id: Id,
    code: kernel::Currency,
}

/// Step 60: the wizard's balances become rows of the opening document. It also creates the
/// counterparties, contracts, items and employees named inline.
pub(super) struct BalancesStep;

impl BalancesStep {
    fn counterparty(
        ctx: &mut WriteCtx<'_>,
        state: &mut SetupState,
        v: &Value,
        path: &str,
        foreign_currency: bool,
        side: crate::accounting::settlements::Side,
    ) -> Result<Id> {
        if let Some(s) = v.as_str() {
            let id = Id::parse(s)
                .map_err(|_| Error::field(path, "Некоректне посилання на контрагента"))?;
            ctx.catalog_item_of("counterparty", &id)
                .map_err(|_| Error::field(path, "Контрагента не знайдено"))?;
            return Ok(id);
        }
        // saturate: a wizard value that is not an object has no fields (the check of the step
        // reports it)
        let src = v.as_object().cloned().unwrap_or_default();
        let name = src
            .text_of("name", crate::meta::NAME_LABEL)?
            .trim()
            .to_string();
        if name.is_empty() {
            return Err(Error::field(
                format!("{path}.name"),
                "Не заповнено найменування контрагента",
            ));
        }
        let key = format!("counterparty:{}", name.to_lowercase());
        if let Some(id) = state.refs.get(&key) {
            return Ok(*id);
        }
        let code = src.text_at(CounterpartyData::F.edrpou)?.trim().to_string();
        if !code.is_empty()
            && let Some(existing) = Self::by_edrpou(&ctx.read(), &code)?
        {
            state.refs.insert(key, existing.id);
            return Ok(existing.id);
        }
        let mut data = src.clone();
        data.remove("name");
        // A row whose country of registration is not Ukraine (ПК КС) is a nonresident: form 9-ЗЕЗ
        // takes the country from its card.
        let country = data
            .text_at(CounterpartyData::F.country)?
            .trim()
            .to_uppercase();
        if !country.is_empty() {
            data.insert("country".into(), json!(country));
        }
        let kind_field = crate::core_catalogs::CounterpartyData::F.kind;
        // An unknown kind of the row is an error naming the field (the wizard shows it).
        let kind = match data.read(kind_field)? {
            Some(kind) => kind,
            None => {
                // A foreign-currency debt of a party with no Ukrainian code is a nonresident's
                // debt, because a resident has its ЄДРПОУ / РНОКПП; otherwise a nonresident in USD
                // would become «Юридична особа» (our reading, not a norm; Закон № 2473-VIII ст. 1
                // defines residents and nonresidents).
                let nonresident = (!country.is_empty() && country != crate::core_catalogs::UKRAINE)
                    || (code.is_empty() && foreign_currency);
                // A 10-digit РНОКПП belongs to a natural person: a supplier with it is a ФОП (an
                // entrepreneur sells), a buyer is an individual (the students of a training centre
                // are not «ФОП»), unless the row's column «Вид» says otherwise.
                let kind = if nonresident {
                    CounterpartyKind::Nonresident
                } else if code.len() == 10 {
                    match side {
                        crate::accounting::settlements::Side::Customer => CounterpartyKind::Person,
                        crate::accounting::settlements::Side::Supplier => CounterpartyKind::Fop,
                    }
                } else {
                    CounterpartyKind::Legal
                };
                data.write(kind_field, kind);
                kind
            }
        };
        if !kind.is_nonresident() && !country.is_empty() {
            // The country is kept for a nonresident only (a resident is in Ukraine).
            data.remove("country");
        }
        let item = ctx
            .save_catalog_item(
                "counterparty",
                CatalogItemInput {
                    name: Some(name.clone()),
                    data: Some(data),
                    ..Default::default()
                },
            )
            .map_err(|e| remap(e, path))?;
        state.forward(path, ctx.catalog_item_warnings(&item)?);
        // Adds the check of the card field ([`crate::requisites::check_notice`]) if the card has
        // not reported it already.
        let at = format!("{path}.edrpou");
        if let Some(n) =
            crate::requisites::check_notice(crate::meta::FieldCheck::EdrpouOrRnokpp, &code)
            && !state.warnings.iter().any(|w| w.field == at)
        {
            state.notice(n.at(at));
        }
        state.refs.insert(key, item.id);
        state.record("catalog", "counterparty", item.id, &item.name);
        Ok(item.id)
    }

    /// The tax credit of an advance paid to a supplier before the start of accounting.
    ///
    /// ПКУ п. 198.6: an advance gives a tax credit only with a tax invoice registered in ЄРПН; its
    /// date is that of the first event, the payment (п. 198.2). The flag «Вхідну ПН зареєстровано»
    /// (`vatRegistered: true`) records that fact: the server computes the amount that follows from
    /// the law, advance × 20/120 (п. 193.1), as it does for the VAT of an advance received and
    /// inside a debt. An explicit `advanceVat` (another rate, a partial invoice) is kept, with a
    /// warning if it differs. Without the flag, an explicit `advanceVat` is taken as entered (API
    /// calls from before the flag existed); with the flag explicitly off there is no tax credit.
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step; grouping them is a separate refactor"
    )]
    fn supplier_advance_vat(
        ctx: &mut WriteCtx<'_>,
        state: &mut SetupState,
        r: &Map<String, Value>,
        cp: Id,
        advance: Amount,
        given: Entered<Amount>,
        vat_rate: Percent,
        draft: &SetupDraft,
        path: &str,
        i: usize,
    ) -> Result<Amount> {
        let Some(registered) = r.opt_flag_of("vatRegistered", labels::VAT_REGISTERED)? else {
            // Without the flag, only an entered tax credit counts (API calls from before the flag
            // existed).
            return Ok(match given {
                Entered::Value(v) => v,
                Entered::NotEntered => Amount::ZERO,
            });
        };
        if !registered {
            // The contradiction «not registered, but a tax credit» is rejected by the draft
            // validation (`draft.rs`); here only the zero is left.
            return Ok(Amount::ZERO);
        }
        let expected = vat_of_advance(advance, vat_rate);
        let vat = match given {
            Entered::Value(v) => v,
            Entered::NotEntered => {
                state.derive(
                    format!("{path}.advanceVat"),
                    expected,
                    format!(
                        "{} від авансу (ПКУ п. 198.6, 193.1)",
                        rate_fraction(vat_rate)
                    ),
                );
                expected
            }
        };
        let row = i + 1;
        if vat != expected {
            state.notice(
                Notice::new(
                    EngineRecordNotice::SetupAdvancePaidVatDiffers,
                    format!(
                        "Постачальники, рядок {row}: ПК з авансу {} не дорівнює {} × {} = {} (ПКУ п. 198.6, 193.1)",
                        kernel::format_amount_ua(vat),
                        kernel::format_amount_ua(advance),
                        rate_fraction(vat_rate),
                        kernel::format_amount_ua(expected)
                    ),
                )
                .at(format!("{path}.advanceVat")),
            );
        }
        // A non-payer issues no tax invoice (ПКУ п. 201.1), so the card contradicts the flag.
        let party = ctx.catalog_item_of("counterparty", &cp)?.data;
        if !crate::accounting::vat::counterparty_vat_payer_on(&party, draft.opening)? {
            state.notice(
                Notice::new(
                    EngineRecordNotice::SetupInvoiceOfNonPayer,
                    format!(
                        "Постачальники, рядок {row}: позначено «Вхідну ПН зареєстровано», але в картці контрагента на {} він не платник ПДВ — ПН складає лише платник (ПКУ п. 201.1); перевірте статус у картці",
                        kernel::format_date_ua(draft.opening)
                    ),
                )
                .at(format!("{path}.vatRegistered")),
            );
        }
        Ok(vat)
    }

    /// The counterparty with the code ЄДРПОУ / РНОКПП `code`, not marked on deletion: the query
    /// of the key [`COUNTERPARTY_EDRPOU`](crate::platform::storage::tables::COUNTERPARTY_EDRPOU)
    /// (unique, by its index).
    fn by_edrpou(ctx: &ReadCtx<'_>, code: &str) -> Result<Option<CatalogItem>> {
        const BY_EDRPOU: &str = crate::__const_concat!(
            "SELECT id FROM pri_core_catalog_items WHERE ",
            crate::platform::storage::tables::COUNTERPARTY_EDRPOU.condition,
            " AND ",
            crate::platform::storage::tables::COUNTERPARTY_EDRPOU.expr,
            " = ?1"
        );
        let id: Option<Id> = rusqlite::OptionalExtension::optional(
            ctx.conn()
                .prepare_cached(BY_EDRPOU)?
                .query_row([code], |r| r.get(0)),
        )?;
        id.map(|id| ctx.catalog_item(&id)).transpose()
    }

    /// The contract of a row of «Покупці» / «Постачальники»: the one chosen in the row, or else the
    /// main contract that the wizard creates once per (counterparty, kind, currency). A hryvnia one
    /// gets the flag «Основний договір»; a foreign-currency one does not, because the main contract
    /// is in hryvnias only.
    ///
    /// The settlements are in the currency of the contract: the register `settlements` keeps the
    /// amount in the currency of its dimension «Договір» without storing the currency itself (Закон
    /// № 996-XIV ст. 9 ч. 3, НП(С)БО 21 п. 5, 7 «а»), so rows of one counterparty in hryvnia and in
    /// USD need two contracts. The key therefore includes the currency; without it the second row
    /// would get the contract of the first one, and the opening document would reject it. A
    /// contract in a foreign currency carries its code in the name («Основний договір з покупцем
    /// (USD)»), so the accountant can tell them apart in a choice list; the hryvnia contract keeps
    /// the plain name.
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step, as in supplier_advance_vat; grouping them is a separate refactor"
    )]
    fn contract(
        ctx: &mut WriteCtx<'_>,
        state: &mut SetupState,
        org: Id,
        counterparty: crate::typed::Ref<crate::kinds::Counterparty>,
        kind: &str,
        currency: Option<RowCurrency>,
        regime: Option<VatRegime>,
        row: &Map<String, Value>,
        path: &str,
    ) -> Result<Id> {
        let cp = counterparty.id();
        if let Some(id) = row.read(SettlementBalance::F.contract).map_err(|_| {
            Error::field(
                format!("{path}.contract"),
                "Некоректне посилання на договір",
            )
        })? {
            let id = id.id();
            let c = ctx
                .catalog_item_of("contract", &id)
                .map_err(|_| Error::field(format!("{path}.contract"), "Договір не знайдено"))?;
            if c.data.get_id("counterparty")? != Some(cp) {
                return Err(Error::field(
                    format!("{path}.contract"),
                    "Договір укладено з іншим контрагентом",
                ));
            }
            return Ok(id);
        }
        // A row «Без ПДВ» gets a separate contract (`vatMode: NONE`, its payments are not a first
        // event); «з ПДВ» and «звільнено» rows share the contract whose prices follow the rates of
        // the items (VatRegime).
        let without_vat = regime == Some(VatRegime::WithoutVat);
        let mut key = match currency {
            Some(cur) => format!("contract:{cp}:{kind}:{}", cur.id),
            None => format!("contract:{cp}:{kind}"),
        };
        if without_vat {
            key.push_str(":without_vat");
        }
        if let Some(id) = state.refs.get(&key) {
            return Ok(*id);
        }
        let side = if kind == "SALE" {
            crate::accounting::settlements::Side::Customer
        } else {
            crate::accounting::settlements::Side::Supplier
        };
        let mut data = json!({"org": org, "counterparty": cp, "kind": kind});
        // A contract with a nonresident buyer has no default mode «Ціни», and the wizard row names
        // none, so it gets «Експорт», the program's usual treatment of such a debt, flagged for
        // confirmation: the card shows a warning and «Перевірка обліку» lists it
        // (`engine.nonresident_contract_mode_confirmed`) until the accountant decides.
        if kind == "SALE"
            && crate::accounting::settlements::accounts::is_nonresident(&ctx.read(), &cp)?
        {
            data["vatMode"] = json!(crate::accounting::catalogs::ContractVatMode::Export.code());
            data["vatModeConfirmed"] = json!(false);
        }
        let base = crate::accounting::settlements::main_contract::name_of(side);
        let mut name = match currency {
            Some(cur) => {
                data["currency"] = json!(cur.id);
                format!("{base} ({})", cur.code)
            }
            None => {
                // The hryvnia contract is the «Основний договір» of the counterparty, the flag by
                // which documents without a contract find it. A contract that already has the flag
                // is reused if its VAT matches the VAT of the row.
                if let Some(main) = crate::accounting::settlements::main_contract::find(
                    &ctx.read(),
                    &org,
                    counterparty,
                    side,
                )? {
                    let none = main.data.read(ContractData::F.vat_mode)?
                        == Some(crate::accounting::catalogs::ContractVatMode::None);
                    if none == without_vat {
                        state.refs.insert(key, main.id);
                        return Ok(main.id);
                    }
                } else {
                    data["main"] = json!(true);
                }
                base.to_string()
            }
        };
        if without_vat {
            data["vatMode"] = json!(crate::accounting::catalogs::ContractVatMode::None.code());
            name.push_str(" (без ПДВ)");
        }
        let item = ctx
            .save_catalog_item(
                "contract",
                CatalogItemInput {
                    name: Some(name),
                    // saturate: wizard data of another shape counts as none (the step asks for it
                    // again)
                    data: serde_json::from_value(data).ok(),
                    ..Default::default()
                },
            )
            .map_err(|e| remap(e, path))?;
        state.refs.insert(key, item.id);
        state.record("catalog", "contract", item.id, &item.name);
        Ok(item.id)
    }

    /// The currency of a row, given as a code (`"USD"`) or an id (the row's «Валюта» field); `None`
    /// if it is hryvnia or absent. The card is read once: its id goes into the rows, its code into
    /// the rate and the name of the contract.
    fn row_currency(
        ctx: &ReadCtx<'_>,
        currency: Option<CurrencyGiven>,
        path: &str,
    ) -> Result<Option<RowCurrency>> {
        let Some(given) = currency else {
            return Ok(None);
        };
        let given = given.as_str();
        let field = format!("{path}.currency");
        let card = if let Ok(id) = Id::parse(given) {
            ctx.catalog_item_of("currency", &id)
                .map_err(|_| Error::field(field.as_str(), "Валюту не знайдено"))?
        } else {
            if given == crate::info::UAH {
                return Ok(None);
            }
            ctx.catalog_by_code("currency", given)?
                .ok_or_else(|| Error::field(field.as_str(), format!("Невідома валюта «{given}»")))?
        };
        if card.code == crate::info::UAH {
            return Ok(None);
        }
        let code = kernel::Currency::parse(&card.code)
            .map_err(|e| Error::field(field.as_str(), e.to_string()))?;
        Ok(Some(RowCurrency { id: card.id, code }))
    }

    /// The item of a row of «Запаси»: an existing card by its id, or a new one named inline. A new
    /// card without a kind takes it from the account of the row (`stock_account`), so that the
    /// account of the card matches the account of its opening balance: 20x gives «Сировина й
    /// матеріали», 26 «Готова продукція», 25 «Напівфабрикат», 22 «МШП», 28 «Товар» (Інструкція
    /// № 291). A row account that differs from the account the core rule gives the kind
    /// (`stock::kind_accounts`: 203 «Паливо», 282 «Товари в торгівлі») becomes the card's «Рахунок
    /// обліку запасу», so later documents credit the account that holds the balance. A row without
    /// an account uses the card's account by the same rule (the wizard keeps no separate table of
    /// accounts).
    fn item(
        ctx: &mut WriteCtx<'_>,
        state: &mut SetupState,
        v: &Value,
        path: &str,
        stock_account: Option<&str>,
        policy: &crate::info::AccountingPolicy,
    ) -> Result<Id> {
        if let Some(s) = v.as_str() {
            let id = Id::parse(s)
                .map_err(|_| Error::field(path, "Некоректне посилання на номенклатуру"))?;
            ctx.catalog_item_of("item", &id)
                .map_err(|_| Error::field(path, "Номенклатуру не знайдено"))?;
            return Ok(id);
        }
        // saturate: a wizard value that is not an object has no fields (the check of the step
        // reports it)
        let src = v.as_object().cloned().unwrap_or_default();
        let name = src
            .text_of("name", crate::meta::NAME_LABEL)?
            .trim()
            .to_string();
        if name.is_empty() {
            return Err(Error::field(
                format!("{path}.name"),
                "Не заповнено найменування номенклатури",
            ));
        }
        let key = format!("item:{}", name.to_lowercase());
        if let Some(id) = state.refs.get(&key) {
            return Ok(*id);
        }
        let mut data = src.clone();
        data.remove("name");
        let account = stock_account.map(str::trim).filter(|a| !a.is_empty());
        let kind = match src.opt_text_at(ItemData::F.kind)? {
            Some(code) => ItemKind::parse(&code),
            None => account.and_then(ItemKind::of_stock_account),
        };
        if let Some(kind) = kind {
            data.insert("kind".into(), json!(kind.code()));
        }
        if let Some(account) = account
            && src.text_at(ItemData::F.stock_account)?.is_empty()
        {
            let of_kind =
                // saturate: an item without a kind is goods (the default of the card)
                crate::stock::kind_accounts(kind.unwrap_or(ItemKind::Goods), policy)?.stock;
            if of_kind.as_ref().is_none_or(|a| a.code() != account) {
                data.insert("stockAccount".into(), json!(account));
            }
        }
        if let Some(unit) = src.opt_text_at(ItemData::F.unit)?
            && Id::parse(&unit).is_err()
        {
            let u = ctx.catalog_by_code("unit", &unit)?.ok_or_else(|| {
                Error::field(
                    format!("{path}.unit"),
                    format!("Невідома одиниця виміру «{unit}»"),
                )
            })?;
            data.insert("unit".into(), json!(u.id));
        }
        let item = ctx
            .save_catalog_item(
                "item",
                CatalogItemInput {
                    name: Some(name),
                    data: Some(data),
                    ..Default::default()
                },
            )
            .map_err(|e| remap(e, path))?;
        state.refs.insert(key, item.id);
        state.record("catalog", "item", item.id, &item.name);
        Ok(item.id)
    }

    /// The warehouse of a «Запаси» row (a production business keeps materials and products in
    /// different warehouses): an id, a new warehouse given by name (created once per name), or, if
    /// blank, the main one of the step «Склад».
    fn warehouse(
        ctx: &mut WriteCtx<'_>,
        state: &mut SetupState,
        v: Option<&Value>,
        path: &str,
    ) -> Result<Id> {
        use crate::typed::Kind;
        let code = crate::kinds::Warehouse::CODE;
        let name = match v {
            None | Some(Value::Null) => {
                return state
                    .refs
                    .get("warehouse")
                    .copied()
                    .ok_or_else(|| Error::field(path, "Не вказано склад"));
            }
            Some(Value::String(s)) => match Id::parse(s) {
                Ok(id) => {
                    ctx.catalog_item_of(code, &id)
                        .map_err(|_| Error::field(path, "Склад не знайдено"))?;
                    return Ok(id);
                }
                Err(_) => s.trim().to_string(),
            },
            Some(_) => return Err(Error::field(path, "Некоректне посилання на склад")),
        };
        if name.is_empty() {
            return Err(Error::field(path, "Не вказано склад"));
        }
        let key = format!("warehouse:{}", name.to_lowercase());
        if let Some(id) = state.refs.get(&key) {
            return Ok(*id);
        }
        // The main warehouse of the step «Склад» by its name.
        if let Some(main) = state.refs.get("warehouse").copied()
            && ctx.catalog_item_of(code, &main)?.name.to_lowercase() == name.to_lowercase()
        {
            state.refs.insert(key, main);
            return Ok(main);
        }
        let item = ctx
            .save_catalog_item(
                code,
                CatalogItemInput {
                    name: Some(name),
                    ..Default::default()
                },
            )
            .map_err(|e| remap(e, path))?;
        state.refs.insert(key, item.id);
        state.record("catalog", code, item.id, &item.name);
        Ok(item.id)
    }

    fn row(v: Value) -> Row {
        match v {
            Value::Object(m) => m,
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => Row::new(),
        }
    }

    /// The employee of a salary balance: an id, or `{name, rnokpp, hireDate?, salary?, …}`, from
    /// which a card of the new organization is created once per РНОКПП. The employees of a new
    /// organization cannot exist before it, and the analytics of 661 is kept per employee
    /// (Інструкція № 291 рах. 66), so the row needs the card before the opening document is posted.
    fn employee(
        ctx: &mut WriteCtx<'_>,
        state: &mut SetupState,
        org: Id,
        v: &Value,
        path: &str,
    ) -> Result<Id> {
        if let Some(s) = v.as_str() {
            let id = Id::parse(s)
                .map_err(|_| Error::field(path, "Некоректне посилання на працівника"))?;
            ctx.catalog_item_of(crate::accounting::people::employee::EMPLOYEE, &id)
                .map_err(|_| Error::field(path, "Працівника не знайдено"))?;
            return Ok(id);
        }
        // saturate: a wizard value that is not an object has no fields (the check of the step
        // reports it)
        let src = v.as_object().cloned().unwrap_or_default();
        let name = src
            .text_of("name", crate::meta::NAME_LABEL)?
            .trim()
            .to_string();
        if name.is_empty() {
            return Err(Error::field(
                format!("{path}.name"),
                "Не заповнено ПІБ працівника",
            ));
        }
        let rnokpp = src.text_at(EmployeeData::F.rnokpp)?.trim().to_string();
        let key = format!(
            "employee:{}",
            if rnokpp.is_empty() {
                name.to_lowercase()
            } else {
                rnokpp.clone()
            }
        );
        if let Some(id) = state.refs.get(&key) {
            return Ok(*id);
        }
        let mut data = src.clone();
        data.remove("name");
        data.insert("org".into(), json!(org));
        // The kind of employment is a field of the personnel records (`mod-payroll`, «Вид
        // зайнятості»), not of the core card.
        if data.text_of("employmentType", "Вид зайнятості")?.is_empty() {
            data.insert("employmentType".into(), json!("MAIN"));
        }
        let item = ctx
            .save_catalog_item(
                crate::accounting::people::employee::EMPLOYEE,
                CatalogItemInput {
                    name: Some(name),
                    data: Some(data),
                    ..Default::default()
                },
            )
            .map_err(|e| remap(e, path))?;
        state.refs.insert(key, item.id);
        state.record(
            "catalog",
            crate::accounting::people::employee::EMPLOYEE,
            item.id,
            &item.name,
        );
        Ok(item.id)
    }
}

impl SetupStep for BalancesStep {
    fn code(&self) -> &str {
        "balances"
    }
    fn order(&self) -> u32 {
        60
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        let org = state.org()?;
        let b = draft.part("balances");
        // Гроші: Дт 301/311/312 Кт 00, регістр `cash`
        for (i, r) in rows(b.and_then(|b| b.get("cash"))).iter().enumerate() {
            let path = format!("draft.balances.cash[{i}]");
            // saturate: a wizard row that is not an object has no fields (the check of the step
            // reports it)
            let r = r.as_object().cloned().unwrap_or_default();
            if blank_balance("cash", &r) {
                continue;
            }
            let f = CashBalance::F;
            let currency_code = r.read(f.currency)?;
            let currency = Self::row_currency(&ctx.read(), currency_code.clone(), &path)?;
            // The amount in the currency of the row (only a currency row has one).
            let cur_amount = match currency {
                Some(c) => cur_in(&r, f.cur_amount, c.code)?,
                None => None,
            };
            let mut amount = r.read(f.amount)?;
            // saturate(input): a damaged kind of the row counts as blank here (the check of the
            // step reports it)
            let kind = r.read(f.kind).ok().flatten();
            if let (None, Some(c)) = (amount, cur_amount.filter(|c| !c.amount().is_zero())) {
                let field = format!("{path}.amount");
                let (uah, note) = uah_of(ctx, c, draft.opening, &field)?;
                state.derive(field, uah, note);
                amount = Some(uah);
            }
            let mut row = Self::row(
                // saturate: a row without a kind or an amount is blank in the preview (the check of
                // the step reports it)
                json!({"kind": kind.map_or("", CashHolder::code), "amount": amount.unwrap_or(Amount::ZERO)}),
            );
            if let Some(cur) = currency {
                row.insert("currency".into(), json!(cur.id));
                row.insert(
                    "curAmount".into(),
                    // saturate: a row without a currency amount is blank in the preview
                    json!(cur_amount.map_or(Amount::ZERO, CurAmount::amount)),
                );
            }
            if kind == Some(CashHolder::Bank) {
                let holder = match r.get("bankAccount") {
                    Some(Value::Number(n)) => n
                        .as_u64()
                        .and_then(|n| state.refs.get(&format!("bank#{n}")).copied()),
                    Some(Value::String(s)) => match Id::parse(s) {
                        Ok(id) => Some(id),
                        // A bank account is the pair (IBAN, currency): the row's currency picks the
                        // account of a multi-currency IBAN.
                        Err(_) => {
                            let iban = kernel::requisites::normalize_iban(s);
                            let code = currency_code.as_ref().map_or_else(
                                || crate::info::UAH.to_string(),
                                |c| c.as_str().trim().to_uppercase(),
                            );
                            state
                                .refs
                                .get(&format!("bank:{iban}:{code}"))
                                .or_else(|| state.refs.get(&format!("bank:{iban}")))
                                .copied()
                        }
                    },
                    _ => (state.refs.contains_key("bank#0") && !state.refs.contains_key("bank#1"))
                        .then(|| state.refs["bank#0"]),
                };
                let holder = holder.ok_or_else(|| {
                    Error::field(
                        format!("{path}.bankAccount"),
                        format!(
                            "Гроші, рядок {}: не знайдено банківський рахунок — вкажіть його IBAN з кроку «Реквізити»",
                            i + 1
                        ),
                    )
                })?;
                row.insert("bankAccount".into(), json!(holder));
            } else {
                let holder = match r.read(f.cash_desk)? {
                    Some(desk) => desk.id(),
                    None => *state.refs.get("cashDesk").ok_or_else(|| {
                        Error::field(
                            format!("{path}.cashDesk"),
                            "Не створено касу для залишку готівки",
                        )
                    })?,
                };
                row.insert("cashDesk".into(), json!(holder));
            }
            if let Some(a) = r.read(f.account)? {
                row.insert("account".into(), json!(a));
            }
            // No money: the account and its holder are created, and there is nothing to enter.
            if amount.is_none_or(|a| a.is_zero()) && cur_amount.is_none_or(|c| c.amount().is_zero())
            {
                continue;
            }
            state.opening.cash.push(opening_row("cash", i, row, &[]));
        }
        // Покупці і постачальники: Дт 361 / Кт 631, аванси Кт 681 / Дт 371, ПДВ з авансів
        // the basic rate on the opening date (the row «основна» of the list `vat_rates`)
        let vat_rate =
            crate::accounting::vat::VatRates::on(&ctx.read(), draft.opening)?.standard_percent()?;
        for (table, side, contract_kind, label) in [
            ("customers", "CUSTOMER", "SALE", "Покупці"),
            ("suppliers", "SUPPLIER", "PURCHASE", "Постачальники"),
        ] {
            let party_side = if side == "CUSTOMER" {
                crate::accounting::settlements::Side::Customer
            } else {
                crate::accounting::settlements::Side::Supplier
            };
            for (i, r) in rows(b.and_then(|b| b.get(table))).iter().enumerate() {
                let path = format!("draft.balances.{table}[{i}]");
                // saturate: a wizard row that is not an object has no fields (the check of the step
                // reports it)
                let r = r.as_object().cloned().unwrap_or_default();
                if blank_balance(table, &r) {
                    continue;
                }
                let f = SettlementBalance::F;
                let currency = Self::row_currency(&ctx.read(), r.read(f.currency)?, &path)?;
                let cp = Self::counterparty(
                    ctx,
                    state,
                    // saturate: a row without a counterparty is blank in the preview
                    r.get("counterparty").unwrap_or(&Value::Null),
                    &format!("{path}.counterparty"),
                    currency.is_some(),
                    party_side,
                )?;
                let regime = r.read(f.vat_regime)?;
                let contract = Self::contract(
                    ctx,
                    state,
                    org,
                    crate::typed::Ref::new(cp),
                    contract_kind,
                    currency,
                    regime,
                    &r,
                    &path,
                )?;
                // A currency debt without a hryvnia amount is converted at the НБУ rate on the
                // opening date, like the money of «Гроші»; otherwise the row would be rejected with
                // «вкажіть суму боргу або авансу» although the debt in the currency is given.
                let cur_amount = match currency {
                    Some(c) => cur_in(&r, f.cur_amount, c.code)?,
                    None => None,
                };
                let debt = match (r.read(f.debt)?, cur_amount) {
                    (Some(debt), _) => debt,
                    (None, Some(c)) if !c.amount().is_zero() => {
                        let field = format!("{path}.{}", f.debt.name());
                        let (uah, note) = uah_of(ctx, c, draft.opening, &field)?;
                        state.derive(field, uah, note);
                        uah
                    }
                    (None, _) => Amount::ZERO,
                };
                // saturate: a row without an advance has none
                let advance = r.read(f.advance)?.unwrap_or(Amount::ZERO);
                let invoice = (
                    r.read(f.advance_vat_rate)?,
                    r.read(f.advance_invoice_number)?,
                    r.read(f.advance_invoice_date)?,
                );
                let push = |amount: Amount, vat: Amount, state: &mut SetupState| {
                    let mut row = Self::row(json!({
                        "counterparty": cp, "contract": contract, "side": side,
                        "amount": amount, "vatAmount": vat,
                    }));
                    // The tax invoice on a buyer's advance of the previous program.
                    if amount.is_negative() && side == "CUSTOMER" {
                        let s = SettlementLine::F;
                        if let Some(rate) = invoice.0 {
                            row.insert(s.advance_vat_rate.name().into(), json!(rate.code()));
                        }
                        if let Some(n) = &invoice.1 {
                            row.insert(s.advance_invoice_number.name().into(), json!(n));
                        }
                        if let Some(d) = invoice.2 {
                            row.insert(s.advance_invoice_date.name().into(), json!(d));
                        }
                    }
                    if let Some(cur) = currency {
                        row.insert("currency".into(), json!(cur.id));
                        // The draft's `curAmount` is the debt in the currency, never the advance;
                        // otherwise one amount would go to both. A currency advance is rejected by
                        // the draft (`draft::parse_draft`) and, without its amount, by the
                        // document.
                        if !amount.is_negative()
                            && let Some(c) = cur_amount
                        {
                            row.insert("curAmount".into(), json!(c));
                        }
                    }
                    let fields: &[(&str, &str)] = if amount.is_negative() {
                        &[("amount", "advance"), ("vatAmount", "advanceVat")]
                    } else {
                        &[("amount", "debt"), ("vatAmount", "debtVat")]
                    };
                    state
                        .opening
                        .settlements
                        .push(opening_row(table, i, row, fields));
                };
                if !debt.is_zero() {
                    // The debt comes from a shipment made before the start of accounting: the first
                    // event has already happened (ПКУ п. 187.1 for sales, п. 198.2 for purchases)
                    // and its VAT was charged or credited in the previous accounting system, so no
                    // VAT entry is posted here. The row's `vatAmount` only describes the VAT inside
                    // the debt (the opening document records the first event from it). An entered
                    // VAT amount, 0 included (an exempt supply, ст. 197 ПКУ, or another rate), is
                    // taken as entered; if none is entered, it follows the VAT of the row.
                    let given: Entered<Amount> = r.read(f.debt_vat)?.into();
                    let vat = if !draft.vat_payer {
                        Amount::ZERO
                    } else if let Entered::Value(given) = given {
                        given
                    } else if !VatRegime::taxed(regime) {
                        Amount::ZERO
                    } else {
                        crate::opening::debt_vat_default(
                            &ctx.read(),
                            &crate::opening::OpeningDebt {
                                org_vat_payer: draft.vat_payer,
                                counterparty: &cp,
                                contract: Some(&contract),
                                side,
                                currency: currency.as_ref().map(|c| &c.id),
                                amount: debt,
                                on: draft.opening,
                            },
                        )?
                    };
                    push(debt, vat, state);
                }
                if !advance.is_zero() {
                    // «не введено» is not 0: a typed 0 is kept as typed.
                    let given: Entered<Amount> = r.read(f.advance_vat)?.into();
                    let vat = if !draft.vat_payer {
                        Amount::ZERO
                    } else if !VatRegime::taxed(regime) {
                        // Exempt or without VAT: no VAT of the advance (the draft refuses one
                        // entered).
                        Amount::ZERO
                    } else if side == "CUSTOMER" {
                        // ПКУ п. 187.1: an advance received is the first event, so the tax
                        // liability arises on it: VAT = advance × 20/120 (п. 193.1), or at the rate
                        // of its tax invoice if the row gives one. The percentage of the rate is
                        // `None` for a rate without VAT (ст. 195, 197).
                        let percent = match invoice.0 {
                            Some(r) if r.is_taxed() => Some(
                                crate::accounting::vat::VatRates::on(&ctx.read(), draft.opening)?
                                    .percent(r)
                                    .ok_or_else(|| {
                                        Error::field(
                                            format!("{path}.advanceVatRate"),
                                            format!(
                                                "Ставка «{}» на {} не діє",
                                                r.label(),
                                                kernel::format_date_ua(draft.opening)
                                            ),
                                        )
                                    })?,
                            ),
                            Some(_) => None,
                            None => Some(vat_rate),
                        };
                        // A rate without VAT (ст. 195, 197) means there is no VAT inside the
                        // advance.
                        let expected = match percent {
                            Some(p) => vat_of_advance(advance, p),
                            None => Amount::ZERO,
                        };
                        let vat = match given {
                            Entered::Value(v) => v,
                            Entered::NotEntered => {
                                state.derive(
                                    format!("{path}.{}", f.advance_vat.name()),
                                    expected,
                                    format!(
                                        "{} від авансу (ПКУ п. 187.1, 193.1)",
                                        match percent {
                                            Some(p) => rate_fraction(p),
                                            None => "0".to_string(),
                                        }
                                    ),
                                );
                                expected
                            }
                        };
                        if vat != expected {
                            state.notice(
                                Notice::new(
                                    EngineRecordNotice::SetupAdvanceReceivedVatDiffers,
                                    format!(
                                        "{label}, рядок {}: ПДВ з авансу {} не дорівнює {} × {} = {} (ПКУ п. 187.1)",
                                        i + 1,
                                        kernel::format_amount_ua(vat),
                                        kernel::format_amount_ua(advance),
                                        match percent {
                                            Some(p) => rate_fraction(p),
                                            None => "0".to_string(),
                                        },
                                        kernel::format_amount_ua(expected)
                                    ),
                                )
                                .at(format!("{path}.advanceVat")),
                            );
                        }
                        vat
                    } else {
                        Self::supplier_advance_vat(
                            ctx, state, &r, cp, advance, given, vat_rate, draft, &path, i,
                        )?
                    };
                    push(-advance, vat, state);
                    if !vat.is_zero() {
                        // The VAT of an advance stays on 643 / 644 until the shipment (Інструкція
                        // до Плану рахунків, наказ МФУ № 291; the scheme of `mod-vat`):
                        // * received (customer): the tax invoice booked the liability Дт 643 Кт
                        //   641, and the shipment closes it with Дт 70x Кт 643 → debit balance;
                        // * paid (supplier, ПН registered): the tax credit was taken with Дт 641 Кт
                        //   644 (п. 198.2, 198.6 ПКУ), and the receipt closes it with Дт 644 Кт 631
                        //   → credit balance.
                        let (account, side_key) = if side == "CUSTOMER" {
                            (crate::acc::TAX_LIABILITIES.code(), "dr")
                        } else {
                            (crate::acc::TAX_CREDIT.code(), "cr")
                        };
                        let mut line = json!({
                            "account": account, side_key: vat, "sub1": cp, "sub2": contract,
                        });
                        // Marks the VAT of an advance received as «ПДВ авансу».
                        if side == "CUSTOMER" {
                            line["sub3"] = json!(crate::accounting::vat::balance_kind::kind_id(
                                ctx,
                                crate::accounting::vat::Kind643::Advance,
                            )?);
                        }
                        state.opening.accounts.push(opening_row(
                            table,
                            i,
                            Self::row(line),
                            &[
                                ("dr", "advanceVat"),
                                ("cr", "advanceVat"),
                                ("sub1", "counterparty"),
                                ("sub2", "contract"),
                            ],
                        ));
                    }
                }
            }
        }
        // «Запаси»: Дт 20x/22/25/26/28x Кт 00 by the account rule of the items, register `stock`
        // (the batch is the opening balances document).
        let stock_rows = rows(b.and_then(|b| b.get("stock")));
        let policy = if stock_rows.is_empty() {
            None
        } else {
            Some(crate::accounting::policy::PolicyReadExt::policy(
                &ctx.read(),
                &org,
                draft.opening,
            )?)
        };
        for (i, r) in stock_rows.iter().enumerate() {
            let path = format!("draft.balances.stock[{i}]");
            // saturate: a row of the wizard that is no object has no fields (the check of the step
            // names it)
            let r = r.as_object().cloned().unwrap_or_default();
            if blank_balance("stock", &r) {
                continue;
            }
            let f = StockBalance::F;
            let account = r.read(f.account)?;
            let item = Self::item(
                ctx,
                state,
                // saturate: a row without an item is blank in the preview
                r.get("item").unwrap_or(&Value::Null),
                &format!("{path}.item"),
                account.as_deref(),
                policy
                    .as_ref()
                    .ok_or_else(|| Error::internal("політику не прочитано"))?,
            )?;
            let wh = Self::warehouse(ctx, state, r.get("warehouse"), &format!("{path}.warehouse"))?;
            // saturate: a row without a quantity has none (the check of the step names it)
            let qty = r.read(f.qty)?.unwrap_or(Qty::ZERO);
            // saturate: a row without an amount has none (the check of the step names it)
            let amount = r.read(f.amount)?.unwrap_or(Amount::ZERO);
            // No stock: the card of the item is created, and there is nothing to enter.
            if qty.is_zero() && amount.is_zero() {
                continue;
            }
            let mut row = Self::row(json!({
                "warehouse": wh, "item": item, "qty": qty, "amount": amount,
            }));
            if let Some(a) = account {
                row.insert("account".into(), json!(a));
            }
            state.opening.stock.push(opening_row("stock", i, row, &[]));
        }
        // «Зарплата»: Кт 661 (or another account 66) by employee, whose card is created here
        // (Інструкція № 291 рах. 66: analytical accounting for each employee).
        for (i, r) in rows(b.and_then(|b| b.get("payroll"))).iter().enumerate() {
            let path = format!("draft.balances.payroll[{i}]");
            // saturate: a wizard row that is not an object has no fields (the check of the step
            // reports it)
            let r = r.as_object().cloned().unwrap_or_default();
            if blank_balance("payroll", &r) {
                continue;
            }
            let f = PayrollBalance::F;
            let employee = Self::employee(
                ctx,
                state,
                org,
                // saturate: a row without an employee is blank in the preview
                r.get("employee").unwrap_or(&Value::Null),
                &format!("{path}.employee"),
            )?;
            // No debt: the card of the employee is created, and there is nothing to enter.
            let Some(amount) = r.read(f.amount)?.filter(|a| !a.is_zero()) else {
                continue;
            };
            let account = r
                .read(f.account)?
                .unwrap_or_else(|| acc::WAGES.code().to_string());
            // A salary debt is a credit balance; a negative amount is an overpayment (debit).
            let (side, value) = if amount.is_negative() {
                ("dr", -amount)
            } else {
                ("cr", amount)
            };
            let row = Self::row(json!({
                "account": account, side: value, "sub1": employee,
            }));
            state.opening.accounts.push(opening_row(
                "payroll",
                i,
                row,
                &[("dr", "amount"), ("cr", "amount"), ("sub1", "employee")],
            ));
        }
        // Capital, taxes and other accounts. An account whose balance a module keeps split by its
        // own analytics (471: vacation pay and ЄСВ) gets the module's rows
        // (`SetupStep::opening_account_rows`).
        let steps = ctx.app().setup_steps().to_vec();
        for (i, r) in rows(b.and_then(|b| b.get("accounts"))).iter().enumerate() {
            // saturate: a wizard row that is not an object has no fields (the check of the step
            // reports it)
            let mut row = r.as_object().cloned().unwrap_or_default();
            if blank_balance("accounts", &row) {
                continue;
            }
            let path = format!("draft.balances.accounts[{i}]");
            let mut parts = None;
            for s in &steps {
                parts = s.opening_account_rows(&ctx.read(), &row, &path)?;
                if parts.is_some() {
                    break;
                }
            }
            if let Some(parts) = parts {
                let parts = parts
                    .into_iter()
                    .map(|row| opening_row("accounts", i, row, &[]));
                state.opening.accounts.extend(parts);
                continue;
            }
            // A balance of zero: there is nothing to enter.
            let f = AccountBalance::F;
            let none = |a: Option<Amount>| a.is_none_or(|a| a.is_zero());
            if none(row.read(f.dr)?) && none(row.read(f.cr)?) {
                continue;
            }
            row.retain(|k, _| {
                matches!(
                    k.as_str(),
                    "account"
                        | "dr"
                        | "cr"
                        | "sub1"
                        | "sub2"
                        | "sub3"
                        | "qty"
                        | "currency"
                        | "curAmount"
                )
            });
            state
                .opening
                .accounts
                .push(opening_row("accounts", i, row, &[]));
        }
        Ok(())
    }
}

/// The row `row` of the opening document made of the row `index` of the draft's table `table`;
/// `fields` are the fields of the draft row that the document names otherwise (`(document,
/// draft)`).
fn opening_row(
    table: &'static str,
    index: usize,
    row: Row,
    fields: &'static [(&'static str, &'static str)],
) -> OpeningRow {
    OpeningRow {
        row,
        from: DraftPlace {
            path: format!("draft.balances.{table}[{index}]"),
            label: match balance_table_label(table) {
                Some(label) => format!("{label}, рядок {}", index + 1),
                None => format!("рядок {}", index + 1),
            },
            fields,
        },
    }
}

/// Converts an amount in a currency to hryvnias at the НБУ rate on `on` (НП(С)БО 21 п. 7 «а»: a
/// monetary item at the date of the balance sheet is measured at the rate of that date, here the
/// money and debts of the opening balances). This is the only place where the wizard converts a
/// currency into hryvnias. If there is no rate on that date, the field `field` is rejected (the
/// accountant may enter the hryvnias instead); any other error is passed through as it is.
fn uah_of(
    ctx: &WriteCtx<'_>,
    cur: CurAmount,
    on: chrono::NaiveDate,
    field: &str,
) -> Result<(Amount, String)> {
    let currency = cur.currency();
    let code = currency.as_str();
    let refused = |e: Error| {
        if let Error::Business(m) = e {
            Error::field(field, m)
        } else {
            e
        }
    };
    let rate = ctx.rate(code, on).map_err(refused)?;
    let uah = ctx.to_uah(code, cur.amount(), on).map_err(refused)?;
    Ok((
        uah,
        format!(
            "за курсом НБУ {} грн за 1 {code} на {}",
            rate.to_string().replace('.', ","),
            kernel::format_date_ua(on)
        ),
    ))
}

/// The fraction of the VAT inside an amount with VAT, as the accountant reads it: `20/120`.
fn rate_fraction(rate: Percent) -> String {
    let p = rate.value().normalize();
    format!("{p}/{}", p + Percent::HUNDRED.value())
}

/// The VAT inside an advance (an amount with VAT, ПКУ п. 187.1 / 198.6: the first event is the
/// payment), at `rate`, to the kopeck (`advance × 20/120`, п. 193.1).
fn vat_of_advance(advance: Amount, rate: Percent) -> Amount {
    kernel::GrossAmount::from_amount(advance)
        .split_vat(rate, kernel::Rounding::Kopeck)
        .vat()
}
