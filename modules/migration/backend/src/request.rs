//! A request of a run: the decoded files, the accountant's choices (sheets, account map) and
//! the options.

use base64::Engine as _;
use chrono::NaiveDate;
use engine::prelude::*;
use sha2::{Digest, Sha256};

use crate::read::limits;
use crate::sheet::SheetOverride;

/// The update policy of existing catalog items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, engine::CodeEnum)]
pub enum Policy {
    #[default]
    #[value(code = "FILL_EMPTY")]
    FillEmpty,
    #[value(code = "OVERWRITE")]
    Overwrite,
    #[value(code = "NEVER")]
    Never,
}

#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub update: Policy,
    pub create_missing: bool,
    pub replace_balances: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            update: Policy::FillEmpty,
            create_missing: true,
            replace_balances: false,
        }
    }
}

/// The accountant's mapping of an account of the file (rule 1).
#[derive(Debug, Clone)]
pub struct AccountMapping {
    pub from: String,
    pub to: Option<String>,
    pub skip: bool,
    /// `{tax: "pdfo"}`
    pub sub: SubcontoMapping,
}

/// A decoded file.
#[derive(Debug, Clone)]
pub struct InputFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl InputFile {
    pub fn sha256(&self) -> String {
        hex::encode(Sha256::digest(&self.bytes))
    }
}

#[derive(Debug, Clone)]
pub struct Request {
    pub org: Id,
    pub date: Option<NaiveDate>,
    pub files: Vec<InputFile>,
    pub sheets: Vec<SheetOverride>,
    pub accounts: Vec<AccountMapping>,
    pub options: Options,
    /// A preview: nothing is kept, ids of created objects are not shown.
    pub preview: bool,
}

impl Request {
    pub fn sheet_override(&self, file: usize, sheet: usize) -> Option<&SheetOverride> {
        self.sheets
            .iter()
            .find(|s| s.file == file && s.sheet == sheet)
    }
}

/// The content that [`Files`] gives an empty file (LIVR `required` refuses an empty string, but an
/// empty file is still a file: it gets its own error `empty_file`).
pub const EMPTY_CONTENT: &str = "data:,";

/// The input `T` with `files[].content` allowed to be empty: an absent content is still a
/// missing field (1001), an empty one is the empty file.
#[derive(Debug)]
pub struct Files<T>(pub T);

impl<T: livr::Schema + engine::usecase::Objects> Validate for Files<T> {
    fn validate(mut data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        if let Some(files) = data.get_mut("files").and_then(Value::as_array_mut) {
            for f in files {
                if let Some(c) = f.get_mut("content")
                    && c.as_str().is_some_and(|s| s.is_empty())
                {
                    *c = json!(EMPTY_CONTENT);
                }
            }
        }
        <T as Validate>::validate(data, ctx).map(Files)
    }

    fn schema() -> Value {
        <T as Validate>::schema()
    }

    fn objects() -> &'static [engine::usecase::ObjectParam] {
        <T as Validate>::objects()
    }
}

/// Decodes the base64 contents and checks the limits: all problems of the fields are
/// returned together (1001).
pub fn decode_files(files: &[(String, String)]) -> Result<Vec<InputFile>> {
    let mut errors = Vec::new();
    if files.len() > limits::MAX_FILES {
        errors.push(FieldError::new(
            "files",
            format!(
                "Поле «Файли»: не більше {} файлів за один раз",
                limits::MAX_FILES
            ),
        ));
    }
    let mut out = Vec::new();
    let mut total = 0usize;
    for (i, (name, content)) in files.iter().enumerate() {
        let clean: String = content.chars().filter(|c| !c.is_whitespace()).collect();
        if clean == EMPTY_CONTENT {
            out.push(InputFile {
                name: name.clone(),
                bytes: Vec::new(),
            });
            continue;
        }
        match base64::engine::general_purpose::STANDARD.decode(clean.as_bytes()) {
            Ok(bytes) => {
                total += bytes.len();
                out.push(InputFile {
                    name: name.clone(),
                    bytes,
                });
            }
            Err(_) => errors.push(FieldError::new(
                format!("files[{i}].content"),
                format!(
                    "Файли, рядок {}: поле «Вміст файлу»: некоректний base64",
                    i + 1
                ),
            )),
        }
    }
    if total > limits::MAX_TOTAL_BYTES {
        errors.push(FieldError::new(
            "files",
            "Поле «Файли»: разом файли більші за 20 МБ — перенесіть їх частинами",
        ));
    }
    Error::check(errors)?;
    Ok(out)
}

/// The JSON Schema of `sheets[].columns`: a field of the sheet → its column.
pub struct ColumnMap;

impl engine::usecase::SchemaByMetadata for ColumnMap {
    const WHY: &'static str = "ключі — поля аркуша за видом аркуша (migration.analyze)";
}

impl schemars::JsonSchema for ColumnMap {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "MigrationColumns".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "object",
            "title": "Колонки аркуша",
            "description": "Поле аркуша (migration.analyze дає поля виду аркуша) → заголовок колонки текстом або номер колонки з 1",
            "additionalProperties": {"anyOf": [{"type": "string"}, {"type": "integer", "minimum": 1}]},
        })
    }
}

/// The analytics of a mapped account, `accounts[].sub` (one source: the schema of the
/// param, the check of the input and the reading of the run are this type).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    rename = "MigrationSubconto",
    title = "Аналітика рахунку",
    description = "Аналітика, яку перенесення задає рахунку"
)]
pub struct SubcontoMapping {
    /// Код податку (довідник «Податки»), наприклад pdfo
    #[serde(default)]
    pub tax: Option<String>,
}

impl engine::usecase::ParsedObject for SubcontoMapping {}
