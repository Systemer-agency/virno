//! A param that is an object with a fixed structure: its JSON Schema comes from a Rust type. LIVR
//! describes the fields of a flat input, but an object inside it (the spec of a report, the context
//! of a form, a map of values) it can only call `any_object`: the description would say just «an
//! object», and an agent would learn the rest from the errors.
//!
//! * A service declares the type of every object field of an input once ([`ObjectParam::of`]). The
//!   bound `T: JsonSchema` is the guarantee: a field without a type to describe it does not
//!   compile. The field takes the rule [`OBJECT`] (`"object"`), the input lists its objects
//!   ([`Objects`]), and the description of the method carries them
//!   ([`crate::MethodInfo::objects`]).
//! * [`crate::Inputs::field_schema_in`] renders the rule `object` of a field as a `$ref` to the
//!   component of its type; the type's own definitions come with it
//!   ([`crate::Converted::components`]). A field with `object` and no declared type, or a declared
//!   type without such a field, is [`crate::Converted::undeclared`], a defect of the description
//!   that the service reports.
//! * One source: a type that a param is read by is a [`ParsedObject`]. The input is checked by
//!   deserializing it ([`check_with_objects`]: its errors at their fields, with the other errors of
//!   the input, 1001), and the handler reads the value as that type ([`read_object`]). A
//!   hand-written schema is a [`SchemaByMetadata`] and says why ([`ObjectParam::by_metadata`]): a
//!   map described by the metadata of a kind, a body of `x-bodyRef`, a value kept as it is.

use std::fmt;

use livr::{CompileCtx, Ctx, Outcome, Rule, SchemaError, rule_fn};
use serde_json::{Map, Value};

use crate::field::FieldError;
use crate::rules::{CustomRule, RuleInfo, RuleSchema};

/// An object field `path` of an input (`spec`, or `sheets.columns` for a field of list items) and
/// the type that describes it.
#[derive(Clone, Copy)]
pub struct ObjectParam {
    path: &'static str,
    name: fn() -> String,
    described: fn() -> (Value, Map<String, Value>),
    read: Read,
    texts_off: fn() -> Vec<String>,
    typed: &'static [TypedBranch],
}

/// How the value of an object param is read: by the type its schema comes from, or by the
/// metadata its hand-written schema names.
#[derive(Clone, Copy)]
enum Read {
    /// [`ParsedObject::errors_in`] of the type: the input is checked by it before the handler
    /// runs.
    ByType(fn(&Value, &str, &crate::InputCtx<'_>) -> Vec<FieldError>),
    /// [`SchemaByMetadata::WHY`]: why the schema is written by hand.
    ByMetadata(&'static str),
}

/// A type that an object param is read by (one source): the schema of the param is that of the
/// type, the input is checked by deserializing it ([`ObjectParam::errors_in`], before the handler
/// runs, with every error reported together with the input's others, 1001), and the handler reads
/// the value as the type ([`read_object`]). Add `#[serde(deny_unknown_fields)]` where an unknown
/// key is an error.
pub trait ParsedObject: schemars::JsonSchema + serde::de::DeserializeOwned {
    /// User-facing texts for a value of a wrong format, keyed by the field relative to the type
    /// (`registrationDate`, `opening.quarters[].income`, `[].asset` for a list; `[]` is any item).
    /// A value that the type cannot read there is reported with this text, not with the JSON path
    /// and the deserializer's wording («Некоректна дата реєстрації»). The keys and the values of a
    /// closed set keep the texts of the schema, which name what is allowed.
    const TEXTS: &'static [(&'static str, &'static str)] = &[];

    /// The errors of `value` read as the type at `path`; none if it deserializes. By default these
    /// are the errors that its schema finds at their fields ([`crate::shape::errors_of`]), with the
    /// texts of the type ([`ParsedObject::TEXTS`]). A type with its own reading (the spec of the
    /// report builder) or with rules beyond its shape (the number of recent documents) provides its
    /// own: all errors that a check without the service's data can find, at once.
    fn errors(value: &Value, path: &str) -> Vec<FieldError> {
        crate::shape::with_texts(
            crate::shape::errors_of::<Self>(value, path),
            path,
            Self::TEXTS,
        )
    }

    /// The errors of `value` in the input check of a method (`ctx` gives the service through
    /// [`crate::InputCtx::host`]): those of [`ParsedObject::errors`]. A type whose rules are
    /// declared by the service build (the modules' parts of the wizard draft) adds them here, so
    /// the user gets them with the others.
    fn errors_in(value: &Value, path: &str, _ctx: &crate::InputCtx<'_>) -> Vec<FieldError> {
        Self::errors(value, path)
    }
}

/// An object param with a hand-written schema, because its shape is not a type of the service: a
/// map described by the metadata of a kind (the fields of a document type, the params of a report),
/// a body named by `x-bodyRef`, a value kept as it is. The type says why
/// ([`SchemaByMetadata::WHY`]); the handler reads such a value by the metadata it names.
pub trait SchemaByMetadata: schemars::JsonSchema {
    /// Why the schema is not a type the handler reads (one sentence, for the description).
    const WHY: &'static str;
    /// The branches of the schema's union that are types the handler reads, chosen by another field
    /// of the input (`spec` of a saved variant by its `kind`: `PARAMS` is [`TypedBranch::of`] the
    /// params type of a ready report). The build checks treat their fixed keys as those of a type,
    /// and their texts ([`ParsedObject::TEXTS`]) as the param's own.
    const READ_BY_TYPE: &'static [TypedBranch] = &[];
}

/// A branch of a hand-written schema that is a type the handler reads
/// ([`SchemaByMetadata::READ_BY_TYPE`]): its component is the type's.
#[derive(Clone, Copy)]
pub struct TypedBranch {
    name: fn() -> String,
    texts_off: fn() -> Vec<String>,
}

impl TypedBranch {
    /// The branch is the type `T`, read as it ([`read_object`]).
    pub const fn of<T: ParsedObject>() -> Self {
        TypedBranch {
            name: name_of::<T>,
            texts_off: texts_off_schema_of::<T>,
        }
    }
}

/// The keys of `T`'s [`ParsedObject::TEXTS`] that name no field of its schema
/// ([`crate::shape::texts_off_schema`]): a text under such a key is never shown. Empty for a
/// correct type. The build checks call it for every type that reads an input or a part of the
/// wizard draft.
pub fn texts_off_schema_of<T: ParsedObject>() -> Vec<String> {
    crate::shape::texts_off_schema(&crate::param_schema_of::<T>(), T::TEXTS)
}

/// No texts: a param read by the metadata.
fn no_texts() -> Vec<String> {
    Vec::new()
}

/// Reads the value of an object param at `path` (`choice`) as its type `T`. The errors are those of
/// the input check ([`ParsedObject::errors`]), so a value that passed the check reads successfully.
pub fn read_object<T: ParsedObject>(value: &Value, path: &str) -> Result<T, Vec<FieldError>> {
    serde_json::from_value::<T>(value.clone()).map_err(|e| {
        let errors = T::errors(value, path);
        if errors.is_empty() {
            vec![FieldError::new(
                path,
                format!("Поле «{path}»: {}", crate::shape::serde_error_text(&e)),
            )]
        } else {
            errors
        }
    })
}

impl ObjectParam {
    /// The field `path` is described and read by the type `T` (its schema as the type
    /// deserializes: `#[serde(default)]` fields are not required).
    pub const fn of<T: ParsedObject>(path: &'static str) -> Self {
        ObjectParam {
            path,
            name: name_of::<T>,
            described: field_schema_of::<T>,
            read: Read::ByType(T::errors_in),
            texts_off: texts_off_schema_of::<T>,
            typed: &[],
        }
    }

    /// The field `path` is described by the hand-written schema of `T`, read by the metadata it
    /// names ([`SchemaByMetadata`]).
    pub const fn by_metadata<T: SchemaByMetadata>(path: &'static str) -> Self {
        ObjectParam {
            path,
            name: name_of::<T>,
            described: field_schema_of::<T>,
            read: Read::ByMetadata(T::WHY),
            texts_off: no_texts,
            typed: T::READ_BY_TYPE,
        }
    }

    /// The text keys of the type (and of its branches read by type,
    /// [`SchemaByMetadata::READ_BY_TYPE`]) that name none of its fields ([`texts_off_schema_of`]).
    pub fn texts_off_schema(&self) -> Vec<String> {
        let mut out = (self.texts_off)();
        for b in self.typed {
            out.extend((b.texts_off)());
        }
        out
    }

    /// The component names of those branches of a hand-written schema that are types the handler
    /// reads ([`SchemaByMetadata::READ_BY_TYPE`]).
    pub fn read_by_type(&self) -> Vec<String> {
        self.typed.iter().map(|b| (b.name)()).collect()
    }

    /// The path of the field: names joined by `.`, without the indexes of lists.
    pub fn path(&self) -> &'static str {
        self.path
    }

    /// The name of the type that describes the field.
    pub fn type_name(&self) -> String {
        (self.name)()
    }

    /// Why the schema of the field is written by hand ([`SchemaByMetadata::WHY`]); `None` if the
    /// field is read by its type.
    pub fn by_metadata_because(&self) -> Option<&'static str> {
        match self.read {
            Read::ByType(_) => None,
            Read::ByMetadata(why) => Some(why),
        }
    }

    /// The errors of the field's values in the params of a call, at their addresses
    /// (`sheets[1].columns.x`): those of its type in the input check `ctx`
    /// ([`ParsedObject::errors_in`]). There are none for a field read by metadata, or for a value
    /// that is not an object (the rule `object` reports it).
    pub fn errors_in(&self, params: &Value, ctx: &crate::InputCtx<'_>) -> Vec<FieldError> {
        let Read::ByType(errors) = self.read else {
            return Vec::new();
        };
        let segments: Vec<&str> = self.path.split('.').collect();
        let mut found = Vec::new();
        objects_at(params, &segments, String::new(), &mut found);
        found
            .into_iter()
            .flat_map(|(at, v)| errors(v, &at, ctx))
            .collect()
    }

    /// The field's JSON Schema and the components it needs: a reference to the component of the
    /// type, or the reference that the type itself is (a type that only points to a shared schema,
    /// `#[schemars(with = …)]`, `inline_schema()`).
    pub fn described(&self) -> (Value, Map<String, Value>) {
        (self.described)()
    }
}

impl fmt::Debug for ObjectParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectParam")
            .field("path", &self.path)
            .field("type", &(self.name)())
            .finish()
    }
}

impl PartialEq for ObjectParam {
    /// Equal if the same field is described by the same type (compared by name).
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && (self.name)() == (other.name)()
    }
}

fn name_of<T: schemars::JsonSchema>() -> String {
    T::schema_name().into_owned()
}

/// The schema of a field of type `T` and the components it needs, named as schemars itself names
/// them. The schema is what `subschema_for` returns for a field of `T`: the `$ref` to the component
/// under which schemars files the type (the reference and the component share one name), or, for an
/// inlined type (a marker that only points to a shared schema), its own schema. A root schema would
/// not work: schemars gives a root a title, and draft-07 turns a `$ref` with a sibling into
/// `allOf`, so a marker would look like a separate schema and become a component named after it
/// (`ref:Policy`) that nothing else knows.
#[expect(
    clippy::expect_used,
    reason = "a schema of schemars is a JSON value: its serialization does not fail, and if it ever did, the description of the method is broken and the service must not start with it"
)]
fn field_schema_of<T: schemars::JsonSchema>() -> (Value, Map<String, Value>) {
    let mut settings = schemars::generate::SchemaSettings::draft07().for_deserialize();
    settings.definitions_path = "/components/schemas".into();
    settings.meta_schema = None;
    let mut generator = settings.into_generator();
    let mut schema = generator.subschema_for::<T>();
    for transform in generator.transforms_mut() {
        transform.transform(&mut schema);
    }
    let mut components = generator.take_definitions(true);
    let schema = serde_json::to_value(&schema).expect("a schema of schemars serializes into JSON");
    let is_ref = schema
        .as_object()
        .is_some_and(|m| m.len() == 1 && m.contains_key("$ref"));
    if is_ref {
        return (schema, components);
    }
    // An inlined type with its own schema gets a component named after the type, like any other.
    let name = name_of::<T>();
    components.insert(name.clone(), schema);
    (crate::schema::component(&name), components)
}

/// The schema of `T` written inline, for a part of a schema that is not a separate component
/// (`draft.modules.<module>` of `OrgSetupDraft`: the part is described by the type of its module,
/// not by hand-written JSON). The fields of `T` with shared types (the value types of the kernel,
/// the markers of the engine) stay `$ref`s to their components. A type specific to `T` is inlined
/// too (`#[schemars(inline)]`), or its `$ref` names a component that nothing registers, which
/// `method_answers_point_to_what_they_leave_out` reports.
#[expect(
    clippy::expect_used,
    reason = "a schema of schemars is a JSON value: its serialization does not fail, and if it ever did, the description of the method is broken and the service must not start with it"
)]
pub fn inline_schema_of<T: schemars::JsonSchema>() -> Value {
    let mut settings = schemars::generate::SchemaSettings::draft07().for_deserialize();
    settings.definitions_path = "/components/schemas".into();
    settings.meta_schema = None;
    let mut generator = settings.into_generator();
    let mut schema = T::json_schema(&mut generator);
    for transform in generator.transforms_mut() {
        transform.transform(&mut schema);
    }
    serde_json::to_value(&schema).expect("a schema of schemars serializes into JSON")
}

/// The draft-07 schema of a param type, as the type deserializes, with its definitions under
/// `components.schemas` (the same layout as [`crate::result_schema_of`]).
#[expect(
    clippy::expect_used,
    reason = "a schema of schemars is a JSON value: its serialization does not fail, and if it ever did, the description of the method is broken and the service must not start with it"
)]
pub fn param_schema_of<T: schemars::JsonSchema>() -> Value {
    let mut settings = schemars::generate::SchemaSettings::draft07().for_deserialize();
    settings.definitions_path = "/components/schemas".into();
    settings.meta_schema = None;
    let schema = settings.into_generator().into_root_schema_for::<T>();
    serde_json::to_value(&schema).expect("a schema of schemars serializes into JSON")
}

/// The object fields of an input and their types: [`ObjectParam`] for each. An input with an
/// object field declares it here, or its description names the field as undeclared.
pub trait Objects {
    const OBJECTS: &'static [ObjectParam];
    /// The rules of the fields whose values are the codes of a list (`{"one_of": Enum}`,
    /// [`crate::CodeRule`]): the published schema writes each as `one_of` over its codes.
    const CODES: &'static [crate::CodeRule] = &[];
}

/// The objects that a field path reaches in the params (`sheets.columns`: the `columns` of every
/// item of `sheets`), with their addresses.
fn objects_at<'a>(v: &'a Value, segments: &[&str], at: String, out: &mut Vec<(String, &'a Value)>) {
    let Some((first, rest)) = segments.split_first() else {
        if v.is_object() {
            out.push((at, v));
        }
        return;
    };
    let Some(x) = v.as_object().and_then(|m| m.get(*first)) else {
        return;
    };
    let here = if at.is_empty() {
        (*first).to_string()
    } else {
        format!("{at}.{first}")
    };
    // A list on the path to a deeper field: visit every item.
    if let (Value::Array(items), false) = (x, rest.is_empty()) {
        for (i, item) in items.iter().enumerate() {
            objects_at(item, rest, format!("{here}[{i}]"), out);
        }
    } else {
        objects_at(x, rest, here, out);
    }
}

/// The params of a call as the input `T`, with its object fields read by their types. All field
/// errors are returned at once: those of the LIVR rules ([`crate::Input::check`]) and those of the
/// object types ([`ObjectParam::errors_in`]).
pub fn check_with_objects<T: livr::Schema + Objects>(
    params: Value,
    ctx: &crate::InputCtx<'_>,
) -> Result<T, crate::InputError> {
    let objects: Vec<FieldError> = T::OBJECTS
        .iter()
        .flat_map(|o| o.errors_in(&params, ctx))
        .collect();
    // The messages read the values of `one_of` off the schema as published (`input_schema_of`).
    let checked = <T as livr::Schema>::validate(&params)
        .map_err(|errors| ctx.livr_error(&errors, &crate::input_schema_of::<T>(), &params));
    match checked {
        Ok(input) if objects.is_empty() => Ok(input),
        Ok(_) => Err(crate::InputError::Fields(objects)),
        Err(crate::InputError::Fields(mut fields)) => {
            fields.extend(objects);
            Err(crate::InputError::Fields(fields))
        }
        Err(crate::InputError::NotObject) => Err(crate::InputError::NotObject),
    }
}

/// The LIVR rule of an object field described by its type: a JSON object, as `any_object`; its
/// JSON Schema is the declared type's ([`ObjectParam`]).
pub const OBJECT: CustomRule = CustomRule {
    info: RuleInfo::own(
        "object",
        "Об'єкт тієї будови, яку описує схема поля",
        &["FORMAT_ERROR"],
    ),
    check: |args, ctx| Ok(Box::new(object_rule(args, ctx)?)),
    texts: &[],
    schema: RuleSchema::Object,
};

/// The check of [`OBJECT`] for `livr::schema!` (`#[rule(object = rpc_kit::object_rule, …)]`): an
/// object, or no value; anything else is `FORMAT_ERROR`.
pub fn object_rule(
    _args: &[Value],
    _ctx: &mut CompileCtx<'_>,
) -> Result<impl Rule + use<>, SchemaError> {
    Ok(rule_fn(|v: &Value, _: &Ctx<'_>| match v {
        Value::Null | Value::Object(_) => Outcome::Valid,
        Value::String(s) if s.is_empty() => Outcome::Valid,
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Outcome::code("FORMAT_ERROR")
        }
    }))
}

/// The output type that a service gives the LIVR rule `any_object` in its inputs to forbid the
/// rule: the type has no conversion from LIVR, so a field with `any_object` does not compile. An
/// object field takes the rule `object` and declares the type that describes it ([`ObjectParam`]).
#[derive(Debug)]
pub enum AnyObjectHasNoSchemaUseObjectWithItsType {}

/// The check a service registers for the forbidden `any_object` (never runs: the field does not
/// compile).
pub fn no_bare_object(
    _args: &[Value],
    _ctx: &mut CompileCtx<'_>,
) -> Result<impl Rule + use<>, SchemaError> {
    Ok(rule_fn(|_: &Value, _: &Ctx<'_>| {
        Outcome::code("FORMAT_ERROR")
    }))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use serde_json::json;

    use super::*;

    /// A test spec.
    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[expect(dead_code, reason = "a type of a schema")]
    struct Spec {
        /// The kind.
        kind: Kind,
        #[serde(default)]
        rows: Vec<String>,
    }

    impl ParsedObject for Spec {}

    #[derive(schemars::JsonSchema, serde::Deserialize)]
    #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
    enum Kind {
        Short,
        LongOne,
    }

    #[test]
    fn a_declared_type_is_a_reference_to_its_component() {
        let (schema, comps) = ObjectParam::of::<Spec>("spec").described();
        assert_eq!(schema, json!({"$ref": "#/components/schemas/Spec"}));
        assert_eq!(comps["Spec"]["required"], json!(["kind"]));
        assert_eq!(comps["Kind"]["enum"], json!(["SHORT", "LONG_ONE"]));
        assert!(comps["Spec"].get("title").is_none());
    }

    /// A type that only points to a shared schema (`refs::Policy` of the engine).
    struct Shared;

    impl schemars::JsonSchema for Shared {
        fn inline_schema() -> bool {
            true
        }

        fn schema_name() -> std::borrow::Cow<'static, str> {
            "ref:Policy".into()
        }

        fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
            schemars::json_schema!({"$ref": "#/components/schemas/Policy"})
        }
    }

    impl SchemaByMetadata for Shared {
        const WHY: &'static str = "the policy by the sections of its modules";
    }

    /// The reference itself, not a component named after the marker (`ref:Policy`).
    #[test]
    fn a_type_that_points_to_a_shared_schema_is_that_reference() {
        let (schema, comps) = ObjectParam::by_metadata::<Shared>("policy").described();
        assert_eq!(schema, json!({"$ref": "#/components/schemas/Policy"}));
        assert!(comps.is_empty(), "{comps:?}");
    }

    #[test]
    fn the_rule_takes_an_object_or_nothing() {
        let schema = json!({"spec": "object"});
        let registry = crate::Inputs::new(&[OBJECT]).registry().unwrap();
        let v = livr::Validator::builder(&schema)
            .registry(&registry)
            .build()
            .unwrap();
        assert!(v.validate(&json!({"spec": {"a": 1}})).is_ok());
        assert!(v.validate(&json!({})).is_ok());
        assert!(v.validate(&json!({"spec": [1]})).is_err());
    }

    #[test]
    fn a_field_with_the_rule_object_is_its_declared_type_or_a_defect() {
        const INPUTS: crate::Inputs = crate::Inputs::new(&[OBJECT]);
        let objects = [
            ObjectParam::of::<Spec>("spec"),
            ObjectParam::of::<Spec>("rows.spec"),
        ];
        let c = INPUTS.field_schema_in("spec", &json!(["required", "object"]), &objects);
        assert!(c.required);
        assert_eq!(
            serde_json::Value::Object(c.schema),
            json!({"$ref": "#/components/schemas/Spec"})
        );
        assert!(c.components.contains_key("Kind"));
        assert_eq!(c.described, vec!["spec".to_string()]);
        let rows = json!({"list_of_objects": {"spec": "object", "other": "object"}});
        let c = INPUTS.field_schema_in("rows", &rows, &objects);
        assert_eq!(
            c.schema["items"]["properties"]["spec"]["$ref"],
            "#/components/schemas/Spec"
        );
        assert_eq!(c.schema["items"]["properties"]["other"]["type"], "object");
        assert_eq!(c.described, vec!["rows.spec".to_string()]);
        assert_eq!(c.undeclared, vec!["rows.other".to_string()]);
    }
}
