//! Analytic types marked «Регламентований»: the closing may read their values, so the regulated
//! projection of the closing's fingerprint holds the dimension set pairs of these types (the
//! virtual pairs `<side>_regulated_dims`, [`crate::platform::ledger::projection`]).
//!
//! Only code of the open version makes a type regulated: a module declares it with
//! [`crate::platform::analytics::AnalyticTypeDecl::regulated`] (`ModuleBuilder::analytic_type`). A
//! user's type is never regulated, which the Rust type of its declaration guarantees. So the set of
//! regulated codes is the application's registry of declarations ([`DeclaredTypes`]), read without
//! an SQL statement per fingerprint. The field `regulated` of the type card (`analytic_type`)
//! mirrors the declaration for the accountant, and the rule `engine.analytic_type_frozen` keeps the
//! code and mark of a used type.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use kernel::Id;

use super::decl::DeclaredTypes;
use super::dim_set::{DimSetKey, pairs_of};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};

/// The catalog of the analytic types.
pub const ANALYTIC_TYPE: &str = "analytic_type";

/// The catalog «Об'єкти аналітики» (the types' own lists): the core reads its cards when an entry
/// is written ([`super::resolve::WRITE_READS_CARDS`]).
pub const ANALYTIC_OBJECT: &str = "analytic_object";

/// Whether the application's modules declared type `code` regulated. These are the only types whose
/// values a closing step may read from a set ([`crate::gl::CarriedDims::regulated`]).
pub(crate) fn is_regulated(
    ctx: &ReadCtx<'_>,
    code: &crate::platform::analytics::AnalyticTypeCode,
) -> bool {
    ctx.app()
        .slot::<DeclaredTypes>()
        .into_iter()
        .flat_map(|d| d.0.iter())
        .any(|t| t.spec.regulated && t.spec.code == code.as_str())
}

/// The database's regulated types, read once per computation, with the JSON of the regulated pairs
/// of every set read so far.
pub(crate) struct RegulatedTypes {
    codes: BTreeSet<String>,
    sets: RefCell<HashMap<String, Option<String>>>,
}

impl RegulatedTypes {
    /// The codes of the types that the application's modules declared regulated.
    pub(crate) fn read(ctx: &ReadCtx<'_>) -> Result<Self> {
        let codes = ctx
            .app()
            .slot::<DeclaredTypes>()
            .into_iter()
            .flat_map(|d| d.0.iter())
            .filter(|t| t.spec.regulated)
            .map(|t| t.spec.code.to_string())
            .collect();
        Ok(RegulatedTypes {
            codes,
            sets: RefCell::new(HashMap::new()),
        })
    }

    /// The canonical JSON object of the pairs of set `set` (its key as stored) whose type is
    /// regulated (`{"<type>":"<value>",…}`, keys in byte order). `None` if there is no such pair.
    pub(crate) fn pairs_json(&self, ctx: &ReadCtx<'_>, set: &str) -> Result<Option<String>> {
        if self.codes.is_empty() {
            return Ok(None);
        }
        if let Some(known) = self.sets.borrow().get(set) {
            return Ok(known.clone());
        }
        let key = DimSetKey::parse(set)
            .ok_or_else(|| Error::internal(format!("ключ набору вимірів «{set}»")))?;
        let pairs: BTreeMap<String, Id> = pairs_of(ctx.conn(), &key)?
            .into_iter()
            .filter(|(ty, _)| self.codes.contains(ty))
            .collect();
        let json = (!pairs.is_empty()).then(|| {
            serde_json::Value::Object(
                pairs
                    .into_iter()
                    .map(|(t, v)| (t, serde_json::Value::String(v.to_string())))
                    .collect(),
            )
            .to_string()
        });
        self.sets.borrow_mut().insert(set.to_string(), json.clone());
        Ok(json)
    }
}
