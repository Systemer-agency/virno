//! The analytics rules of an organization as the accountant sets them: an edition of the rules from
//! a date ([`set_rules`]) and what a client shows from them ([`fields`]). The record and its
//! reading belong to the platform ([`crate::platform::analytics::org_rules`]); this module holds
//! what the chart of accounts and the type catalogs say about a rule:
//!
//! * the core's ceiling is not crossed: a type goes only on the accounts of the `CostObject` and
//!   `Dimensions` ceilings (a derived one on `DerivedOnly` too), never on 641, 30, 44, class 4 or
//!   off-balance accounts. The role is not set by a rule: a type that may be a cost object is the
//!   cost object on a side of a `CostObject` account and a dimension elsewhere;
//! * at most [`MAX_ENABLED_TYPES`] types are enabled in an organization on a date;
//! * the type exists in the database and is active; the default value is one of its values;
//! * a rule starting on a date in a closed period is rejected by the period lock of the record;
//! * a rule that would leave entries dated from its start date carrying a type where it no longer
//!   goes is rejected (1001), listing the documents to repost. A stricter presence («обов'язковий»)
//!   does not affect existing entries: it is an input requirement, checked when a document is
//!   posted.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;

use super::ceiling::{Ceiling, ceiling, dimension_accounts_text};
use super::object::ANALYTIC_OBJECT;
use super::types::{ANALYTIC_TYPE, AnalyticTypeData, TypeState, ValueSource};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, FieldError, Result};
use crate::fields::Row;
use crate::kinds::Organization;
use crate::meta::ChoiceParam;
use crate::platform::analytics::AnalyticTypeCode;
use crate::platform::analytics::decl::DeclaredTypes;
use crate::platform::analytics::org_rules::{
    AnalyticsRule, DefaultSource, MAX_ENABLED_TYPES, Presence, RuleBody,
};
use crate::platform::analytics::registers::ANALYTICS_RULES;
use crate::platform::ledger::accounts::Chart;
use crate::typed::{Kind, TypedRow};

/// The rule of one type in an edition: the type code and the rule body.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeRule {
    pub analytic_type: AnalyticTypeCode,
    pub body: RuleBody,
}

/// The database's type with this code, together with its card.
fn type_card(ctx: &dyn crate::posting::BoundedReads, code: &str) -> Result<Option<(String, Row)>> {
    Ok(ctx
        .catalog_by_code(ANALYTIC_TYPE, code)?
        .map(|i| (i.name, i.data)))
}

/// The facts of the type `code` for the decomposition of a side
/// ([`crate::platform::analytics::resolve::AnalyticsPort`]).
pub(crate) fn type_facts(
    ctx: &dyn crate::posting::BoundedReads,
    code: &AnalyticTypeCode,
) -> Result<Option<crate::platform::analytics::resolve::TypeFacts>> {
    let Some((name, data)) = type_card(ctx, code.as_str())? else {
        return Ok(None);
    };
    let catalog = match value_source(&data)? {
        ValueSource::OwnList => None,
        ValueSource::Catalog => Some(data.read_req(AnalyticTypeData::F.catalog)?),
    };
    Ok(Some(crate::platform::analytics::resolve::TypeFacts {
        name,
        may_be_cost_object: is_cost_object(&data)?,
        catalog,
    }))
}

/// Whether a cost address names an expense that the closing allocates between the cost objects: its
/// expense item is of the «Загальновиробничі» kind (НП(С)БО 16 п. 16: overheads go to 91, and a
/// closing step allocates them by the allocation base set in the policy). «Розподілити рядок» warns
/// against splitting such an item between cost objects by row (situation Б;
/// [`crate::platform::analytics::resolve::AnalyticsPort`]).
pub(crate) fn closing_allocates(
    ctx: &dyn crate::posting::BoundedReads,
    values: &crate::platform::analytics::Analytics,
) -> Result<bool> {
    use crate::accounting::catalogs::{ExpenseItemData, ExpenseKind};
    let Some(item) = values.get(crate::kinds::ExpenseItem::CODE) else {
        return Ok(false);
    };
    let Some(card) = ctx.catalog_item_opt(&item)? else {
        return Ok(false);
    };
    Ok(card.data.read(ExpenseItemData::F.kind)? == Some(ExpenseKind::Overhead))
}

/// Whether a type may be a cost object (`mayBeCostObject` of its card).
fn is_cost_object(data: &Row) -> Result<bool> {
    Ok(data.read(AnalyticTypeData::F.may_be_cost_object)? == Some(true))
}

/// Where a type's values come from (`values` on its card; the field's default is its own list).
fn value_source(data: &Row) -> Result<ValueSource> {
    Ok(match data.read(AnalyticTypeData::F.values)? {
        Some(v) => v,
        None => ValueSource::OwnList,
    })
}

/// The chart accounts under `mask` (the mask itself first) whose ceiling does not accept the type:
/// a derived type (`derived`) is also allowed on `DerivedOnly`.
fn outside_ceiling(chart: &Chart, mask: &str, derived: bool) -> Vec<String> {
    let takes = |c: Ceiling| match c {
        Ceiling::CostObject | Ceiling::Dimensions => true,
        Ceiling::DerivedOnly => derived,
        Ceiling::Transit | Ceiling::None => false,
    };
    chart
        .subtree(mask)
        .into_iter()
        .filter(|a| !takes(ceiling(chart, &a.code)))
        .map(|a| a.code.clone())
        .collect()
}

/// All problems of the rule edition of `org` from `from`, reported together, with the input paths
/// (`rules.<i>.…`).
fn edition_problems(ctx: &ReadCtx<'_>, org: &Id, rules: &[TypeRule]) -> Result<Vec<FieldError>> {
    let chart = ctx.chart()?;
    let mut errors = Vec::new();
    let mut seen = BTreeMap::new();
    for (i, rule) in rules.iter().enumerate() {
        let code = rule.analytic_type.as_str();
        let path = format!("rules.{i}");
        if let Some(first) = seen.insert(code.to_string(), i) {
            errors.push(FieldError::new(
                format!("{path}.analyticType"),
                format!(
                    "Вид аналітики «{code}» уже є в правилах (рядок {})",
                    first + 1
                ),
            ));
            continue;
        }
        let Some((name, data)) = type_card(ctx, code)? else {
            errors.push(FieldError::new(
                format!("{path}.analyticType"),
                format!("Виду аналітики «{code}» у базі немає"),
            ));
            continue;
        };
        let body = &rule.body;
        if body.enabled && data.read(AnalyticTypeData::F.state)? == Some(TypeState::Closed) {
            errors.push(FieldError::new(
                format!("{path}.enabled"),
                format!("Вид аналітики «{name}» закрито: увімкнути його не можна"),
            ));
        }
        let derived = body.derived_from_subconto.is_some();
        for (j, acc) in body.accounts.iter().enumerate() {
            let at = format!("{path}.accounts.{j}.mask");
            if chart.get(&acc.mask).is_none() {
                errors.push(FieldError::new(
                    at,
                    format!("Рахунку {} немає в плані рахунків", acc.mask),
                ));
                continue;
            }
            if !acc.presence.allows() {
                continue;
            }
            let outside = outside_ceiling(&chart, &acc.mask, derived);
            if !outside.is_empty() {
                errors.push(FieldError::new(
                    at,
                    format!(
                        "Вид «{name}» не ведеться на рахунку {}: аналітику ведуть лише на рахунках {} (стеля програми за Інструкцією № 291 і НП(С)БО 16)",
                        outside.join(", "),
                        dimension_accounts_text()
                    ),
                ));
            }
        }
        if let Some(kind) = &body.derived_from_subconto
            && ctx.app().subconto_kind(kind).is_none()
        {
            errors.push(FieldError::new(
                format!("{path}.derivedFromSubconto"),
                format!("Виду аналітики рахунку «{kind}» немає"),
            ));
        }
        if let DefaultSource::Value { value } = &body.default
            && !is_value_of(ctx, crate::typed::Ref::new(*org), code, &data, value)?
        {
            errors.push(FieldError::new(
                format!("{path}.default.value"),
                format!("Типове значення — не значення виду «{name}» цієї організації"),
            ));
        }
    }
    Ok(errors)
}

/// Whether `value` is a value of the type `code` (its card `data`) in `org`.
fn is_value_of(
    ctx: &ReadCtx<'_>,
    org: crate::typed::Ref<crate::kinds::Organization>,
    code: &str,
    data: &Row,
    value: &Id,
) -> Result<bool> {
    let Some(item) = ctx.catalog_item_opt(value)? else {
        return Ok(false);
    };
    let fits = match value_source(data)? {
        ValueSource::Catalog => {
            data.read(AnalyticTypeData::F.catalog)?.as_deref() == Some(item.catalog_type.as_str())
        }
        ValueSource::OwnList => {
            item.catalog_type == ANALYTIC_OBJECT && item.subtype.as_deref() == Some(code)
        }
    };
    Ok(fits && item.org.is_none_or(|o| o == org.id()))
}

/// The documents of `org` dated from `from` whose entries carry the type `code` on a side where
/// `body` no longer allows it: `(recorder, date)`, ordered by date.
fn entries_outside(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    org: &Id,
    (from, until): (NaiveDate, Option<NaiveDate>),
    code: &str,
    body: &RuleBody,
) -> Result<Vec<(Id, NaiveDate)>> {
    let takes = |account: &Option<String>| {
        body.enabled
            && account
                .as_deref()
                .and_then(|a| body.presence(chart, a))
                .is_some_and(Presence::allows)
    };
    let mut out: Vec<(Id, NaiveDate)> = Vec::new();
    for e in
        crate::platform::analytics::usage::entries_with_type(ctx.conn(), org, from, until, code)?
    {
        if ((e.on_dr && !takes(&e.dr)) || (e.on_cr && !takes(&e.cr)))
            && !out.iter().any(|(r, _)| *r == e.recorder)
        {
            out.push((e.recorder, e.date));
        }
    }
    Ok(out)
}

/// The rule history of `org` with `edition` written from `from`: the dated rule bodies of each
/// type, in order (an edition with the same date replaces the record).
fn history_with(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    edition: &[TypeRule],
) -> Result<BTreeMap<String, Vec<(NaiveDate, RuleBody)>>> {
    let mut out: BTreeMap<String, Vec<(NaiveDate, RuleBody)>> = BTreeMap::new();
    for rec in ctx.info_history(ANALYTICS_RULES, Some(org), &[])? {
        let Some(code) = rec.dims[0].clone() else {
            continue;
        };
        let body: RuleBody = serde_json::from_value(rec.value)
            .map_err(|e| Error::internal(format!("правило аналітики «{code}»: {e}")))?;
        out.entry(code).or_default().push((rec.period, body));
    }
    for rule in edition {
        let list = out
            .entry(rule.analytic_type.as_str().to_string())
            .or_default();
        list.retain(|(d, _)| *d != from);
        list.push((from, rule.body.clone()));
        list.sort_by_key(|(d, _)| *d);
    }
    Ok(out)
}

/// The number of types enabled on `date` according to the history.
fn enabled_at(history: &BTreeMap<String, Vec<(NaiveDate, RuleBody)>>, date: NaiveDate) -> usize {
    history
        .values()
        .filter(|list| {
            list.iter()
                .rev()
                .find(|(d, _)| *d <= date)
                .is_some_and(|(_, b)| b.enabled)
        })
        .count()
}

/// Writes the edition `rules` of the rules of `org` from `from` (`analytics.rule.set`): the rule of
/// each type given. A type enabled before the date but absent from the edition is disabled from
/// that date. All problems are reported together (1001); the period lock rejects a date in a closed
/// period.
pub fn set_rules(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    from: NaiveDate,
    rules: Vec<TypeRule>,
) -> Result<()> {
    ctx.catalog_item_of(Organization::CODE, org)?;
    let read = ctx.read();
    let mut errors = edition_problems(&read, org, &rules)?;
    // The types on before the date and not in the edition go off from it.
    let given = rules.len();
    let mut edition = rules;
    for before in AnalyticsRule::in_force(&read, org, from)? {
        let code = before.analytic_type.as_str();
        if before.body.enabled && !edition.iter().any(|r| r.analytic_type.as_str() == code) {
            edition.push(TypeRule {
                analytic_type: before.analytic_type.clone(),
                body: RuleBody {
                    enabled: false,
                    ..before.body
                },
            });
        }
    }
    // The limit applies from this date and at every later edition of the organization: an edition
    // inserted before a later one adds its types to the later one's days too.
    let history = history_with(&read, org, from, &edition)?;
    let mut dates: Vec<NaiveDate> = history
        .values()
        .flatten()
        .map(|(d, _)| *d)
        .filter(|d| *d >= from)
        .collect();
    dates.sort_unstable();
    dates.dedup();
    if let Some((date, enabled)) = dates
        .iter()
        .map(|d| (*d, enabled_at(&history, *d)))
        .find(|(_, n)| *n > MAX_ENABLED_TYPES)
    {
        let when = if date == from {
            String::new()
        } else {
            format!(
                " з {} (разом із пізнішими правилами)",
                kernel::format_date_ua(date)
            )
        };
        errors.push(FieldError::new(
            "rules",
            format!(
                "В організації можна вести до {MAX_ENABLED_TYPES} видів аналітики одночасно, а в правилах їх {enabled}{when}"
            ),
        ));
    }
    let chart = read.chart()?;
    for (i, rule) in edition.iter().enumerate() {
        // The rule acts until the next record of its type: the entries after it are judged by that
        // one.
        let until = history
            .get(rule.analytic_type.as_str())
            .and_then(|list| list.iter().map(|(d, _)| *d).find(|d| *d > from));
        let docs = entries_outside(
            &read,
            &chart,
            org,
            (from, until),
            rule.analytic_type.as_str(),
            &rule.body,
        )?;
        if docs.is_empty() {
            continue;
        }
        let mut shown: Vec<String> = Vec::new();
        for (r, d) in docs.iter().take(10) {
            shown.push(match read.document_title(r)? {
                Some(title) => title,
                None => format!("документ від {}", kernel::format_date_ua(*d)),
            });
        }
        let more = docs.len().saturating_sub(shown.len());
        // A type turned off by the edition is not a row of the input.
        let path = if i < given {
            format!("rules.{i}")
        } else {
            "rules".to_string()
        };
        errors.push(FieldError::new(
            path,
            format!(
                "Після {} вид «{}» є в проводках там, де нове правило його не дозволяє. Спершу змініть і перепроведіть документи: {}{}",
                kernel::format_date_ua(from),
                rule.analytic_type,
                shown.join("; "),
                if more > 0 { format!(" і ще {more}") } else { String::new() }
            ),
        ));
    }
    Error::check(errors)?;
    for rule in edition {
        let value = serde_json::to_value(&rule.body)?;
        ctx.set_core_info(
            ANALYTICS_RULES,
            Some(org),
            from,
            &[rule.analytic_type.as_str()],
            value,
        )?;
    }
    Ok(())
}

/// The role of a type on the accounts of a mask: decided by the ceiling and the type,
/// never by the rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Role {
    /// The cost object of the side (a type that may be one, on an account of the ceiling
    /// `CostObject`).
    CostObject,
    /// A dimension of the side.
    Dimension,
    /// Derived from the analytics of the account, read and never stored (`DerivedOnly`).
    Derived,
}

/// Where a type applies: an account of the rule, with its presence and role.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FieldAccount {
    pub mask: String,
    pub presence: Presence,
    pub role: Role,
}

/// Where the values of a field come from: the catalog to choose from with its filters.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FieldValues {
    /// `OWN_LIST` or `CATALOG`.
    pub source: ValueSource,
    /// The catalog to choose from: `analytic_object` for a type's own list.
    pub catalog: String,
    /// `analytic_object` only: the type of the objects (`catalog.list {subtype}`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    /// The choice filter that a module declared for its type.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(with = "Vec<serde_json::Value>")]
    pub choice: Vec<ChoiceParam>,
    /// The values form a hierarchy within the type.
    pub hierarchy: bool,
}

/// A field of the block «Аналітика» for a client and an agent (`analytics.field.list`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AnalyticsField {
    pub analytic_type: String,
    pub label: String,
    pub label_many: String,
    pub values: FieldValues,
    /// The type may be a cost object.
    pub cost_object: bool,
    pub accounts: Vec<FieldAccount>,
    /// The default value the rule gives, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub default: Option<Id>,
    /// The document field from which a module takes the default, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_field: Option<String>,
    /// The type's presence on every chart account that a mask of the rule covers, decided by the
    /// server's rule ([`RuleBody::presence`]: the most specific mask the account falls under in the
    /// chart). A client shows it for the account on a form and decides nothing itself.
    pub presence_by_account: Vec<AccountPresence>,
}

/// The presence of a type on one account of the chart (`analytics.field.list`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccountPresence {
    pub account: String,
    pub presence: Presence,
}

/// The fields of the types enabled in `org` on `date` (under the rules in force), ordered by code.
pub fn fields(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Vec<AnalyticsField>> {
    let chart = ctx.chart()?;
    let declared = ctx.app().slot::<DeclaredTypes>();
    let f = AnalyticTypeData::F;
    let mut out = Vec::new();
    for rule in AnalyticsRule::in_force(ctx, org, date)? {
        if !rule.body.enabled {
            continue;
        }
        let code = rule.analytic_type.as_str();
        let Some((name, data)) = type_card(ctx, code)? else {
            continue;
        };
        let cost_object = is_cost_object(&data)?;
        let source = value_source(&data)?;
        let own = source == ValueSource::OwnList;
        let accounts = rule
            .body
            .accounts
            .iter()
            .map(|a| FieldAccount {
                mask: a.mask.clone(),
                presence: a.presence,
                role: match ceiling(&chart, &a.mask) {
                    Ceiling::CostObject if cost_object => Role::CostObject,
                    Ceiling::DerivedOnly => Role::Derived,
                    Ceiling::CostObject
                    | Ceiling::Dimensions
                    | Ceiling::Transit
                    | Ceiling::None => Role::Dimension,
                },
            })
            .collect();
        let (default, default_field) = match &rule.body.default {
            DefaultSource::None => (None, None),
            DefaultSource::Value { value } => (Some(*value), None),
            DefaultSource::Field { field } => (None, Some(field.clone())),
        };
        let label_many = match data.read(f.name_many)? {
            Some(many) => many,
            None => name.clone(),
        };
        out.push(AnalyticsField {
            analytic_type: code.to_string(),
            label: name,
            label_many,
            values: FieldValues {
                source,
                catalog: match source {
                    ValueSource::OwnList => ANALYTIC_OBJECT.to_string(),
                    // A type «З довідника» names its catalog (the check of its card).
                    ValueSource::Catalog => data.read_req(f.catalog)?,
                },
                subtype: own.then(|| code.to_string()),
                choice: declared
                    .and_then(|d| d.get(code))
                    .into_iter()
                    .flat_map(|d| d.spec.choice.iter().cloned())
                    .collect(),
                hierarchy: data.read(f.hierarchy)? == Some(true),
            },
            cost_object,
            accounts,
            default,
            default_field,
            presence_by_account: chart
                .all()
                .filter_map(|a| {
                    rule.body
                        .presence(&chart, &a.code)
                        .map(|presence| AccountPresence {
                            account: a.code.clone(),
                            presence,
                        })
                })
                .collect(),
        });
    }
    Ok(out)
}
