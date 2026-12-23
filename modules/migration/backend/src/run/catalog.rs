//! The catalog objects of a run: the in-memory index of the database, matching keys, links from
//! earlier migrations, and creation and update by the update policies.

use engine::accounting::assets::FixedAsset;
use engine::core_catalogs::ContractData;
use engine::kinds::Organization;
use engine::kinds::{BankAccount, CashDesk, Contract, Division, Employee};
use engine::prelude::*;
use engine::typed::{FieldId, FieldValue, Kind, Ref, TypedRow};
use serde_json::Map;

use super::Run;
use crate::dict::normalize_name;
use crate::links;
use crate::report::{FieldChange, FieldConflict, Issue, ItemRecord, Place};
use crate::request::Policy;

/// The wanted state of a catalog item from a row of a file. The fields are set by the
/// identifiers of the card (`CounterpartyData::F.edrpou`): the value is written as the card
/// stores it; the state stays a row of the card because the update policies compare it
/// with the stored card field by field, whatever the card is.
#[derive(Debug, Clone, Default)]
pub struct Desired {
    pub name: String,
    pub code: Option<String>,
    /// The fields that the file gives (compared with the database).
    pub data: Map<String, Value>,
    /// Fields derived by the program (only for a new item).
    pub defaults: Map<String, Value>,
}

impl Desired {
    /// The state of an item named `name`.
    pub fn named(name: impl Into<String>) -> Self {
        Desired {
            name: name.into(),
            ..Default::default()
        }
    }

    /// A field given by the file.
    pub fn set<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: T) {
        self.data.write(field, value);
    }

    /// Sets a field if the file gives it.
    pub fn set_opt<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: Option<T>) {
        if let Some(v) = value {
            self.set(field, v);
        }
    }

    /// A field derived by the program (a new item only).
    pub fn by_default<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: T) {
        self.defaults.write(field, value);
    }

    /// A field that the file gives, in the JSON form that the migration has always written for it
    /// (the price to the kopeck, as the file gives it, not with the four decimals of the card's
    /// price).
    pub fn set_json<T>(&mut self, field: FieldId<T, impl Sized>, value: Value) {
        self.data.insert(field.name().to_string(), value);
    }

    /// A field that another module adds to a card of the core (its catalog extension, e.g. the
    /// payroll fields of an employee or the depreciation of a fixed asset): its name is the data
    /// of that module, not a type this module may name.
    pub fn set_ext(&mut self, name: &str, value: Value) {
        self.data.insert(name.to_string(), value);
    }

    /// [`Desired::set_ext`] for a value derived by the program.
    pub fn ext_by_default(&mut self, name: &str, value: Value) {
        self.defaults.insert(name.to_string(), value);
    }
}

/// The organization that owns an item of an org-scoped type. Every such card has this field under
/// the same key, so it is named here through the contract card.
const ORG: FieldId<Ref<Organization>, ContractData> = ContractData::F.org;

/// Types whose items belong to an organization.
fn org_scoped(ty: &str) -> bool {
    [
        Contract::CODE,
        Division::CODE,
        Employee::CODE,
        FixedAsset::CODE,
        BankAccount::CODE,
        CashDesk::CODE,
    ]
    .contains(&ty)
}

pub fn is_empty(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.trim().is_empty(),
        Some(Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => false,
    }
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Null => String::new(),
        other @ (Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            other.to_string()
        }
    }
}

/// Values equal for the accountant: texts trimmed, numbers as decimals (`"30000.00"` = `30000`).
pub fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    if is_empty(a) && is_empty(b) {
        return true;
    }
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    if let (Value::Bool(x), Value::Bool(y)) = (a, b) {
        return x == y;
    }
    let (x, y) = (text_of(a), text_of(b));
    if x == y {
        return true;
    }
    match (
        x.parse::<rust_decimal::Decimal>(),
        y.parse::<rust_decimal::Decimal>(),
    ) {
        (Ok(p), Ok(q)) => p == q,
        _ => false,
    }
}

impl Run<'_> {
    /// Items of a type (not deleted and not groups; for org-scoped types, only the organization's),
    /// loaded once per run and kept in sync with what the run saves.
    pub fn items(&mut self, ctx: &ReadCtx<'_>, ty: &str) -> Result<&Vec<CatalogItem>> {
        if !self.cache.contains_key(ty) {
            let org = org_scoped(ty).then_some(self.org_id);
            let list = ctx.catalog_items(ty, org.as_ref())?;
            self.cache.insert(ty.to_string(), list);
        }
        Ok(&self.cache[ty])
    }

    /// Ids of the items of a type that satisfy `pred`.
    pub fn find(
        &mut self,
        ctx: &ReadCtx<'_>,
        ty: &str,
        pred: impl Fn(&CatalogItem) -> bool,
    ) -> Result<Vec<Id>> {
        Ok(self
            .items(ctx, ty)?
            .iter()
            .filter(|i| pred(i))
            .map(|i| i.id)
            .collect())
    }

    /// [`Self::find`] with a predicate that reads the fields of the cards: a damaged field is
    /// an error, not a card that does not match.
    pub fn find_by(
        &mut self,
        ctx: &ReadCtx<'_>,
        ty: &str,
        pred: impl Fn(&CatalogItem) -> Result<bool>,
    ) -> Result<Vec<Id>> {
        let mut out = Vec::new();
        for i in self.items(ctx, ty)? {
            if pred(i)? {
                out.push(i.id);
            }
        }
        Ok(out)
    }

    /// Items by normalized name.
    pub fn by_name(&mut self, ctx: &ReadCtx<'_>, ty: &str, name: &str) -> Result<Vec<Id>> {
        let n = normalize_name(name);
        self.find(ctx, ty, |i| crate::dict::norm(&i.name) == n)
    }

    /// An item of the index.
    pub fn get(&self, ty: &str, id: &Id) -> Option<&CatalogItem> {
        self.cache.get(ty)?.iter().find(|i| &i.id == id)
    }

    /// Returns the object that an earlier migration linked to `key`, if it still exists.
    pub fn linked(&mut self, ctx: &ReadCtx<'_>, ty: &str, key: &str) -> Result<Option<Id>> {
        let Some(id) = self.links.get(&(ty.to_string(), key.to_string())).copied() else {
            return Ok(None);
        };
        self.items(ctx, ty)?;
        Ok(self.get(ty, &id).map(|i| i.id))
    }

    /// Records the link of a row key to an object.
    pub fn set_link(&mut self, ctx: &mut WriteCtx<'_>, ty: &str, key: &str, id: Id) -> Result<()> {
        let k = (ty.to_string(), key.to_string());
        if self.links.get(&k) == Some(&id) {
            return Ok(());
        }
        links::save(
            ctx,
            engine::typed::Ref::new(self.org_id),
            ty,
            key,
            &id,
            links::BatchId(self.batch),
        )?;
        self.links.insert(k, id);
        Ok(())
    }

    /// The id to show in the report: objects created by a preview do not exist.
    pub fn shown(&self, id: Option<Id>) -> Option<Id> {
        id.filter(|i| !(self.req.preview && self.created.contains(i)))
    }

    fn remember(&mut self, ty: &str, item: CatalogItem) {
        let list = self.cache.entry(ty.to_string()).or_default();
        match list.iter_mut().find(|i| i.id == item.id) {
            Some(slot) => *slot = item,
            None => list.push(item),
        }
    }

    /// Saves an item in a savepoint; an engine error becomes an issue of the row.
    pub fn save(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        ty: &str,
        input: CatalogItemInput,
        place: &Place,
    ) -> std::result::Result<CatalogItem, Issue> {
        let new = input.id.is_none();
        if new && self.report.created() >= crate::read::limits::MAX_CREATED {
            return Err(place.at(
                "too_many_objects",
                "за один раз можна створити не більше 50 000 елементів довідників — розділіть файли",
            ));
        }
        let saved = ctx.savepoint(|c| c.save_catalog_item(ty, input));
        match saved {
            Ok(item) => {
                if new {
                    self.created.insert(item.id);
                }
                self.remember(ty, item.clone());
                Ok(item)
            }
            Err(Error::Validation { messages }) => {
                let text = messages
                    .iter()
                    .map(|m| m.message.clone())
                    .collect::<Vec<_>>()
                    .join("; ");
                Err(place.at("catalog_error", text))
            }
            Err(e) => Err(place.at("catalog_error", e.to_string())),
        }
    }

    /// Creates an object referenced by a balance row (an item of the report, `row` = the row of
    /// the balances, `source` = the value of the subconto).
    pub fn create_ref(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        ty: &str,
        place: &Place,
        source: &str,
        d: Desired,
    ) -> std::result::Result<Id, Issue> {
        let mut data = d.defaults;
        data.extend(d.data);
        if org_scoped(ty) {
            data.write(ORG, Ref::new(self.org_id));
        }
        let changes = self.changes_of_new(ctx, ty, &d.name, &data);
        let item = self.save(
            ctx,
            ty,
            CatalogItemInput {
                code: d.code,
                name: Some(d.name.clone()),
                data: Some(data),
                ..Default::default()
            },
            place,
        )?;
        let id = item.id;
        let rec = ItemRecord {
            file: place.file.clone(),
            sheet: place.sheet,
            row: place.row,
            object_type: ty.to_string(),
            action: "create".into(),
            source_text: source.to_string(),
            name: item.name.clone(),
            matched_by: None,
            id: self.shown(Some(id)),
            changes,
            conflicts: Vec::new(),
            duplicate_of: None,
            message: None,
            counterparty: None,
            counterparty_matched_by: None,
        };
        self.report.item(rec);
        Ok(id)
    }

    fn label(ctx: &ReadCtx<'_>, ty: &str, field: &str) -> String {
        if field == "name" {
            return "Найменування".into();
        }
        if field == "code" {
            return "Код".into();
        }
        ctx.app()
            .catalog_meta(ty)
            .and_then(|m| m.fields.iter().find(|f| f.name == field))
            .map(|f| f.label.clone())
            .unwrap_or_else(|| field.to_string())
    }

    /// A value as the accountant reads it: references by name, enumerations by label,
    /// booleans as «Так» / «Ні».
    fn display(ctx: &ReadCtx<'_>, ty: &str, field: &str, v: &Value) -> Value {
        let meta = ctx.app().catalog_meta(ty);
        let f = meta.and_then(|m| m.fields.iter().find(|f| f.name == field));
        match v {
            Value::String(s) if f.is_some_and(|f| f.kind == FieldKind::Ref) && !s.is_empty() => {
                json!(ctx.repr(s).unwrap_or_else(|_| s.clone()))
            }
            Value::String(s) if f.is_some_and(|f| f.kind == FieldKind::Enum) => {
                // saturate: a value of a field without a label shows as itself
                json!(f.map(|f| f.enum_label(s).to_string()).unwrap_or_default())
            }
            Value::Bool(b) => json!(if *b { "Так" } else { "Ні" }),
            other @ (Value::Null
            | Value::String(_)
            | Value::Number(_)
            | Value::Array(_)
            | Value::Object(_)) => other.clone(),
        }
    }

    /// A value for `to` / `from` / `file` / `base`: references are given by name, other values as
    /// they are stored («6», `true`).
    fn value_of(ctx: &ReadCtx<'_>, ty: &str, field: &str, v: &Value) -> Value {
        let shown = Self::display(ctx, ty, field, v);
        let is_ref = ctx
            .app()
            .catalog_meta(ty)
            .and_then(|m| m.fields.iter().find(|f| f.name == field))
            .is_some_and(|f| f.kind == FieldKind::Ref);
        if let Value::String(_) = shown
            && is_ref
        {
            shown
        } else {
            v.clone()
        }
    }

    /// Returns a value as the text the wizard shows.
    fn text_of(ctx: &ReadCtx<'_>, ty: &str, field: &str, v: Option<&Value>) -> String {
        match v.map(|v| Self::display(ctx, ty, field, v)) {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(s)) => s,
            Some(other) => other.to_string(),
        }
    }

    fn changes_of_new(
        &self,
        ctx: &ReadCtx<'_>,
        ty: &str,
        name: &str,
        data: &Map<String, Value>,
    ) -> Vec<FieldChange> {
        let mut out = vec![FieldChange {
            field: "name".into(),
            label: "Найменування".into(),
            from: Value::Null,
            to: json!(name),
            text: name.to_string(),
        }];
        for (k, v) in data {
            if k == ORG.name() || is_empty(Some(v)) {
                continue;
            }
            out.push(FieldChange {
                field: k.clone(),
                label: Self::label(ctx, ty, k),
                from: Value::Null,
                to: Self::value_of(ctx, ty, k, v),
                text: Self::text_of(ctx, ty, k, Some(v)),
            });
        }
        out
    }

    /// Creates the item of a sheet row or updates the matched one by the policy; returns the
    /// record of the report (not yet added) and the id.
    pub fn upsert(
        &mut self,
        ctx: &mut WriteCtx<'_>,
        at: UpsertAt<'_>,
        d: Desired,
        found: Option<(Id, String)>,
        link_key: Option<&str>,
    ) -> (Option<Id>, ItemRecord) {
        let UpsertAt {
            ty,
            place,
            text: source,
        } = at;
        let mut rec = ItemRecord {
            file: place.file.clone(),
            sheet: place.sheet,
            row: place.row,
            object_type: ty.to_string(),
            action: "create".into(),
            source_text: source.to_string(),
            name: d.name.clone(),
            matched_by: None,
            id: None,
            changes: Vec::new(),
            conflicts: Vec::new(),
            duplicate_of: None,
            message: None,
            counterparty: None,
            counterparty_matched_by: None,
        };
        let policy = self.req.options.update;
        let result = match found {
            None => {
                let mut data = d.defaults.clone();
                data.extend(d.data.clone());
                if org_scoped(ty) {
                    data.write(ORG, Ref::new(self.org_id));
                }
                rec.changes = self.changes_of_new(&ctx.read(), ty, &d.name, &data);
                self.save(
                    ctx,
                    ty,
                    CatalogItemInput {
                        code: d.code.clone(),
                        name: Some(d.name.clone()),
                        data: Some(data),
                        ..Default::default()
                    },
                    place,
                )
            }
            Some((id, matched_by)) => {
                rec.matched_by = Some(matched_by);
                let base = match self.get(ty, &id).cloned() {
                    Some(b) => b,
                    None => match ctx.catalog_item_opt(&id) {
                        Ok(Some(b)) => b,
                        _ => {
                            rec.action = "error".into();
                            return (None, rec);
                        }
                    },
                };
                rec.name = base.name.clone();
                let mut new_name = base.name.clone();
                let mut new_code = base.code.clone();
                let mut data = base.data.clone();
                let r = ctx.read();
                if normalize_name(&d.name) != normalize_name(&base.name) && !d.name.is_empty() {
                    match policy {
                        Policy::Overwrite => {
                            rec.changes.push(FieldChange {
                                field: "name".into(),
                                label: "Найменування".into(),
                                from: json!(base.name),
                                to: json!(d.name),
                                text: d.name.clone(),
                            });
                            new_name = d.name.clone();
                        }
                        Policy::FillEmpty => rec.conflicts.push(FieldConflict {
                            field: "name".into(),
                            label: "Найменування".into(),
                            file: json!(d.name),
                            base: json!(base.name),
                        }),
                        Policy::Never => {}
                    }
                }
                if let Some(code) = &d.code
                    && !code.is_empty()
                    && code != &base.code
                {
                    match policy {
                        Policy::Overwrite => {
                            rec.changes.push(FieldChange {
                                field: "code".into(),
                                label: "Код".into(),
                                from: json!(base.code),
                                to: json!(code),
                                text: code.clone(),
                            });
                            new_code = code.clone();
                        }
                        Policy::FillEmpty if base.code.is_empty() => {
                            rec.changes.push(FieldChange {
                                field: "code".into(),
                                label: "Код".into(),
                                from: Value::Null,
                                to: json!(code),
                                text: code.clone(),
                            });
                            new_code = code.clone();
                        }
                        Policy::FillEmpty => rec.conflicts.push(FieldConflict {
                            field: "code".into(),
                            label: "Код".into(),
                            file: json!(code),
                            base: json!(base.code),
                        }),
                        Policy::Never => {}
                    }
                }
                for (k, v) in &d.data {
                    if is_empty(Some(v)) {
                        continue;
                    }
                    let bv = base.data.get(k).cloned();
                    let bool_field = v.is_boolean();
                    let base_empty = if bool_field {
                        false
                    } else {
                        is_empty(bv.as_ref())
                    };
                    let bv_cmp = if bool_field && is_empty(bv.as_ref()) {
                        Some(json!(false))
                    } else {
                        bv.clone()
                    };
                    if same(bv_cmp.as_ref(), Some(v)) {
                        continue;
                    }
                    let change = FieldChange {
                        field: k.clone(),
                        label: Self::label(&r, ty, k),
                        from: bv
                            .as_ref()
                            .map(|b| Self::value_of(&r, ty, k, b))
                            // saturate: a value missing from the card compares as null
                            .unwrap_or(Value::Null),
                        to: Self::value_of(&r, ty, k, v),
                        text: format!(
                            "{} → {}",
                            Self::text_of(&r, ty, k, bv.as_ref()),
                            Self::text_of(&r, ty, k, Some(v))
                        ),
                    };
                    match policy {
                        Policy::Overwrite => {
                            rec.changes.push(change);
                            data.insert(k.clone(), v.clone());
                        }
                        Policy::FillEmpty if base_empty => {
                            rec.changes.push(change);
                            data.insert(k.clone(), v.clone());
                        }
                        Policy::FillEmpty => rec.conflicts.push(FieldConflict {
                            field: k.clone(),
                            label: change.label,
                            file: change.to,
                            base: change.from,
                        }),
                        Policy::Never => {}
                    }
                }
                if rec.changes.is_empty() {
                    rec.action = "match".into();
                    Ok(base)
                } else {
                    rec.action = "update".into();
                    self.save(
                        ctx,
                        ty,
                        CatalogItemInput {
                            id: Some(id),
                            code: Some(new_code),
                            name: Some(new_name.clone()),
                            data: Some(data),
                            ..Default::default()
                        },
                        place,
                    )
                }
            }
        };
        match result {
            Ok(item) => {
                rec.name = item.name.clone();
                rec.id = self.shown(Some(item.id));
                if let Some(k) = link_key
                    && let Err(e) = self.set_link(ctx, ty, k, item.id)
                {
                    rec.message = Some(e.to_string());
                }
                (Some(item.id), rec)
            }
            Err(issue) => {
                rec.action = "error".into();
                rec.message = Some(issue.message.clone());
                self.report.error(issue);
                (None, rec)
            }
        }
    }
}

/// The target of [`Run::upsert`] for an item of a sheet row: its catalog type, the location of the
/// row in the files and the text the item came from.
#[derive(Debug, Clone, Copy)]
pub struct UpsertAt<'a> {
    pub ty: &'a str,
    pub place: &'a Place,
    /// The text of the row the item comes from.
    pub text: &'a str,
}
