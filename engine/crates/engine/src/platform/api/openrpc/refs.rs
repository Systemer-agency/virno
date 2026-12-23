//! Markers for typed results. An output type field that holds a shared component of
//! [`super::components`] (a document, a catalog item, a date, a decimal…) or a body described by
//! the metadata (`doc:<type>`, `catalog:<type>`) declares it with
//! `#[schemars(with = "refs::CatalogItem")]`; its schema is then a `$ref` to
//! `#/components/schemas/<Name>`, not a copy.
//!
//! [`FreeForm`] is the only documented escape: a value whose shape the API does not fix (interface
//! settings, a form draft the client keeps). The field that uses it must say in its doc comment
//! what is inside.

use crate::platform::api::openrpc::extensions::Ext;
use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};

macro_rules! component_ref {
    ($(#[$doc:meta])* $ty:ident => $name:literal) => {
        $(#[$doc])*
        pub struct $ty;

        impl JsonSchema for $ty {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> Cow<'static, str> {
                concat!("ref:", $name).into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!({"$ref": concat!("#/components/schemas/", $name)})
            }
        }
    };
}

component_ref!(
    /// A document as the server returns it (`Document`).
    Document => "Document"
);
component_ref!(
    /// A catalog item as the server returns it (`CatalogItem`).
    CatalogItem => "CatalogItem"
);
component_ref!(
    /// A catalog item a client sends (`CatalogItemInput`): the blank of `catalog.new`.
    CatalogItemInput => "CatalogItemInput"
);
component_ref!(
    /// A screen of the program (`Target`).
    Target => "Target"
);
component_ref!(
    /// A date `YYYY-MM-DD` (`Date`).
    Date => "Date"
);
component_ref!(
    /// A block «Аналітика»: the code of a type → the id of its value (`Analytics`).
    Analytics => "Analytics"
);
component_ref!(
    /// A UTC moment, ISO 8601 (`Timestamp`).
    Timestamp => "Timestamp"
);
component_ref!(
    /// A decimal of arbitrary precision as a string (`Decimal`).
    Decimal => "Decimal"
);
component_ref!(
    /// An account code of the chart of accounts (`Account`).
    Account => "Account"
);
component_ref!(
    /// The content of a file in base64 (`File`).
    File => "File"
);
component_ref!(
    /// A validation error of a field (`FieldError`).
    FieldError => "FieldError"
);
component_ref!(
    /// A warning or a notice of a field (`FieldWarning`): `{field, message}`.
    FieldWarning => "FieldWarning"
);
component_ref!(
    /// An error of a step of a failed closing of a month (`ClosingStepError`): `field` is the step
    /// code, not a path of a request.
    ClosingStepError => "ClosingStepError"
);
component_ref!(
    /// A violation of a rule of the ledger (`Violation`).
    Violation => "Violation"
);
component_ref!(
    /// The accounting policy of an organization (`Policy`, `api.schema {ref: "schema:Policy"}`):
    /// the core settings and a section per module (`meta.policyOptions`).
    Policy => "Policy"
);

/// A value whose shape the API does not fix: any JSON object. The field that uses it documents
/// what it holds.
pub struct FreeForm;

impl JsonSchema for FreeForm {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "FreeForm".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "object", (Ext::FreeForm.key()): true})
    }
}

/// A LIVR schema: `{field: rules}` (`x-livr` of the params).
pub struct LivrSchema;

impl JsonSchema for LivrSchema {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "LivrSchema".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "object",
            "description": "Схема LIVR: {поле: правила}",
            "additionalProperties": {"type": ["string", "array", "object"]},
        })
    }
}

/// Both schemas at once (`allOf`): a shared component extended by the fields of a method
/// (`catalog.version.get` — a `CatalogItem` with `versionInfo`).
pub struct AllOf<A, B>(std::marker::PhantomData<(A, B)>);

impl<A: JsonSchema, B: JsonSchema> JsonSchema for AllOf<A, B> {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        format!("AllOf_{}_{}", A::schema_name(), B::schema_name()).into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        json_schema!({"allOf": [generator.subschema_for::<A>(), generator.subschema_for::<B>()]})
    }
}

component_ref!(
    /// The settings of a report builder variant (`spec`): what `report.variant.save {spec}` takes
    /// and `reportBuilder.validate {spec}` checks. The component is the builder's type
    /// (`report-builder` registers it); a build without the builder has [`report_spec_stub`].
    ReportSpec => "ReportSpec"
);

/// The `ReportSpec` component of a build without the report builder (the open build): the settings
/// that a build with the builder saved, a map whose keys this build does not know, so none is named
/// here (a hand-written schema with fixed keys would be a type the handler parses). The build reads
/// such a variant and never saves one (`report.variant.save` rejects the kind `BUILDER`,
/// `variants::store::not_a_spec_report`). The type's schema replaces it when the builder is in the
/// build.
pub fn report_spec_stub(_: &crate::App) -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "description": "Налаштування конструктора звітів. У цій збірці конструктора немає: збережений варіант конструктора лише читається, новий не зберігається",
        "additionalProperties": {
            "description": "Налаштування, як його зберегла збірка з конструктором звітів",
        },
    })
}

/// The settings of a saved variant of a report (`spec`): of the report builder (`kind: BUILDER`,
/// [`ReportSpec`]) or the params of a ready report (`kind: PARAMS`).
pub struct VariantSpec;

impl JsonSchema for VariantSpec {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "VariantSpec".into()
    }

    /// `kind: PARAMS`: the type the handler reads
    /// ([`crate::platform::report::variants::ParamsVariantSpec`]).
    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let params =
            generator.subschema_for::<crate::platform::report::variants::ParamsVariantSpec>();
        json_schema!({
            "description": "Налаштування варіанта: для kind BUILDER — налаштування конструктора (ReportSpec), для kind PARAMS — параметри готового звіту",
            "anyOf": [
                {"$ref": "#/components/schemas/ReportSpec"},
                params,
            ],
        })
    }
}

component_ref!(
    /// A report's params as its metadata describes them (`ReportParams`: `report:{code}`).
    ReportParams => "ReportParams"
);

/// A schema written once for the engine's object params: what the object's keys and values are.
/// These params are maps defined by a type's metadata, so the schema says where the keys come from
/// and why it is not an engine type ([`crate::usecase::SchemaByMetadata`]). An object with fixed
/// keys is a type its handler reads (`ChoiceContext`, `DocumentDraft`, `UiPrefValues`:
/// [`crate::usecase::ParsedObject`]).
macro_rules! object_schema {
    ($(#[$doc:meta])* $ty:ident => $name:literal, why: $why:literal, $schema:tt) => {
        $(#[$doc])*
        pub struct $ty;

        impl crate::usecase::SchemaByMetadata for $ty {
            const WHY: &'static str = $why;
        }

        impl JsonSchema for $ty {
            fn inline_schema() -> bool {
                true
            }

            fn schema_name() -> Cow<'static, str> {
                $name.into()
            }

            fn json_schema(_: &mut SchemaGenerator) -> Schema {
                json_schema!($schema)
            }
        }
    };
}

/// A scalar value of a field in a filter or a form.
const SCALAR: [&str; 4] = ["string", "number", "boolean", "null"];

object_schema!(
    /// `where` of `doc.list`: a key of search of the header → its condition.
    KeyConditions => "KeyConditions",
    why: "ключі — коди полів шапки, оголошених ключами пошуку (key у meta.documentTypes), за метаданими виду документа",
    {
        "type": "object",
        "title": "Відбір за ключами пошуку",
        "description": "Код поля шапки, оголошеного ключем пошуку (поле з key: true у meta.documentTypes {code}), або шлях поля табличної частини <таблиця>.<поле> з key: true → умова: eq — дорівнює (null — поле порожнє), in — одне зі значень, notIn — жодне зі значень (порожнє теж), blank: true — поле порожнє, gte — заповнене й не менше (дата, місяць, код), lte — заповнене й не більше. Поле табличної частини — лише eq, in, gte, lte за організацією й видами документів. Поле без key — помилка 1001 «поле не індексоване»",
        "additionalProperties": {
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "eq": {"type": SCALAR},
                "in": {"type": "array", "items": {"type": SCALAR}},
                "notIn": {"type": "array", "items": {"type": SCALAR}},
                "blank": {"type": "boolean", "const": true},
                "gte": {"type": SCALAR},
                "lte": {"type": SCALAR},
            },
            "minProperties": 1,
            "maxProperties": 1,
        },
    }
);

object_schema!(
    /// `dataIn` of `catalog.list`: a field → the values it may have.
    ValuesIn => "ValuesIn",
    why: "ключі — коди полів виду документа чи довідника за його метаданими",
    {
        "type": "object",
        "title": "Поля мають одне зі значень",
        "description": "Код поля data довідника за метаданими його виду → список значень, з яких поле має одне; одне значення — як список з нього",
        "additionalProperties": {"anyOf": [{"type": "array", "items": {"type": SCALAR}}, {"type": SCALAR}]},
    }
);

object_schema!(
    /// The values of a form (`choice.links.calculate {values, previous}`).
    FormValues => "FormValues",
    why: "ключі — коди полів форми за метаданими її виду (довідник чи звіт)",
    {
        "type": "object",
        "title": "Значення полів форми",
        "description": "Код поля форми (data елемента довідника з code і name або параметри звіту) → значення; таблиця — список рядків",
        "additionalProperties": {"description": "значення поля форми: рядок, число, логічне, null; таблиця — список рядків-об'єктів"},
    }
);

object_schema!(
    /// The flags of a profile of an organization (`setup.profileDefault.get {profile}`).
    ProfileFlags => "ProfileFlags",
    why: "ключі — коди позначок профілю, які оголошують модулі",
    {
        "type": "object",
        "title": "Позначки профілю",
        "description": "Код позначки профілю підприємства → так чи ні; решта значень не береться",
        "additionalProperties": {"type": "boolean"},
    }
);

/// The schemas of the shared components that object params point to. They are written by hand
/// because they follow the program's metadata: the handlers read these objects by that metadata.
macro_rules! by_metadata {
    ($($ty:ty => $why:literal;)*) => {
        $(impl crate::usecase::SchemaByMetadata for $ty {
            const WHY: &'static str = $why;
        })*
    };
}

by_metadata! {
    ReportParams => "параметри звіту за його метаданими (report:{code})";
}

impl crate::usecase::SchemaByMetadata for VariantSpec {
    const WHY: &'static str = "за kind: BUILDER — налаштування конструктора (тип ReportSpec, розбирає report-builder), PARAMS — параметри звіту за його метаданими (тип ReportParamsVariantSpec)";
    const READ_BY_TYPE: &'static [rpc_kit::TypedBranch] = &[rpc_kit::TypedBranch::of::<
        crate::platform::report::variants::ParamsVariantSpec,
    >()];
}
