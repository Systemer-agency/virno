//! `rpc-kit`: the use-case engine shared by chekchek and the services that run next to it.
//!
//! The kit holds what any service with use cases needs and nothing about accounting: no `kernel`,
//! `store` or `engine`, no I/O. Its modules cover the input and its schema, the envelope and errors
//! on the wire, the method description, the registry, the proof of access, the minimal OpenRPC
//! document and the steps of a call.
//!
//! **Description, registry and proof.** A service is a [`Host`]: it defines what it adds to a
//! description (`Ext`), its handler, who calls (`Actor`) and the key its access check issues for
//! one call (`Key`). It describes a method through the contract [`Described`], which has no default
//! values, so a forgotten constant does not compile; the single builder [`info`] turns that into a
//! [`MethodInfo`]. A [`Method`] is a description with its handler hidden, and a [`Registry`] holds
//! the methods in order, each name unique and well formed ([`name_problem`]). The handler can only
//! be reached through the proof [`Granted`], which is made only from the service's key and carries
//! the method, the actor and the checked params. The service creates keys in a leaf module of its
//! access layer, after its checks. One proof allows one call ([`Granted::run`]: the handler with
//! the params of the proof, [`Call`]). The context inside that call carries [`Inside`], the marker
//! a service requires wherever its own code calls a method. [`openrpc::document`] renders a
//! registry as a minimal OpenRPC document.
//!
//! **Repeated calls.** [`call`] holds the `requestId` of a call as a value ([`call::RequestId`]),
//! the fingerprint of its params ([`call::Fingerprint`]) and the pure decision about a repeat
//! ([`call::repeat`], [`call::kept`]): the same call gets the first answer, a different call with
//! the same `requestId` is rejected, and an answer containing a secret is never kept. The service
//! reads and writes the kept rows itself.
//!
//! **Input.** A service declares its input language once, as a constant [`Inputs`]: its own LIVR
//! rules ([`CustomRule`]: the check, the texts of its codes, its JSON Schema), the texts it refines
//! ([`Refine`]) and the common labels of its parameter names. With it the kit
//!
//! * checks the params of a call ([`Input`], [`check`], [`InputCtx`]): they must be an object of
//!   named fields, else [`InputError::NotObject`]; then all field errors come together
//!   ([`InputError::Fields`]). Each [`FieldError`] is in Ukrainian and names the field by its
//!   label, with the row for a list. In strict mode ([`check_strict`]) a top-level key that is not
//!   a field of a typed input is also an error ([`unknown_fields`], [`UNKNOWN_FIELD`]); LIVR alone
//!   drops it silently;
//! * builds validators for schemas created at run time ([`Inputs::registry`]);
//! * renders the rules as JSON Schema draft-07 ([`Inputs::field_schema`],
//!   [`Inputs::params_schema`]) and describes them for clients ([`Inputs::described`],
//!   [`Inputs::rule_names`]);
//! * types the outputs of the service's own rules in `livr::schema!` ([`Valid`]).
//!
//! ```
//! use rpc_kit::{CodeText, CustomRule, InputCtx, InputError, Inputs, RuleInfo, RuleSchema};
//! use serde_json::json;
//!
//! fn even(_: &[livr::Value], _: &mut livr::CompileCtx<'_>)
//!     -> Result<impl livr::Rule + use<>, livr::SchemaError> {
//!     Ok(livr::rule_fn(|v: &livr::Value, _: &livr::Ctx<'_>| match v.as_u64() {
//!         Some(n) if n % 2 == 1 => livr::Outcome::code("NOT_EVEN"),
//!         _ => livr::Outcome::Valid,
//!     }))
//! }
//!
//! const INPUTS: Inputs = Inputs::new(&[CustomRule {
//!     info: RuleInfo::own("even", "Парне ціле число", &["NOT_EVEN"]),
//!     check: |args, ctx| Ok(Box::new(even(args, ctx)?)),
//!     texts: &[&CodeText { code: "NOT_EVEN", text: |p| format!("непарне число {}", p.value_text()) }],
//!     schema: RuleSchema::Component("Even", || json!({"type": "string", "pattern": "^[0-9]*[02468]$"})),
//! }]);
//!
//! livr::schema! {
//!     #[rule(even = even, output = i64)]
//!     pub struct Page { size: ["required", "even"] }
//! }
//!
//! let ctx = InputCtx::new(&INPUTS, &[("size", "Розмір сторінки")]);
//! let Err(InputError::Fields(errors)) = rpc_kit::check::<Page>(json!({"size": 3}), &ctx) else {
//!     unreachable!()
//! };
//! assert_eq!(errors[0].message, "Поле «Розмір сторінки»: непарне число 3");
//! assert_eq!(
//!     INPUTS.field_schema(&json!(["required", "even"])).schema["$ref"],
//!     "#/components/schemas/Even"
//! );
//! ```
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]
// Every dependency of the crate is used.
#![warn(unused_crate_dependencies)]

pub mod call;
mod codes;
mod describe;
mod envelope;
mod error;
pub mod extensions;
mod field;
mod input;
mod messages;
mod method;
mod object;
pub mod openrpc;
mod registry;
mod rules;
mod schema;
pub mod shape;
mod strict;
#[cfg(test)]
mod testing;
mod valid;

pub use codes::{CodeRule, input_schema_of, with_codes};
pub use describe::{Audience, Paging, Stability, Workflow};
pub use envelope::{Id, Invalid, Item, Message, Request, answer, failure, success};
pub use error::{Code, Owner, ToWire, WireError, owner_of};
pub use field::{BUSINESS_RULE, FieldError, field_pointer, field_segments};
pub use input::{
    Input, InputCtx, InputError, NoInput, UNKNOWN_FIELD, check, check_strict, object_params,
    schema_of, unknown_fields,
};
pub use messages::{FieldHint, FieldLabel, LivrCode, Problem, Seg, path_text, translate_with};
pub use method::{
    Call, Checked, Declared, DeclaredError, Described, Granted, Host, Inside, Method, MethodInfo,
    info,
};
pub use object::{
    AnyObjectHasNoSchemaUseObjectWithItsType, OBJECT, ObjectParam, Objects, ParsedObject,
    SchemaByMetadata, TypedBranch, check_with_objects, inline_schema_of, no_bare_object,
    object_rule, param_schema_of, read_object, texts_off_schema_of,
};
pub use registry::{Finding, Registry, Rejected, first_bad_name, name_problem};
pub use rules::{
    Check, CodeText, CustomRule, Inputs, LIVR_25_MARKER, LIVR_25_RULES, LIVR_STANDARD_RULES,
    LIVR_VERSION, Refine, RuleInfo, RuleSchema, Text,
};
pub use schema::{Converted, Mapping, component, finalize, result_schema_of};
pub use strict::{UnknownKey, unknown_keys, unknown_keys_with};
pub use valid::Valid;

/// The LIVR library that the signatures of the kit are built on ([`Check`], the errors of
/// [`InputCtx::livr_error`]): a service that refers to it through the kit gets the same version.
pub use livr;
/// The JSON Schema library of [`result_schema_of`] (`T: schemars::JsonSchema`). A service refers to
/// it through the kit (`rpc_kit::schemars::JsonSchema`, `#[schemars(crate = "rpc_kit::schemars")]`
/// on a derive), so its trait is the kit's, whatever versions the service lists.
pub use schemars;
