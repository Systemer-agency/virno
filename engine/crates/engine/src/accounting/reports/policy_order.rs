//! «Наказ про облікову політику»: the edition of an organization's accounting policy in force on a
//! date, presented as the order that approves it, with the details of the order and its numbered
//! clauses by sections ([`policy_order`]). The report `accounting_policy {org, date}` shows them on
//! the screen and is printed by the form `policy_order` of the crate `print`.
//!
//! What the sources say (a checked norm states its edition; an unchecked one is shown here with
//! «(перевірити)» and is not printed in the order):
//!
//! * Закон № 996-XIV ст. 8 ч. 5: the only requirement of the law. The enterprise determines its
//!   accounting policy itself «за погодженням з власником (власниками) або уповноваженим ним
//!   органом (посадовою особою) відповідно до установчих документів». Neither the law nor the
//!   standards fix a form or a list of details of the order; the mandatory details of a primary
//!   document (ст. 9) do not apply to an administrative document.
//! * НП(С)БО 6 п. 9: the grounds for changing the policy (`changeGround`).
//! * Методичні рекомендації щодо облікової політики підприємства (наказ Мінфіну від 27.06.2013
//!   № 635) are recommendations, not a requirement. Under п. 1.3 the document names the methods for
//!   which the normative acts allow more than one variant, and the estimates; a method with one
//!   variant is left out. Under п. 3.4 a change is made to the base document from a stated date,
//!   and a considerable change as a new edition.
//! * Правила організації діловодства та архівного зберігання документів (наказ Мін'юсту від
//!   18.06.2015 № 1000/5, ред. від 04.04.2026) are binding for enterprises of every form of
//!   ownership (розд. I п. 1). The structure of an order is set by розд. II гл. 10: п. 3, the
//!   heading starts with «Про»; п. 4, the preamble and the operative part; п. 5, «НАКАЗУЮ:» in
//!   capitals on a new line; п. 6, clauses in Arabic numerals; п. 9, the control; п. 10, the order
//!   comes into force when signed and registered unless its text sets another date, so the date the
//!   edition applies from is in the text. Under гл. 1 п. 6 an administrative document is changed
//!   only by a new one; under гл. 1 п. 11 it has the details «з урахуванням вимог ДСТУ 4163:2020»
//!   (the text of the standard is not checked, so this is unverified).
//! * Типова інструкція з діловодства (постанова КМУ від 17.01.2018 № 55), п. 87–93, is binding for
//!   state bodies only and is a sample for the others.
//!
//! So the order has a place for the owner's agreement, and an edition that changes an approved one
//! refers to the previous order ([`PreviousOrder`]).
//!
//! What the calculation applies but is not an element of the accounting policy (the conditions of
//! pay) goes into a reference appendix to the order ([`OrderSection::appendix`]). An option the
//! order does not print keeps its number and is left out.
//!
//! The numbers of the clauses are permanent ([`crate::platform::policy::PolicyClause`]). A clause
//! of an option prints its label and the chosen value in words, and a fixed clause prints its text.
//! A section that does not apply to the organization (its profile) prints «не застосовується», and
//! so does a clause that is hidden by its condition or does not apply to the organization
//! (`NumberedOption::applies`).

use chrono::{Datelike, NaiveDate};
use kernel::Id;
use serde::Serialize;
use serde_json::{Map, Value};

use super::params::read;
use super::{Report, ReportResult, ReportRow, RowStyle, typed_row};
use crate::accounting::catalogs::OrgKind;
use crate::accounting::policy::{OrderRequisites, PolicyReadExt};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::fields::Fields;
use crate::kinds::Organization;
use crate::meta::{FieldKind, FieldMeta, Placement, ReportMeta};
use crate::notice::{EnginePolicyNotice, Notice};
use crate::platform::integrity::Basis;
use crate::platform::meta::sections::Visibility;
use crate::platform::policy::{ClauseRef, PolicyClause, PolicyOption, StatementKind};
use crate::typed::{FieldSet, Kind, Ref, ReportParams, ReportRow as TypedRow, ReportRowValues};

/// Code of the report.
pub const ACCOUNTING_POLICY: &str = "accounting_policy";

/// What a section that does not apply to the organization and a clause hidden by its
/// condition say.
pub const NOT_APPLICABLE: &str = "не застосовується";
/// The value of an option that is not set and has no default.
pub const NOT_SET: &str = "не встановлено";

/// Key of the order's tax decisions block ([`OrderSection::tax_decisions`]).
pub const TAX_DECISIONS: &str = "tax_decisions";
/// Title of the tax decisions block.
pub const TAX_DECISIONS_TITLE: &str = "Податковий облік (рішення платника податків)";
/// The note under the title of the tax decisions block (clause 7.1 rests on an order of the
/// Ministry of Finance made under the Code, ПКУ п. 3.1, 201.2; the clause numbers are those of
/// their sections).
pub const TAX_DECISIONS_NOTE: &str = "Рішення прийнято відповідно до Податкового кодексу України та нормативно-правових актів, прийнятих на його виконання; елементами облікової політики (ст. 1 Закону № 996-XIV) вони не є. Пункти наведено під їхніми сталими номерами.";

/// What a clause of the order is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderClauseKind {
    /// A policy option: its label and the chosen value.
    Option,
    /// A method the program keeps in one way.
    Fixed,
}

/// A clause of the order.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderClause {
    /// `section.clause` (`9.3`).
    pub number: String,
    /// `section.name`: the name of the clause in the lock file.
    pub key: String,
    pub kind: OrderClauseKind,
    /// The option's label, or the text of a fixed clause.
    pub text: String,
    /// The chosen value in words (options only): the label of an enumeration value,
    /// «так» / «ні», a number as printed, [`NOT_SET`], [`NOT_APPLICABLE`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// The norm of the clause: «КЗпП, ст. 108».
    #[serde(skip_serializing_if = "Option::is_none")]
    pub norm: Option<String>,
    /// The norm is checked against the primary source. If `false`, the printed order leaves the
    /// norm out, and the report says that it is still being checked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub norm_verified: bool,
}

impl OrderClause {
    /// The norm as the report shows it: «КЗпП, ст. 108 (норму ще звіряємо)».
    pub fn norm_label(&self) -> Option<String> {
        self.norm.as_ref().map(|n| {
            if self.norm_verified {
                n.clone()
            } else {
                format!("{n} (норму ще звіряємо)")
            }
        })
    }

    /// Whether the option has no value and no default. The report then shows [`NOT_SET`] and the
    /// order leaves the clause out, because an order states what the enterprise decided.
    pub fn is_unset(&self) -> bool {
        self.kind == OrderClauseKind::Option && self.value.as_deref() == Some(NOT_SET)
    }

    /// The clause as a sentence of the order, without its number and norm: «Доплата за нічні, %:
    /// 20».
    pub fn sentence(&self) -> String {
        match &self.value {
            Some(v) => format!("{}: {v}", self.text),
            None => self.text.clone(),
        }
    }
}

/// A section of the order.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderSection {
    pub no: u16,
    pub key: String,
    pub title: String,
    /// Whether the section applies to the organization; if `false`, it is printed as
    /// [`NOT_APPLICABLE`], without clauses.
    pub applies: bool,
    /// The note under the title: what the clauses of the section are.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The section is a reference appendix to the order, printed after its signatures.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub appendix: bool,
    /// Whether this is the block «Податковий облік (рішення платника податків)»: the taxpayer's
    /// decisions from every section ([`crate::platform::policy::NumberedOption::tax_decision`])
    /// under their permanent numbers, placed after the sections of the policy. It has no number of
    /// its own (`no` is 0) and lists only the clauses that apply to the organization.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub tax_decisions: bool,
    pub clauses: Vec<OrderClause>,
}

/// The order that approved the edition in force before this one: the new order changes it and
/// names it by its number and date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviousOrder {
    pub number: String,
    pub date: NaiveDate,
}

/// The order on the accounting policy of an organization as of a date.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyOrder {
    pub org: Id,
    /// The date the order is requested for.
    pub date: NaiveDate,
    /// The first day of the edition in force on the date; `None` if no edition was in force.
    pub valid_from: Option<NaiveDate>,
    /// Number of the order (`policy.engine.orderNumber`).
    pub number: String,
    /// Date of the order (`policy.engine.orderDate`).
    pub order_date: Option<NaiveDate>,
    /// Place where the order is drawn up (`policy.engine.orderPlace`).
    pub place: String,
    /// The ground of a change (`policy.engine.changeGround`).
    pub change_ground: String,
    /// The order of the edition in force before this one, if an order approved that edition. The
    /// current order is then «Про внесення змін до наказу від … № …».
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<PreviousOrder>,
    pub sections: Vec<OrderSection>,
}

impl PolicyOrder {
    /// Whether the edition is approved by its own order: the number and date are set and are not
    /// those of the previous edition (a new edition is recorded with the details of the edition
    /// before it until the accountant enters the new order). Otherwise the form is printed as a
    /// draft («ПРОЄКТ») without a number and a date.
    pub fn approved(&self) -> bool {
        let own = !self.number.trim().is_empty() && self.order_date.is_some();
        let carried = self
            .previous
            .as_ref()
            .is_some_and(|p| p.number == self.number.trim() && Some(p.date) == self.order_date);
        own && !carried
    }

    /// The order changes an approved edition: it refers to the previous order.
    pub fn is_change(&self) -> bool {
        self.previous.is_some()
    }

    /// Whether the edition is in force from the start of accounting. The typical policy of an
    /// organization without a date for the start of accounting is recorded from the earliest date
    /// (`accounting::policy::register`), which is not a date to print.
    pub fn from_the_start(&self) -> bool {
        self.valid_from
            .is_some_and(|d| d.year() <= kernel::MIN_YEAR)
    }
}

/// «КЗпП, ст. 108».
fn norm_text(norm: &Basis) -> String {
    format!("{}, {}", norm.act, norm.article)
}

/// A number as printed: a decimal comma, no trailing zeros of a decimal.
fn number_text(value: &Value) -> String {
    let raw = value
        .as_str()
        .map_or_else(|| value.to_string(), |s| s.trim().to_string());
    let raw = if raw.contains('.') {
        raw.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        raw
    };
    raw.replace('.', ",")
}

/// Returns the value of an option in words.
fn value_text(ctx: &ReadCtx<'_>, field: &FieldMeta, value: &Value) -> Result<String> {
    let raw = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_string);
    Ok(match field.kind {
        FieldKind::Bool => {
            match crate::fields::value::boolean(&field.name, &field.label, Some(value))? {
                Some(true) => "так".into(),
                Some(false) => "ні".into(),
                None => raw,
            }
        }
        FieldKind::Enum => field.enum_label(&raw).to_string(),
        // A value object with parts: its presentation (engine::typed::composite).
        FieldKind::Composite => value
            .get(engine::typed::composite::PRESENTATION)
            .and_then(Value::as_str)
            // saturate: a value without a label of its option is printed as it is
            .map_or(raw, str::to_string),
        FieldKind::Analytics | FieldKind::CostAddress => {
            crate::analytics::doc::block_text(ctx, field.kind, value)?
        }
        FieldKind::AnalyticsSplit => crate::analytics::split::text(value),
        FieldKind::Amount => {
            let mut row = Map::new();
            row.insert("v".into(), value.clone());
            match row.get_amount("v") {
                Ok(a) => kernel::format_amount_ua(a),
                // saturate(shown_as_stored): a damaged amount is printed as it is stored (the order shows it, not
                // a blank)
                Err(_) => raw,
            }
        }
        FieldKind::Int
        | FieldKind::Decimal
        | FieldKind::Qty
        | FieldKind::Price
        | FieldKind::Rate => number_text(value),
        FieldKind::Date => match kernel::parse_date(&raw) {
            Ok(d) => kernel::format_date_ua(d),
            Err(_) => raw,
        },
        FieldKind::Ref => match raw.parse::<Id>() {
            // saturate: an id of a card that is gone is printed as it is
            Ok(id) => ctx.catalog_item_opt(&id)?.map_or(raw, |item| item.name),
            // saturate(shown_as_stored): a reference that cannot be read is printed in the order as
            // it is stored, never as a blank
            Err(_) => raw,
        },
        FieldKind::Account => match ctx.chart()?.get(&raw) {
            Some(account) => format!("{raw} «{}»", account.name),
            None => raw,
        },
        FieldKind::String | FieldKind::Text | FieldKind::Period => raw,
    })
}

/// Builds a form row of the option values of one holder (a policy section or a group inside it):
/// what is set in the policy, else the default of the option. The options' conditions
/// (`visibleWhen`) read this row.
fn section_values<'o>(
    options: impl Iterator<Item = &'o PolicyOption>,
    policy: &Map<String, Value>,
) -> Map<String, Value> {
    options
        .filter_map(|o| {
            o.value_in(policy)
                .or(o.field.default.as_ref())
                .map(|v| (o.field.name.clone(), v.clone()))
        })
        .collect()
}

/// Returns the section `module` of the record as its owner reads it: every option at its path (a
/// part of a group inside the group's object), with the set value or else the option's default.
/// This is what a clause in words reads ([`crate::platform::policy::NumberedOption::describe`]).
fn section_object<'o>(
    options: impl Iterator<Item = &'o PolicyOption>,
    policy: &Map<String, Value>,
) -> Map<String, Value> {
    let mut out = Map::new();
    for o in options {
        let Some(v) = o.value_in(policy).or(o.field.default.as_ref()) else {
            continue;
        };
        match &o.group {
            None => {
                out.insert(o.field.name.clone(), v.clone());
            }
            Some(g) => {
                if let Value::Object(group) = out
                    .entry(g.clone())
                    .or_insert_with(|| Value::Object(Map::new()))
                {
                    group.insert(o.field.name.clone(), v.clone());
                }
            }
        }
    }
    out
}

fn option_clause(
    ctx: &ReadCtx<'_>,
    option: &PolicyOption,
    clause: &PolicyClause,
    values: &Map<String, Value>,
    section: &Map<String, Value>,
    profile: Option<&crate::accounting::tax_profile::on::ProfileOn>,
    inherited: bool,
) -> Result<OrderClause> {
    // A clause is hidden by its condition on the other options of the section, or because it does
    // not apply to the organization by its profile (like the cash flow statement of an organization
    // that draws up the simplified statements, 14.1).
    let hidden = option
        .field
        .visible_when
        .as_ref()
        .is_some_and(|c| !c.holds(&|name: &str| values.get(name)))
        || match (clause.applies.as_ref(), profile) {
            // A clause with its own condition is decided by it.
            (Some(w), Some(p)) => !w.holds(p),
            // A clause without one: by the section (its module).
            (None, _) | (Some(_), None) => !inherited,
        };
    let value = if hidden {
        NOT_APPLICABLE.to_string()
    } else if let Some(describe) = clause.describe {
        // An element made of several options of the form, in words.
        (describe.0)(section)
    } else {
        match values.get(&option.field.name).filter(|v| !v.is_null()) {
            Some(v) if v.as_str() != Some("") => {
                let text = value_text(ctx, &option.field, v)?;
                // Appends the ground the law gives for this choice.
                match clause.value_note(v) {
                    Some(note) => format!("{text} — {note}"),
                    None => text,
                }
            }
            // An option that is not set shows what the program does in that case, if its clause
            // says it (`value_note("null", …)`), and otherwise «не встановлено». The report shows
            // «не встановлено», but the order leaves the clause out (the head signs decisions, not
            // blanks).
            _ => match clause.value_note(&Value::Null) {
                Some(note) => note.to_string(),
                None => NOT_SET.to_string(),
            },
        }
    };
    let norm = clause.norm.as_ref();
    Ok(OrderClause {
        number: clause.number.clone(),
        key: option.clause_key(),
        kind: OrderClauseKind::Option,
        // Takes the text of the clause in the order, or else the label of the option.
        text: clause
            .order_text
            .clone()
            .unwrap_or_else(|| option.field.label.clone()),
        value: Some(value),
        norm: norm.map(norm_text),
        norm_verified: norm.is_some_and(|n| n.verified),
    })
}

/// The clause is a decision of the taxpayer ([`crate::platform::policy::PolicyClause::tax_decision`]).
fn is_tax_decision(clause: &ClauseRef<'_>) -> bool {
    match clause {
        ClauseRef::Option(_, c) => c.tax_decision,
        ClauseRef::Statement(_) => false,
    }
}

/// Returns the approval details of a policy: the `(number, date)` of its order.
fn approval(
    policy: &crate::accounting::policy::AccountingPolicy,
) -> Result<(String, Option<NaiveDate>)> {
    let r = policy.section::<OrderRequisites>()?;
    Ok((
        r.order_number
            .map(|s| s.trim().to_string())
            // saturate: an option without a value is printed blank
            .unwrap_or_default(),
        r.order_date,
    ))
}

/// Builds an organization's order on the accounting policy as of a date: the edition in force then,
/// with the details of its approval. Without an edition in force (`valid_from: None`), the clauses
/// show the program's defaults.
pub fn policy_order(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<PolicyOrder> {
    let app = ctx.app();
    let record = ctx.policy_record(org, date)?;
    let mut policy = ctx.policy(org, date)?;
    // A value removed from an option prints as the legal code that replaces it, the one the program
    // applies (`PolicySection::RETIRED`).
    policy.retire(app);
    // The flat keys of the accounting core with their defaults, and the module sections.
    let stored = match serde_json::to_value(&policy)? {
        Value::Object(m) => m,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Map::new()
        }
    };
    let requisites = policy.section::<OrderRequisites>()?;
    let requisite =
        // saturate: an option without a value is printed blank
        |v: &Option<String>| v.as_deref().map(str::trim).unwrap_or_default().to_string();
    let (number, order_date) = approval(&policy)?;
    // The edition in force the day before this one starts, when an order approved it.
    let previous = match record.valid_from.and_then(|d| d.pred_opt()) {
        Some(before) if ctx.policy_record(org, before)?.valid_from.is_some() => {
            match approval(&ctx.policy(org, before)?)? {
                (n, Some(d)) if !n.is_empty() => Some(PreviousOrder { number: n, date: d }),
                _ => None,
            }
        }
        _ => None,
    };
    // Applicability is taken on the first day of the edition, not today: an edition of 01.01.2026
    // of a company that became a single tax payer on 01.04.2026 prints its clauses of the profit
    // tax. Without an edition, it is taken on the date of the order.
    let profile = crate::accounting::profile_flags::profile_on_opt(
        ctx,
        org,
        // Without an edition in force, applicability is taken on the date of the order.
        match record.valid_from {
            Some(from) => from,
            None => date,
        },
    )?;
    // The form rows of the holders the options keep their values in (a section, a group), and the
    // sections as their owners read them (a clause in words).
    let mut values: std::collections::BTreeMap<String, Map<String, Value>> = Default::default();
    let mut objects: std::collections::BTreeMap<&str, Map<String, Value>> = Default::default();
    for o in app.policy_options() {
        if let std::collections::btree_map::Entry::Vacant(e) = values.entry(o.form_key()) {
            let row = section_values(
                app.policy_options().filter(|x| x.form_key() == *e.key()),
                &stored,
            );
            e.insert(row);
        }
        if !objects.contains_key(o.module.as_str()) {
            let options = app.policy_options().filter(|x| x.module == o.module);
            objects.insert(o.module.as_str(), section_object(options, &stored));
        }
    }
    let empty = Map::new();
    let mut sections = Vec::new();
    // Collects the taxpayer's decisions of every section, in the order of their numbers.
    let mut tax = Vec::new();
    for section in app.policy_sections().filter(|s| s.printed) {
        // A section takes the applicability of the module that owns it as the run reads it: a flag
        // of the card means «the flag, or the module has data», so a module whose steps run by its
        // documents prints the clauses they read …
        let inherited = match profile.as_ref() {
            None => true,
            Some(p) => {
                let has_data = match app.policy_section_module(&section.key) {
                    Some(module) => crate::accounting::closing::applicability::module_has_data(
                        ctx, module, org,
                        // Looks at the data of the area up to the date of the order.
                        date,
                    )?,
                    None => false,
                };
                let run = crate::accounting::closing::applicability::RunProfile::new(p, has_data);
                app.policy_section_applies(&section.key, section.applies.as_ref(), &run)
            }
        };
        let mut clauses = Vec::new();
        // If the section prints clauses and every one of them is a tax decision, nothing of it is
        // left among the sections of the policy (for a payer of VAT and a non-payer alike).
        let printed_clauses: Vec<ClauseRef<'_>> = app
            .policy_clauses(&section.key)
            .into_iter()
            .filter(ClauseRef::is_printed)
            .collect();
        // … and a clause the module declares with its own condition is decided by that condition:
        // the VAT on a nonresident's services to a single tax payer who is not a VAT payer
        // (п. 208.2 ПКУ) is a clause of the «ПДВ» section of a non-payer.
        let explicit_holds = profile.as_ref().is_some_and(|p| {
            printed_clauses.iter().any(|c| match c {
                ClauseRef::Option(_, cl) => cl.applies.as_ref().is_some_and(|w| w.holds(p)),
                ClauseRef::Statement(_) => false,
            })
        });
        let applies = inherited || explicit_holds;
        let only_tax = !printed_clauses.is_empty() && printed_clauses.iter().all(is_tax_decision);
        if applies {
            // An option the order does not print keeps its number and is left out.
            let printed = app
                .policy_clauses(&section.key)
                .into_iter()
                .filter(ClauseRef::is_printed);
            for clause in printed {
                let tax_decision = is_tax_decision(&clause);
                let built = match clause {
                    ClauseRef::Option(o, cl) => option_clause(
                        ctx,
                        o,
                        cl,
                        // saturate: a holder without values has none to print
                        values.get(&o.form_key()).unwrap_or(&empty),
                        // saturate: a module without objects has none to print
                        objects.get(o.module.as_str()).unwrap_or(&empty),
                        profile.as_ref(),
                        inherited,
                    )?,
                    // If the module does not apply to a section, its statements are not the
                    // organization's, even when the section is printed for a clause with its own
                    // condition.
                    ClauseRef::Statement(_) if !inherited => continue,
                    ClauseRef::Statement(s) => OrderClause {
                        number: s.number.clone(),
                        key: format!("{}.{}", s.section, s.name),
                        kind: match s.kind {
                            StatementKind::Fixed => OrderClauseKind::Fixed,
                        },
                        text: s.text.clone(),
                        value: None,
                        norm: s.norm.as_ref().map(norm_text),
                        norm_verified: s.norm.as_ref().is_some_and(|n| n.verified),
                    },
                };
                if !tax_decision {
                    clauses.push(built);
                } else if built.value.as_deref() != Some(NOT_APPLICABLE) {
                    // A decision that does not apply to the organization is left out of the block.
                    tax.push(built);
                }
            }
        }
        if only_tax {
            continue;
        }
        sections.push(OrderSection {
            no: section.no,
            key: section.key.clone(),
            title: section.title.clone(),
            applies,
            note: if applies {
                section.note.clone()
            } else {
                String::new()
            },
            appendix: section.appendix,
            tax_decisions: false,
            clauses,
        });
    }
    if !tax.is_empty() {
        // The last block of the policy: after its last section, before the reference appendices.
        let at = match sections.iter().rposition(|s| !s.appendix) {
            Some(i) => i + 1,
            None => 0,
        };
        sections.insert(
            at,
            OrderSection {
                no: 0,
                key: TAX_DECISIONS.to_string(),
                title: TAX_DECISIONS_TITLE.to_string(),
                applies: true,
                note: TAX_DECISIONS_NOTE.to_string(),
                appendix: false,
                tax_decisions: true,
                clauses: tax,
            },
        );
    }
    Ok(PolicyOrder {
        org: *org,
        date,
        valid_from: record.valid_from,
        number,
        order_date,
        place: requisite(&requisites.order_place),
        change_ground: requisite(&requisites.change_ground),
        previous,
        sections,
    })
}

/// «з 01.01.2026» / «з початку ведення обліку».
pub fn effective_text(order: &PolicyOrder) -> String {
    match order.valid_from {
        Some(_) if order.from_the_start() => "з початку ведення обліку".to_string(),
        Some(d) => format!("з {}", kernel::format_date_ua(d)),
        None => String::new(),
    }
}

/// «наказ від 02.01.2026 № 1-ОП».
pub fn order_ref(number: &str, date: NaiveDate) -> String {
    format!("наказ від {} № {number}", kernel::format_date_ua(date))
}

/// «наказ від 02.01.2026 № 1-ОП» / «наказом не затверджена» / «зміни до наказу від
/// 02.01.2026 № 1-ОП наказом не затверджені».
pub fn approval_text(order: &PolicyOrder) -> String {
    match (order.order_date, &order.previous) {
        (Some(d), _) if order.approved() => order_ref(&order.number, d),
        (_, Some(p)) => format!(
            "зміни до {} наказом не затверджені",
            order_ref(&p.number, p.date).replacen("наказ ", "наказу ", 1)
        ),
        _ => "типова, наказом не затверджена".to_string(),
    }
}

/// «Наказ про облікову політику»: the sections and the clauses of the edition in force on the
/// date. Printed by the form `policy_order`.
pub struct AccountingPolicyOrder;

/// The parameters of «Наказ про облікову політику».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct PolicyOrderParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(
        label = "На дату",
        hint = "Друкується редакція облікової політики, чинна на цю дату"
    )]
    pub date: NaiveDate,
}

/// A row of «Наказ про облікову політику»: a section or a clause.
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
pub struct PolicyOrderRow {
    #[column(label = "№")]
    pub no: Option<String>,
    #[column(label = "Пункт", kind = "text")]
    pub text: Option<String>,
    #[column(label = "Значення")]
    pub value: Option<String>,
    #[column(label = "Норма")]
    pub norm: Option<String>,
}

impl Report for AccountingPolicyOrder {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(ACCOUNTING_POLICY, "Наказ про облікову політику")
            .params(PolicyOrderParams::field_metas())
            // Next to «Облікова політика» of the section «Головне»; an entrepreneur keeps no
            // accounting policy: the law covers legal entities (Закон № 996-XIV ст. 2 ч. 1, ред.
            // від 01.04.2026).
            .place(Placement::new("main", "reports", 10).visible(Visibility::legal_entity()))
            // The clauses go in the order of their numbers.
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PolicyOrderParams = read(params)?;
        let (org, date) = (p.org.id(), p.date);
        let item = ctx.catalog_item_of(Organization::CODE, &org)?;
        let mut result = ReportResult::new(
            "Наказ про облікову політику",
            item.name.clone(),
            PolicyOrderRow::columns(),
        );
        if OrgKind::of(&item)? != OrgKind::Legal {
            result.notice(Notice::new(
                EnginePolicyNotice::PolicyOrderNotForFop,
                "Облікову політику визначає юридична особа: фізична особа — підприємець наказу про облікову політику не складає (Закон № 996-XIV, ст. 2)",
            ));
            return Ok(result);
        }
        let order = policy_order(ctx, &org, date)?;
        if order.valid_from.is_none() {
            result.notice(Notice::new(
                EnginePolicyNotice::PolicyOrderNotInForce,
                format!(
                    "На {} облікова політика організації ще не діяла: оберіть дату, не ранішу за початок її першої редакції",
                    kernel::format_date_ua(date)
                ),
            ));
            return Ok(result);
        }
        result.subtitle = format!(
            "{}; редакція {}; {}",
            item.name,
            effective_text(&order),
            approval_text(&order)
        );
        if !order.approved() {
            result.notice(Notice::new(
                EnginePolicyNotice::PolicyOrderNotApproved,
                match &order.previous {
                    Some(p) => format!(
                        "Редакція змінює політику, затверджену раніше ({}), а номера й дати наказу про зміни не вказано: форма друкується з позначкою «ПРОЄКТ»",
                        order_ref(&p.number, p.date)
                    ),
                    None => "Номер і дату наказу не вказано: облікова політика типова, наказом не затверджена, тож форма друкується з позначкою «ПРОЄКТ»".into(),
                },
            ));
        }
        // Warns about a missing ground of a change (НП(С)БО 6 п. 9) for an order that changes an
        // approved edition, and for an edition that changes, during a year, a policy already
        // applied, even a typical one. `policy.set` warns by the same rule, so the screen and the
        // report say the same thing.
        if order.change_ground.is_empty() {
            if order.is_change() {
                result.notice(Notice::new(
                    EnginePolicyNotice::PolicyChangeGroundMissing,
                    "Редакція змінює затверджену політику: вкажіть підставу зміни облікової політики (НП(С)БО 6 п. 9)",
                ));
            } else if let Some(from) = order.valid_from
                && crate::accounting::policy::changes_during_year(ctx, &org, from)?
            {
                result.notice(Notice::new(
                    EnginePolicyNotice::PolicyChangeGroundMissing,
                    format!(
                        "Облікову політику змінено з {} — не з початку року: вкажіть підставу зміни облікової політики (НП(С)БО 6 п. 9)",
                        kernel::format_date_ua(from)
                    ),
                ));
            }
        }
        for section in &order.sections {
            let title = if section.appendix {
                format!("Додаток. {}", section.title)
            } else {
                section.title.clone()
            };
            let head = PolicyOrderRow {
                // The tax decisions block has no number of its own.
                no: (!section.tax_decisions).then(|| section.no.to_string()),
                text: Some(title),
                value: (!section.applies).then(|| NOT_APPLICABLE.to_string()),
                norm: None,
            };
            let mut row: ReportRow = typed_row(0, &head).style(RowStyle::Group);
            if !section.note.is_empty() {
                let note = PolicyOrderRow {
                    text: Some(section.note.clone()),
                    ..Default::default()
                };
                row = row.child(typed_row(1, &note));
            }
            for clause in &section.clauses {
                let line = PolicyOrderRow {
                    no: Some(clause.number.clone()),
                    text: Some(clause.text.clone()),
                    value: clause.value.clone(),
                    norm: clause.norm_label(),
                };
                row = row.child(typed_row(1, &line));
            }
            result.rows.push(row);
        }
        Ok(result)
    }
}
