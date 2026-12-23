//! A module declares an analytic type:
//! `m.analytic_type(AnalyticTypeDecl::own_list("projects.project").label("Проєкт",
//! "Проєкти").cost_object())`. The declaration becomes a seeded row of the catalog «Види аналітики»
//! (`analytic_type`) with the source `MODULE` (`crate::accounting::analytics::types`).
//!
//! What the types keep (guaranteed by the compiler):
//! * the type parameter says where the values come from: [`OwnList`] (the objects of
//!   `analytic_object`) or [`FromCatalog`] (the items of an existing catalog). «Може бути об'єктом
//!   витрат» and the hierarchy exist only for an own list (a cost object needs the regulated card
//!   of `analytic_object`), and the choice filter only for a catalog; the other combinations do not
//!   compile;
//! * [`AnalyticTypeDecl::regulated`] makes a type «Регламентований» (the closing may read its
//!   values) and returns another type, [`Regulated`], so a registrar that takes a plain
//!   [`AnalyticTypeDecl`] (the extension modules) cannot be given a regulated one (the
//!   `compile_fail` examples below);
//!
//! ```
//! use engine::platform::analytics::{AnalyticTypeDecl, OwnList};
//! fn extension(_: AnalyticTypeDecl<OwnList>) {}
//! extension(AnalyticTypeDecl::own_list("projects.project").cost_object().hierarchy());
//! ```
//!
//! A registrar that takes a plain declaration is not given a regulated one:
//!
//! ```compile_fail,E0308
//! use engine::platform::analytics::{AnalyticTypeDecl, OwnList};
//! fn extension(_: AnalyticTypeDecl<OwnList>) {}
//! extension(AnalyticTypeDecl::own_list("projects.project").regulated());
//! ```
//!
//! A type over a catalog is never a cost object:
//!
//! ```compile_fail,E0599
//! use engine::platform::analytics::AnalyticTypeDecl;
//! let _ = AnalyticTypeDecl::catalog::<engine::kinds::Counterparty>("retail.client").cost_object();
//! ```
//!
//! * the code is checked when the module registers it
//!   ([`crate::app::ModuleBuilder::analytic_type`]): it must be in the module's namespace
//!   (`<module>.<snake_case>`), with one declaration per code.

use std::marker::PhantomData;

use crate::meta::ChoiceParam;
use crate::typed::Kind;

/// The type's values are its own list: the `analytic_object` objects of the type.
#[derive(Debug, Clone, Copy)]
pub struct OwnList;

/// The values of the type are the items of an existing catalog.
#[derive(Debug, Clone, Copy)]
pub struct FromCatalog;

/// Where the values of a declared type come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeclValues {
    /// `OWN_LIST`.
    OwnList,
    /// `CATALOG` with the catalog code.
    Catalog(&'static str),
}

/// What a declaration says, whatever its type parameter. The application keeps it in the registry
/// of declared types ([`DeclaredTypes`]).
#[derive(Debug, Clone)]
pub struct TypeSpec {
    pub code: &'static str,
    pub name_one: &'static str,
    pub name_many: &'static str,
    pub values: DeclValues,
    pub cost_object: bool,
    pub hierarchy: bool,
    pub turnover_only: bool,
    pub regulated: bool,
    /// The filter for choosing values (catalog types only).
    pub choice: Vec<ChoiceParam>,
    /// A shortcut in the section of the module: `(section, order)`.
    pub place: Option<(&'static str, u32)>,
}

/// A module's declaration of an analytic type (see the module documentation).
#[derive(Debug, Clone)]
pub struct AnalyticTypeDecl<V> {
    spec: TypeSpec,
    values: PhantomData<V>,
}

/// A declaration marked «Регламентований»: only a registrar of a regulated module takes it.
#[derive(Debug, Clone)]
pub struct Regulated<V>(AnalyticTypeDecl<V>);

impl<V> AnalyticTypeDecl<V> {
    fn of(code: &'static str, values: DeclValues) -> Self {
        AnalyticTypeDecl {
            spec: TypeSpec {
                code,
                name_one: code,
                name_many: code,
                values,
                cost_object: false,
                hierarchy: false,
                turnover_only: false,
                regulated: false,
                choice: Vec::new(),
                place: None,
            },
            values: PhantomData,
        }
    }

    /// The type's names as the accountant sees them: singular («Проєкт») and plural («Проєкти»).
    pub fn label(mut self, one: &'static str, many: &'static str) -> Self {
        self.spec.name_one = one;
        self.spec.name_many = many;
        self
    }

    /// The values have no balance (`TURNOVER_ONLY`): the reports show their turnovers only.
    pub fn turnover_only(mut self) -> Self {
        self.spec.turnover_only = true;
        self
    }

    /// Adds a shortcut to the list of values in the module's section `section`, at `order`.
    pub fn place(mut self, section: &'static str, order: u32) -> Self {
        self.spec.place = Some((section, order));
        self
    }

    /// «Регламентований»: the closing may read the type's values. Only code of the open version
    /// (the core or a regulated module) sets it.
    pub fn regulated(mut self) -> Regulated<V> {
        self.spec.regulated = true;
        Regulated(self)
    }

    /// The code of the declared type.
    pub fn code(&self) -> &'static str {
        self.spec.code
    }
}

impl AnalyticTypeDecl<OwnList> {
    /// A type whose values are its own list of objects (`analytic_object` of the type).
    pub fn own_list(code: &'static str) -> Self {
        Self::of(code, DeclValues::OwnList)
    }

    /// «Може бути об'єктом витрат»: an object of the type may be the cost object of a side;
    /// its card gets the group «Об'єкт витрат».
    pub fn cost_object(mut self) -> Self {
        self.spec.cost_object = true;
        self
    }

    /// The objects of the type form a hierarchy within the type (a project → its stages).
    pub fn hierarchy(mut self) -> Self {
        self.spec.hierarchy = true;
        self
    }
}

impl AnalyticTypeDecl<FromCatalog> {
    /// A type whose values are the items of the catalog `K` (several types over one catalog are
    /// possible: «Клієнт» and «Постачальник» over `counterparty`).
    pub fn catalog<K: Kind>(code: &'static str) -> Self {
        Self::of(code, DeclValues::Catalog(K::CODE))
    }

    /// [`AnalyticTypeDecl::catalog`] by catalog code, for a declaration that arrived as data (the
    /// `module-sdk` host) and whose catalog has no marker type. The host checks that the build has
    /// the catalog.
    pub fn catalog_code(code: &'static str, catalog: &'static str) -> Self {
        Self::of(code, DeclValues::Catalog(catalog))
    }

    /// A filter on the values offered for choosing (the shops among the warehouses).
    pub fn choice(mut self, p: ChoiceParam) -> Self {
        self.spec.choice.push(p);
        self
    }
}

mod sealed {
    pub trait Sealed {}
    impl<V> Sealed for super::AnalyticTypeDecl<V> {}
    impl<V> Sealed for super::Regulated<V> {}
}

/// What [`crate::app::ModuleBuilder::analytic_type`] takes: a declaration, plain or regulated.
pub trait TypeDeclaration: sealed::Sealed {
    /// What the declaration says.
    fn into_spec(self) -> TypeSpec;
}

impl<V> TypeDeclaration for AnalyticTypeDecl<V> {
    fn into_spec(self) -> TypeSpec {
        self.spec
    }
}

impl<V> TypeDeclaration for Regulated<V> {
    fn into_spec(self) -> TypeSpec {
        self.0.spec
    }
}

/// A declared type with the module that declared it.
#[derive(Debug, Clone)]
pub struct DeclaredType {
    pub module: String,
    pub spec: TypeSpec,
}

/// The registry of the types the modules declared, in the order of the registration (an app
/// slot; the seeder of the types writes them, `analytics.field.list` reads their filters).
#[derive(Debug, Clone, Default)]
pub struct DeclaredTypes(pub Vec<DeclaredType>);

impl DeclaredTypes {
    /// The declaration of the type `code`, if a module declared it.
    pub fn get(&self, code: &str) -> Option<&DeclaredType> {
        self.0.iter().find(|t| t.spec.code == code)
    }
}

/// Why a module may not declare `code`, or `None` if it may: the code is outside the code space, is
/// not in the module's namespace, or is declared twice.
pub(crate) fn refusal(module: &str, code: &str, known: &DeclaredTypes) -> Option<String> {
    if super::codes::RESERVED_MODULE_CODES.contains(&module) {
        return Some(format!(
            "вид аналітики «{code}»: код модуля «{module}» зарезервовано (види користувача й ядра)"
        ));
    }
    if let Err(e) = super::AnalyticTypeCode::parse(code) {
        return Some(e);
    }
    let Some((space, _)) = code.split_once('.') else {
        return Some(format!(
            "вид аналітики «{code}» модуля «{module}»: код модуля — «{module}.<код>»"
        ));
    };
    if space != module {
        return Some(format!(
            "вид аналітики «{code}» модуля «{module}»: код не в просторі модуля («{module}.<код>»)"
        ));
    }
    known.get(code).map(|first| {
        format!(
            "вид аналітики «{code}» оголошено двічі: модулем «{}» і модулем «{module}»",
            first.module
        )
    })
}

/// The URL of the values page of type `code` (`/catalogs/analytics/<code>`): the page «Довідники →
/// Аналітика» with the type fixed. A shortcut and the type's row on that page open the same page.
pub fn values_route(code: &str) -> String {
    format!("/catalogs/analytics/{code}")
}

/// The shortcut of a placed type ([`AnalyticTypeDecl::place`]) in its module's section: a processor
/// `<module>.<camelName>Values`, named after the type's values («Проєкти»), that opens
/// [`values_route`]. The menu stays static (code declares it), so a user's type has no shortcut.
pub fn shortcut(spec: &TypeSpec) -> Option<crate::platform::meta::sections::ProcessorMeta> {
    use crate::platform::meta::sections::{ProcessorMeta, Visibility};
    let (section, order) = spec.place?;
    let (ns, name) = spec.code.split_once('.')?;
    let mut camel = String::new();
    for (i, part) in name.split('_').enumerate() {
        let mut chars = part.chars();
        match (i, chars.next()) {
            (0, Some(c)) => camel.push(c),
            (_, Some(c)) => camel.extend(c.to_uppercase()),
            (_, None) => {}
        }
        camel.push_str(chars.as_str());
    }
    Some(
        ProcessorMeta::new(
            &format!("{ns}.{camel}Values"),
            spec.name_many,
            section,
            order,
        )
        .group("catalogs")
        .route(&values_route(spec.code))
        // Analytics R lives on the accounts in the books of a legal entity.
        .visible(Visibility::legal_entity()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_outside_the_namespace_or_twice_is_refused() {
        let mut known = DeclaredTypes::default();
        assert_eq!(refusal("projects", "projects.project", &known), None);
        known.0.push(DeclaredType {
            module: "projects".into(),
            spec: AnalyticTypeDecl::own_list("projects.project").into_spec(),
        });
        assert!(
            refusal("projects", "projects.project", &known)
                .unwrap()
                .contains("двічі")
        );
        assert!(
            refusal("retail", "projects.stage", &known)
                .unwrap()
                .contains("не в просторі")
        );
        assert!(refusal("retail", "point", &known).is_some());
        assert!(refusal("user", "user.t1", &known).is_some());
        assert!(refusal("retail", "retail.Point", &known).is_some());
    }

    #[test]
    fn regulated_is_a_mark_of_the_spec() {
        let spec = AnalyticTypeDecl::own_list("retail.segment")
            .label("Сегмент", "Сегменти")
            .regulated()
            .into_spec();
        assert!(spec.regulated);
        assert_eq!(spec.name_one, "Сегмент");
    }

    #[test]
    fn a_placed_type_gets_a_shortcut_to_its_values() {
        let spec = AnalyticTypeDecl::own_list("projects.project_stage")
            .label("Етап проєкту", "Етапи проєктів")
            .place("management", 10)
            .into_spec();
        let p = shortcut(&spec).expect("placed");
        assert_eq!(p.code, "projects.projectStageValues");
        assert_eq!(p.label, "Етапи проєктів");
        assert_eq!(
            p.route.as_deref(),
            Some("/catalogs/analytics/projects.project_stage")
        );
        let unplaced = AnalyticTypeDecl::own_list("projects.project").into_spec();
        assert!(shortcut(&unplaced).is_none());
    }
}
