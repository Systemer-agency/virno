//! What a typed structure tells `App::build` about a field it generated ([`TypedOrigin`],
//! `FieldMeta::typed`). It carries the marker types of typed references, so that the build can
//! check module boundaries (a type's marker is declared in the crate of its module or of the core),
//! and declaration problems that only the generated code can see (a `ctor` of a different kind than
//! the type, two operations with one code given by expressions). It is neither serialized nor
//! compared, so the metadata stays byte for byte the same as hand-written metadata.

use super::refs::Kind;

/// The marker type of a typed reference (`Ref<T>`, `Code<T>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarkerInfo {
    /// The code of the type (`T::CODE`).
    pub code: &'static str,
    /// The module path where the marker is declared (`T::OWNER`, `module_path!()`).
    pub declared_in: &'static str,
    /// The Rust path of the marker type (two markers of one code are an error).
    pub marker: &'static str,
}

impl MarkerInfo {
    /// The crate that declares the marker (the first segment of the module path).
    pub fn crate_name(&self) -> &'static str {
        crate_of(self.declared_in)
    }
}

/// The first segment of a Rust path (`mod_cash::documents` → `mod_cash`).
pub fn crate_of(path: &str) -> &str {
    // saturate: a path without «::» is the crate itself
    path.split("::").next().unwrap_or(path)
}

/// See the module.
#[derive(Debug, Clone, Default)]
pub struct TypedOrigin {
    pub(crate) markers: Vec<MarkerInfo>,
    pub(crate) problems: Vec<String>,
    pub(crate) currency: Option<super::currency::CurrencySource>,
}

impl TypedOrigin {
    /// The field refers to the marker `K`.
    pub fn marker<K: Kind + ?Sized>(&mut self) {
        let m = MarkerInfo {
            code: K::CODE,
            declared_in: K::OWNER,
            marker: std::any::type_name::<K>(),
        };
        if !self.markers.contains(&m) {
            self.markers.push(m);
        }
    }

    /// Records a problem in the field's declaration; `App::build` reports it as an error.
    pub fn problem(&mut self, text: impl Into<String>) {
        self.problems.push(text.into());
    }

    /// The field is an amount in the currency of `src` (`#[field(currency_of = …)]`): `App::build`
    /// checks the field `src`.
    pub fn currency(&mut self, src: super::currency::CurrencySource) {
        self.currency = Some(src);
    }

    /// The field holding the currency of the amount.
    pub fn currency_source(&self) -> Option<super::currency::CurrencySource> {
        self.currency
    }

    /// The markers the field refers to.
    pub fn markers(&self) -> &[MarkerInfo] {
        &self.markers
    }

    /// The problems of the declaration.
    pub fn problems(&self) -> &[String] {
        &self.problems
    }
}

/// The origin only serves the build, so two fields are equal regardless of their origins.
impl PartialEq for TypedOrigin {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}
