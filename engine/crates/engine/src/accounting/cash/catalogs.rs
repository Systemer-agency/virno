//! The catalogs of the money holders: `bank_account` (банківські рахунки) and `cash_desk` (каси),
//! the catalogs of the core service «Гроші», with their logic: the default GL account by kind and
//! currency, and the floor of the negative balance control of a bank account with an overdraft
//! ([`overdraft_floor`]).
//!
//! Both are organization-scoped. A bank account carries its IBAN (checked by the platform's single
//! IBAN policy, ISO 13616; an invalid one is an error), the bank, the currency, the kind (current /
//! VAT electronic administration account (СЕА ПДВ) / deposit) and the GL account it is kept on.
//! When the GL account is left empty, the default is derived from the kind and the currency
//! (311/312, СЕА — 315, deposit — 313/314).
//!
//! A bank account is the pair (IBAN, currency): a multi-currency current account has one IBAN for
//! the hryvnia and for each currency (a provisional decision, **unverified:** Інструкцію НБУ про
//! відкриття рахунків, постанова Правління НБУ від 29.07.2022 № 162), so two accounts with the same
//! IBAN differ by the currency, and the same pair is a duplicate.
//!
//! A cash desk has its cash limit («ліміт каси»). Положення про ведення касових операцій у
//! національній валюті (постанова НБУ від 29.12.2017 № 148, чинне з 05.01.2018) leaves the amount
//! to the enterprise, but the limit itself is mandatory: the enterprise «ліміт каси … установлює»
//! and hands the cash above it in to the bank (п. 14–15 розд. II); banks and FOPs have none (п. 14
//! абз. 3). The closing step reports an excess as a warning. The cash settlement limit per day is
//! checked by the cash module. The fiscal number of the ПРРО (`prro`, 10 digits, Закон № 265/95-ВР)
//! links the cash desk with the Z-reports of a shop.

use crate::acc;
use crate::meta::Condition;
use chrono::NaiveDate;
use kernel::{Amount, Bic, Id};
use serde_json::{Value, json};

use crate::accounting::fx::{UAH, currency_code};
use crate::catalog::{CatalogFilter, CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::fields::Row;
use crate::kinds::{BankAccount, CashDesk, Currency, Organization};
use crate::meta::{CatalogTypeMeta, ChoiceParam, FieldMeta, FieldSemantic};
use crate::posting::PostingReads;
use crate::typed::{
    Account, CardDraft, CatalogFields, CatalogInvariants, FieldEnum, FieldId, Kind, Ref, TypedRow,
};

/// Code of the catalog of bank accounts.
pub const BANK_ACCOUNT: &str = "bank_account";
/// Code of the catalog of cash desks.
pub const CASH_DESK: &str = "cash_desk";

/// The kind of a bank account (`bank_account.kind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BankAccountKind {
    #[value(code = "CURRENT", label = "Поточний")]
    Current,
    /// The account of the system of electronic administration of VAT (СЕА ПДВ).
    #[value(code = "VAT", label = "Електронний рахунок у СЕА ПДВ")]
    Vat,
    #[value(code = "DEPOSIT", label = "Депозитний")]
    Deposit,
}

/// Kinds of bank accounts.
pub const BANK_ACCOUNT_KINDS: &[(&str, &str)] = BankAccountKind::OPTIONS;

/// The pattern of a SWIFT code (BIC, ISO 9362: 8 or 11 characters, characters 5–6 are the country).
/// This is the client's check; the value itself is a [`kernel::Bic`].
pub const SWIFT_PATTERN: &str = r"^[A-Za-z0-9]{4}[A-Za-z]{2}[A-Za-z0-9]{2}([A-Za-z0-9]{3})?$";

/// The data of a bank account card (`bank_account.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct BankAccountData {
    // No length limit here: the IBAN may be typed in groups, the type's rules remove the spaces and
    // check the 29 characters of a Ukrainian IBAN.
    #[field(label = "IBAN", summary, key)]
    pub iban: String,
    #[field(label = "Банк")]
    pub bank_name: Option<String>,
    /// The city of the bank (its location: Положення НБУ № 216, п. 14 пп. 4 requires the «назви
    /// країни і міста» of the payer's payment service provider in a foreign currency payment
    /// instruction).
    #[field(
        label = "Місто банку",
        hint = "Для платіжної інструкції в іноземній валюті (Положення НБУ № 216, п. 14): країна — за кодом IBAN, місто — звідси. Порожньо — місто вписують на бланку вручну"
    )]
    pub bank_city: Option<String>,
    #[field(
        label = "МФО банку",
        read_only,
        computed,
        semantic(FieldSemantic::Code),
        hint = "Заповнюється з IBAN, щойно його введено (код банку — знаки 5–10)"
    )]
    pub bank_code: Option<String>,
    #[field(
        label = "Валюта",
        hint = "Типово — гривня (UAH)",
        summary,
        key,
        derived("currency.national", &["org"])
    )]
    pub currency: Option<Ref<Currency>>,
    #[field(key, label = "Вид рахунку", default_value(json!("CURRENT")))]
    pub kind: BankAccountKind,
    #[field(
        label = "Рахунок обліку",
        meta = |f| money_account_choices(f, "31"),
        hint = "Порожньо — 311/312; СЕА ПДВ — 315; депозит — 313/314"
    )]
    pub account: Option<Account>,
    #[field(
        label = "Овердрафт",
        hint = "Банк дозволяє платежі понад залишок: від'ємний залишок до ліміту — кредитове сальдо рахунку 31, у балансі — рядок 1600 «Короткострокові кредити банків»"
    )]
    pub overdraft: bool,
    #[field(
        label = "Ліміт овердрафту",
        visible_when(Condition::field_in(Self::F.overdraft, &["true"])),
        hint = "У валюті рахунку, за договором з банком"
    )]
    pub overdraft_limit: Option<Amount>,
    #[field(label = "Дата відкриття")]
    pub opened_on: Option<NaiveDate>,
    #[field(label = "Дата закриття")]
    pub closed_on: Option<NaiveDate>,
    // Details for a payment from abroad (the invoice to a nonresident): the bank's name in English,
    // its SWIFT (BIC, ISO 9362: 8 or 11 characters) and the intermediary (correspondent) bank for
    // the currency.
    #[field(
        label = "Банк англійською",
        hint = "Наприклад «JSC CB PRIVATBANK». Порожньо — назва банку латиницею"
    )]
    pub bank_name_en: Option<String>,
    #[field(
        label = "SWIFT (BIC) банку",
        hint = "8 або 11 знаків, наприклад PBANUA2X",
        semantic(FieldSemantic::Code),
        pattern(SWIFT_PATTERN)
    )]
    pub swift: Option<Bic>,
    #[field(
        label = "Банк-посередник (кореспондент)",
        hint = "Для платежів у валюті: банк, через який іноземний платник переказує кошти"
    )]
    pub intermediary_bank: Option<String>,
    #[field(
        label = "SWIFT банку-посередника",
        semantic(FieldSemantic::Code),
        pattern(SWIFT_PATTERN)
    )]
    pub intermediary_swift: Option<Bic>,
    #[field(
        label = "Рахунок банку в банку-посереднику",
        hint = "Кореспондентський рахунок банку отримувача в банку-посереднику"
    )]
    pub intermediary_account: Option<String>,
}

/// The data of a cash desk card (`cash_desk.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct CashDeskData {
    #[field(
        label = "Валюта",
        hint = "Типово — гривня (UAH)",
        summary,
        derived("currency.national", &["org"])
    )]
    pub currency: Option<Ref<Currency>>,
    #[field(
        label = "Ліміт каси (установлює підприємство, п. 14–15 розд. II Положення № 148)",
        hint = "Сума за розпорядчим документом підприємства (розд. V п. 50); понадлімітну готівку здають у банк, перевищення показує крок закриття як попередження. ФОП ліміт каси не встановлюють — залиште порожнім"
    )]
    pub limit: Option<Amount>,
    #[field(
        label = "Рахунок обліку",
        meta = |f| money_account_choices(f, "30"),
        hint = "Порожньо — 301 або 302"
    )]
    pub account: Option<Account>,
    /// The cashier: an individual working in the organization today or, for a ФОП, the entrepreneur
    /// himself (a ФОП without staff keeps his cash desk himself). It is a soft condition, because
    /// the card outlives the employment. The cash orders and the cash book print the name from the
    /// person card as their forms require ([`desk_cashier`]).
    #[field(label = "Касир", meta = crate::accounting::people::person_signer_of_card)]
    pub cashier: Option<Ref<crate::accounting::people::person::Person>>,
    #[field(label = "Адреса", ctor = text)]
    pub address: Option<String>,
    #[field(
        label = "Фіскальний номер ПРРО",
        hint = "10 цифр; для каси магазину, де готівку приймає програмний РРО"
    )]
    pub prro: Option<String>,
}

/// The cashier of the cash desk card `desk` on `on`: the name from the person card that it points
/// to and the position on that date, taken from the person's employee record, else «Фізична особа —
/// підприємець» for the entrepreneur himself ([`crate::accounting::people::person_signatory`]).
/// `None` if no cashier is named (the forms leave the line blank to fill in by hand). The cash
/// orders and the cash book print the name as the caption on their forms requires (Положення № 148,
/// додатки 2, 3, 5: «прізвище, ініціали»).
pub fn desk_cashier(
    ctx: &dyn crate::posting::BoundedReads,
    desk: &CatalogItem,
    on: NaiveDate,
) -> Result<Option<crate::accounting::people::Signatory>> {
    let cashier = desk.data_draft::<CashDeskData>().strict()?.cashier;
    match desk.org {
        Some(org) => crate::accounting::people::person_signatory(ctx, &org, cashier, on),
        // A cash desk outside an organization names nobody of it.
        None => Ok(None),
    }
}

/// Writes the SWIFT code of `field` in its single form, capitals without spaces (`kernel::Bic`). A
/// typed write keeps the stored JSON of a value it reads as equal, and `Bic` reads `pbanua2x` as
/// `PBANUA2X`, so the field is written anew, and only when its JSON changes (a correctly typed card
/// keeps the order of its keys).
pub(crate) fn write_bic(row: &mut Row, field: FieldId<Bic, impl Sized>) -> Result<()> {
    if let Some(code) = row.read(field)? {
        let mut canonical = row.clone();
        canonical.unset(field);
        canonical.write(field, code);
        // The maps compare by their pairs, not by the order of the keys.
        if canonical != *row {
            *row = canonical;
        }
    }
    Ok(())
}

/// Default GL account of a bank account by kind and currency (Інструкція № 291, рах. 31, ред.
/// 23.12.2025): 311 / 312 for current accounts, 313 / 314 for other (deposit) accounts, 315
/// «Спеціальні рахунки в національній валюті» for the account in the system of electronic
/// administration of VAT (СЕА), opened in the Treasury («Субрахунок 315 … призначений для обліку
/// коштів на рахунку у системі електронного адміністрування податку на додану вартість»).
pub fn default_bank_gl(kind: &str, foreign: bool) -> &'static str {
    match (kind, foreign) {
        ("DEPOSIT", false) => "313",
        ("DEPOSIT", true) => "314",
        ("VAT", _) => "315",
        (_, false) => "311",
        (_, true) => "312",
    }
}

/// Default GL account of a cash desk by currency.
pub fn default_cash_gl(foreign: bool) -> &'static str {
    if foreign { "302" } else { "301" }
}

/// Normalizes an IBAN: no spaces, upper case (the shared implementation of `kernel::requisites`).
pub use kernel::requisites::normalize_iban;

/// The bank code (МФО) embedded in a Ukrainian IBAN (`UAkk` + 6 digits), read by bytes, so a letter
/// typed instead of a digit gives `None`, not a panic (the shared implementation of
/// `kernel::requisites`).
pub use kernel::requisites::iban_bank_code;

/// The code of the rule that derives «Валюта» of a bank account and a cash desk
/// ([`national_currency`]).
pub const NATIONAL_CURRENCY_RULE: &str = "currency.national";

/// The derived «Валюта» of a bank account and a cash desk: the national currency, the hryvnia
/// (UAH), until the accountant chooses another one; `None` if the database has no hryvnia card.
pub(crate) fn national_currency(
    ctx: &crate::ctx::ReadCtx<'_>,
    _scope: &crate::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let reads: &dyn PostingReads = ctx;
    Ok(reads
        .catalog_by_code(Currency::CODE, UAH)?
        .map(|uah| Value::String(uah.id.to_string())))
}

/// The GL account choice for a bank account (`31`) or a cash desk (`30`): a sub-account of the
/// money account (the error texts come from `check_gl_account`, which also checks the currency of
/// the sub-account).
fn money_account_choices(f: FieldMeta, parent: &str) -> FieldMeta {
    f.choice(ChoiceParam::values("$account", &[parent]).message(&format!(
        "Рахунок {{value}} не є рахунком грошових коштів (очікується {parent})"
    )))
    .choice(
        ChoiceParam::value("$leaf", json!(true))
            .message("Рахунок {value} має субрахунки; вкажіть субрахунок"),
    )
}

/// Checks a GL account of a money holder: it must exist, be a leaf, lie under `parent` and match
/// the currency flag of the holder.
fn check_gl_account(
    ctx: &dyn PostingReads,
    code: &str,
    parents: &[&str],
    foreign: bool,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let chart = ctx.chart()?;
    let Some(acc) = chart.get(code) else {
        errors.push(FieldError::new(
            "data.account",
            format!("Рахунок {code} відсутній у плані рахунків"),
        ));
        return Ok(());
    };
    if !chart.is_leaf(code) {
        errors.push(FieldError::new(
            "data.account",
            format!("Рахунок {code} має субрахунки; вкажіть субрахунок"),
        ));
    }
    if !parents.iter().any(|p| chart.is_under(code, p)) {
        errors.push(FieldError::new(
            "data.account",
            format!(
                "Рахунок {code} не є рахунком грошових коштів (очікується {})",
                parents.join(" або ")
            ),
        ));
    }
    if acc.currency != foreign {
        let msg = if foreign {
            format!(
                "Для валютного рахунку потрібен валютний рахунок обліку, {code} веде облік лише в гривні"
            )
        } else {
            format!("Рахунок {code} валютний, а валюта — гривня; оберіть гривневий рахунок обліку")
        };
        errors.push(FieldError::new("data.account", msg));
    }
    Ok(())
}

/// The floor of the negative balance control of `cash` (`AppBuilder::negative_floor`, the core
/// `negative_floor` of the «Гроші» service): a bank account with «Овердрафт» may go below zero down
/// to minus its limit (in the account's currency, like the control resource `curAmount`); other
/// keys have a floor of zero. Інструкція № 291, рах. 31, does not forbid a credit balance; the
/// statements show it in line 1600 (НП(С)БО 1 розд. IV п. 3: no netting with other accounts; лист
/// Мінфіну від 09.12.2003 № 31-04200-30-5/7021 (unverified)).
pub fn overdraft_floor(
    ctx: &dyn PostingReads,
    _org: &Id,
    dims: &serde_json::Map<String, Value>,
) -> Result<i64> {
    let f = super::CashRecord::F;
    let dim = |key: &str| dims.get(key).and_then(Value::as_str);
    if dim(f.kind.name()) != Some(super::HolderKind::Bank.code()) {
        return Ok(0);
    }
    let what = format!("вимір «{}» регістра", f.account.label());
    let Some(id) = crate::stored_id(dim(f.account.name()), &what)? else {
        return Ok(0);
    };
    let Some(item) = ctx.catalog_item_opt(&id)? else {
        return Ok(0);
    };
    let d = BankAccountData::F;
    // saturate: a blank «Овердрафт» on the card means no overdraft
    if !item.data.read(d.overdraft)?.unwrap_or(false) {
        return Ok(0);
    }
    Ok(-item
        .data
        .read(d.overdraft_limit)?
        // saturate: with no limit given, the overdraft is zero
        .unwrap_or(Amount::ZERO)
        .abs()
        .to_scaled())
}

/// Банківський рахунок.
pub struct BankAccountCatalog;

impl CatalogType for BankAccountCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = BankAccountData::F;
        CatalogTypeMeta::of(BANK_ACCOUNT, "Банківський рахунок", "Банківські рахунки")
            .owner("org", &[Organization::CODE])
            .search_by(&[
                "code",
                "name",
                f.iban.name(),
                f.bank_name.name(),
                f.currency.name(),
            ])
            .org_scoped()
            .data_of::<BankAccountData>()
            // Semantic groups of the fields (`FieldMeta::facet`, the module guide, «Групи
            // реквізитів і позначки полів»): the overdraft decides how a negative balance is
            // accounted (a credit balance of 31), so it is grouped with the account.
            .facet(
                "Облік",
                &[
                    f.account.name(),
                    f.overdraft.name(),
                    f.overdraft_limit.name(),
                ],
            )
            .facet("Строки", &[f.opened_on.name(), f.closed_on.name()])
            .facet(
                "Платежі з-за кордону",
                &[
                    f.bank_name_en.name(),
                    f.swift.name(),
                    f.intermediary_bank.name(),
                    f.intermediary_swift.name(),
                    f.intermediary_account.name(),
                ],
            )
    }

    fn fill(&self, r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = BankAccountData::F;
        if let Some(iban) = item.data.read(f.iban)? {
            let iban = normalize_iban(&iban);
            if let Some(code) = iban_bank_code(&iban) {
                // Fills in the bank of a known МФО when its name is not typed (305299 is
                // ПриватБанк) from the database's set `engine.banks`; no external register is
                // queried.
                if item
                    .data
                    .read(f.bank_name)?
                    .is_none_or(|n| n.trim().is_empty())
                    && let Some(bank) = crate::accounting::catalogs::bank::bank_by_mfo(r, &code)?
                {
                    item.data.write(f.bank_name, bank);
                }
                item.data.write(f.bank_code, code);
            }
            item.data.write(f.iban, iban);
        }
        // SWIFT codes are written in capitals without spaces (ISO 9362, `kernel::Bic`)
        for key in [f.swift, f.intermediary_swift] {
            write_bic(&mut item.data, key)?;
        }
        Ok(())
    }
}

crate::typed_catalog!(BankAccount => BankAccountData);

/// The invariants of a bank account card, checked on its structure read as a draft (the platform
/// runs them with the generic card checks, leaving out the values those reject): one card per IBAN
/// and currency, СЕА accounts in hryvnias, the GL account, the overdraft and its limit, and the
/// dates.
impl CatalogInvariants for BankAccount {
    type Reading = CardDraft<BankAccount>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // A malformed value refuses as the strict reading did (`read(…)?`).
        card.strict_problems()?;
        let item = &card.item;
        let d = &card.data;
        // The IBAN itself is checked by the platform's single IBAN policy (the field's IBAN
        // semantic).
        // saturate: a card without an IBAN is checked without it (the field's own check reports it)
        let iban = d.iban.clone().unwrap_or_default();
        let currency_id = d.currency.as_ref().map(Ref::id);
        let currency = currency_code(ctx, currency_id)?;
        if !iban.is_empty() {
            // Unique by the pair (IBAN, currency).
            let k = BankAccountData::K;
            let mut data_in = vec![(k.iban.name().to_string(), vec![json!(iban)])];
            if let Some(c) = currency_id {
                data_in.push((k.currency.name().to_string(), vec![json!(c)]));
            }
            let dup = ctx
                .catalog_list(&CatalogFilter {
                    catalog_type: BANK_ACCOUNT.into(),
                    ids_not: [item.id].into_iter().collect(),
                    data_in: data_in.into_iter().collect(),
                    ..Default::default()
                })?
                .0
                .into_iter()
                .next()
                .map(|i| i.name);
            if let Some(name) = dup {
                errors.push(FieldError::new(
                    "data.iban",
                    format!(
                        "Рахунок з IBAN {} у валюті {currency} уже існує: «{name}». Для іншої \
                         валюти того самого рахунку вкажіть її у полі «Валюта»",
                        kernel::requisites::group_iban(&iban)
                    ),
                ));
            }
        }
        let foreign = currency != UAH;
        // A code unknown to the enumeration counts as no kind (the card's generic check rejects it
        // earlier).
        let kind = d.kind;
        if kind == Some(BankAccountKind::Vat) && foreign {
            errors.push(FieldError::new(
                "data.currency",
                "Електронний рахунок у СЕА ПДВ ведеться лише в гривні",
            ));
        }
        if let Some(account) = &d.account {
            check_gl_account(
                ctx,
                account.code(),
                &[acc::BANK_ACCOUNTS.code()],
                foreign,
                errors,
            )?;
        }
        let limit = d.overdraft_limit;
        // saturate: a blank «Овердрафт» on the card means no overdraft
        if d.overdraft.unwrap_or(false) {
            if kind != Some(BankAccountKind::Current) {
                errors.push(FieldError::new(
                    "data.overdraft",
                    "Овердрафт буває лише на поточному рахунку",
                ));
            }
            if !limit.is_some_and(|l| l.is_positive()) {
                errors.push(FieldError::new(
                    "data.overdraftLimit",
                    "Вкажіть ліміт овердрафту — суму, на яку банк дозволяє платежі понад залишок",
                ));
            }
        } else if limit.is_some_and(|l| !l.is_zero()) {
            errors.push(FieldError::new(
                "data.overdraftLimit",
                "Ліміт вказують лише для рахунку з ознакою «Овердрафт»",
            ));
        }
        if let (Some(from), Some(to)) = (d.opened_on, d.closed_on)
            && to < from
        {
            errors.push(FieldError::new(
                "data.closedOn",
                "Дата закриття рахунку раніша за дату відкриття",
            ));
        }
        Ok(())
    }
}

/// Каса.
pub struct CashDeskCatalog;

impl CatalogType for CashDeskCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = CashDeskData::F;
        CatalogTypeMeta::of(CASH_DESK, "Каса", "Каси")
            .owner("org", &[Organization::CODE])
            .search_by(&["code", "name", f.prro.name()])
            .org_scoped()
            .data_of::<CashDeskData>()
    }

    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        CashDeskCatalog::before_save_prro(item)
    }
}

crate::typed_catalog!(CashDesk => CashDeskData);

/// The invariants of a cash desk card, checked on its structure read as a draft (the platform runs
/// them with the generic card checks, leaving out the values those reject): the limit, the GL
/// account and the ПРРО.
impl CatalogInvariants for CashDesk {
    type Reading = CardDraft<CashDesk>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // A malformed value refuses as the strict reading did (`read(…)?`).
        card.strict_problems()?;
        let d = &card.data;
        if d.limit.is_some_and(|l| l.is_negative()) {
            errors.push(FieldError::new(
                "data.limit",
                "Ліміт залишку каси не може бути від'ємним",
            ));
        }
        let currency = currency_code(ctx, d.currency.as_ref().map(Ref::id))?;
        let foreign = currency != UAH;
        if let Some(account) = &d.account {
            check_gl_account(ctx, account.code(), &[acc::CASH.code()], foreign, errors)?;
        }
        // saturate: a card without a fiscal number is checked without it
        let prro = d.prro.clone().unwrap_or_default();
        if !prro.trim().is_empty() && !prro_is_valid(prro.trim()) {
            errors.push(FieldError::new(
                "data.prro",
                "Фіскальний номер ПРРО — 10 цифр",
            ));
        }
        if !prro.trim().is_empty() && foreign {
            errors.push(FieldError::new(
                "data.prro",
                "ПРРО приймає готівку в гривні: каса з ПРРО має бути гривневою",
            ));
        }
        Ok(())
    }
}

impl CashDeskCatalog {
    fn before_save_prro(item: &mut CatalogItem) -> Result<()> {
        let f = CashDeskData::F;
        if let Some(prro) = item.data.read(f.prro)?
            && prro.trim() != prro
        {
            item.data.write(f.prro, prro.trim().to_string());
        }
        Ok(())
    }
}

/// A fiscal number of a ПРРО: 10 digits (as issued by the ДПС on registration).
pub fn prro_is_valid(code: &str) -> bool {
    code.len() == 10 && code.chars().all(|c| c.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_accounts() {
        assert_eq!(default_bank_gl("CURRENT", false), "311");
        assert_eq!(default_bank_gl("CURRENT", true), "312");
        assert_eq!(default_bank_gl("VAT", false), "315");
        assert_eq!(default_bank_gl("DEPOSIT", false), "313");
        assert_eq!(default_bank_gl("DEPOSIT", true), "314");
        assert_eq!(default_cash_gl(false), "301");
        assert_eq!(default_cash_gl(true), "302");
    }

    #[test]
    fn prro_numbers() {
        assert!(prro_is_valid("4000123456"));
        assert!(!prro_is_valid("400012345"));
        assert!(!prro_is_valid("40001234567"));
        assert!(!prro_is_valid("40001234a6"));
    }

    #[test]
    fn iban_helpers() {
        assert_eq!(
            normalize_iban("ua21 3223 1300 0002 6007 2335 6600 1"),
            "UA213223130000026007233566001"
        );
        assert_eq!(
            iban_bank_code("UA213223130000026007233566001").as_deref(),
            Some("322313")
        );
        assert_eq!(iban_bank_code("DE89370400440532013000"), None);
    }
}
