//! The surface of `module-sdk` is data (a WASM requirement): every type that a module and the host
//! exchange is `Serialize + DeserializeOwned + JsonSchema`, so a host behind a serialization
//! boundary serves the same contract. A new public type of `src/` without its line here fails the
//! test: it is either data (a line in `surface()`) or one of the few kinds of types that are not
//! ([`NOT_DATA`], each with the reason).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

use std::collections::BTreeSet;

use module_sdk::{code, decl, error, host, query, registrar, report, version};
use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The short name of a type of data of the surface: only a type that is data compiles here.
fn data<T: Serialize + DeserializeOwned + JsonSchema>() -> String {
    let full = std::any::type_name::<T>();
    full.rsplit("::").next().unwrap_or(full).to_string()
}

/// Every data type of the surface, grouped by module.
fn surface() -> Vec<String> {
    vec![
        // code
        data::<code::ModuleCode>(),
        data::<code::ObjectCode>(),
        data::<code::MethodName>(),
        data::<code::FieldCode>(),
        data::<code::HelpSlug>(),
        // decl
        data::<decl::AnalyticValues>(),
        data::<decl::Place>(),
        data::<decl::AnalyticTypeDecl>(),
        data::<decl::EnumValue>(),
        data::<decl::FieldKind>(),
        data::<decl::FieldDecl>(),
        data::<decl::CatalogDecl>(),
        data::<decl::RegisterDecl>(),
        data::<decl::ReportDecl>(),
        data::<decl::MethodDecl>(),
        data::<decl::SectionDecl>(),
        data::<decl::HelpPage>(),
        // error
        data::<error::SdkErrorKind>(),
        data::<error::FieldError>(),
        data::<error::SdkError>(),
        // host
        data::<host::CatalogList>(),
        data::<host::ById>(),
        data::<host::RateOnDate>(),
        data::<host::RegisterRead>(),
        data::<host::RegisterWrite>(),
        data::<host::DraftDocument>(),
        data::<host::SaveItem>(),
        data::<host::ReadCall>(),
        data::<host::CommandCall>(),
        // query
        data::<query::Relation>(),
        data::<query::Side>(),
        data::<query::Target>(),
        data::<query::Op>(),
        data::<query::Filter>(),
        data::<query::Group>(),
        data::<query::Measure>(),
        data::<query::LedgerQuery>(),
        data::<query::LedgerRows>(),
        // registrar
        data::<registrar::ModuleManifest>(),
        data::<registrar::ModuleMetadata>(),
        // report
        data::<report::ColumnKind>(),
        data::<report::ReportColumn>(),
        data::<report::RowStyle>(),
        data::<report::ReportLine>(),
        data::<report::ReportTable>(),
        // version
        data::<version::SdkVersion>(),
        data::<version::SdkRequirement>(),
    ]
}

/// The public types of `src/` that are not data, and why.
const NOT_DATA: &[(&str, &str)] = &[
    (
        "ExtensionRegistrar",
        "the registrar is the code of the host the module calls, never sent: what it collects is \
         `ModuleMetadata`, which is data",
    ),
    (
        "Declarations",
        "the declarations with their handlers (code): their data part is `ModuleMetadata`",
    ),
    (
        "Handled",
        "a declaration with its handler (code); the declaration alone is data",
    ),
    (
        "CodeError",
        "the error of a parser of a code, returned inside the module that parses: a code that \
         crosses a boundary is the text of a valid code",
    ),
    (
        "RequirementError",
        "the error of the parser of a requirement, evaluated by the compiler of the module \
         (`sdk_requirement!`) or by the host on assembly: it never crosses a boundary",
    ),
];

/// The names of `pub struct` and `pub enum` declared in the files of `src/` (the types of the code
/// macro `code_type!` are counted apart: [`CODE_TYPES`]).
fn declared() -> BTreeSet<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = BTreeSet::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        for line in text.lines() {
            let line = line.trim_start();
            let rest = line
                .strip_prefix("pub struct ")
                .or_else(|| line.strip_prefix("pub enum "));
            if let Some(rest) = rest {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
                    .collect();
                if !name.starts_with('$') {
                    out.insert(name);
                }
            }
        }
    }
    out
}

/// The types `code_type!` makes, and how many times `src/code.rs` invokes it.
const CODE_TYPES: &[&str] = &[
    "ModuleCode",
    "ObjectCode",
    "MethodName",
    "FieldCode",
    "HelpSlug",
];

#[test]
fn every_type_of_the_surface_is_data() {
    let surface: BTreeSet<String> = surface().into_iter().collect();
    let excluded: BTreeSet<String> = NOT_DATA.iter().map(|(n, _)| n.to_string()).collect();
    for name in declared() {
        assert!(
            surface.contains(&name) || excluded.contains(&name),
            "the public type `{name}` of module-sdk is neither in the list of data of this test \
             nor among the types that are not data (with the reason): a type of the surface is \
             Serialize + Deserialize + JsonSchema"
        );
    }
    for name in &excluded {
        assert!(
            !surface.contains(name),
            "`{name}` is data and is excluded at once"
        );
    }
    let code = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/code.rs"),
    )
    .unwrap();
    let invocations = code
        .lines()
        .filter(|l| l.trim_start().starts_with("code_type!("))
        .count();
    assert_eq!(
        invocations,
        CODE_TYPES.len(),
        "a new code type of `code_type!` needs its line in the list of data"
    );
    for name in CODE_TYPES {
        assert!(surface.contains(*name), "{name}");
    }
}

/// The data reads back from its JSON: a declaration of a module crosses a boundary as is.
#[test]
fn a_declaration_reads_back_from_its_json() {
    let d = decl::RegisterDecl {
        code: "projects.rate".parse().unwrap(),
        label: "Ставки".to_string(),
        periodic: true,
        dimensions: vec![decl::FieldDecl {
            code: "employee".parse().unwrap(),
            label: "Працівник".to_string(),
            kind: decl::FieldKind::Ref {
                catalog: "employee".to_string(),
            },
            required: true,
        }],
        resources: vec![decl::FieldDecl {
            code: "hourlyRate".parse().unwrap(),
            label: "Ставка за годину".to_string(),
            kind: decl::FieldKind::Amount,
            required: true,
        }],
    };
    let wire = serde_json::to_value(&d).unwrap();
    assert_eq!(
        serde_json::from_value::<decl::RegisterDecl>(wire).unwrap(),
        d
    );
    let schema = schemars::schema_for!(registrar::ModuleMetadata);
    assert!(serde_json::to_value(&schema).unwrap().is_object());
}
