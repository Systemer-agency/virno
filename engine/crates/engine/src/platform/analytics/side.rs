//! The analytics of a stored entry side as the accountant sees it («У документі видно проводки»):
//! the cost object and the «type → value» pairs of its set. The set key stays internal to the core:
//! a reader gets the pairs, never the key, and a client or an agent reads the values with the names
//! of their types and values (a document's «Проводки» panel, [`side_values`]).

use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;

use super::dim_set::{DimSetKey, pairs_of};
use super::doc::Analytics;
use super::regulated::ANALYTIC_TYPE;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::ledger::gl::GlEntry;

/// A value of analytics R on a side.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SideValue {
    // The type's code and name («Проєкт»).
    pub analytic_type: String,
    #[serde(rename = "analyticType$")]
    pub analytic_type_repr: String,
    #[schemars(with = "String")]
    pub value: Id,
    #[serde(rename = "value$")]
    pub value_repr: String,
    /// The cost object of the side, else a dimension.
    pub cost_object: bool,
}

/// A side's analytics R: its cost object, then its dimensions. One schema serves every side in a
/// response (`drAnalytics`, `crAnalytics`, `originAnalytics` of `doc.movements.get`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct SideAnalytics(pub Vec<SideValue>);

impl SideAnalytics {
    /// The side carries no analytics R.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A side's values: the cost object `carrier` first, then the pairs of the set `dims` ordered by
/// type code. Empty if the side carries no analytics R.
pub fn side_values(
    ctx: &dyn crate::posting::BoundedReads,
    carrier: Option<&Id>,
    dims: Option<&DimSetKey>,
) -> Result<SideAnalytics> {
    let names = ctx.names();
    // A stored side names a type of «Види аналітики» (a card is never deleted).
    let type_name = |code: &str| -> Result<String> {
        match ctx.catalog_by_code(ANALYTIC_TYPE, code)? {
            Some(t) => Ok(t.name),
            None => Err(Error::internal(format!(
                "сторона проводки несе вид аналітики «{code}», якого немає в довіднику «Види аналітики»"
            ))),
        }
    };
    let mut out = Vec::new();
    if let Some(id) = carrier {
        // A cost object is an object of its type's own list (only a type with its own list can be
        // «Може бути об'єктом витрат»), so its subtype is the type code.
        let item = ctx.catalog_item(id)?;
        let Some(code) = item.subtype.clone() else {
            return Err(Error::internal(format!(
                "об'єкт витрат сторони проводки «{}» — не об'єкт власного списку виду аналітики",
                item.name
            )));
        };
        out.push(SideValue {
            analytic_type_repr: type_name(&code)?,
            analytic_type: code,
            value: *id,
            value_repr: item.name,
            cost_object: true,
        });
    }
    if let Some(key) = dims {
        for (code, value) in ctx.dim_set_pairs(key)? {
            out.push(SideValue {
                analytic_type_repr: type_name(&code)?,
                analytic_type: code,
                value_repr: names.get(&value.to_string()),
                value,
                cost_object: false,
            });
        }
    }
    Ok(SideAnalytics(out))
}

/// One side: its cost object and the values of its set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SideView {
    pub cost_object: Option<Id>,
    pub analytics: Analytics,
}

/// The two sides of an entry and the function account of class 8 (or the replaced account of a
/// correction of the prior years) that it carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntrySides {
    pub dr: SideView,
    pub cr: SideView,
    pub origin: SideView,
}

impl ReadCtx<'_> {
    /// The analytics R of the sides of a stored entry.
    pub fn entry_sides(&self, e: &GlEntry) -> Result<EntrySides> {
        Ok(EntrySides {
            dr: self.side_view(e.dr_carrier, e.dr_dims.as_ref())?,
            cr: self.side_view(e.cr_carrier, e.cr_dims.as_ref())?,
            origin: match &e.origin {
                Some(o) => self.side_view(o.carrier, o.dims.as_ref())?,
                None => SideView::default(),
            },
        })
    }

    /// The pairs of the stored set `key`, empty if there is no such set; O(pairs) by the key.
    pub fn dim_set_pairs(&self, key: &DimSetKey) -> Result<std::collections::BTreeMap<String, Id>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "dim_set_pairs");
        super::dim_set::pairs_of(self.conn(), key)
    }

    fn side_view(&self, carrier: Option<Id>, dims: Option<&DimSetKey>) -> Result<SideView> {
        let analytics = match dims {
            Some(key) => {
                let pairs = pairs_of(self.conn(), key)?;
                Analytics::of(pairs.iter().map(|(t, v)| (t.as_str(), Some(*v))))?
            }
            None => Analytics::new(),
        };
        Ok(SideView {
            cost_object: carrier,
            analytics,
        })
    }
}
