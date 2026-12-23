//! «Відповідність витрат класу 8» (`cost_mapping`) gives the cost address that an expense on class
//! 8 is written off to when the entry does not carry one: a manual operation or a document posted
//! straight to 80–84 («801 → 23/91/92/93/94 залежно від рахунку витрат (статті витрат) або центру
//! витрат»). The cost address is the function account (23, 91–94) and the values of the types of
//! analytics R the organization keeps on it, stored as one field of the platform rather than a
//! group «рахунок · стаття · підрозділ». The accountant edits the table; a row names an expense
//! item (or a group of items), a division (cost centre) or both.
//!
//! The table is a dated information register (the rules share one date model, as in
//! `analytics_rules`): the key is the expense item and the division, the period is the date the row
//! takes effect, and the value is the cost address; a record without an address ends the row from
//! its date. A change from a given date leaves the earlier months as they were closed. Step 8 of
//! the closing (`class8_writeoff`) puts the values of the address on the function account side,
//! under the expense item and division of the class 8 side.
//!
//! The address of an expense (`function_account`) is the first match:
//! 1. the organization's rows in force on the date, the most specific first: item and division,
//!    then the item (its own row before the row of its group), then the division;
//! 2. the cost account of the division (`defaultCostAccount`, otherwise by its kind: production 23,
//!    administration 92, sales 93, other 91), an address without values of R;
//! 3. the account of the expense item («Рахунок витрат», if it is 23 or 91–94), also without values
//!    of R.
//!
//! The defaults come from the standard expense items and divisions; the table holds the exceptions.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;

use crate::accounting::catalogs::division_cost_account;
use crate::analytics::{Analytics, CostAddress};
use crate::ctx::WriteCtx;
use crate::error::{Error, FieldError, Result};
use crate::kinds::{Division, ExpenseItem, Organization};
use crate::meta::{ChoiceParam, FieldMeta};
use crate::platform::meta::info_meta::InfoRegisterDef;
use crate::posting::BoundedReads;
use crate::registers::DimDef;
use crate::typed::TypedRow;
use crate::typed::{Account, FieldValue, InfoRecordValue, Kind, Ref, RegisterRecord};

pub const COST_MAPPING: &str = CostMappingRecord::CODE;

/// The accounts that a row can write class 8 expenses off to (Інструкція № 291, клас 8: «801 →
/// 23/91/92/93/94»), as a leaf sub-account; 24 «Брак у виробництві» is not a row account.
pub const MAPPING_ACCOUNTS: &[&str] = &[
    crate::acc::PRODUCTION.code(),
    crate::acc::OVERHEADS.code(),
    crate::acc::ADMINISTRATIVE_EXPENSES.code(),
    crate::acc::SELLING_EXPENSES.code(),
    crate::acc::OTHER_OPERATING_EXPENSES.code(),
];

/// The name of a record's value field: the cost address.
const EXPENSE: &str = "expense";

/// The «Адреса витрат» field of a record (`register:cost_mapping`, the table dialog): the account,
/// a leaf sub-account of [`MAPPING_ACCOUNTS`], and the values of the organization's types of
/// analytics on it. This is what [`set_mapping`] accepts.
fn mapping_address(f: FieldMeta) -> FieldMeta {
    f.hint("Рахунок без субрахунків під 23, 91, 92, 93 або 94 і аналітика, яку організація веде на ньому: куди закриття місяця списує витрати класу 8")
        .address_account(|a| {
            a.choice(ChoiceParam::value(crate::meta::LEAF_PARAM, serde_json::json!(true)))
                .choice(ChoiceParam::values("$account", MAPPING_ACCOUNTS))
        })
}

/// The metadata of the address of a record, as the check of its values reads it.
fn address_meta() -> FieldMeta {
    mapping_address(CostAddress::field_meta(EXPENSE, "Адреса витрат"))
}

/// The «Стаття витрат» of a row: an item or a group of items, and the picker offers both (a group's
/// row applies to every item in it, [`function_account`]).
fn item_or_group(name: &str, label: &str) -> DimDef {
    DimDef::new(name, label, Some(ExpenseItem::CODE)).choice(ChoiceParam::value(
        "$isGroup",
        serde_json::json!([true, false]),
    ))
}

/// The cost address of an expense and where it came from (for the texts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapped {
    pub address: CostAddress,
    pub by: &'static str,
}

impl Mapped {
    /// The function account of the address.
    pub fn account(&self) -> &str {
        self.address.account.code()
    }
}

/// A register record. Dimensions: the expense item and the division (either may be empty:
/// «будь-яка»). Value: the cost address of the function account; without it, the row ends from the
/// date of the record.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "cost_mapping",
    label = "Відповідність витрат класу 8",
    info, overlap = exclusive, class = closing_input,
    org_scoped
)]
pub struct CostMappingRecord {
    #[dim(label = "Стаття витрат", ctor = self::item_or_group())]
    pub expense_item: Option<Ref<ExpenseItem>>,
    #[dim(label = "Підрозділ (центр витрат)")]
    pub division: Option<Ref<Division>>,
    #[value(label = "Адреса витрат", meta = mapping_address)]
    pub expense: Option<CostAddress>,
}

pub fn info_register() -> InfoRegisterDef {
    CostMappingRecord::info_def()
}

/// A table row, in effect from its date.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MappingRow {
    /// The expense item or group of items; none means any.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub expense_item: Option<Id>,
    /// The division (cost centre); none means any.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub division: Option<Id>,
    /// The cost address (the function account and the values of R on it); with none, the row ends
    /// from `validFrom`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expense: Option<CostAddress>,
    /// The date the row acts from.
    pub valid_from: NaiveDate,
}

/// All records of the table of `org`, ordered by key and date, that is, every change of the rows.
pub fn history(ctx: &dyn BoundedReads, org: &Id) -> Result<Vec<MappingRow>> {
    let mut rows = Vec::new();
    for rec in ctx.info_history(COST_MAPPING, Some(org), &[])? {
        let record = CostMappingRecord::from_record(&rec)?;
        rows.push(MappingRow {
            expense_item: record.expense_item.map(|i| i.id()),
            division: record.division.map(|d| d.id()),
            expense: record.expense,
            valid_from: rec.period,
        });
    }
    rows.sort_by(|a, b| {
        (a.expense_item, a.division, a.valid_from).cmp(&(b.expense_item, b.division, b.valid_from))
    });
    Ok(rows)
}

/// The rows of `org` in force on `date`: for each key, the latest record on or before the date,
/// skipping ended rows.
pub fn in_force(ctx: &dyn BoundedReads, org: &Id, date: NaiveDate) -> Result<Vec<MappingRow>> {
    let mut latest: BTreeMap<(Option<Id>, Option<Id>), MappingRow> = BTreeMap::new();
    for row in history(ctx, org)? {
        if row.valid_from <= date {
            latest.insert((row.expense_item, row.division), row);
        }
    }
    Ok(latest
        .into_values()
        .filter(|r| r.expense.is_some())
        .collect())
}

/// A change to the table: a key's row from a date.
#[derive(Debug, Clone)]
pub struct MappingChange {
    pub org: Id,
    pub valid_from: NaiveDate,
    pub expense_item: Option<Id>,
    pub division: Option<Id>,
    /// The function account of the address; none ends the row from the date.
    pub account: Option<String>,
    /// The values of the address's types of analytics R (under the account).
    pub analytics: Analytics,
}

/// Writes the row of `change` from its date (all problems are reported together, 1001; the period
/// lock rejects a date in a closed period, 1002). The account of the address is a function account
/// of the chart (23, 91–94, Інструкція № 291, клас 8), and its values must be of the types the
/// organization keeps on the account on that date (the platform check, as for a cost address of a
/// card); the key names an expense item, a division or both.
pub fn set_mapping(ctx: &mut WriteCtx<'_>, change: &MappingChange) -> Result<MappingRow> {
    ctx.catalog_item_of(Organization::CODE, &change.org)?;
    let read = ctx.read();
    let mut errors = Vec::new();
    if change.expense_item.is_none() && change.division.is_none() {
        errors.push(FieldError::new(
            "expenseItem",
            "Укажіть статтю витрат, підрозділ або обидва",
        ));
    }
    for (path, id, kind, what) in [
        (
            "expenseItem",
            change.expense_item,
            ExpenseItem::CODE,
            "статей витрат",
        ),
        ("division", change.division, Division::CODE, "підрозділів"),
    ] {
        let Some(id) = id else { continue };
        match read.catalog_item_opt(&id)? {
            Some(item) if item.catalog_type == kind => {
                if kind == Division::CODE && item.org.is_some_and(|o| o != change.org) {
                    errors.push(FieldError::new(path, "Підрозділ іншої організації"));
                }
            }
            _ => errors.push(FieldError::new(
                path,
                format!("Такого елемента немає в довіднику {what}"),
            )),
        }
    }
    if let Some(account) = &change.account {
        let chart = read.chart()?;
        if chart.get(account).is_none() {
            errors.push(FieldError::new(
                "expense.account",
                format!("Рахунку {account} немає в плані рахунків"),
            ));
        } else if !MAPPING_ACCOUNTS.iter().any(|r| chart.is_under(account, r)) {
            errors.push(FieldError::new(
                "expense.account",
                "Витрати класу 8 списуються на 23, 91, 92, 93 або 94 (Інструкція № 291, клас 8)",
            ));
        } else if !chart.is_leaf(account) {
            errors.push(FieldError::new(
                "expense.account",
                format!("Рахунок {account} має субрахунки: укажіть субрахунок"),
            ));
        } else if !change.analytics.is_empty() {
            let address = CostAddress::new(Account::stored(account), change.analytics.clone());
            let mut data = crate::fields::Row::new();
            data.insert(EXPENSE.to_string(), address.write_value());
            errors.extend(crate::platform::analytics::doc::address_errors(
                &read,
                &[address_meta()],
                &data,
                &change.org,
                change.valid_from,
            )?);
        }
    } else if !change.analytics.is_empty() {
        errors.push(FieldError::new(
            "expense.account",
            "Укажіть рахунок адреси витрат",
        ));
    }
    Error::check(errors)?;
    let expense = match &change.account {
        Some(code) => Some(CostAddress::new(
            Account::parse(code, &read.chart()?)?,
            change.analytics.clone(),
        )),
        None => None,
    };
    let item = change
        .expense_item
        .map(|i| i.to_string())
        // saturate: a change without an expense item is compared as a blank one (the check of the
        // record names it)
        .unwrap_or_default();
    // saturate: a change without a division counts as blank
    let division = change.division.map(|d| d.to_string()).unwrap_or_default();
    let value = CostMappingRecord {
        expense_item: change.expense_item.map(Ref::new),
        division: change.division.map(Ref::new),
        expense: expense.clone(),
    }
    .value();
    ctx.set_core_info(
        COST_MAPPING,
        Some(&change.org),
        change.valid_from,
        &[item.as_str(), division.as_str()],
        value,
    )?;
    Ok(MappingRow {
        expense_item: change.expense_item,
        division: change.division,
        expense,
        valid_from: change.valid_from,
    })
}

/// How specific a table row is: whether it names both item and division, then the rank of the item
/// (its own row ranks above the row of its group), then the division.
type Specificity = (bool, usize, bool);

/// The expense item and its groups, the item first.
fn item_chain(ctx: &dyn crate::posting::BoundedReads, item: &str) -> Result<Vec<Id>> {
    let mut out = Vec::new();
    // A subconto that is not an id means a damaged database, reported with its analytics. It must
    // never give an item without its chain, silently mapped by the next rule.
    let mut next = crate::document::stored_subconto(ctx.app(), "expense_item", None, Some(item))?;
    while let Some(id) = next {
        if out.contains(&id) || out.len() > 16 {
            break;
        }
        out.push(id);
        next = ctx.catalog_item_opt(&id)?.and_then(|i| i.parent);
    }
    Ok(out)
}

/// The cost address of an expense on class 8 of `org` on `date`, by its expense item and division
/// (`None` if nothing maps it): the address of a table row, otherwise the account of the cost
/// centre or of the item, without values of R.
pub fn function_account(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
    expense_item: Option<&str>,
    division: Option<&str>,
) -> Result<Option<Mapped>> {
    let chain = match expense_item {
        Some(i) => item_chain(ctx, i)?,
        None => Vec::new(),
    };
    // 1. the table
    let mut best: Option<(Specificity, CostAddress)> = None;
    for row in in_force(ctx, org, date)? {
        let Some(address) = row.expense else { continue };
        let item_rank = match row.expense_item {
            None => 0,
            Some(i) => match chain.iter().position(|c| *c == i) {
                Some(depth) => chain.len() + 1 - depth,
                None => continue,
            },
        };
        let div_rank = match row.division.map(|d| d.to_string()) {
            None => false,
            Some(d) if Some(d.as_str()) == division => true,
            Some(_) => continue,
        };
        if item_rank == 0 && !div_rank {
            continue;
        }
        let key = (item_rank > 0 && div_rank, item_rank, div_rank);
        if best.as_ref().is_none_or(|(k, _)| key > *k) {
            best = Some((key, address));
        }
    }
    if let Some((_, address)) = best {
        return Ok(Some(Mapped {
            address,
            by: "відповідністю витрат класу 8",
        }));
    }
    let plain = |account: &str| CostAddress::new(Account::stored(account), Analytics::new());
    let chart = ctx.chart()?;
    let is_function = |a: &str| {
        chart.get(a).is_some()
            && chart.is_leaf(a)
            && MAPPING_ACCOUNTS.iter().any(|p| chart.is_under(a, p))
    };
    // 2. The cost centre.
    // A subconto that is not an id means a damaged database, reported with its analytics; the cost
    // account of the division must never be skipped.
    if let Some(d) = crate::document::stored_subconto(ctx.app(), "division", None, division)?
        && let Some(div) = ctx.catalog_item_opt(&d)?
    {
        let account = division_cost_account(&div)?;
        if is_function(&account) {
            return Ok(Some(Mapped {
                address: plain(&account),
                by: "рахунком витрат підрозділу",
            }));
        }
    }
    // 3. the expense item
    for id in &chain {
        if let Some(item) = ctx.catalog_item_opt(id)? {
            let account = match item
                .data
                .read(crate::core_catalogs::ExpenseItemData::F.account)?
            {
                Some(a) => a.code().to_string(),
                None => String::new(),
            };
            let account = account.trim();
            if !account.is_empty() && is_function(account) {
                return Ok(Some(Mapped {
                    address: plain(account),
                    by: "рахунком витрат статті",
                }));
            }
        }
    }
    Ok(None)
}
