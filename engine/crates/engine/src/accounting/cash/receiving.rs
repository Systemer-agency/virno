//! The organization's bank account that receives a payment: the «Банківський рахунок організації»
//! field of a document whose print form gives the buyer the payment details (an invoice, a sale, an
//! act), the «Рахунок для отримання коштів» field of a contract, and the single rule that both
//! follow.
//!
//! **The rule.** A buyer pays in the contract's currency (ЦКУ ст. 524, 533: a monetary obligation
//! is expressed and paid in the currency that the contract names (unverified)), so the account is
//! * an account of the document's organization (implicit);
//! * in the contract's currency (`UAH` without a contract);
//! * a current account (`kind` «Поточний»): an account in the system of electronic administration
//!   of VAT (СЕА) receives only the payer's own top-ups (ПКУ п. 200¹.3 (unverified)), and a deposit
//!   account only the organization's placements;
//! * open on the date of the document (between the catalog dates `openedOn` and `closedOn`: a
//!   closed account has no transactions).
//!
//! The rule is the field's choice model ([`receiving_account_field`],
//! [`contract_receiving_account_field`], the predicate [`OPEN_ON`]): the picker offers only such
//! accounts, and posting (and saving a document that is not posted, `engine::choice`) rejects any
//! other with code 1001. The field is derived ([`RECEIVING_ACCOUNT_RULE`]): the contract's account,
//! else the only fitting account ([`default_receiving_account`]), until the accountant chooses
//! another. The print forms take the document's account ([`account_to_print`]); a document saved
//! before the field existed (blank) prints the default, else the first fitting account, and never
//! an account in another currency.

use super::catalogs::{BankAccountData, BankAccountKind};
use crate::typed::TypedRow;
use std::collections::HashSet;

use chrono::NaiveDate;
use kernel::Id;
use serde_json::Value;

use super::catalogs::BANK_ACCOUNT;
use crate::accounting::fx;
use crate::catalog::CatalogItem;
use crate::choice::ChoicePredicate;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::meta::{ChoiceContextKey, ChoiceParam, FieldMeta};

/// The header field of a document (and the data field of a contract) that holds the organization's
/// receiving bank account. The money documents keep their own bank account in a field of the same
/// name, so a payment «на підставі» takes it as is.
pub const RECEIVING_ACCOUNT: &str = "bankAccount";

/// `@bankAccountOpenOn ← date`: the bank accounts of the organization open on the date.
pub const OPEN_ON: ChoicePredicate = ChoicePredicate {
    code: "bankAccountOpenOn",
    target: BANK_ACCOUNT,
    label: "Відкритий на дату",
    eval: open_on,
    holds: open_on_holds,
};

/// The message for a bank account in a currency other than the contract's (`{actual}` is the
/// account's currency, `{expected}` the contract's).
const CURRENCY_MESSAGE: &str = "Валюта рахунку «{value}» — {actual}, а валюта договору — {expected}. Оберіть рахунок у валюті договору: покупець платить у валюті договору на рахунок у цій самій валюті";
const KIND_MESSAGE: &str =
    "Рахунок «{value}» не є поточним ({actual}): оплату від покупця отримують на поточний рахунок";
const OPEN_MESSAGE: &str = "Рахунок «{value}» не відкритий на дату документа {expected}: перевірте дати відкриття й закриття в картці рахунку або оберіть інший рахунок";

/// Whether a bank account is open on `date` (`openedOn ≤ date < closedOn`; blank dates set no
/// bound). The closing day itself is outside.
pub fn is_open_on(item: &CatalogItem, date: NaiveDate) -> Result<bool> {
    let f = BankAccountData::F;
    let opened = item.data.read(f.opened_on)?;
    let closed = item.data.read(f.closed_on)?;
    Ok(opened.is_none_or(|d| d <= date) && closed.is_none_or(|d| d > date))
}

/// Whether a bank account is a current account. The kind is a required field that defaults to
/// «Поточний», so a new database has no blank kind; a blank one is not read as current.
pub fn is_current(item: &CatalogItem) -> Result<bool> {
    Ok(item.data_draft::<BankAccountData>().strict()?.kind == Some(BankAccountKind::Current))
}

/// Whether `item` may receive a payment of `org` in `currency` on `date` (the rule of the module
/// documentation).
pub fn fits(
    ctx: &dyn crate::posting::BoundedReads,
    item: &CatalogItem,
    org: &Id,
    date: NaiveDate,
    currency: &str,
) -> Result<bool> {
    Ok(item.catalog_type == BANK_ACCOUNT
        && !item.deletion_mark
        && item.org.as_ref() == Some(org)
        && is_current(item)?
        && is_open_on(item, date)?
        && fx::currency_of(ctx, item)? == currency)
}

/// The bank accounts of `org` that may receive a payment in `currency` on `date`, by name.
pub fn receiving_accounts(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
    currency: &str,
) -> Result<Vec<CatalogItem>> {
    if ctx.app().catalog_meta(BANK_ACCOUNT).is_none() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for a in ctx.catalog_items_page(BANK_ACCOUNT, Some(org))? {
        if fits(ctx, &a, org, date, currency)? {
            out.push(a);
        }
    }
    Ok(out)
}

/// The payment currency of a document: the currency of the contract in `contract_field` (`UAH`
/// without a contract).
pub fn payment_currency(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    contract_field: &str,
) -> Result<String> {
    match doc.header.get_id(contract_field)? {
        Some(c) => fx::contract_currency(ctx, &c),
        None => Ok(fx::UAH.to_string()),
    }
}

/// The default bank account of a document: the «Рахунок для отримання коштів» of its contract
/// when it fits, else the only fitting account; `None` when several fit (the accountant chooses)
/// or none.
pub fn default_receiving_account(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &Document,
    contract_field: &str,
) -> Result<Option<Id>> {
    let currency = payment_currency(ctx, doc, contract_field)?;
    if let Some(c) = doc.header.get_id(contract_field)?
        && let Some(contract) = ctx.catalog_item_opt(&c)?
        && let Some(id) = contract.data.get_id(RECEIVING_ACCOUNT)?
        && let Some(acc) = ctx.catalog_item_opt(&id)?
        && fits(ctx, &acc, &doc.org, doc.date, &currency)?
    {
        return Ok(Some(id));
    }
    let accounts = receiving_accounts(ctx, &doc.org, doc.date, &currency)?;
    Ok(match accounts.as_slice() {
        [one] => Some(one.id),
        _ => None,
    })
}

/// The contract field of a document with [`RECEIVING_ACCOUNT`]; the account follows it.
pub const CONTRACT_FIELD: &str = "contract";

/// The rule that derives a document's [`RECEIVING_ACCOUNT`]: the document's default
/// ([`default_receiving_account`]), the same whether the document is filled in a form or saved
/// through the API or the import. It applies only once the contract is chosen, because the currency
/// is unknown before that (a new draft would get a hryvnia account that its foreign contract then
/// rejects).
pub const RECEIVING_ACCOUNT_RULE: &str = "bank_account.receiving";

/// [`RECEIVING_ACCOUNT_RULE`] for the form of `scope`: the id of the default account, `None`
/// without a contract or when several accounts fit (the accountant chooses).
pub fn derive_receiving_account(
    ctx: &ReadCtx<'_>,
    scope: &crate::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (Some(org), Some(date)) = (scope.org, scope.date) else {
        return Ok(None);
    };
    if scope.get(CONTRACT_FIELD).is_none() {
        return Ok(None);
    }
    let mut view = Document::new(scope.form, org, date);
    view.header = scope.header.clone();
    Ok(default_receiving_account(ctx, &view, CONTRACT_FIELD)?
        .map(|id| Value::String(id.to_string())))
}

/// Registers [`RECEIVING_ACCOUNT_RULE`].
pub(crate) fn register_rules(app: &mut crate::app::CoreBuilder<'_>) {
    app.derive_rule(
        RECEIVING_ACCOUNT_RULE,
        crate::meta::derived::offers(derive_receiving_account),
    );
}

/// The bank account that a print form of `doc` shows as the payment details in `currency`: the
/// document's account (error 1001 when it is in another currency, because the contract changed
/// after the document was saved), else the document's default, else the first fitting account.
/// `None` if the organization has no current account in `currency` that is open on the date.
pub fn account_to_print(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    contract_field: &str,
    currency: &str,
) -> Result<Option<CatalogItem>> {
    if let Some(id) = doc.header.get_id(RECEIVING_ACCOUNT)?
        && let Some(acc) = ctx.catalog_item_opt(&id)?
    {
        let own = fx::currency_of(ctx, &acc)?;
        if own != currency {
            return Err(Error::field(
                RECEIVING_ACCOUNT,
                format!(
                    "Валюта рахунку «{}» — {own}, а валюта документа — {currency}. Оберіть у документі рахунок у валюті договору",
                    acc.name
                ),
            ));
        }
        return Ok(Some(acc));
    }
    if let Some(id) = default_receiving_account(ctx, doc, contract_field)?
        && let Some(acc) = ctx.catalog_item_opt(&id)?
    {
        return Ok(Some(acc));
    }
    Ok(receiving_accounts(ctx, &doc.org, doc.date, currency)?
        .into_iter()
        .next())
}

/// The conditions of the rule shared by the document and the contract fields: a current account
/// open on the form date.
fn kind_and_date(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(
            BankAccountData::F.kind.name(),
            &[BankAccountKind::Current.code()],
        )
        .message(KIND_MESSAGE),
    )
    .choice(
        ChoiceParam::context(&format!("@{}", OPEN_ON.code), ChoiceContextKey::Date)
            .message(OPEN_MESSAGE),
    )
}

/// The «Банківський рахунок організації» field of a document that prints payment details, bound to
/// its contract ([`CONTRACT_FIELD`]) and derived by `rule` ([`RECEIVING_ACCOUNT_RULE`]: the
/// contract's account, else the only fitting account) until the accountant chooses another.
pub fn receiving_account_field(rule: &str) -> FieldMeta {
    kind_and_date(
        FieldMeta::reference(RECEIVING_ACCOUNT, "Банківський рахунок організації", BANK_ACCOUNT)
            .hint("Рахунок, на який покупець платить: друкується в реквізитах рахунку, накладної й акта. Лише поточний рахунок у валюті договору, відкритий на дату документа. Якщо не змінено вручну — рахунок договору, інакше єдиний відповідний")
            .choice(
                ChoiceParam::attr("$currencyCode", CONTRACT_FIELD, "$currencyCode")
                    .message(CURRENCY_MESSAGE),
            ),
    )
    .derived(rule, &[CONTRACT_FIELD, "date"])
}

/// The «Рахунок для отримання коштів» field of a contract: the default bank account for the
/// contract's documents (a current account of the contract's organization in its currency, open
/// today).
pub fn contract_receiving_account_field() -> FieldMeta {
    kind_and_date(
        FieldMeta::reference(RECEIVING_ACCOUNT, "Рахунок для отримання коштів", BANK_ACCOUNT)
            .hint("Поточний рахунок організації у валюті договору: його підставляють рахунки покупцю, реалізації й акти за договором і друкують у реквізитах для оплати")
            .choice(ChoiceParam::field("currency", "currency").message(CURRENCY_MESSAGE)),
    )
}

/// The date from the argument (a form's date as the client sends it); if blank or not yet a date,
/// the form's date `on`.
fn arg_date(arg: &Value, on: Option<NaiveDate>) -> Option<NaiveDate> {
    // saturate: a date argument that does not parse counts as not given, so the form's date applies
    arg.as_str().and_then(|s| kernel::parse_date(s).ok()).or(on)
}

/// [`OPEN_ON`] of one bank account: its card (a read by the key).
fn open_on_holds(
    ctx: &dyn crate::InteractiveReads,
    q: &crate::choice::ChoiceHolds<'_>,
) -> Result<bool> {
    let crate::choice::ChoiceHolds { org, arg, on, id } = *q;
    let date = arg_date(arg, on);
    let Some(a) = ctx.catalog_item_opt(id)? else {
        return Ok(false);
    };
    if a.catalog_type != BANK_ACCOUNT || a.org != Some(*org) || a.is_group || a.deletion_mark {
        return Ok(false);
    }
    open_on_date(&a, date)
}

/// Whether the bank account is open on `date` (always true if no date is given).
fn open_on_date(a: &CatalogItem, date: Option<NaiveDate>) -> Result<bool> {
    // saturate: with no date to check, every account is open
    date.map_or(Ok(true), |d| is_open_on(a, d))
}

fn open_on(ctx: &ReadCtx<'_>, org: &Id, arg: &Value, on: Option<NaiveDate>) -> Result<HashSet<Id>> {
    let date = arg_date(arg, on);
    let mut out = HashSet::new();
    for a in ctx.catalog_items(BANK_ACCOUNT, Some(org))? {
        if open_on_date(&a, date)? {
            out.insert(a.id);
        }
    }
    Ok(out)
}
