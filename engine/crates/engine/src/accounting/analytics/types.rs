//! «Види аналітики», the core catalog `analytic_type`: one list of the analytic breakdowns of the
//! books, for the accountant and for reading. An item's code is the type code
//! ([`AnalyticTypeCode`]) and never changes; the item belongs to the database (`org_id` is empty:
//! an organization enables a type through its rules, `analytics_rules`).
//!
//! Who declares a type:
//! * the core: a row per subconto kind that has a catalog, with the same code (`division`,
//!   `counterparty`, …; `SubcontoKind` remains a type of the chart of accounts only), and the base
//!   type `cost_object` «Об'єкт витрат», disabled until the rules enable it;
//! * a module: `m.analytic_type(AnalyticTypeDecl::…)` (`crate::platform::analytics::decl`);
//! * the user: «Довідники → Аналітика → Види аналітики → Створити»; the core gives the code
//!   `user.t<n>` (one more than the greatest in the database).
//!
//! The seeder [`seed_types`] writes the rows of the core and of the modules once per revision of
//! their list; a row already in the database keeps what the accountant changed (the names, the
//! state).
//!
//! `engine.analytic_type_frozen`: after a type is first used (in a set of dimensions or a rule of
//! an organization, or through one of its cost objects on an entry), its `values`, `catalog`,
//! `costObject` and `regulated` do not change ([`AnalyticTypeFrozen`]).

use serde_json::{Value, json};

use crate::catalog::{CardChecks, CatalogItem, CatalogType, Phase};
use crate::ctx::WriteCtx;
use crate::error::{FieldError, Result};
use crate::fields::Row;
use crate::meta::{CatalogTypeMeta, Condition, ValueOutcome};
use crate::platform::analytics::AnalyticTypeCode;
use crate::platform::analytics::decl::{DeclValues, DeclaredTypes};
use crate::platform::analytics::registers::ANALYTICS_RULES;
use crate::platform::integrity::{Basis, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta};
use crate::posting::PostingReads;
use crate::typed::{CatalogFields, FieldEnum, FieldSet, TypedRow};

/// The catalog code.
pub const ANALYTIC_TYPE: &str = crate::platform::analytics::regulated::ANALYTIC_TYPE;

/// The code of the core's base type «Об'єкт витрат».
pub const COST_OBJECT_TYPE: &str = "cost_object";

/// The code of `engine.analytic_type_frozen`.
pub const ANALYTIC_TYPE_FROZEN: &str = "engine.analytic_type_frozen";

/// Who declared a type.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeSource {
    #[value(code = "CORE", label = "Програма")]
    Core,
    #[value(code = "MODULE", label = "Модуль")]
    Module,
    #[value(code = "USER", label = "Користувач")]
    User,
}

/// Where the values of a type are.
#[derive(
    FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ValueSource {
    /// The type's `analytic_object` objects.
    #[value(code = "OWN_LIST", label = "Власний список")]
    OwnList,
    /// The items of an existing catalog.
    #[value(code = "CATALOG", label = "З довідника")]
    Catalog,
}

/// Whether a type's values keep a balance (the «лише обороти» flag of a subconto kind).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BalanceKind {
    #[value(code = "HAS_BALANCE", label = "Із залишком")]
    HasBalance,
    #[value(code = "TURNOVER_ONLY", label = "Лише обороти")]
    TurnoverOnly,
}

/// The state of a type.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeState {
    #[value(code = "ACTIVE", label = "Діє")]
    Active,
    #[value(code = "CLOSED", label = "Закрито")]
    Closed,
}

/// The card of a type (`analytic_type.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct AnalyticTypeData {
    #[field(protected, label = "Назва (однина)")]
    pub name_one: String,
    #[field(protected, label = "Назва (множина)")]
    pub name_many: String,
    /// Set by the core, never by a form.
    #[field(technical, read_only, label = "Хто оголосив", default_value(json!("USER")))]
    pub declared_by: TypeSource,
    #[field(technical, read_only, label = "Модуль")]
    pub module: Option<String>,
    #[field(closing_input, label = "Значення", default_value(json!("OWN_LIST")), summary)]
    pub values: ValueSource,
    /// The code of the catalog that holds the values (`CATALOG` only).
    #[field(closing_input,
        label = "Довідник значень",
        visible_when(Condition::field_in(Self::F.values, &["CATALOG"]))
    )]
    pub catalog: Option<String>,
    /// `OWN_LIST` only: the object card gets the «Об'єкт витрат» group.
    #[field(closing_input,
        label = "Може бути об'єктом витрат",
        default_value(json!(false)),
        visible_when(Condition::field_in(Self::F.values, &["OWN_LIST"]))
    )]
    pub may_be_cost_object: bool,
    #[field(protected,
        label = "Ієрархія (етапи)",
        default_value(json!(false)),
        visible_when(Condition::field_in(Self::F.values, &["OWN_LIST"]))
    )]
    pub hierarchy: bool,
    #[field(closing_input, label = "Залишок", default_value(json!("HAS_BALANCE")))]
    pub balance_mode: BalanceKind,
    /// «Регламентований»: the closing may read the values. Set only by the code of the
    /// open version (the seeder of the core and of the regulated modules), never by a form.
    #[field(closing_input, read_only, label = "Регламентований", default_value(json!(false)))]
    pub regulated: bool,
    #[field(
        protected,
        label = "Стан",
        default_value(json!("ACTIVE")),
        outcomes(&[
            (TypeState::Active.code(), ValueOutcome::Done),
            (TypeState::Closed.code(), ValueOutcome::Neutral),
        ])
    )]
    pub state: TypeState,
}

crate::catalog_kind!(
    /// «Види аналітики».
    pub AnalyticType = ANALYTIC_TYPE
);
crate::typed_catalog!(AnalyticType => AnalyticTypeData);

pub(crate) struct AnalyticTypeCatalog;

impl CatalogType for AnalyticTypeCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        // The code of a type is an identifier of the program (`cost_object`, `user.t1`): the API
        // names a type by it, the accountant reads the name.
        CatalogTypeMeta::of(ANALYTIC_TYPE, "Вид аналітики", "Види аналітики")
            .internal_codes()
            // The analytics R lives on the accounts of the books, which a legal entity
            // keeps (Закон № 996-XIV ст. 2; a ФОП keeps no chart of accounts, as «План рахунків»)
            .applies(crate::platform::meta::sections::Visibility::legal_entity())
            .data_of::<AnalyticTypeData>()
    }

    /// A new user type: the code `user.t<n>` comes from the database counter; the source and the
    /// module are set by the core when it writes, never by the form.
    fn fill(&self, r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = AnalyticTypeData::F;
        let stored = r.catalog_item_opt(&item.id)?;
        match &stored {
            // Keeps the code, the source, the module and «Регламентований» as they were written.
            Some(old) => {
                item.code = old.code.clone();
                item.data
                    .write_opt(f.declared_by, old.data.read(f.declared_by)?);
                item.data.write_opt(f.module, old.data.read(f.module)?);
                item.data
                    .write_explicit(f.regulated, old.data.read(f.regulated)? == Some(true));
            }
            None if item.code.is_empty() => {
                // A user type gets its code here, because the form gives none.
                item.code = next_user_code(r)?;
                item.data.write(f.declared_by, TypeSource::User);
                item.data.unset(f.module);
                item.data.write_explicit(f.regulated, false);
            }
            None => {}
        }
        if item.name.trim().is_empty()
            && let Some(one) = item.data.read(f.name_one)?
        {
            item.name = one;
        }
        Ok(())
    }

    fn check(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        item: &CatalogItem,
        phase: Phase,
        out: &mut CardChecks,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        let f = AnalyticTypeData::F;
        let catalog = item.data.read(f.catalog)?;
        if !item.code.is_empty()
            && let Err(e) = AnalyticTypeCode::parse(&item.code)
        {
            out.error(FieldError::new("code", e));
        }
        match item.data.read(f.values)? {
            Some(ValueSource::Catalog) => {
                if catalog.is_none() {
                    out.error(FieldError::new(
                        "data.catalog",
                        "Укажіть довідник, з якого беруться значення",
                    ));
                }
                if item.data.read(f.may_be_cost_object)? == Some(true) {
                    out.error(FieldError::new(
                        "data.mayBeCostObject",
                        "Об'єктом витрат може бути лише вид з власним списком: об'єкту витрат потрібна картка з групою «Об'єкт витрат»",
                    ));
                }
                if item.data.read(f.hierarchy)? == Some(true) {
                    out.error(FieldError::new(
                        "data.hierarchy",
                        "Ієрархія — лише для виду з власним списком",
                    ));
                }
            }
            // «Значення» defaults to the type's own list.
            Some(ValueSource::OwnList) | None => {
                if catalog.is_some() {
                    out.error(FieldError::new(
                        "data.catalog",
                        "Довідник значень — лише для виду «З довідника»",
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_books(
        &self,
        r: &dyn PostingReads,
        item: &CatalogItem,
        phase: Phase,
        out: &mut CardChecks,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        let f = AnalyticTypeData::F;
        if let Some(catalog) = item.data.read(f.catalog)?
            && r.app().catalog_meta(&catalog).is_none()
        {
            out.error(FieldError::new(
                "data.catalog",
                format!("Довідника «{catalog}» у програмі немає"),
            ));
        }
        let Some(old) = r.catalog_item_opt(&item.id)? else {
            return Ok(());
        };
        let changed = Frozen::of(&old.data)?.changed(&Frozen::of(&item.data)?);
        if changed.is_empty() || !type_used(r, &old.code)? {
            return Ok(());
        }
        // Reports each changed field as an error of that field, so the form puts the cursor there.
        for (key, label) in changed {
            out.error(FieldError::new(
                format!("data.{key}"),
                format!(
                    "Вид аналітики «{}» уже вжито в обліку: не можна змінити «{label}»",
                    old.name
                ),
            ));
        }
        Ok(())
    }
}

/// The fields of a type that cannot change after its first use (`engine.analytic_type_frozen`),
/// read by their types: a blank field means its default (the own list, no catalog, `false`).
#[derive(Debug, Clone, PartialEq)]
struct Frozen {
    values: ValueSource,
    catalog: Option<String>,
    may_be_cost_object: bool,
    regulated: bool,
}

impl Frozen {
    fn of(data: &Row) -> Result<Self> {
        let f = AnalyticTypeData::F;
        Ok(Frozen {
            values: match data.read(f.values)? {
                Some(v) => v,
                None => ValueSource::OwnList,
            },
            catalog: data.read(f.catalog)?,
            may_be_cost_object: data.read(f.may_be_cost_object)? == Some(true),
            regulated: data.read(f.regulated)? == Some(true),
        })
    }

    /// The fields of `other` that differ from these: `(JSON key, label)`.
    fn changed(&self, other: &Frozen) -> Vec<(&'static str, &'static str)> {
        let f = AnalyticTypeData::F;
        let mut out = Vec::new();
        if self.values != other.values {
            out.push((f.values.name(), f.values.label()));
        }
        if self.catalog != other.catalog {
            out.push((f.catalog.name(), f.catalog.label()));
        }
        if self.may_be_cost_object != other.may_be_cost_object {
            out.push((f.may_be_cost_object.name(), f.may_be_cost_object.label()));
        }
        if self.regulated != other.regulated {
            out.push((f.regulated.name(), f.regulated.label()));
        }
        out
    }

    /// Writes the fields into the card `data`.
    fn write(&self, data: &mut Row) {
        let f = AnalyticTypeData::F;
        data.write(f.values, self.values);
        data.write_opt(f.catalog, self.catalog.clone());
        data.write_explicit(f.may_be_cost_object, self.may_be_cost_object);
        data.write_explicit(f.regulated, self.regulated);
    }
}

/// Whether the type `code` is used: a pair of a set of dimensions, a rule of an organization, an
/// object of the type as the cost object of an entry.
pub(crate) fn type_used(r: &dyn PostingReads, code: &str) -> Result<bool> {
    let conn = crate::posting::read_ctx(r).conn();
    let used: bool = conn
        .prepare_cached(
            "SELECT EXISTS(SELECT 1 FROM pri_core_info_records WHERE register = ?2 AND d1 = ?1)
             OR EXISTS(SELECT 1 FROM pri_core_catalog_items o
                        WHERE o.type = 'analytic_object' AND o.subtype = ?1
                          AND (EXISTS(SELECT 1 FROM led_core_gl_entries WHERE dr_carrier = o.id)
                            OR EXISTS(SELECT 1 FROM led_core_gl_entries WHERE cr_carrier = o.id)
                            OR EXISTS(SELECT 1 FROM led_core_gl_entries WHERE origin_carrier = o.id)))",
        )?
        .query_row(rusqlite::params![code, ANALYTICS_RULES], |row| row.get(0))?;
    Ok(used || crate::platform::analytics::usage::type_in_sets(conn, code)?)
}

/// `engine.analytic_type_frozen`: the catalog check above rejects the change; this rule is its
/// entry in the rule catalogue.
pub struct AnalyticTypeFrozen;

impl Invariant for AnalyticTypeFrozen {
    fn code(&self) -> &str {
        ANALYTIC_TYPE_FROZEN
    }

    fn label(&self) -> &str {
        "Вжитий вид аналітики не змінює джерела значень, ознаки «Може бути об'єктом витрат» і «Регламентований»"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 (дані аналітичних рахунків тотожні синтетичним): значення, уже записані в проводки й набори, не змінюють свого змісту"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn write_time(&self) -> bool {
        true
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Закон № 996-XIV", "ст. 9 ч. 3"))
            .area("analytics")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since(crate::platform::analytics::rules::SINCE)
            // To give values already in use another meaning, create a new type (a user type with
            // the wanted meaning, and close the used one) and transfer the balances to it by an
            // accounting certificate (Положення № 88 п. 4.6), as for an account with entries
            // (`engine.chart_attributes_frozen`).
            .legal_paths(&["manual_operation"])
    }
}

/// The rows of the core and module types: `(code, name, data)`.
fn declared_rows(app: &crate::app::App) -> Vec<(String, String, Row)> {
    let card = |data: AnalyticTypeData| {
        let mut row = Row::new();
        data.write(&mut row);
        row
    };
    let mut rows = Vec::new();
    // A row per subconto kind with a catalog: one list for the accountant and the reading.
    for k in app.subconto_kinds() {
        let Some(catalog) = &k.ref_type else {
            continue;
        };
        let balance = match k.mode {
            crate::app::SubcontoMode::BalanceAndTurnover => BalanceKind::HasBalance,
            crate::app::SubcontoMode::TurnoverOnly => BalanceKind::TurnoverOnly,
        };
        rows.push((
            k.code.clone(),
            k.label.clone(),
            card(AnalyticTypeData {
                name_one: k.label.clone(),
                name_many: k.label.clone(),
                declared_by: TypeSource::Core,
                module: None,
                values: ValueSource::Catalog,
                catalog: Some(catalog.clone()),
                may_be_cost_object: false,
                hierarchy: false,
                balance_mode: balance,
                regulated: false,
                state: TypeState::Active,
            }),
        ));
    }
    // Adds the base type «Об'єкт витрат», disabled until the rules enable it.
    rows.push((
        COST_OBJECT_TYPE.to_string(),
        "Об'єкт витрат".to_string(),
        card(AnalyticTypeData {
            name_one: "Об'єкт витрат".to_string(),
            name_many: "Об'єкти витрат".to_string(),
            declared_by: TypeSource::Core,
            module: None,
            values: ValueSource::OwnList,
            catalog: None,
            may_be_cost_object: true,
            hierarchy: true,
            balance_mode: BalanceKind::HasBalance,
            regulated: false,
            state: TypeState::Active,
        }),
    ));
    // Adds the module types in code order, not registration order, so the database does not depend
    // on the order of the modules (`module_order::`).
    let mut of_modules: Vec<_> = app
        .slot::<DeclaredTypes>()
        .into_iter()
        .flat_map(|d| d.0.iter())
        .collect();
    of_modules.sort_by_key(|t| t.spec.code);
    for t in of_modules {
        let s = &t.spec;
        let (values, catalog) = match s.values {
            DeclValues::OwnList => (ValueSource::OwnList, None),
            DeclValues::Catalog(c) => (ValueSource::Catalog, Some(c.to_string())),
        };
        rows.push((
            s.code.to_string(),
            s.name_one.to_string(),
            card(AnalyticTypeData {
                name_one: s.name_one.to_string(),
                name_many: s.name_many.to_string(),
                declared_by: TypeSource::Module,
                module: Some(t.module.clone()),
                values,
                catalog,
                may_be_cost_object: s.cost_object,
                hierarchy: s.hierarchy,
                balance_mode: if s.turnover_only {
                    BalanceKind::TurnoverOnly
                } else {
                    BalanceKind::HasBalance
                },
                regulated: s.regulated,
                state: TypeState::Active,
            }),
        ));
    }
    // Creates the cards in code order, not in the registration order of the kinds and modules, so
    // the database (its texts, its search index) does not depend on the order of the modules
    // (`module_order::`).
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

/// The revision of the seeded types: their codes and what the code declares of them.
pub(crate) fn revision(app: &crate::app::App) -> String {
    let rows: Vec<Value> = declared_rows(app)
        .into_iter()
        .map(|(code, name, data)| Value::Array(vec![code.into(), name.into(), data.into()]))
        .collect();
    use sha2::Digest;
    let digest = sha2::Sha256::digest(Value::Array(rows).to_string().as_bytes());
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// The «Види аналітики» seeder: adds a row for each declared type that the database does not have
/// yet. A row already in the database keeps its names and state (the accountant renames «Об'єкт
/// витрат» to «Замовлення»); a change in what the code declares of a type (a new release changing a
/// declared type) applies only while the type is unused (`engine.analytic_type_frozen`).
pub(crate) fn seed_types(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let rows = declared_rows(ctx.app());
    for (code, name, data) in rows {
        match ctx.catalog_by_code(ANALYTIC_TYPE, &code)? {
            // Creates a type declared in code. It is not a predefined item of
            // `ensure_catalog_item`: its own rule, `engine.analytic_type_frozen`, keeps what the
            // code declares.
            None => {
                ctx.create_catalog_item(ANALYTIC_TYPE, &code, &name, Value::Object(data))?;
            }
            Some(item) => {
                let declared = Frozen::of(&data)?;
                if Frozen::of(&item.data)? != declared && !type_used(&ctx.read(), &code)? {
                    let mut patch = item.data.clone();
                    declared.write(&mut patch);
                    ctx.save_catalog_item(
                        ANALYTIC_TYPE,
                        crate::catalog::CatalogItemInput {
                            id: Some(item.id),
                            data: Some(patch),
                            ..Default::default()
                        },
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// The code of a new user type: `user.t<n>`, where `n` is one more than the greatest in the
/// database (starting from 1). Catalog items are never removed from a database (only marked for
/// deletion), so a number is never issued twice: the catalog itself is the database's counter.
fn next_user_code(r: &dyn PostingReads) -> Result<String> {
    let n: i64 = crate::posting::read_ctx(r)
        .conn()
        .prepare_cached(
            "SELECT COALESCE(MAX(CAST(substr(code, 7) AS INTEGER)), 0) FROM pri_core_catalog_items
              WHERE type = ?1 AND code LIKE 'user.t%'",
        )?
        .query_row([ANALYTIC_TYPE], |row| row.get(0))?;
    Ok(format!("user.t{}", n + 1))
}

/// Registers the catalog, its field classes, the rule and the seeder.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.catalog(AnalyticTypeCatalog).typed::<AnalyticType>();
    const { assert!(<AnalyticTypeData as FieldSet>::CLASSIFIED) };
    let mut classes = Vec::new();
    <AnalyticTypeData as FieldSet>::field_classes(&mut classes);
    app.app().card_field_classes(
        <AnalyticType as crate::typed::Kind>::CODE,
        "engine",
        classes,
    );
    app.rule(AnalyticTypeFrozen);
}

/// The catalog item of the type `code` in the database, if it is there.
pub fn type_item(r: &dyn crate::posting::BoundedReads, code: &str) -> Result<Option<CatalogItem>> {
    r.catalog_by_code(ANALYTIC_TYPE, code)
}

/// The organization never owns a type: a helper for the texts that name a type by its code.
pub fn type_name(r: &dyn crate::posting::BoundedReads, code: &str) -> Result<String> {
    Ok(type_item(r, code)?.map_or_else(|| code.to_string(), |i| i.name))
}
