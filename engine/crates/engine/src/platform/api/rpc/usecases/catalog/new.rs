//! `catalog.new {type, org?, choice?, name?, parent?, isGroup?}` — the template of a new item
//! created straight from a picker (`Ins`, or «Створити» in an empty filtered list). Nothing is
//! saved: the client opens the card with the template and saves through `catalog.save`.
//!
//! `choice` is the same form-field context as in `catalog.list {choice}` (1C «параметри вибору»),
//! and every strict condition applies to the new item. A single value fills the field (a contract
//! created from a sale gets its counterparty and organization). Several values of an `enum` field
//! narrow its options and fill in the first one («Договір оренди» → «Вид фінансового договору» =
//! «Операційна оренда — орендар», the options are the two leases of a lessee). The filled values
//! then fill in what they imply (`EnumValue::sets`: «Вид договору» = «З постачальником»), see
//! [`crate::choice::new_item`]. `fieldStates` are those of `catalog.get` for the new item (the
//! `options` the organization profile offers) narrowed by the picker, and `availableActions` are
//! those of an item not stored yet. `name` is the text the user typed in the picker's search. For a
//! type whose name the server composes (`nameComputed`), the text goes to the card fields instead
//! ([`crate::catalog::CatalogType::fill_from_name`]: for an individual, the last, first and middle
//! names), and `name` stays empty. The read-only fields that saving computes from the template come
//! filled in (`crate::choice::card_preview`: «Рахунок зносу» 131 for a new fixed asset on 104).

use indexmap::IndexMap;
use kernel::Id;
use serde::Serialize;
use serde_json::Value;

use crate::catalog::CatalogItem;
use crate::choice::{ChoiceRequest, new_item};
use crate::error::{Error, FieldError, Result};
use crate::fields::Row;
use crate::usecase::{Query, Valid};

crate::input! {
    #[derive(Debug)]
    pub struct CatalogNewInput {
        "type": ["required", "string"],
        org: "uuid",
        choice: "object",
        name: ["trim", "string"],
        parent: "uuid",
        isGroup: "boolean",
        subtype: ["trim", "string"],
    }
    objects { choice: crate::meta::choice::ChoiceContext }
}

/// The new item: what the card starts from.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "CatalogNewItem")]
pub struct NewItem {
    pub name: String,
    pub parent: Option<Id>,
    pub is_group: bool,
    /// The type within a subtyped catalog (for `analytic_object`, the code of the analytics type).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    /// The name of the `subtype` type («Проєкт»), used as the card title.
    #[serde(rename = "subtype$", skip_serializing_if = "Option::is_none")]
    pub subtype_repr: Option<String>,
    /// The fields of the type (`api.schema {ref: "catalog:<type>"}`).
    pub data: Row,
}

/// The template of a new catalog item.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct CatalogNewOutput {
    pub item: NewItem,
    /// Display texts of the filled reference and enumeration fields (`{counterparty:
    /// «ТОВ «Офіс-Центр»», kind: «З покупцем»}`), the same as `<field>$` of `catalog.get`.
    pub repr: IndexMap<String, String>,
    /// The states of the card fields, as `fieldStates` of `catalog.get`
    /// (`{finKind: {options: ["LEASE_IN_FINANCE", "LEASE_IN_OPERATING"]}}`): the `enum` values
    /// offered to the organization, narrowed by the strict conditions of the picker.
    #[serde(rename = "fieldStates")]
    pub field_states: crate::field_states::FieldStates,
    /// The commands of the card, as `availableActions` of `catalog.get`: the item is not
    /// stored yet, so marking for deletion and printing are unavailable («Елемент ще не
    /// записано»).
    #[serde(rename = "availableActions")]
    pub available_actions: Vec<crate::actions::AvailableAction>,
}

pub struct CatalogNew;

impl Query for CatalogNew {
    const NAME: &'static str = "catalog.new";
    /// `CREATE` of the type (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Create,
        crate::usecase::Target::Param("type"),
    );
    const DESCRIPTION: &'static str =
        "Шаблон нового елемента довідника для створення з поля вибору";
    /// An unknown catalog type or parent.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[crate::usecase::ErrorCode::NotFound];
    const DETAILS: &'static str = "Шаблон нового елемента довідника для створення з поля вибору (типові значення, організація, строгі умови вибору: одне значення заповнює поле, кілька значень переліку звужують його варіанти й заповнюють перше; похідні поля за обраним значенням; fieldStates — варіанти полів для організації); нічого не записує.";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["catalog.save"],
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("type", "Тип довідника"),
        ("choice", "Параметри вибору"),
        ("name", "Назва"),
        ("parent", "Група"),
        ("isGroup", "Група"),
        ("subtype", "Вид аналітики"),
    ];
    type Speed = crate::usecase::Fast;
    type Input = CatalogNewInput;
    type Output = CatalogNewOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: CatalogNewInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<CatalogNewOutput> {
        let app = ctx.app();
        crate::usecase::codes::check(
            app,
            crate::usecase::codes::CodeKind::CatalogType,
            "type",
            &input.r#type,
        )?;
        let (ty, meta) = app.catalog_type_with_meta(&input.r#type)?;
        // saturate: an optional parameter: an item unless a group is asked for
        let is_group = input.is_group.unwrap_or(false);
        let parent = input.parent.map(Valid::into_inner);
        if !meta.hierarchical {
            let message = format!("Довідник «{}» не має груп", meta.label_plural);
            let mut errors = Vec::new();
            if is_group {
                errors.push(FieldError::new("isGroup", message.clone()));
            }
            if parent.is_some() {
                errors.push(FieldError::new("parent", message));
            }
            Error::check(errors)?;
        }
        // The type of an item of a subtyped catalog (`analytic_object` of «Проєкт»): its card shows
        // the groups of that type (`CatalogType::view`) and its name.
        let subtype = input
            .subtype
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        let subtype_repr = match (&subtype, &meta.subtype_catalog) {
            (Some(code), Some(types)) => ctx.catalog_by_code(types, code)?.map(|t| t.name),
            (Some(_), None) => {
                return Err(Error::field(
                    "subtype",
                    "Вид усередині довідника мають лише об'єкти аналітики",
                ));
            }
            (None, _) => None,
        };
        let choice = input
            .choice
            .map(|c| ChoiceRequest::from_json(&Value::Object(c)))
            .transpose()?;
        let template = new_item(
            ctx,
            &input.r#type,
            input.org.map(Valid::into_inner),
            choice.as_ref(),
            is_group,
        )?;
        let mut data = template.data;
        // saturate: an optional parameter: a new item without a name has an empty one (the form fills it)
        let mut name = input.name.unwrap_or_default();
        // The server composes this name on save (`nameComputed`), so the typed text goes to the
        // card fields the name is made of (for an individual, the last, first and middle names) and
        // the name stays empty.
        if meta.name_computed && !is_group && !name.is_empty() {
            let mut filled = CatalogItem::new(&input.r#type, "");
            filled.data = data;
            ty.fill_from_name(&mut filled, &name);
            data = filled.data;
            name = String::new();
        }
        // Show right away what saving computes from the template (the account of a new fixed asset
        // is 104, its «Рахунок зносу» 131).
        if !is_group {
            let mut header = data.clone();
            header.insert("name".into(), Value::String(name.clone()));
            for c in crate::choice::card_preview(ctx, meta, None, &header, &IndexMap::new())? {
                data.insert(c.path, c.value);
            }
        }
        let mut probe = CatalogItem::new(&input.r#type, &name);
        probe.is_group = is_group;
        probe.subtype = subtype.clone();
        probe.data = data.clone();
        // The organization of an org-scoped item mirrors `data.org`, as on a save
        // (`Catalogs::validate_item`): the states of the modules read it (u8b).
        if meta.org_scoped {
            probe.org = crate::fields::Fields::get_id(&probe.data, "org")?;
        }
        let mut field_states = crate::field_states::catalog_states(ctx, &probe)?;
        let available_actions = crate::actions::catalog_actions(ctx, &probe)?;
        for (field, options) in template.options {
            crate::field_states::narrow(
                &mut field_states,
                field,
                crate::field_states::FieldState::options(options),
            );
        }
        let mut shown = data.clone();
        ctx.enrich_row(&meta.fields, &mut shown)?;
        let repr = shown
            .into_iter()
            .filter_map(|(k, v)| match (k.strip_suffix('$'), v) {
                (Some(field), Value::String(t)) => Some((field.to_string(), t)),
                _ => None,
            })
            .collect();
        Ok(CatalogNewOutput {
            item: NewItem {
                name,
                parent,
                is_group,
                subtype,
                subtype_repr,
                data,
            },
            repr,
            field_states,
            available_actions,
        })
    }
}
