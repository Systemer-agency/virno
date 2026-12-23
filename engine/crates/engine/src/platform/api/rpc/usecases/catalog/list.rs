//! `catalog.list {type, org?, search?, parent?, includeDeleted?, groupsOnly?, choice?, choiceAll?,
//! dataIn?, orderBy?, ascending?, limit?, offset?, around?}`.
//!
//! `choice` is the context of a picker (`{form, field, table?, org?, date?, values, row?}`): the
//! server resolves the choice parameters of that field (`engine::choice`) and filters the list by
//! them. The applied conditions come back as `applied` (the picker's chips), and `relaxed` tells
//! that `choiceAll` dropped the soft ones. `orderBy` is `code`, `name` or a data field of the type
//! (groups always come first). `search` ignores case and the kind of apostrophe (`kernel::search`)
//! and ranks the matches in this order: the exact code, an exact name or `searchBy` field, a prefix
//! of the code or the name, a prefix of another `searchBy` field, then the rest. `around` (an item
//! id, without `offset`) returns the page with that item in the middle, so a picker opens at the
//! current value of its field.
//!
//! **Permissions** (`Rule::Choice`): the list needs `READ` of the type; a choice (`choice`) needs
//! only `CHOOSE`, which a document with a field of this type grants. With `CHOOSE` alone, an item
//! consists of its code, name, group and `searchBy` fields, and the list accepts no filter or order
//! by other data (`dataIn`, or `orderBy` other than `code` and `name`). Only the choice conditions
//! the server derives apply; otherwise a filter would reveal a salary. The answer includes the
//! commands of the list (`availableActions`).

use serde::Serialize;
use serde_json::Value;

use crate::catalog::{CatalogFilter, values_in};
use crate::choice::{ChoiceApplied, ChoiceRequest, list_conds};
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct CatalogListInput {
        "type": ["required", "string"],
        org: "uuid",
        search: ["string", {"max_length": 200}],
        parent: "uuid",
        includeDeleted: "boolean",
        groupsOnly: "boolean",
        choice: "object",
        choiceAll: "boolean",
        dataIn: "object",
        orderBy: "string",
        ascending: "boolean",
        limit: "integer",
        offset: "integer",
        around: "uuid",
        subtype: ["trim", "string"],
    }
    objects { choice: crate::meta::choice::ChoiceContext }
    by_metadata { dataIn: crate::usecase::refs::ValuesIn }
}

/// A page of a catalog.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct CatalogListOutput {
    #[schemars(with = "Vec<crate::usecase::refs::CatalogItem>")]
    pub items: Vec<Value>,
    /// The number of items in the list, counted up to 10 000 (`totalExact: false` means «понад
    /// 10 000»), so a big catalog is not counted in full on every call.
    pub total: i64,
    #[serde(rename = "totalExact", skip_serializing_if = "is_exact")]
    pub total_exact: bool,
    /// Conditions of `choice` applied to the list (chips of the picker).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub applied: Vec<ChoiceApplied>,
    /// `choiceAll` dropped soft conditions.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub relaxed: bool,
    /// The list commands of the type («Створити», «Записати», «Позначити на вилучення», «Друк»),
    /// with the reason if the caller cannot run them.
    #[serde(rename = "availableActions", skip_serializing_if = "Vec::is_empty")]
    pub available_actions: Vec<crate::actions::AvailableAction>,
}

/// `totalExact` is left out when the total is the count.
fn is_exact(exact: &bool) -> bool {
    *exact
}

/// The item keys that a caller with only `CHOOSE` gets.
const CHOSEN_KEYS: &[&str] = &[
    "id",
    "type",
    "code",
    "internalCode",
    "name",
    "parent",
    "parent$",
    "isGroup",
    "org",
    "deletionMark",
];

/// An item as a caller with only `CHOOSE` sees it: [`CHOSEN_KEYS`], plus the `searchBy` fields
/// (with their display texts) in `data`.
fn chosen(item: Value, search_by: &[String]) -> Value {
    let Value::Object(mut full) = item else {
        return item;
    };
    let mut out = serde_json::Map::new();
    for k in CHOSEN_KEYS {
        if let Some(v) = full.remove(*k) {
            out.insert((*k).to_string(), v);
        }
    }
    let mut data = serde_json::Map::new();
    if let Some(Value::Object(mut d)) = full.remove("data") {
        for f in search_by {
            for key in [f.clone(), format!("{f}$")] {
                if let Some(v) = d.remove(&key) {
                    data.insert(key, v);
                }
            }
        }
    }
    out.insert("data".to_string(), Value::Object(data));
    Value::Object(out)
}

pub struct CatalogList;

impl Query for CatalogList {
    const NAME: &'static str = "catalog.list";
    /// `READ` of the type; in a choice (`choice`) `CHOOSE` is enough, and then the caller gets only
    /// the code, the name and `searchBy`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Read,
        crate::usecase::Target::Param("type"),
    )
    .rule(crate::usecase::Rule::Choice("choice"));
    const DESCRIPTION: &'static str = "Список елементів довідника";
    const PAGING: Option<crate::usecase::Paging> =
        Some(crate::usecase::Paging::Offset { limit_max: None });
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "search",
        "Текст у коді, назві й реквізитах пошуку довідника (ЄДРПОУ, артикул…); регістр і вид апострофа (ʼ, ’, ') не важать, «%» і «_» — буквально. Першими — точний код, далі точна назва чи реквізит, початок коду чи назви, початок іншого реквізиту, решта",
    )];
    type Speed = crate::usecase::Fast;
    type Input = CatalogListInput;
    type Output = CatalogListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: CatalogListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<CatalogListOutput> {
        crate::usecase::codes::check(
            ctx.app(),
            crate::usecase::codes::CodeKind::CatalogType,
            "type",
            &input.r#type,
        )?;
        let mut filter = CatalogFilter {
            catalog_type: input.r#type,
            org: input.org.map(|v| v.into_inner()),
            search: input.search,
            parent: input.parent.map(|v| v.into_inner()),
            // saturate: an optional parameter: deleted items are hidden unless asked
            include_deleted: input.include_deleted.unwrap_or(false),
            // saturate: an optional parameter: items and groups unless only groups are asked for
            groups_only: input.groups_only.unwrap_or(false),
            // The page the list reads (`catalog_list`: 100 by default, at most 10 000)
            // saturate: no `limit` is the documented default page of 100.
            limit: Some(input.limit.unwrap_or(100).clamp(1, 10_000)),
            offset: input.offset,
            // saturate: an optional parameter: by default no data filter
            data_in: input.data_in.map(values_in).unwrap_or_default(),
            order_by: input.order_by,
            ascending: input.ascending,
            around: input.around.map(|v| v.into_inner()),
            ..Default::default()
        };
        ctx.app().catalog_type(&filter.catalog_type)?;
        // The items of one type of a subtyped catalog (the objects of «Проєкт»).
        if let Some(subtype) = input.subtype.filter(|s| !s.is_empty()) {
            if !ctx
                .app()
                .catalog_meta(&filter.catalog_type)
                .is_some_and(|m| m.subtyped)
            {
                return Err(crate::error::Error::field(
                    "subtype",
                    "Вид усередині довідника мають лише об'єкти аналітики",
                ));
            }
            filter.subtype = Some(subtype.to_string());
        }
        // A choice with only `CHOOSE` (the dispatcher let it in, `Rule::Choice`) may not filter or
        // order by the data: that needs `READ`.
        let read = crate::platform::access::PermCode::catalog(
            &filter.catalog_type,
            crate::platform::access::CatAction::Read,
        );
        let only_choose = !ctx.access().can_code(&read);
        if only_choose
            && (!filter.data_in.is_empty()
                || filter
                    .order_by
                    .as_deref()
                    .is_some_and(|o| o != "code" && o != "name"))
        {
            ctx.access().require_code(&read, Some(Self::NAME))?;
        }
        let available_actions = crate::actions::list_actions(ctx, false, &filter.catalog_type);
        // The type is registered (checked above); these are its search fields.
        let search_by: &[String] = match ctx.app().catalog_meta(&filter.catalog_type) {
            Some(m) => &m.search_by,
            None => &[],
        };
        let (mut applied, mut relaxed) = (Vec::new(), false);
        if let Some(choice) = input.choice {
            let req = ChoiceRequest::from_json(&Value::Object(choice))?;
            // saturate: an optional parameter: the choice is filtered unless all items are asked
            // for
            let conds = list_conds(ctx, &req, !input.choice_all.unwrap_or(false))?;
            // A field of another catalog (`choice.field` = contract, `type` = counterparty).
            conds.check_catalog_type(ctx.app(), &filter.catalog_type)?;
            filter.apply_conds(&conds);
            (applied, relaxed) = (conds.applied, conds.relaxed);
        }
        let (items, total) = ctx.catalog_page(&filter)?;
        let items = items
            .iter()
            .map(|i| {
                let item = ctx.catalog_item_json(i)?;
                Ok(if only_choose {
                    chosen(item, search_by)
                } else {
                    item
                })
            })
            .collect::<Result<_>>()?;
        let total = crate::usecase::Total::bounded(u64::try_from(total.max(0)).map_err(|_| {
            crate::error::Error::internal(format!("від'ємна кількість карток {total}"))
        })?);
        Ok(CatalogListOutput {
            items,
            total: i64::try_from(total.count())
                .map_err(|_| crate::error::Error::internal("кількість карток понад межу i64"))?,
            total_exact: total.is_exact(),
            applied,
            relaxed,
            available_actions,
        })
    }
}
