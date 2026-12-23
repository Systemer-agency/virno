//! Sample documents of a module for the print samples (`ledgerd print-samples`, the server test
//! `every_print_form_prints_on_the_demo_year`).
//!
//! The demo year has no documents of many module types (production, retail, the newer payroll
//! orders). A module that can build a small month of its own documents on top of any organization
//! contributes a builder to the extension point [`Samples`] of this crate (`Many`). The server
//! calls it inside a savepoint that it rolls back, so the database is never changed:
//!
//! ```ignore
//! m.contribute::<print::samples::Samples>(print::samples::sample(
//!     mod_production::documents::TYPES,
//!     |ctx, org, year| mod_production::setup::samples::build_samples(ctx, org, year),
//! ));
//! ```
//!
//! A document type covered by two builders is error D02 of `build`.
//!
//! **On demand.** A builder made by [`on_demand`] runs only when the form of its type is printed,
//! after the builders above and on top of what they made: a sample document a module makes of a
//! document of the demo year (a currency sale of the currency bought, a liquidation of an asset put
//! into use) or by a method of its own (the salary for the first half of a month).
//!
//! **Groups.** The catalog of the samples (`README.md` of `ledgerd print-samples`) lists the forms
//! of a module under the title it contributes to [`SampleGroups`] ([`group`]), in the order of the
//! modules; a module without one is listed after them under its code.
//!
//! The builder gets the demo organization and the demo year, creates what it needs (catalog items
//! with the suffix «(зразок)»), posts one document of every type it covers in December and returns
//! them by type.

use std::collections::BTreeMap;
use std::sync::Arc;

use engine::app::{BuildView, Contribution, Many, Point};
use engine::platform::declare::{Check, Findings};
use engine::{Result, WriteCtx};
use kernel::Id;

/// Builds sample documents for an organization in December of a year; returns them by type.
pub type SampleFn =
    Arc<dyn Fn(&mut WriteCtx<'_>, Id, i32) -> Result<BTreeMap<String, Id>> + Send + Sync>;

/// A registered builder.
#[derive(Clone)]
pub struct SampleBuilder {
    /// Module that registered it.
    pub module: String,
    /// Document types it builds.
    pub doc_types: Vec<String>,
    pub build: SampleFn,
    /// It runs when its form is printed, after the other builders ([`on_demand`]).
    pub on_demand: bool,
}

/// What a module contributes to [`Samples`]: the document types it builds and the builder.
pub struct SampleSet {
    pub doc_types: Vec<String>,
    pub build: SampleFn,
    /// It runs when its form is printed, after the other builders ([`on_demand`]).
    pub on_demand: bool,
}

/// The extension point for sample document builders (`Many`), declared by [`crate::PrintModule`].
pub struct Samples;

// surface: the point Samples — the extension point for sample document builders (`Many`)
impl Point for Samples {
    type Item = SampleSet;
    type Arity = Many;
    const NAME: &'static str = "print_samples";

    /// A document type covered by two builders: the server would run the first only.
    fn verify(items: &[Contribution<SampleSet>], _view: &BuildView<'_>, out: &mut Findings) {
        for (i, c) in items.iter().enumerate() {
            for t in &c.item().doc_types {
                if let Some(first) = items[..i].iter().find(|x| x.item().doc_types.contains(t)) {
                    out.add(
                        Check::D02,
                        c.module(),
                        format!("point:{}:{t}", Self::NAME),
                        format!(
                            "зразок документа «{t}» оголошено двічі: модулями «{}» і «{}»",
                            first.module(),
                            c.module()
                        ),
                    );
                }
            }
        }
    }
}

/// The contribution of a builder of sample documents of `doc_types` (to [`Samples`]).
pub fn sample<K, F>(doc_types: &[&str], build: F) -> SampleSet
where
    K: Into<String>,
    F: Fn(&mut WriteCtx<'_>, Id, i32) -> Result<BTreeMap<K, Id>> + Send + Sync + 'static,
{
    set(doc_types, build, false)
}

/// A builder, as a contribution to [`Samples`], that runs on demand: when the form of one of
/// `doc_types` is printed, after the other builders, so its sample can build on the demo year and
/// the other samples. An empty result means there is no sample of the type («без зразка»).
pub fn on_demand<K, F>(doc_types: &[&str], build: F) -> SampleSet
where
    K: Into<String>,
    F: Fn(&mut WriteCtx<'_>, Id, i32) -> Result<BTreeMap<K, Id>> + Send + Sync + 'static,
{
    set(doc_types, build, true)
}

fn set<K, F>(doc_types: &[&str], build: F, on_demand: bool) -> SampleSet
where
    K: Into<String>,
    F: Fn(&mut WriteCtx<'_>, Id, i32) -> Result<BTreeMap<K, Id>> + Send + Sync + 'static,
{
    let build: SampleFn = Arc::new(move |ctx, org, year| {
        Ok(build(ctx, org, year)?
            .into_iter()
            .map(|(k, v)| (k.into(), v))
            .collect())
    });
    SampleSet {
        doc_types: doc_types.iter().map(|t| t.to_string()).collect(),
        build,
        on_demand,
    }
}

/// The groups of the sample catalog (`Many`, one per module, declared by [`crate::PrintModule`]):
/// the title under which the contributing module's forms are listed, in module order.
pub struct SampleGroups;

/// What a module contributes to [`SampleGroups`]: the title of its group («Банк і каса»).
pub struct SampleGroup {
    pub title: &'static str,
}

// surface: the point SampleGroups — the groups of the sample catalog (`Many`, one per module,
// declared by [`crate::PrintModule`])
impl Point for SampleGroups {
    type Item = SampleGroup;
    type Arity = Many;
    const NAME: &'static str = "print_sample_groups";

    /// A second group of one module: the catalog would list its forms under the first title.
    fn verify(items: &[Contribution<SampleGroup>], _view: &BuildView<'_>, out: &mut Findings) {
        for (i, c) in items.iter().enumerate() {
            if let Some(first) = items[..i].iter().find(|x| x.module() == c.module()) {
                out.add(
                    Check::D02,
                    c.module(),
                    format!("point:{}:{}", Self::NAME, c.module()),
                    format!(
                        "група зразків модуля «{}» оголошена двічі: «{}» і «{}»",
                        c.module(),
                        first.item().title,
                        c.item().title
                    ),
                );
            }
        }
    }
}

/// A module's sample group title, as a contribution to [`SampleGroups`].
pub fn group(title: &'static str) -> SampleGroup {
    SampleGroup { title }
}

/// The groups of an application: `(module, title)` in the order of the contributions.
pub fn groups(app: &engine::App) -> Vec<(String, String)> {
    app.contributions::<SampleGroups>()
        .iter()
        .map(|c| (c.module().as_str().to_string(), c.item().title.to_string()))
        .collect()
}

/// The builders of an application ([`builders`]), in the order of the contributions.
#[derive(Default, Clone)]
pub struct SampleBuilders {
    builders: Vec<SampleBuilder>,
}

impl SampleBuilders {
    /// The builder covering a document type.
    pub fn for_type(&self, doc_type: &str) -> Option<&SampleBuilder> {
        self.builders
            .iter()
            .find(|b| b.doc_types.iter().any(|t| t == doc_type))
    }

    pub fn all(&self) -> &[SampleBuilder] {
        &self.builders
    }
}

/// The builders of an application, each with the module that contributed it.
pub fn builders(app: &engine::App) -> SampleBuilders {
    SampleBuilders {
        builders: app
            .contributions::<Samples>()
            .iter()
            .map(|c| SampleBuilder {
                module: c.module().as_str().to_string(),
                doc_types: c.item().doc_types.clone(),
                build: Arc::clone(&c.item().build),
                on_demand: c.item().on_demand,
            })
            .collect(),
    }
}

// ---- the helpers of the builders -----------------------------------------------------------
//
// A builder goes through the RPC methods the clients use (`ctx.call_method`), the way a user
// would make the document; these are the reads most of them share.

/// The params of `doc.list`: the posted documents of one type.
#[derive(serde::Serialize)]
struct PostedList<'a> {
    org: Id,
    types: [&'a str; 1],
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    ascending: Option<bool>,
    limit: u32,
}

/// The params of `doc.get` and `catalog.get`.
#[derive(serde::Serialize)]
struct Get<'a> {
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    kind: Option<&'a str>,
    id: &'a serde_json::Value,
}

/// The `id` of a response (`{"id": …}`).
pub fn id_of(v: &serde_json::Value) -> Result<Id> {
    let Some(id) = v["id"].as_str() else {
        return Err(engine::Error::internal("зразок: у відповіді немає id"));
    };
    Id::parse(id).map_err(engine::Error::from)
}

/// Up to `limit` posted documents of `doc_type` for `org`, as the `items` of `doc.list`
/// (`ascending` puts the earliest first; `None` keeps the method's default order).
pub fn posted(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    doc_type: &str,
    ascending: Option<bool>,
    limit: u32,
) -> Result<Vec<serde_json::Value>> {
    let params = PostedList {
        org,
        types: [doc_type],
        status: "POSTED",
        ascending,
        limit,
    };
    let list = ctx.call_method("doc.list", serde_json::to_value(params)?)?;
    list["items"]
        .as_array()
        .cloned()
        .ok_or_else(|| engine::Error::internal("зразок: doc.list без items"))
}

/// The whole document `id` (`doc.get`).
pub fn document(ctx: &mut WriteCtx<'_>, id: &serde_json::Value) -> Result<serde_json::Value> {
    let params = Get { kind: None, id };
    ctx.call_method("doc.get", serde_json::to_value(params)?)
}

/// The first posted document of `doc_type` of `org`, the earliest (the whole document).
pub fn first_posted(
    ctx: &mut WriteCtx<'_>,
    org: Id,
    doc_type: &str,
) -> Result<Option<serde_json::Value>> {
    match posted(ctx, org, doc_type, Some(true), 1)?.first() {
        Some(item) if item["id"].is_string() => Ok(Some(document(ctx, &item["id"])?)),
        Some(_) | None => Ok(None),
    }
}

/// The card `id` of the catalog `catalog_type` (`catalog.get`).
pub fn catalog_item(
    ctx: &mut WriteCtx<'_>,
    catalog_type: &str,
    id: &serde_json::Value,
) -> Result<serde_json::Value> {
    let params = Get {
        kind: Some(catalog_type),
        id,
    };
    ctx.call_method("catalog.get", serde_json::to_value(params)?)
}
