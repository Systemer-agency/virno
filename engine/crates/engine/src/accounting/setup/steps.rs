//! The core steps of `org.create` (order): 10 organization, 15 Дія Сіті, 20 policy, 30 bank
//! accounts and cash desk, 40 warehouse, 50 sub-accounts, 70 opening document, then the turnovers
//! before the start and the tax status, 90 period lock, 95 preferences; 60 balances is
//! [`super::balances`].

use chrono::Datelike;
use kernel::Id;
use serde_json::{Map, Value, json};

use super::draft::{blank_balance, diia_city_of, diia_city_special_from};
use super::{obj, register_gl_mismatches, remap, rows};
use crate::accounting::cash::BankAccountData;
use crate::accounting::catalogs::OrganizationData;
use crate::accounting::policy::PolicyWriteExt;
use crate::accounting::tax_profile::diia_city::DiiaCityWriteExt;
use crate::accounts::Account;
use crate::catalog::CatalogItemInput;
use crate::ctx::WriteCtx;
use crate::diia_city::DiiaCityStatus;
use crate::document::Document;
use crate::error::{Error, FieldError, Result};
use crate::fields::{Fields, Row};
use crate::info::AccountingPolicy;
use crate::meta::FieldCheck;
use crate::notice::{EngineRecordNotice, Notice};
use crate::platform::setup::{DraftPlace, SetupDraft, SetupState, SetupStep, opening_error};
use crate::typed::TypedRow;

use super::labels;

/// Step 10: the organization with its kind, profile and start of accounting.
pub(super) struct OrganizationStep;

/// The organization profile flags that the wizard writes into the card. The wizard asks «Є
/// транспорт» (a large area); «Комісія і переробка» is a card-only flag that the wizard sends as an
/// explicit `false`, because a card without the key keeps the profile of old cards
/// (`PROFILE_DEFAULTS`).
pub const PROFILE_FLAGS: &[&str] = &[
    "hasInventory",
    "hasProduction",
    "hasRetail",
    "hasEmployees",
    "hasForeignCurrency",
    "hasFixedAssets",
    // Written when the wizard sends them; a draft without them keeps the modules (the profile
    // default of a card without the key)
    "hasTransport",
    "hasConsignment",
];

impl SetupStep for OrganizationStep {
    fn code(&self) -> &str {
        "organization"
    }
    fn order(&self) -> u32 {
        10
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        // saturate: a wizard without the «organization» part has none of its fields (the step asks
        // for them)
        let src = obj(draft.part("organization")).cloned().unwrap_or_default();
        let name = src.text_of("name", labels::ORG_NAME)?.trim().to_string();
        let mut data: Row = src.clone();
        data.remove("name");
        data.insert("kind".into(), json!(draft.kind));
        // Derived from the tax system and the rate (one fact, one source: `parse_draft`).
        data.insert("vatPayer".into(), json!(draft.vat_payer));
        data.insert("accountingStartDate".into(), json!(draft.start));
        for flag in PROFILE_FLAGS {
            if let Some(v) = obj(draft.part("profile")).and_then(|p| p.get(*flag)) {
                data.insert((*flag).into(), v.clone());
            }
        }
        // J0500111 R085G3: a resident's ЄСВ payer kind follows from the `diia_city_status` status,
        // so no field of the card keeps it.
        if draft.is_fop() && !data.contains_key("hasProduction") {
            data.insert("hasProduction".into(), json!(false));
        }
        let item = ctx
            .save_catalog_item(
                "organization",
                CatalogItemInput {
                    name: Some(name.clone()),
                    data: Some(data),
                    ..Default::default()
                },
            )
            .map_err(|e| remap(e, "draft.organization"))?;
        state.forward("draft.organization", ctx.catalog_item_warnings(&item)?);
        // Details the organization type may not check itself: adds the check of the card field
        // ([`crate::requisites::check_notice`]) if the card has not reported it already.
        let code = item.data.text_at(OrganizationData::F.edrpou)?;
        let check = if draft.is_fop() {
            FieldCheck::Rnokpp
        } else {
            FieldCheck::Edrpou
        };
        for (field, check, value) in [
            ("edrpou", check, code),
            (
                "ipn",
                FieldCheck::Ipn,
                item.data.text_at(OrganizationData::F.ipn)?,
            ),
        ] {
            let path = format!("draft.organization.{field}");
            if let Some(n) = crate::requisites::check_notice(check, &value)
                && !state.warnings.iter().any(|w| w.field == path)
            {
                state.notice(n.at(path));
            }
        }
        state.org = Some(item.id);
        state.record("catalog", "organization", item.id, &item.name);
        Ok(())
    }
}

/// Step 15: the status of a Дія Сіті resident, a `diia_city_status` record from the date of entry
/// in the register, with the profit tax regime (загальні умови: ст. 134 ПКУ; особливі умови:
/// податок на виведений капітал, п. 141.10 ПКУ). A later change of regime or loss of the status is
/// a new record in the organization card (`org.diiaCityStatus.set`).
pub(super) struct DiiaCityStep;

impl SetupStep for DiiaCityStep {
    fn code(&self) -> &str {
        "diia_city"
    }
    fn order(&self) -> u32 {
        15
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        let Some(Ok(status)) = diia_city_of(&draft.raw) else {
            return Ok(());
        };
        let org = state.org()?;
        // `parse_draft` rejects a status without the date; this is the same rejection in case one
        // ever gets here.
        let from = status.status_date.ok_or_else(|| {
            Error::field(
                "draft.diiaCity.statusDate",
                "Вкажіть дату внесення організації до реєстру резидентів Дія Сіті",
            )
        })?;
        if status.profit_regime == crate::diia_city::ProfitRegime::Special {
            // The special conditions start from the quarter after the entry in the register
            // (пп. 141.10.2 ПКУ): the general conditions up to then.
            let general = DiiaCityStatus {
                profit_regime: crate::diia_city::ProfitRegime::General,
                ..status.clone()
            };
            // The profile warnings come with the draft (`SetupDraft::warnings`).
            ctx.set_diia_city_status(&org, from, &general)
                .map_err(|e| remap(e, "draft.diiaCity"))?;
            // Uses the transition date the wizard asks for («Особливі умови з»), else the first day
            // of the quarter after the entry.
            let special_from = diia_city_special_from(&draft.raw)
                // saturate: a wizard value that does not parse counts as none (the step asks for it
                // again)
                .ok()
                .flatten()
                .unwrap_or_else(|| crate::diia_city::after_quarter_of(from));
            ctx.set_diia_city_status(&org, special_from, &status)
                .map_err(|e| remap(e, "draft.diiaCity"))?;
            return Ok(());
        }
        ctx.set_diia_city_status(&org, from, &status)
            .map_err(|e| remap(e, "draft.diiaCity"))?;
        Ok(())
    }
}

/// Step 85: «Податковий статус» at the start of accounting for a legal entity on the general
/// system. The status of a single tax payer or a ФОП comes with the part of the module that keeps
/// it (`fop`, 80). A ТОВ on the general system gets the INITIAL status of the draft (the tax system
/// and the VAT status), so it has a dated VAT status from its first day in the program.
pub(super) struct TaxStatusStep;

impl SetupStep for TaxStatusStep {
    fn code(&self) -> &str {
        "tax_status"
    }
    fn order(&self) -> u32 {
        85
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        use crate::accounting::tax_profile::status_doc::{self, StatusReason, TaxStatusHeader};
        use crate::typed::TypedRow;
        let org = state.org()?;
        if !status_doc::timeline(&ctx.read(), &org)?.is_empty() {
            return Ok(());
        }
        // The profile of the draft (checked while it was parsed), not the card the step 10 wrote.
        let kind = if draft.is_fop() {
            crate::accounting::catalogs::OrgKind::Fop
        } else {
            crate::accounting::catalogs::OrgKind::Legal
        };
        let system = match draft
            .part("organization")
            .and_then(|o| {
                o.get(
                    <crate::accounting::catalogs::OrganizationData as crate::typed::FieldSet>::F
                        .tax_system
                        .name(),
                )
            })
            .filter(|v| !v.is_null())
        {
            // Uses the declared default of the card field (`default_value("GENERAL")`), which the
            // card written by step 10 has too.
            None => crate::accounting::catalogs::OrgTaxSystem::General,
            Some(v) => v
                .as_str()
                .and_then(crate::accounting::catalogs::OrgTaxSystem::parse)
                .ok_or_else(|| {
                    Error::field(
                        "draft.organization.taxSystem",
                        "Невідома система оподаткування",
                    )
                })?,
        };
        if kind != crate::accounting::catalogs::OrgKind::Legal
            || system != crate::accounting::catalogs::OrgTaxSystem::General
        {
            return Ok(());
        }
        let rate = ctx
            .app()
            .setup_steps()
            .iter()
            .find_map(|s| s.rate3(&draft.raw))
            .and_then(|r| r.rate3());
        let tax = crate::accounting::tax_profile::OrgTax::of_parts(
            kind,
            system,
            rate,
            draft.vat_payer,
            None,
        )
        .map_err(|p| {
            Error::field(
                "draft.organization.taxSystem",
                p.into_iter()
                    .map(|p| p.message)
                    .collect::<Vec<_>>()
                    .join("; "),
            )
        })?;
        let (system, group, rate) = status_doc::doc::parts_of(tax);
        let f = TaxStatusHeader::F;
        let mut doc = Document::new(status_doc::TAX_STATUS_CODE, org, draft.start);
        doc.comment = "Податковий статус на початок обліку (майстер «Нова організація»)".into();
        doc.header.write(f.reason, StatusReason::Initial);
        doc.header.write(f.system, system);
        if let Some(g) = group {
            doc.header.write(f.group, g);
        }
        if let Some(r) = rate {
            doc.header.write(f.rate, r);
        }
        doc.header
            .insert(f.vat_payer.name().into(), json!(tax.vat_payer()));
        // This is the only source of the date of registration as a VAT payer (СЕА ПДВ reads it from
        // the status).
        if let Some(on) = draft.vat_registered_on.filter(|_| tax.vat_payer()) {
            doc.header.write(f.vat_registered_on, on);
        }
        let saved = ctx
            .save_document(doc, true)
            .map_err(|e| remap(e, "draft.organization"))?;
        state.documents.push(saved.id);
        state.created.push(crate::platform::setup::SetupCreated {
            kind: "document".into(),
            object_type: status_doc::TAX_STATUS_CODE.into(),
            id: saved.id.to_string(),
            name: saved.number.clone(),
        });
        Ok(())
    }
}

/// Step 20: the accounting policy from the start date, for legal entities (Закон 996-XIV ст. 8: the
/// enterprise sets its accounting policy itself; a ФОП keeps no accounting, ст. 2).
pub(super) struct PolicyStep;

impl SetupStep for PolicyStep {
    fn code(&self) -> &str {
        "policy"
    }
    fn order(&self) -> u32 {
        20
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        if draft.is_fop() {
            return Ok(());
        }
        let org = state.org()?;
        // Takes the defaults of a new organization with the draft's profile: each option declares
        // its own (`PolicyOption::default_for`: production gives the weighted average, a new legal
        // entity gives classes 8 and 9). A draft that names an option keeps it, and a value equal
        // to the metadata default is not written, since a record without the option reads as that
        // default.
        let mut raw = match draft.part("policy") {
            // With no policy choice in the draft, every option takes its default below.
            None => serde_json::Map::new(),
            Some(Value::Object(p)) => p.clone(),
            Some(_) => {
                return Err(Error::field(
                    "draft.policy",
                    "Облікова політика чернетки має бути набором параметрів",
                ));
            }
        };
        let profile = super::defaults::DraftProfile::of_setup(ctx.app(), draft)?;
        for o in ctx.app().policy_options().filter(|o| o.setup) {
            let Some(value) = o.default_for(&profile) else {
                continue;
            };
            if Some(&value) == o.field.default.as_ref() {
                continue;
            }
            super::defaults::put_absent(&mut raw, &o.key(), value);
        }
        let policy: AccountingPolicy = serde_json::from_value(Value::Object(raw))
            .map_err(|e| Error::field("draft.policy", crate::error::invalid_params_text(&e)))?;
        // Normalizes every key to a single form.
        let policy = policy.normalized(ctx.app());
        let warnings = ctx
            .set_policy_with_warnings(&org, draft.start, &policy)
            .map_err(|e| e.with_field_prefix("draft"))?;
        state.forward("draft", warnings);
        Ok(())
    }
}

/// Step 30: the bank accounts (current and СЕА ПДВ) and the main cash desk. The catalog types
/// belong to `mod-cash`; without it the step fails only if the draft asks for them.
pub(super) struct MoneyStep;

impl SetupStep for MoneyStep {
    fn code(&self) -> &str {
        "money"
    }
    fn order(&self) -> u32 {
        30
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        let org = state.org()?;
        let banks = rows(draft.part("bankAccounts"));
        let cash_rows = rows(draft.part("balances").and_then(|b| b.get("cash")));
        let has_bank_type = ctx.app().catalog_meta("bank_account").is_some();
        let has_cash_type = ctx.app().catalog_meta("cash_desk").is_some();
        if !banks.is_empty() && !has_bank_type {
            return Err(Error::field(
                "draft.bankAccounts",
                "Модуль «Банк і каса» не підключено: банківські рахунки створити неможливо",
            ));
        }
        // Accounts with one IBAN in several currencies (a multicurrency account) get the currency
        // in their names: «Поточний рахунок UA53… (USD)».
        let iban_of = |b: &Value| {
            kernel::requisites::normalize_iban(
                // saturate: a row without an IBAN has a blank one (the check of the step reports
                // it)
                b.get("iban").and_then(Value::as_str).unwrap_or_default(),
            )
        };
        let repeated = |iban: &str| banks.iter().filter(|&b| iban_of(b) == iban).count() > 1;
        for (i, b) in banks.iter().enumerate() {
            // saturate: a wizard value that is not an object has no fields (the check of the step
            // reports it)
            let b = b.as_object().cloned().unwrap_or_default();
            let iban = kernel::requisites::normalize_iban(&b.text_at(BankAccountData::F.iban)?);
            let kind = match b.text_at(BankAccountData::F.kind)?.as_str() {
                "" => "CURRENT".to_string(),
                k => k.to_string(),
            };
            let mut data: Row = b.clone();
            data.remove("name");
            data.insert("org".into(), json!(org));
            data.insert("iban".into(), json!(iban));
            data.insert("kind".into(), json!(kind));
            if let Some(code) = b.opt_text_at(BankAccountData::F.currency)?
                && Id::parse(&code).is_err()
            {
                let cur = ctx
                    .require_catalog_by_code("currency", &code)
                    .map_err(|_| {
                        Error::field(
                            format!("draft.bankAccounts[{i}].currency"),
                            format!("Невідома валюта «{code}»"),
                        )
                    })?;
                data.insert("currency".into(), json!(cur.id));
            }
            let name = match b.text_of("name", crate::meta::NAME_LABEL)?.trim() {
                "" if kind == "VAT" => {
                    "Рахунок у системі електронного адміністрування ПДВ".to_string()
                }
                "" if repeated(&iban) => {
                    let code = match data.get("currency").and_then(Value::as_str) {
                        Some(id) => match Id::parse(id) {
                            Ok(id) => {
                                ctx.read()
                                    .catalog_item_of(crate::accounting::catalogs::CURRENCY, &id)?
                                    .code
                            }
                            // A code the step did not turn into an id is the code itself.
                            Err(_) => id.to_string(),
                        },
                        None => crate::info::UAH.to_string(),
                    };
                    format!("Поточний рахунок {iban} ({code})")
                }
                "" => format!("Поточний рахунок {iban}"),
                n => n.to_string(),
            };
            let item = ctx
                .save_catalog_item(
                    "bank_account",
                    CatalogItemInput {
                        name: Some(name),
                        data: Some(data),
                        ..Default::default()
                    },
                )
                .map_err(|e| remap(e, &format!("draft.bankAccounts[{i}]")))?;
            let currency = match item.data.get_id("currency")? {
                Some(id) => ctx.read().catalog_item_of("currency", &id)?.code,
                None => crate::info::UAH.to_string(),
            };
            state
                .refs
                .insert(format!("bank:{iban}:{currency}"), item.id);
            state.refs.entry(format!("bank:{iban}")).or_insert(item.id);
            state.refs.insert(format!("bank#{i}"), item.id);
            state.record("catalog", "bank_account", item.id, &item.name);
        }
        let wants_cash = cash_rows.iter().any(|r| {
            r.as_object().is_some_and(|r| !blank_balance("cash", r))
                && r.get("kind").and_then(Value::as_str) == Some("CASH")
                && r.get("cashDesk").is_none_or(Value::is_null)
        });
        if has_cash_type {
            // «Основна каса» is always created.
            // saturate: a wizard without the «cashDesk» part has none of its fields (the step asks
            // for them)
            let src = obj(draft.part("cashDesk")).cloned().unwrap_or_default();
            let name = match src.text_of("name", crate::meta::NAME_LABEL)?.trim() {
                "" => "Основна каса".to_string(),
                n => n.to_string(),
            };
            let mut data = src.clone();
            data.remove("name");
            data.insert("org".into(), json!(org));
            let item = ctx
                .save_catalog_item(
                    "cash_desk",
                    CatalogItemInput {
                        name: Some(name),
                        data: Some(data),
                        ..Default::default()
                    },
                )
                .map_err(|e| remap(e, "draft.cashDesk"))?;
            state.refs.insert("cashDesk".into(), item.id);
            state.record("catalog", "cash_desk", item.id, &item.name);
        } else if wants_cash {
            return Err(Error::field(
                "draft.balances.cash",
                "Модуль «Банк і каса» не підключено: касу створити неможливо",
            ));
        }
        Ok(())
    }
}

/// Step 40: the main warehouse, when the organization keeps inventory.
pub(super) struct WarehouseStep;

impl SetupStep for WarehouseStep {
    fn code(&self) -> &str {
        "warehouse"
    }
    fn order(&self) -> u32 {
        40
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        let stock = rows(draft.part("balances").and_then(|b| b.get("stock")));
        let needs_default = stock
            .iter()
            .filter(|r| r.as_object().is_some_and(|r| !blank_balance("stock", r)))
            .any(|r| r.get("warehouse").is_none_or(Value::is_null));
        if !(draft.flag(OrganizationData::F.has_inventory, !draft.is_fop())? || needs_default) {
            return Ok(());
        }
        // saturate: a wizard without the «warehouse» part has none of its fields (the step asks for
        // them)
        let src = obj(draft.part("warehouse")).cloned().unwrap_or_default();
        let name = match src.text_of("name", crate::meta::NAME_LABEL)?.trim() {
            "" => "Основний склад".to_string(),
            n => n.to_string(),
        };
        let mut data = src.clone();
        data.remove("name");
        let item = ctx
            .save_catalog_item(
                "warehouse",
                CatalogItemInput {
                    name: Some(name),
                    data: Some(data),
                    ..Default::default()
                },
            )
            .map_err(|e| remap(e, "draft.warehouse"))?;
        state.refs.insert("warehouse".into(), item.id);
        state.record("catalog", "warehouse", item.id, &item.name);
        Ok(())
    }
}

/// Step 50: sub-accounts added to the chart of Наказ 291 (the chart itself cannot be changed).
pub(super) struct SubaccountsStep;

impl SetupStep for SubaccountsStep {
    fn code(&self) -> &str {
        "subaccounts"
    }
    fn order(&self) -> u32 {
        50
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        for a in rows(draft.part("subaccounts")) {
            // saturate: a wizard value that is not an object has no fields (the check of the step
            // reports it)
            let a = a.as_object().cloned().unwrap_or_default();
            let parent = ctx
                .account(&a.text_of("parent", labels::SUBACCOUNT_PARENT)?)?
                .ok_or_else(|| Error::internal("батьківський рахунок перевірено раніше"))?;
            let account = Account {
                code: a.text_of("code", labels::SUBACCOUNT_CODE)?,
                name: a
                    .text_of("name", labels::SUBACCOUNT_NAME)?
                    .trim()
                    .to_string(),
                kind: parent.kind,
                parent_code: Some(parent.code.clone()),
                quantitative: a
                    .opt_flag_of("quantitative", labels::SUBACCOUNT_QUANTITATIVE)?
                    // saturate: a sub-account without its own flag takes the flag of its parent
                    // account
                    .unwrap_or(parent.quantitative),
                currency: a
                    .opt_flag_of("currency", labels::SUBACCOUNT_CURRENCY)?
                    // saturate: a sub-account without its own flag takes the flag of its parent
                    // account
                    .unwrap_or(parent.currency),
                off_balance: parent.off_balance,
                subconto: match a.get("subconto").and_then(Value::as_array) {
                    Some(k) => k
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect(),
                    None => parent.subconto.clone(),
                },
            };
            ctx.upsert_account(&account)?;
            state.record("account", "account", &account.code, &account.name);
        }
        Ok(())
    }
}

/// Step 70: the posted «Введення залишків» on the last day of the month before the start, plus the
/// controls: the balance of account 00 and registers = GL.
pub(super) struct OpeningStep;

impl SetupStep for OpeningStep {
    fn code(&self) -> &str {
        "opening_balance"
    }
    fn order(&self) -> u32 {
        70
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        // Finds the profile rule that closes the difference (401 for a ФОП), with or without
        // balances: it means that the control of 00 does not apply to the draft.
        let close_rule = ctx
            .app()
            .setup_steps()
            .iter()
            .find_map(|s| s.close_opening_difference(draft));
        state.balance_closed_to = close_rule.as_ref().map(|c| c.account);
        if state.opening.is_empty() {
            return Ok(());
        }
        use crate::core_docs::{AccountLine, OpeningBalanceTables, OpeningBalanceTotals};
        use crate::typed::TypedRow;
        let org = state.org()?;
        let mut doc = Document::new("opening_balance", org, draft.opening);
        doc.comment = "Залишки на початок обліку (майстер «Нова організація»)".to_string();
        let rows = std::mem::take(&mut state.opening);
        let t = OpeningBalanceTables::F;
        // An error of a row of the document is shown at the row of the draft it was made of.
        let mut places = Vec::new();
        for (table, rows) in [
            (t.accounts.name(), rows.accounts),
            (t.stock.name(), rows.stock),
            (t.settlements.name(), rows.settlements),
            (t.cash.name(), rows.cash),
        ] {
            let (rows, from): (Vec<_>, Vec<_>) = rows.into_iter().map(|r| (r.row, r.from)).unzip();
            doc.tables.insert(table.into(), rows);
            places.push((table, from));
        }
        // Computes the row totals before saving, because a module may close their difference in
        // this same document (`SetupStep::close_opening_difference`: the own funds of a ФОП, one
        // document).
        let doc = ctx
            .recalc_document(doc)
            .map_err(|e| opening_error(&places, e))?;
        let mut doc = doc;
        // The recalculation writes both totals (`OpeningBalanceType::fill`).
        let totals = OpeningBalanceTotals::F;
        let total = |v: Option<kernel::Amount>| {
            v.ok_or_else(|| Error::internal("«Введення залишків» без підсумків після перерахунку"))
        };
        let (mut dr, mut cr) = (
            total(doc.totals.read(totals.dr)?)?,
            total(doc.totals.read(totals.cr)?)?,
        );
        let closed = close_rule.filter(|_| !(dr - cr).is_zero());
        if let Some(close) = &closed {
            let diff = dr - cr;
            let line = AccountLine::F;
            let mut row = Row::new();
            row.write(line.account, crate::typed::Account::stored(close.account));
            if diff.is_positive() {
                row.write(line.cr, diff);
                cr += diff;
            } else {
                row.write(line.dr, -diff);
                dr -= diff;
            }
            doc.tables
                .entry(t.accounts.name().to_string())
                .or_default()
                .push(row);
            state.notice(
                Notice::new(
                    EngineRecordNotice::OpeningDifferenceClosed,
                    format!(
                        "Різницю вступних залишків {} записано як {} ({} {}): {}",
                        kernel::format_amount_ua(diff.abs()),
                        close.what,
                        if diff.is_positive() { "Кт" } else { "Дт" },
                        close.account,
                        close.why
                    ),
                )
                .at("draft.balances"),
            );
        }
        let saved = ctx
            .save_document(doc, true)
            .map_err(|e| opening_error(&places, e))?;
        let diff = dr - cr;
        if !diff.is_zero() {
            let (side, saldo) = if diff.is_positive() {
                ("дебет", "Кт")
            } else {
                ("кредит", "Дт")
            };
            let a = kernel::format_amount_ua(diff.abs());
            state.notice(
                Notice::new(
                    EngineRecordNotice::OpeningUnbalanced,
                    format!(
                        "Залишки не збалансовані: {side} більше на {a}. Перевірте капітал (40, 44)"
                    ),
                )
                .at("draft.balances"),
            );
            state.notice(
                Notice::new(
                    EngineRecordNotice::Opening00Balance,
                    format!("Сальдо рахунку 00 — {a} ({saldo})"),
                )
                .at("draft.balances"),
            );
        }
        for m in register_gl_mismatches(&ctx.read(), &org, draft.opening)? {
            state.notice(
                Notice::new(EngineRecordNotice::OpeningRegisterMismatch, m).at("draft.balances"),
            );
        }
        state.balance = Some((dr, cr, diff));
        state.documents.push(saved.id);
        state.record("document", "opening_balance", saved.id, &saved.number);
        Ok(())
    }
}

/// Step 75: «Обороти до початку обліку» for an organization that starts its books after 1 January
/// (one core document serves both the migration and the wizard, which lets the accountant skip it
/// with the warning `mid_year`). The income statement and the profit tax of the year are cumulative
/// from 1 January (ч. 1 ст. 13 Закону № 996-XIV; пп. 134.1.1 ПКУ), so the turnovers of classes 7–9
/// from 1 January to the day before the start (`balances.preStart`: account, Дт, Кт) become a
/// posted document dated like the opening balances: data, not entries. An entrepreneur keeps no
/// income statement (their income from 1 January goes into «Вступні дані єдиного податку» of the
/// single tax module), and a start on 1 January has no months before it.
pub(super) struct PreStartStep;

/// The draft path of the turnover rows (the «Обороти з 1 січня» tab of «Залишки»).
const PRE_START_PATH: &str = "draft.balances.preStart";

impl SetupStep for PreStartStep {
    fn code(&self) -> &str {
        "pre_start_turnovers"
    }
    fn order(&self) -> u32 {
        75
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        use crate::core_docs::{PreStartTurnovers, PreStartTurnoversTables, TurnoverLine};
        use crate::typed::Kind;
        let src = rows(obj(draft.part("balances")).and_then(|b| b.get("preStart")));
        let mid_year = !(draft.start.month() == 1 && draft.start.day() == 1);
        if draft.is_fop() || !mid_year {
            if !src.is_empty() {
                let why = if draft.is_fop() {
                    "Підприємець не складає звіту про фінансові результати: дохід з 1 січня вносять у «Вступні дані єдиного податку»"
                } else {
                    "Облік починається з 1 січня: місяців до початку обліку в цьому році немає, обороти не вносяться"
                };
                return Err(Error::field(PRE_START_PATH, why));
            }
            return Ok(());
        }
        let year_start = kernel::dates::first_day_of_year(draft.start);
        let given = |raw: &Value| match raw.as_object() {
            Some(raw) => !blank_balance("preStart", raw),
            // The reading of the rows refuses it.
            None => true,
        };
        if !src.iter().any(given) {
            // The profit tax return applies only on the general system (`year_reports_cover`).
            let system =
                <crate::accounting::catalogs::OrganizationData as crate::typed::FieldSet>::F
                    .tax_system
                    .name();
            let profit_tax = match draft
                .part("organization")
                .and_then(|o| o.get(system))
                .filter(|v| !v.is_null())
            {
                // The declared default of the card field, as the step of the tax status.
                None => true,
                Some(v) => {
                    v.as_str()
                        .and_then(crate::accounting::catalogs::OrgTaxSystem::parse)
                        == Some(crate::accounting::catalogs::OrgTaxSystem::General)
                }
            };
            state.notice(
                Notice::new(
                    EngineRecordNotice::PreStartTurnoversMissing,
                    format!(
                    "Облік у програмі ведеться з {}: без оборотів доходів і витрат з {} {} лише місяці обліку в програмі. Якщо підприємство працювало до {}, внесіть їх на вкладці «Обороти з 1 січня» або пізніше документом «Обороти до початку обліку» (розділ «Головне»)",
                    kernel::format_date_ua(draft.start),
                    kernel::format_date_ua(year_start),
                    crate::core_docs::year_reports_cover(draft.start.year(), profit_tax),
                    kernel::format_date_ua(draft.start),
                ),
                )
                .at(PRE_START_PATH),
            );
            return Ok(());
        }
        let org = state.org()?;
        let f = TurnoverLine::F;
        let mut lines = Vec::new();
        let mut places = Vec::new();
        for (i, raw) in src.iter().enumerate() {
            let Some(raw) = raw.as_object() else {
                return Err(Error::field(
                    format!("{PRE_START_PATH}[{i}]"),
                    "Рядок оборотів має бути записом: рахунок, оборот Дт, оборот Кт",
                ));
            };
            // Copies the fields of the document row; the wizard's own keys (uid) are left out.
            let mut row = Row::new();
            for name in [
                f.account.name(),
                f.sub1.name(),
                f.sub2.name(),
                f.sub3.name(),
                f.dr.name(),
                f.cr.name(),
            ] {
                if let Some(v) = raw.get(name).filter(|v| !v.is_null()) {
                    row.insert(name.into(), v.clone());
                }
            }
            // A row with nothing entered and one with a turnover of zero are left out.
            let entered = [row.read(f.dr)?, row.read(f.cr)?];
            let zero = entered.iter().flatten().all(|a| a.is_zero());
            if blank_balance("preStart", raw) || (zero && entered.iter().any(Option::is_some)) {
                continue;
            }
            lines.push(row);
            places.push(DraftPlace {
                path: format!("{PRE_START_PATH}[{i}]"),
                label: format!("Обороти з 1 січня, рядок {}", i + 1),
                fields: &[],
            });
        }
        // Every turnover is zero: there is nothing to bring over.
        if lines.is_empty() {
            return Ok(());
        }
        let mut doc = Document::new(PreStartTurnovers::CODE, org, draft.opening);
        doc.comment = format!(
            "Обороти з {} по {} (майстер «Нова організація»)",
            kernel::format_date_ua(year_start),
            kernel::format_date_ua(draft.opening)
        );
        let table = PreStartTurnoversTables::F.turnovers.name();
        doc.tables.insert(table.into(), lines);
        let saved = ctx
            .save_document(doc, true)
            .map_err(|e| pre_start_paths(e, table, &places))?;
        // The document is posted: its rows read.
        let lines = saved.table(PreStartTurnoversTables::F.turnovers)?;
        if let Some(message) = crate::accounting::docs::pre_start_turnovers::result_mismatch(
            &ctx.read(),
            &saved,
            &lines,
        )? {
            state.notice(
                crate::notice::Notice::new(
                    crate::accounting::invariants::notices::records::EngineRecordNotice::PreStartResultMismatch,
                    message,
                )
                .at(PRE_START_PATH),
            );
        }
        state.documents.push(saved.id);
        state.record("document", PreStartTurnovers::CODE, saved.id, &saved.number);
        Ok(())
    }
}

/// Maps the error paths of «Обороти до початку обліку» to draft paths: `turnovers[1].account` → the
/// field of the row it was made of (`draft.balances.preStart[1].account`); an error about the
/// document as a whole goes to the tab.
fn pre_start_paths(err: Error, table: &str, places: &[DraftPlace]) -> Error {
    let err = opening_error(&[(table, places.to_vec())], err);
    let Error::Validation { messages } = err else {
        return err;
    };
    Error::Validation {
        messages: messages
            .into_iter()
            .map(|m| match m.field.starts_with(PRE_START_PATH) {
                true => m,
                false => FieldError::new(PRE_START_PATH, m.message),
            })
            .collect(),
    }
}

/// Step 90: the period lock on the opening date, if the user agreed.
pub(super) struct LockStep;

impl SetupStep for LockStep {
    fn code(&self) -> &str {
        "period_lock"
    }
    fn order(&self) -> u32 {
        90
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        if draft.raw.flag_of("lockOpening", labels::LOCK_OPENING)? {
            ctx.set_period_lock(&state.org()?, Some(draft.opening))?;
        }
        Ok(())
    }
}

/// Step 95: makes the new organization and the start month the user's selection.
pub(super) struct PrefsStep;

impl SetupStep for PrefsStep {
    fn code(&self) -> &str {
        "ui_prefs"
    }
    fn order(&self) -> u32 {
        95
    }
    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        let mut v = Map::new();
        v.insert("selectedOrg".into(), json!(state.org()?));
        v.insert(
            "workingPeriod".into(),
            json!(format!(
                "{:04}-{:02}",
                draft.start.year(),
                draft.start.month()
            )),
        );
        ctx.set_ui_prefs(&v)
    }
}
