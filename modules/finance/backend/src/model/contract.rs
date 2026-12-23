//! A financial contract: an item of the core catalog `contract` with a financial contract kind
//! (`finKind`) and its parsed terms (the settlement account, the currency, the subconto of its
//! accounts, whether interest is charged).

use chrono::NaiveDate;
use engine::core_catalogs::ContractData;
use engine::kinds::{Contract, Counterparty, Currency as CurrencyItem};
use engine::prelude::*;
use engine::typed::{Currencies, FieldSet, Kind, Ref};
use kernel::{CurAmount, Currency, FxRate};

use super::fin_kind::FinKind;
use super::terms::{TermClass, Terms};
use crate::extensions::contract::ContractTerms;

/// A contract with financial terms.
#[derive(Debug, Clone)]
pub struct FinContract {
    pub id: Id,
    pub org: Id,
    pub name: String,
    pub counterparty: Id,
    pub kind: FinKind,
    pub terms: Terms,
    /// The term's classification as of its start, by the norms and the organization's policy
    /// ([`Terms::class`]).
    pub class: TermClass,
    pub number: String,
    pub date: Option<NaiveDate>,
}

impl FinContract {
    /// Settlement account of the contract.
    pub fn account(&self) -> String {
        self.terms.account(self.class)
    }

    pub fn is_foreign(&self) -> bool {
        self.terms.is_foreign()
    }

    /// Currency of the contract (the hryvnia for a hryvnia contract).
    pub fn currency(&self) -> Currency {
        self.terms.currency
    }

    /// The contract as a reference (a dimension of the registers of the module).
    pub fn r(&self) -> Ref<Contract> {
        Ref::new(self.id)
    }

    /// The counterparty of the contract as a reference.
    pub fn counterparty_ref(&self) -> Ref<Counterparty> {
        Ref::new(self.counterparty)
    }

    /// An amount in the contract currency.
    pub fn cur(&self, amount: Amount) -> CurAmount {
        CurAmount::new(amount, self.currency())
    }

    /// The NBU rate of the contract currency on `date`; the hryvnia is 1, with no lookup.
    pub fn rate_on(&self, ctx: &dyn PostingReads, date: NaiveDate) -> Result<FxRate> {
        let currency = self.currency();
        if currency.is_uah() {
            return Ok(FxRate::uah());
        }
        let rate = ctx.rate(currency.as_str(), date)?;
        FxRate::entered(currency, rate).map_err(|e| Error::validation(e.to_string()))
    }

    /// Subconto of `account` for this contract by the chart (counterparty, contract).
    pub fn subs(&self, chart: &Chart, account: &str) -> Vec<String> {
        engine::analytics::resolve::slots_of(
            chart,
            account,
            &[
                (Counterparty::CODE, Some(self.counterparty)),
                (Contract::CODE, Some(self.id)),
            ],
        )
        .map(Option::unwrap_or_default)
        .to_vec()
    }

    /// The principal of a short deposit is kept on its deposit bank account (313/314).
    pub fn deposit_account(&self) -> Option<Id> {
        if self.kind == FinKind::Deposit {
            self.terms.deposit_account.map(|r| r.id())
        } else {
            None
        }
    }

    /// Whether interest is charged at all.
    pub fn bears_interest(&self) -> bool {
        self.kind.has_principal()
            && !(self.terms.rate.is_zero() && self.terms.overdue_rate().is_zero())
    }

    /// The text «договір «…»» for messages.
    pub fn title(&self) -> String {
        format!("«{}»", self.name)
    }
}

/// The currency of a `currency` catalog item (the core service «Валюта»): the hryvnia if there is
/// no currency or the item no longer exists. A code that is not an ISO 4217 letter code is an
/// error, because the contract's amounts cannot be read in it.
pub fn currency_code(
    ctx: &dyn engine::BoundedReads,
    currency: Option<Ref<CurrencyItem>>,
) -> Result<Currency> {
    let Some(r) = currency else {
        return Ok(Currency::UAH);
    };
    let Some(item) = ctx.catalog_item_opt(&r.id())? else {
        return Ok(Currency::UAH);
    };
    Currency::parse(item.code.trim()).map_err(|e| Error::validation(e.to_string()))
}

/// The contract with financial terms, `None` for an ordinary contract.
pub fn load(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<Option<FinContract>> {
    let Some(item) = ctx.catalog_item_opt(id)? else {
        return Ok(None);
    };
    of_item(ctx, &item)
}

/// The contract with financial terms of a method or a report parameter (1004 for an unknown
/// id, 1001 without terms).
pub fn required(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<FinContract> {
    let item = ctx.catalog_item_of(Contract::CODE, id)?;
    of_item(ctx, &item)?.ok_or_else(|| {
        Error::field(
            Contract::CODE,
            format!(
                "Договір «{}» не має фінансових умов: оберіть у картці вид фінансового договору",
                item.name
            ),
        )
    })
}

/// The financial contract of a catalog item, `None` without `finKind`.
pub fn of_item(ctx: &dyn engine::BoundedReads, item: &CatalogItem) -> Result<Option<FinContract>> {
    if item.catalog_type != Contract::CODE {
        return Ok(None);
    }
    // The stored card read strictly, the amounts in the currency of its field «Валюта».
    let Some(kind) = ContractTerms::read_draft_in(&item.data, &Currencies::of(ctx))
        .strict()?
        .fin_kind
    else {
        return Ok(None);
    };
    let core = item.data_draft::<ContractData>().strict()?;
    let currency = currency_code(ctx, core.currency)?;
    let mut ignored = Vec::new();
    let terms = Terms::parse(
        &Currencies::of(ctx),
        &item.data,
        currency,
        "data",
        &mut ignored,
    );
    let class = terms.class(ctx, item.org.as_ref())?;
    Ok(Some(FinContract {
        id: item.id,
        class,
        // saturate: a card without an organisation is the organisation itself (a group of the catalog)
        org: item.org.unwrap_or(item.id),
        name: item.name.clone(),
        // saturate: a card without a counterparty is the card itself (a group of the catalog)
        counterparty: core.counterparty.map_or(item.id, |r| r.id()),
        kind,
        terms,
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        number: core.number.unwrap_or_default(),
        date: core.date,
    }))
}

/// Every financial contract of an organization (not marked for deletion).
pub fn of_org(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<FinContract>> {
    let mut out = Vec::new();
    for item in ctx.catalog_items(Contract::CODE, Some(org))? {
        if item.deletion_mark || item.is_group {
            continue;
        }
        if let Some(c) = of_item(ctx, &item)? {
            out.push(c);
        }
    }
    out.sort_by_cached_key(|c| engine::catalog::uk_sort_key(&c.name));
    Ok(out)
}
