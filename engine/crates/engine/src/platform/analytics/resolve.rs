//! The decomposition of an entry side, a single core mechanism. The analytics values a side is
//! given (the document row's values over its header's ([`super::doc::LineRef`]), a card's cost
//! address, a posting's values by kind) each go where they belong:
//!
//! 1. **a subconto slot**: the account has the subconto kind with this code (the value fills the
//!    slot if the writer left it empty; the account's subconto analytics is never a dimension);
//! 2. **the cost object** (`dr_carrier` / `cr_carrier`): the account has the ceiling `CostObject`,
//!    the type may be a cost object and the organization's rules at the date allow it on the
//!    account; at most one per side;
//! 3. **a pair of the dimension set**: the rules allow the type on the account and its ceiling
//!    takes dimensions (`CostObject`, `Dimensions`);
//! 4. **nowhere**: the type is forbidden or not named for the account, or its ceiling is
//!    `DerivedOnly` (a dimension of settlements and stocks is derived from the account's analytics
//!    when a report is read at a date, never stored) or `None`.
//!
//! With analytics off (no type enabled in the organization at the date), only step 1 runs: the
//! entries are the same as before R. A type required on the account but not given is a field error
//! of the document's block ([`SideInput::block`]). A document without a block (the payroll accrual
//! of an older version) is rejected as a whole, since it has no field for the type
//! ([`SideInput::document`]). A derived writer (a closing step, a calculator) puts the amount into
//! the pool, and a closing step is warned by its own check.
//!
//! The rule `analytics-decomposition` of `cargo xtask check-deps` keeps the placing of a value by
//! its kind inside this module.

use chrono::NaiveDate;
use kernel::Id;

use super::AnalyticTypeCode;
use super::dim_set::DimSet;
use super::doc::Analytics;
use super::org_rules::{AnalyticsRule, Presence};
use super::rules::{ANALYTIC_VALUE, ANALYTICS_REQUIRED, COST_OBJECT_VALUE};
use crate::error::{Error, FieldError, Result};
use crate::platform::ledger::accounts::Chart;
use crate::platform::typed::{Account, AnyItemRef};

/// The information registers that the decomposition reads besides the books when writing an entry
/// (the organization's rules at the date). They are an input of every calculator that writes
/// entries, but none declares them: the core reads them for each (`calc_reads::undeclared` counts
/// them as declared, and a record written to or deleted from them makes every calculator's keys
/// dirty from its day).
pub(crate) const WRITE_READS_INFO: &[&str] = &[super::registers::ANALYTICS_RULES];

/// The catalogs whose cards the decomposition reads on write: the types (their facts) and their own
/// lists (a value belongs to its type); treated like [`WRITE_READS_INFO`].
pub(crate) const WRITE_READS_CARDS: &[&str] = &[
    super::regulated::ANALYTIC_TYPE,
    super::regulated::ANALYTIC_OBJECT,
];

/// What the core accepts on an account side, whatever the rules say: a core constant per chart
/// account (the table belongs to the accounting core, `accounting::analytics::ceiling`, and reaches
/// the platform through [`AnalyticsPort`]). In the API it is the account ceiling in an
/// organization's rules (`analytics.rule.list`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Ceiling {
    /// Р: the cost object and the sets.
    CostObject,
    /// Т: both in transit with the entry's function account (`origin_*`), nothing on the side.
    Transit,
    /// The sets only.
    Dimensions,
    /// Neither: the derived dimensions are read, not stored.
    DerivedOnly,
    /// Neither.
    None,
}

impl Ceiling {
    /// Whether a side of the account may carry a cost object.
    pub fn cost_object(self) -> bool {
        self == Ceiling::CostObject
    }

    /// Whether a side of the account may carry a set of dimensions.
    pub fn dimensions(self) -> bool {
        matches!(self, Ceiling::CostObject | Ceiling::Dimensions)
    }
}

/// What the platform needs to know of a type of analytics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypeFacts {
    /// The type's name for the accountant («Проєкт»).
    pub(crate) name: String,
    /// The type may be the cost object of a side of the ceiling `CostObject`.
    pub(crate) may_be_cost_object: bool,
    /// The catalog of the values, or `None` for the own list (`analytic_object` of the type).
    pub(crate) catalog: Option<String>,
}

impl TypeFacts {
    /// The catalog whose items are the type's values: its own catalog or, for an own list, the
    /// port's catalog of analytic objects (an item of it by subtype).
    pub(crate) fn values_catalog<'a>(&'a self, port: &'a AnalyticsPort) -> &'a str {
        match &self.catalog {
            Some(catalog) => catalog,
            None => port.object_catalog,
        }
    }
}

/// What the accounting core provides to the decomposition (an application extension slot, like the
/// entry rules): the ceiling of an account of its chart and a type's facts from its catalog «Види
/// аналітики». The platform does not know the chart of Інструкція № 291.
#[derive(Clone, Copy)]
pub(crate) struct AnalyticsPort {
    pub(crate) ceiling: fn(&Chart, &str) -> Ceiling,
    pub(crate) type_facts:
        fn(&dyn crate::posting::BoundedReads, &AnalyticTypeCode) -> Result<Option<TypeFacts>>,
    /// The catalog of the types' own lists (`analytic_object`).
    pub(crate) object_catalog: &'static str,
    /// Whether `values` (a cost address) name an expense that the closing allocates between cost
    /// objects, an overhead item (НП(С)БО 16 п. 16). «Розподілити рядок» warns against splitting it
    /// between cost objects by a row.
    pub(crate) closing_allocates: fn(&dyn crate::posting::BoundedReads, &Analytics) -> Result<bool>,
}

/// The slot of the application the accounting core registers its [`AnalyticsPort`] into.
#[derive(Default)]
pub(crate) struct AnalyticsPortSlot(pub(crate) Option<AnalyticsPort>);

/// The application's port, if the accounting core registered one.
pub(crate) fn port_of(app: &crate::app::App) -> Option<&AnalyticsPort> {
    app.slot::<AnalyticsPortSlot>().and_then(|s| s.0.as_ref())
}

/// An organization's analytics at a date: the rules in force of the enabled types, each with its
/// type's facts. Read once per organization and date within a transaction (`LedgerTx`).
#[derive(Debug, Clone, Default)]
pub(crate) struct OrgAnalytics {
    org: Option<Id>,
    rules: Vec<(AnalyticsRule, TypeFacts)>,
}

impl OrgAnalytics {
    /// The rules of `org` in force on `date` and the facts of their types.
    pub(crate) fn read(
        r: &dyn crate::posting::BoundedReads,
        port: &AnalyticsPort,
        org: &Id,
        date: NaiveDate,
    ) -> Result<Self> {
        let rules: Vec<AnalyticsRule> = AnalyticsRule::in_force(r, org, date)?
            .into_iter()
            .filter(|rule| rule.body.enabled)
            .collect();
        // A rule names a type in «Види аналітики» (`analytics.rule.set` checks it, and a card is
        // never deleted), so a type without its card means a broken database, not a type to skip.
        let mut with_facts = Vec::with_capacity(rules.len());
        for rule in rules {
            let Some(f) = (port.type_facts)(r, &rule.analytic_type)? else {
                return Err(Error::internal(format!(
                    "правило аналітики організації {org} називає вид «{}», якого немає в довіднику «Види аналітики»",
                    rule.analytic_type.as_str()
                )));
            };
            with_facts.push((rule, f));
        }
        Ok(OrgAnalytics {
            org: Some(*org),
            rules: with_facts,
        })
    }

    /// No type is enabled: the decomposition only fills the slots.
    pub(crate) fn is_off(&self) -> bool {
        self.rules.is_empty()
    }

    /// Why the organization does not accept `value` of type `ty` at the date: the type is not
    /// enabled or the value is not in its catalog. `None` if it is accepted.
    pub(crate) fn value_problem_at(
        &self,
        r: &dyn crate::posting::BoundedReads,
        port: &AnalyticsPort,
        ty: &AnalyticTypeCode,
        value: &Id,
    ) -> Result<Option<(&'static str, String)>> {
        let Some((_, facts)) = self.rule(ty.as_str()) else {
            let name = match (port.type_facts)(r, ty)? {
                Some(f) => f.name,
                None => ty.as_str().to_string(),
            };
            return Ok(Some((
                super::rules::ANALYTICS_ENABLED,
                format!("вид аналітики «{name}» не ведеться в організації на дату документа"),
            )));
        };
        Ok(
            value_problem(r, port, self.org.as_ref(), facts, ty, AnyItemRef(*value))?
                .map(|t| (super::rules::ANALYTIC_VALUE, t)),
        )
    }

    /// The enabled types with a default value.
    pub(crate) fn defaults(
        &self,
    ) -> impl Iterator<Item = (&AnalyticTypeCode, &super::org_rules::DefaultSource)> {
        self.rules
            .iter()
            .filter(|(r, _)| r.body.default != super::org_rules::DefaultSource::None)
            .map(|(r, _)| (&r.analytic_type, &r.body.default))
    }

    /// The enabled types derived from the cost object of a side
    /// (`derived_from_cost_object`).
    pub(crate) fn derived_from_cost_object(&self) -> impl Iterator<Item = &AnalyticTypeCode> {
        self.rules
            .iter()
            .filter(|(r, _)| r.body.derived_from_cost_object)
            .map(|(r, _)| &r.analytic_type)
    }

    /// A block's cost object: its single value of an enabled type that may be a cost object. `None`
    /// if there is none or there are several different ones: a side takes one cost object, and
    /// posting rejects the second (`engine.cost_object_value`).
    pub(crate) fn cost_object_of(&self, block: &Analytics) -> Option<Id> {
        let mut objects = block.iter().filter_map(|(ty, value)| {
            self.rule(ty.as_str())
                .is_some_and(|(_, facts)| facts.may_be_cost_object)
                .then_some(*value)
        });
        let first = objects.next()?;
        objects.all(|o| o == first).then_some(first)
    }

    /// Whether the enabled type `code` may be a cost object.
    pub(crate) fn is_cost_object_type(&self, code: &str) -> bool {
        self.rule(code)
            .is_some_and(|(_, facts)| facts.may_be_cost_object)
    }

    /// Whether the rules of the enabled type `ty` allow it on `account` (a value of a block on the
    /// account's side goes there).
    pub(crate) fn allows(&self, ty: &AnalyticTypeCode, chart: &Chart, account: &str) -> bool {
        self.rule(ty.as_str()).is_some_and(|(r, _)| {
            r.body
                .presence(chart, account)
                .is_some_and(Presence::allows)
        })
    }

    /// Whether a value of type `ty` goes to a side of `account`: into a subconto slot of the
    /// account, or, for an enabled type, where the rules allow it and the account ceiling takes
    /// analytics (the cost object, the set). «Розподілити рядок» splits only the sides its parts
    /// reach (`split::expand`).
    pub(crate) fn takes(
        &self,
        port: &AnalyticsPort,
        chart: &Chart,
        account: &str,
        ty: &str,
    ) -> bool {
        if slot_of(chart, account, ty).is_some() {
            return true;
        }
        self.rule(ty).is_some_and(|(r, _)| {
            r.body
                .presence(chart, account)
                .is_some_and(Presence::allows)
                && (port.ceiling)(chart, account).dimensions()
        })
    }

    /// Whether a rule requires a type on some account (the closing checks its entries only
    /// then).
    pub(crate) fn requires_any(&self) -> bool {
        self.rules.iter().any(|(r, _)| {
            r.body
                .accounts
                .iter()
                .any(|a| a.presence == Presence::Required)
        })
    }

    /// The names of the types required on `account` that a written side lacks, with no value in its
    /// slots (`sub`) or its set (`pairs`). Cost object types are not asked for on an account that
    /// takes a cost object (an amount without one goes to the pool).
    pub(crate) fn missing_required(
        &self,
        port: &AnalyticsPort,
        chart: &Chart,
        account: &str,
        sub: &[Option<String>; 3],
        pairs: &std::collections::BTreeMap<String, Id>,
    ) -> Vec<String> {
        let ceiling = (port.ceiling)(chart, account);
        self.rules
            .iter()
            .filter(|(r, _)| r.body.presence(chart, account) == Some(Presence::Required))
            .filter(|(_, f)| !(ceiling.cost_object() && f.may_be_cost_object))
            .filter(|(r, _)| {
                let ty = r.analytic_type.as_str();
                let in_slot = slot_of(chart, account, ty).is_some_and(|p| sub[p].is_some());
                !in_slot && !pairs.contains_key(ty)
            })
            .map(|(_, f)| f.name.clone())
            .collect()
    }

    /// Whether the type `code`, enabled in the organization, may be the cost object of a side.
    pub(crate) fn may_be_cost_object(&self, code: &str) -> bool {
        self.rule(code).is_some_and(|(_, f)| f.may_be_cost_object)
    }

    /// The rule and facts of the enabled type `code`.
    fn rule(&self, code: &str) -> Option<&(AnalyticsRule, TypeFacts)> {
        self.rules
            .iter()
            .find(|(r, _)| r.analytic_type.as_str() == code)
    }
}

/// A side as the writer and the document give it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SideInput<'a> {
    pub(crate) account: &'a Account,
    /// The values of the side: those the writer named over those of the row and the document
    /// header.
    pub(crate) values: &'a Analytics,
    /// The cost object the writer set itself (a closing step, a calculator, the fixture of the
    /// tests): kept; a value of the rows that would give another one is a finding.
    pub(crate) carrier: Option<Id>,
    /// The path of the document's analytics block that the values were entered in (`analytics`,
    /// `services[3].analytics`, `entries[0].drAnalytics`): the required types are checked only with
    /// it (`engine.analytics_required`).
    pub(crate) block: Option<&'a str>,
    /// The type of the document that posts the entry («Реалізація товарів і послуг»), or `None` for
    /// a derived writer (a closing step, a calculator). For a document, a type required on the
    /// account but given nowhere is an error of the document even without a block (it has no field
    /// for the type); a derived writer leaves the amount in the pool.
    pub(crate) document: Option<&'a str>,
}

/// What the decomposition gives a side besides the slots.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Resolved {
    pub(crate) carrier: Option<Id>,
    pub(crate) set: Option<DimSet>,
}

/// A value the decomposition refuses: the rule, the path of the field and the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AnalyticsFinding {
    pub(crate) rule: &'static str,
    pub(crate) path: Option<String>,
    pub(crate) text: String,
}

impl AnalyticsFinding {
    /// The finding as a form error: on the field at its path or, without one (a document with no
    /// field for a required type), on the whole document ([`Error::validation`]).
    pub(crate) fn field_error(&self) -> FieldError {
        match &self.path {
            Some(path) => FieldError::new(path.as_str(), &self.text),
            None => FieldError::new("", &self.text),
        }
    }
}

/// The position of subconto kind `kind` on `account` of the chart, or `None` if it is not among the
/// account's three. This is step 1 of the decomposition, the only place where a value finds its
/// slot by kind.
fn slot_of(chart: &Chart, account: &str, kind: &str) -> Option<usize> {
    chart
        .get(account)
        .and_then(|a| a.subconto_index(kind))
        .filter(|p| *p < 3)
}

/// The subconto slots of `account` filled by kind (step 1 of the decomposition, for things that are
/// not entry sides: a costing request, the key of a read, a side of the typed entries). Kinds the
/// account does not have are left out, and a blank value leaves its slot empty. An entry gives its
/// values to the write instead ([`crate::gl::GlEntry::dr_by_kind`]), which also puts the R values
/// into the cost object and the set.
pub fn slots_of<S: SlotText>(
    chart: &Chart,
    account: &str,
    values: &[(&str, S)],
) -> [Option<String>; 3] {
    let mut out: [Option<String>; 3] = Default::default();
    for (kind, value) in values {
        if let Some(pos) = slot_of(chart, account, kind) {
            out[pos] = value.slot_text().filter(|v| !v.is_empty());
        }
    }
    out
}

/// A slot value as the program code holds it: an id, stored text, or nothing.
pub trait SlotText {
    /// The value's stored text, or `None` if there is no value.
    fn slot_text(&self) -> Option<String>;
}

impl SlotText for Id {
    fn slot_text(&self) -> Option<String> {
        Some(self.to_string())
    }
}

impl SlotText for String {
    fn slot_text(&self) -> Option<String> {
        Some(self.clone())
    }
}

impl SlotText for &str {
    fn slot_text(&self) -> Option<String> {
        Some((*self).to_string())
    }
}

impl<T: SlotText> SlotText for Option<T> {
    fn slot_text(&self) -> Option<String> {
        self.as_ref().and_then(SlotText::slot_text)
    }
}

impl<T: SlotText> SlotText for &T {
    fn slot_text(&self) -> Option<String> {
        (*self).slot_text()
    }
}

/// Step 1 of the decomposition, from the chart alone: a value of a subconto kind of `account` fills
/// the empty slot of its kind (the account's subconto analytics is never a dimension). Values of
/// other kinds are returned for the rule-based steps (the cost object, the set). The write
/// ([`resolve_side`]) and the values given to an entry or a costing request by kind (`gl::place`,
/// at the moment they are given) use this one function, so a posting that reads an entry's slots
/// before the write reads what will be written.
pub(crate) fn fill_slots<'v>(
    chart: &Chart,
    account: &str,
    values: &'v Analytics,
    subconto: &mut [Option<String>; 3],
) -> Vec<(&'v AnalyticTypeCode, Id)> {
    let mut left = Vec::new();
    for (ty, value) in values.iter() {
        match slot_of(chart, account, ty.as_str()) {
            Some(pos) => {
                if subconto[pos].is_none() {
                    subconto[pos] = Some(value.to_string());
                }
            }
            None => left.push((ty, *value)),
        }
    }
    left
}

/// Whether a value of `kind` on `account` goes beyond its slots (to the organization's rules).
pub(crate) fn beyond_slots(chart: &Chart, account: &str, kind: &str) -> bool {
    slot_of(chart, account, kind).is_none()
}

/// Decomposes one side (see the module documentation): fills the empty slots of `subconto` and
/// returns the cost object and the set, or what is wrong with the values. `org` is the
/// organization's analytics at the entry date (`None` if off).
pub(crate) fn resolve_side(
    r: &dyn crate::posting::BoundedReads,
    port: Option<&AnalyticsPort>,
    org: Option<&OrgAnalytics>,
    chart: &Chart,
    side: SideInput<'_>,
    subconto: &mut [Option<String>; 3],
) -> Result<std::result::Result<Resolved, Vec<AnalyticsFinding>>> {
    let code = side.account.code();
    // 1. the slots: the analytics of the account
    let left = fill_slots(chart, code, side.values, subconto);
    let mut out = Resolved {
        carrier: side.carrier,
        set: None,
    };
    let (Some(port), Some(org)) = (port, org) else {
        return Ok(Ok(out));
    };
    if org.is_off() {
        return Ok(Ok(out));
    }
    let ceiling = (port.ceiling)(chart, code);
    let mut findings = Vec::new();
    let path = |ty: &AnalyticTypeCode| side.block.map(|b| format!("{b}.{}", ty.as_str()));
    // 2–4. the cost object, the set or nowhere
    let mut pairs: Vec<(AnalyticTypeCode, Id)> = Vec::new();
    for (ty, value) in left {
        // A type that is not enabled, or not allowed on the account (checked below): the value goes
        // nowhere (step 4).
        let Some((rule, facts)) = org.rule(ty.as_str()) else {
            continue;
        };
        if !rule
            .body
            .presence(chart, code)
            .is_some_and(Presence::allows)
            || !ceiling.dimensions()
        {
            continue;
        }
        if let Some(problem) =
            value_problem(r, port, org.org.as_ref(), facts, ty, AnyItemRef(value))?
        {
            findings.push(AnalyticsFinding {
                rule: if ceiling.cost_object() && facts.may_be_cost_object {
                    COST_OBJECT_VALUE
                } else {
                    ANALYTIC_VALUE
                },
                path: path(ty),
                text: problem,
            });
            continue;
        }
        if ceiling.cost_object() && facts.may_be_cost_object {
            match out.carrier {
                Some(c) if c == value => {}
                Some(_) => findings.push(AnalyticsFinding {
                    rule: COST_OBJECT_VALUE,
                    path: path(ty),
                    text: format!(
                        "Рахунок {code}: на одній стороні проводки — один об'єкт витрат (НП(С)БО 16 п. 7); «{}» тут другий",
                        facts.name
                    ),
                }),
                None => out.carrier = Some(value),
            }
        } else {
            pairs.push((ty.clone(), value));
        }
    }
    // Required types: for every entry of a document, reported in the field of its block or, without
    // a block, as an error of the document, which has no field for the type; a derived writer
    // leaves the amount in the pool.
    let place = match (side.block, side.document) {
        (Some(block), _) => Some(Required::Block(block)),
        (None, Some(document)) => Some(Required::Document(document)),
        (None, None) => None,
    };
    if let Some(place) = place {
        for (rule, facts) in &org.rules {
            if rule.body.presence(chart, code) != Some(Presence::Required) {
                continue;
            }
            let ty = rule.analytic_type.as_str();
            let given = side.values.get(ty).is_some()
                || slot_of(chart, code, ty).is_some_and(|p| subconto[p].is_some());
            if given {
                continue;
            }
            let name = facts.name.as_str();
            findings.push(match place {
                Required::Block(block) => AnalyticsFinding {
                    rule: ANALYTICS_REQUIRED,
                    path: Some(format!("{block}.{ty}")),
                    text: match out.carrier.filter(|_| rule.body.derived_from_cost_object) {
                        // The block takes the type from its cost object (`doc::fill_defaults`
                        // empties it when the object gives none). A value typed in the field would
                        // be replaced, so the accountant sets it for the object.
                        Some(object) => {
                            let Some(card) = r.catalog_item_opt(&object)? else {
                                return Err(Error::internal(format!(
                                    "об'єкта витрат {object} рахунку {code} немає в довіднику"
                                )));
                            };
                            let object = &card.name;
                            format!(
                                "Рахунок {code}: «{name}» похідний від об'єкта витрат «{object}», а для «{object}» на дату документа його не задано — задайте «{name}» у похідній аналітиці «{object}»"
                            )
                        }
                        None => format!("Рахунок {code}: вкажіть «{name}»"),
                    },
                },
                Required::Document(document) => AnalyticsFinding {
                    rule: ANALYTICS_REQUIRED,
                    path: None,
                    text: format!(
                        "Рахунок {code}: вид аналітики «{name}» обов'язковий, але документ «{document}» не має поля для цього виду — зробіть вид необов'язковим для рахунку {code} у правилах аналітики організації"
                    ),
                },
            });
        }
    }
    if !findings.is_empty() {
        return Ok(Err(findings));
    }
    out.set = DimSet::new(pairs)?;
    Ok(Ok(out))
}

/// Where a missing type that the account requires is reported.
#[derive(Clone, Copy)]
enum Required<'a> {
    /// In the type's field in the document block (`<block>.<код>`).
    Block(&'a str),
    /// As an error of the document that has no field for the type (its name).
    Document(&'a str),
}

/// Why `value` is not a value of the type (`engine.analytic_value`, `engine.cost_object_value`). A
/// value must be an item of the type's catalog (for an own list, an object of the type), not a
/// group, and of the entry's organization when the catalog is organization-specific.
pub(super) fn value_problem(
    r: &dyn crate::posting::BoundedReads,
    port: &AnalyticsPort,
    org: Option<&Id>,
    facts: &TypeFacts,
    ty: &AnalyticTypeCode,
    value: AnyItemRef,
) -> Result<Option<String>> {
    let item = r.catalog_item_opt(&value.id())?;
    let catalog = facts.values_catalog(port);
    let ok = item.as_ref().is_some_and(|i| {
        i.catalog_type == catalog
            && !i.is_group
            && (facts.catalog.is_some() || i.subtype.as_deref() == Some(ty.as_str()))
            && i.org.is_none_or(|o| Some(&o) == org)
    });
    Ok((!ok).then(|| {
        format!(
            "«{}»: значення не з переліку цього виду аналітики",
            facts.name
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ceiling_says_what_a_side_takes() {
        assert!(Ceiling::CostObject.cost_object() && Ceiling::CostObject.dimensions());
        assert!(!Ceiling::Dimensions.cost_object() && Ceiling::Dimensions.dimensions());
        for c in [Ceiling::Transit, Ceiling::DerivedOnly, Ceiling::None] {
            assert!(!c.cost_object() && !c.dimensions(), "{c:?}");
        }
    }
}
