//! `module.toml` is the manifest of a module: what the tools read without building it. It is one
//! file in the module folder, `ce/modules/<code>/module.toml`; the crate of the module is in
//! `ce/modules/<code>/backend`:
//!
//! ```toml
//! code = "production"          # the code of the module, the name of its folder
//! name = "Виробництво"         # its name for the accountant
//! tier = "ledger"              # "ledger" (posts to the books) or "extension" (reads them)
//! type = "ProductionModule"    # the struct of the crate root that is the module
//! order = 120                  # ledger: its place in the editions, the order of every registry
//! requires = ["inventory"]     # the modules it cannot work without
//! # sdk = "1.x"                # the version of the contract module-sdk (required for an extension)
//! # example = true             # a template or a sample: checked, never composed into an edition
//!
//! [[client]]                   # its client modules, in their order
//! file = "../../engine/app/lib/features/production/production_module.dart"
//! name = "productionModule"
//! ```
//!
//! A path is relative to the module folder. Every problem of a file is reported at once; an unknown
//! key is a problem, so a mistyped key is not read as its default.

use std::path::{Path, PathBuf};

use toml::{Table, Value};

/// The keys of the file.
const KEYS: &[&str] = &[
    "code", "name", "tier", "type", "order", "requires", "sdk", "example", "client",
];
/// The keys of a `[[client]]` entry.
const CLIENT_KEYS: &[&str] = &["file", "name"];
/// The crate folder of a module, inside the module folder.
pub const BACKEND: &str = "backend";
/// The longest code of a module (the rule of `module_sdk::code::ModuleCode`).
const CODE_MAX: usize = 32;

/// What a module may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Posts to the books: written on the API of the engine (later `module-sdk-ledger`).
    Ledger,
    /// Reads the books, keeps its own data and posts nothing; written on `module-sdk`.
    Extension,
}

impl Tier {
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Ledger => "ledger",
            Tier::Extension => "extension",
        }
    }

    pub fn parse(text: &str) -> Option<Tier> {
        match text {
            "ledger" => Some(Tier::Ledger),
            "extension" => Some(Tier::Extension),
            _ => None,
        }
    }
}

/// A client module of a module: the Dart file that declares it and the name of its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Client {
    /// As written in the manifest.
    pub file: String,
    /// `file` from the folder of the module.
    pub path: PathBuf,
    /// The top-level value of the file (`productionModule`).
    pub name: String,
}

/// A manifest that reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    /// The folder of the module.
    pub dir: PathBuf,
    pub code: String,
    pub name: String,
    pub tier: Tier,
    /// The struct in the crate root that implements the module.
    pub type_name: String,
    pub order: Option<i64>,
    pub requires: Vec<String>,
    pub sdk: Option<String>,
    pub example: bool,
    pub client: Vec<Client>,
}

impl Manifest {
    /// The folder of its crate.
    pub fn backend(&self) -> PathBuf {
        self.dir.join(BACKEND)
    }
}

/// Whether `text` is a code of a module: `[a-z][a-z0-9_]*`, no `__`, no `_` at the end, at most
/// [`CODE_MAX`] characters (the rule of `module_sdk::code::ModuleCode`).
pub fn is_code(text: &str) -> bool {
    text.len() <= CODE_MAX
        && text.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !text.contains("__")
        && !text.ends_with('_')
}

/// Whether `text` is a Rust type name: `[A-Z][A-Za-z0-9]*`.
fn is_type_name(text: &str) -> bool {
    text.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && text.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Whether `text` is a Dart identifier of a value: `[a-z][A-Za-z0-9]*`.
fn is_dart_name(text: &str) -> bool {
    text.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && text.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Whether `text` is a requirement of the contract: `<major>.x` or `<major>.<minor>`.
fn is_sdk_requirement(text: &str) -> bool {
    let Some((major, minor)) = text.split_once('.') else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    digits(major) && (minor == "x" || digits(minor))
}

fn string(table: &Table, key: &str, problems: &mut Vec<String>) -> Option<String> {
    match table.get(key) {
        None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(other) => {
            problems.push(format!("`{key}` is a {}, not a string", other.type_str()));
            None
        }
    }
}

/// Parses the text of `dir/module.toml` into the manifest, or returns every problem of the file.
pub fn parse(text: &str, dir: &Path) -> Result<Manifest, Vec<String>> {
    let table: Table = text
        .parse()
        .map_err(|e: toml::de::Error| vec![format!("not TOML: {}", e.message())])?;
    let mut problems = Vec::new();
    for key in table.keys() {
        if !KEYS.contains(&key.as_str()) {
            problems.push(format!("unknown key `{key}` (known: {})", KEYS.join(", ")));
        }
    }
    let folder = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let code = string(&table, "code", &mut problems);
    match &code {
        None => problems.push("no `code`".to_string()),
        Some(c) if !is_code(c) => problems.push(format!(
            "`code = \"{c}\"`: a code is snake_case in Latin letters, at most {CODE_MAX} characters"
        )),
        Some(c) if *c != folder => problems.push(format!(
            "`code = \"{c}\"` in the folder `{folder}`: the folder of a module is its code"
        )),
        Some(_) => {}
    }
    let name = string(&table, "name", &mut problems);
    if name.as_deref().is_none_or(|n| n.trim().is_empty()) {
        problems.push("no `name`: the name of the module for the accountant".to_string());
    }
    let tier = match string(&table, "tier", &mut problems).as_deref() {
        None => {
            problems.push("no `tier` (\"ledger\" or \"extension\")".to_string());
            None
        }
        Some(t) => {
            let tier = Tier::parse(t);
            if tier.is_none() {
                problems.push(format!(
                    "`tier = \"{t}\"`: known are \"ledger\" and \"extension\""
                ));
            }
            tier
        }
    };
    let type_name = string(&table, "type", &mut problems);
    match &type_name {
        None => problems.push(
            "no `type`: the struct of the crate root that is the module (`TradeModule`)"
                .to_string(),
        ),
        Some(t) if !is_type_name(t) => {
            problems.push(format!("`type = \"{t}\"`: the name of a Rust type"));
        }
        Some(_) => {}
    }
    let order = match table.get("order") {
        None => None,
        Some(Value::Integer(n)) if *n >= 0 => Some(*n),
        Some(other) => {
            problems.push(format!("`order` is {other:?}: a whole number, 0 or more"));
            None
        }
    };
    match (tier, table.contains_key("order")) {
        (Some(Tier::Ledger), false) => problems.push(
            "no `order`: a ledger module has its place in the editions (the order of every \
             registry of the application)"
                .to_string(),
        ),
        (Some(Tier::Extension), true) => problems.push(
            "`order` in an extension: an extension registers after every ledger module".to_string(),
        ),
        _ => {}
    }
    let mut requires = Vec::new();
    match table.get("requires") {
        None => {}
        Some(Value::Array(items)) => {
            for item in items {
                match item.as_str() {
                    Some(r) if is_code(r) => requires.push(r.to_string()),
                    _ => problems.push(format!("`requires`: {item:?} is not a code of a module")),
                }
            }
        }
        Some(other) => problems.push(format!(
            "`requires` is a {}, not an array of codes",
            other.type_str()
        )),
    }
    let sdk = string(&table, "sdk", &mut problems);
    match (tier, &sdk) {
        (Some(Tier::Extension), None) => problems.push(
            "no `sdk`: an extension names the version of module-sdk it is written on (\"1.x\")"
                .to_string(),
        ),
        (_, Some(s)) if !is_sdk_requirement(s) => problems.push(format!(
            "`sdk = \"{s}\"`: a version is \"<major>.x\" or \"<major>.<minor>\""
        )),
        _ => {}
    }
    let example = match table.get("example") {
        None => false,
        Some(Value::Boolean(b)) => *b,
        Some(other) => {
            problems.push(format!(
                "`example` is a {}: true or false",
                other.type_str()
            ));
            false
        }
    };
    let mut client = Vec::new();
    match table.get("client") {
        None => {}
        Some(Value::Array(entries)) => {
            for (i, entry) in entries.iter().enumerate() {
                let Value::Table(entry) = entry else {
                    problems.push(format!("`client[{i}]` is not a table (`[[client]]`)"));
                    continue;
                };
                for key in entry.keys() {
                    if !CLIENT_KEYS.contains(&key.as_str()) {
                        problems.push(format!(
                            "`client[{i}]`: unknown key `{key}` (known: {})",
                            CLIENT_KEYS.join(", ")
                        ));
                    }
                }
                let file = string(entry, "file", &mut problems);
                let value = string(entry, "name", &mut problems);
                match (file, value) {
                    (Some(file), Some(value)) if is_dart_name(&value) => client.push(Client {
                        path: dir.join(&file),
                        file,
                        name: value,
                    }),
                    (Some(_), Some(value)) => problems.push(format!(
                        "`client[{i}].name = \"{value}\"`: the name of a Dart value (`tradeModule`)"
                    )),
                    _ => problems.push(format!(
                        "`client[{i}]`: a client module has `file` and `name`"
                    )),
                }
            }
        }
        Some(other) => problems.push(format!(
            "`client` is a {}, not an array of tables (`[[client]]`)",
            other.type_str()
        )),
    }
    let (Some(code), Some(name), Some(tier), Some(type_name)) = (code, name, tier, type_name)
    else {
        return Err(problems);
    };
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(Manifest {
        dir: dir.to_path_buf(),
        code,
        name,
        tier,
        type_name,
        order,
        requires,
        sdk,
        example,
        client,
    })
}
