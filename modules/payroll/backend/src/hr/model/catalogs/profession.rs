//! Catalog `hr.profession` («Класифікатор професій ДК 003:2010») and its CSV import.
//!
//! One classifier code covers several professional names (ДК 003:2010, розділ 1: код — клас
//! професій, назва — професійна назва роботи), so the code is the field `kpCode`, the pair (code,
//! name) is unique, and the item code belongs to the engine. The full classifier is not shipped:
//! the accountant imports the official text (`hr.profession.import`, columns `code;name`, UTF-8 or
//! windows-1251). Positions with the same classifier code get the profession.

use base64::Engine as _;
use engine::prelude::*;
use engine::typed::{CardDraft, CatalogFields, CatalogInvariants, TypedRow};
use schemars::JsonSchema;

use crate::hr::model::catalogs::position::{POSITION, PositionProfession, classifier_code};

pub const PROFESSION: &str = "hr.profession";
engine::catalog_kind!(
    /// «Професія».
    pub Profession = PROFESSION
);
engine::typed_catalog!(Profession => ProfessionData);

/// The card of a profession (`profession.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct ProfessionData {
    #[field(
        label = "Код КП",
        semantic(FieldSemantic::Code),
        summary,
        hint = "Код за Класифікатором професій ДК 003:2010, наприклад 3433 або 1210.1"
    )]
    pub kp_code: String,
    #[field(label = "Редакція класифікатора", hint = "Наприклад: «Зміна № 17»")]
    pub edition: Option<String>,
}

/// The classifier code of a profession card (empty if blank).
fn kp_code_of(data: &Row) -> Result<String> {
    data.read_or_default(ProfessionData::F.kp_code)
}

/// The edition of a profession card (empty if blank).
fn edition_of(data: &Row) -> Result<String> {
    data.read_or_default(ProfessionData::F.edition)
}

/// `^\d{4}(\.\d{1,2})?$`: `3433`, `1210.1`.
pub fn is_kp_code(s: &str) -> bool {
    let (head, tail) = match s.split_once('.') {
        Some((h, t)) => (h, Some(t)),
        None => (s, None),
    };
    head.len() == 4
        && head.chars().all(|c| c.is_ascii_digit())
        && tail.is_none_or(|t| (1..=2).contains(&t.len()) && t.chars().all(|c| c.is_ascii_digit()))
}

/// Catalog type `hr.profession`.
pub struct ProfessionCatalog;

impl CatalogType for ProfessionCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of(PROFESSION, "Професія", "Класифікатор професій")
            .search_by(&["code", "name", ProfessionData::F.kp_code.name()])
            .data_of::<ProfessionData>()
    }

    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let code = kp_code_of(&item.data)?.trim().to_string();
        item.data.write(ProfessionData::F.kp_code, code);
        item.name = item.name.split_whitespace().collect::<Vec<_>>().join(" ");
        Ok(())
    }
}

/// A profession by code and name (case-insensitive name).
pub fn find(ctx: &dyn PostingReads, code: &str, name: &str) -> Result<Option<CatalogItem>> {
    let key = name.to_lowercase();
    for i in ctx.catalog_items(PROFESSION, None)? {
        if kp_code_of(&i.data)? == code && i.name.to_lowercase() == key {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// Result of an import.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrProfessionImport")]
pub struct ImportResult {
    pub created: u32,
    pub updated: u32,
    pub skipped: u32,
    pub errors: Vec<ImportError>,
    pub linked_positions: u32,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, JsonSchema)]
#[schemars(rename = "HrProfessionImportError")]
pub struct ImportError {
    pub line: u32,
    pub message: String,
}

/// Decodes the file: base64, then UTF-8 (with or without BOM), else windows-1251.
pub fn decode(file: &str) -> Result<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(file.trim())
        .map_err(|_| Error::field("file", "Файл має бути закодований у base64"))?;
    // saturate: text without a BOM or a separator is read as it is
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    Ok(match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::WINDOWS_1251.decode(bytes).0.into_owned(),
    })
}

/// Imports `code;name` lines (`,` or a tab also works as the separator). A line with an invalid
/// code goes to `errors`, the other lines are imported, and a header line (`code;name`,
/// `код;назва`) is skipped. Apart from `catalog.save`, this is the only place that writes the
/// classifier (audit: the method is a `Command`, so the dispatcher records its operation).
pub fn import(
    ctx: &mut WriteCtx<'_>,
    text: &str,
    edition: &str,
    link_positions: bool,
) -> Result<ImportResult> {
    engine::platform::text_list::check_length("file", text)?;
    let mut out = ImportResult::default();
    for (line, raw) in (1_u32..).zip(text.lines()) {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let sep = [';', '\t', ',']
            .into_iter()
            .find(|c| raw.contains(*c))
            // saturate: text without a BOM or a separator is read as it is
            .unwrap_or(';');
        let (code, name) = match raw.split_once(sep) {
            Some((c, n)) => (c.trim().trim_matches('"'), n.trim().trim_matches('"')),
            None => (raw, ""),
        };
        if line == 1 && matches!(code.to_lowercase().as_str(), "code" | "код" | "код кп") {
            continue;
        }
        if !is_kp_code(code) {
            out.errors.push(ImportError {
                line,
                message: format!(
                    "Рядок {line}: код «{code}» не відповідає формату ДК 003:2010 (3433, 1210.1)"
                ),
            });
            continue;
        }
        if name.is_empty() {
            out.errors.push(ImportError {
                line,
                message: format!("Рядок {line}: не заповнено назву професії"),
            });
            continue;
        }
        match find(&ctx.read(), code, name)? {
            Some(item) if edition_of(&item.data)? == edition => out.skipped += 1,
            Some(mut item) => {
                item.data
                    .write(ProfessionData::F.edition, edition.to_string());
                ctx.save_catalog_item(
                    PROFESSION,
                    CatalogItemInput {
                        id: Some(item.id),
                        data: Some(std::mem::take(&mut item.data)),
                        ..Default::default()
                    },
                )?;
                out.updated += 1;
            }
            None => {
                let f = ProfessionData::F;
                let data = crate::hr::model::stored(&[
                    (f.kp_code.name(), json!(code)),
                    (f.edition.name(), json!(edition)),
                ]);
                ctx.create_catalog_item(PROFESSION, "", name, data)?;
                out.created += 1;
            }
        }
    }
    if link_positions {
        out.linked_positions = link(ctx)?;
    }
    Ok(out)
}

/// Gives a profession to each position without one whose classifier code has exactly one profession
/// (or one with the same name).
fn link(ctx: &mut WriteCtx<'_>) -> Result<u32> {
    let professions = ctx.catalog_items(PROFESSION, None)?;
    let mut n = 0;
    for mut pos in ctx.catalog_items(POSITION, None)? {
        let f = PositionProfession::F;
        if !pos.data.blank_at(f.profession) {
            continue;
        }
        let code = classifier_code(&pos.data)?;
        let mut same: Vec<&CatalogItem> = Vec::new();
        for p in &professions {
            if kp_code_of(&p.data)? == code {
                same.push(p);
            }
        }
        let pick = same
            .iter()
            .find(|p| p.name.to_lowercase() == pos.name.to_lowercase())
            .or_else(|| (same.len() == 1).then(|| &same[0]))
            .map(|p| p.id);
        let Some(pid) = pick else { continue };
        pos.data
            .write(f.profession, engine::typed::Ref::<Profession>::new(pid));
        ctx.save_catalog_item(
            POSITION,
            CatalogItemInput {
                id: Some(pos.id),
                data: Some(std::mem::take(&mut pos.data)),
                ..Default::default()
            },
        )?;
        n += 1;
    }
    Ok(n)
}

/// The invariants of a profession (`engine::typed::CatalogInvariants`): the code of ДК
/// 003:2010 and one profession per code and name. The first error refuses the card.
impl CatalogInvariants for Profession {
    type Reading = CardDraft<Profession>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let item = &card.item;
        // The code as `before_save` normalized it (a blank one is the empty text, which is not a
        // classifier code).
        let code = kp_code_of(&item.data)?;
        if !is_kp_code(&code) {
            return Err(Error::field(
                format!("data.{}", ProfessionData::F.kp_code.name()),
                format!(
                    "Код «{code}» не відповідає формату ДК 003:2010: чотири цифри і, можливо, крапка з однією-двома цифрами (3433, 1210.1)"
                ),
            ));
        }
        if let Some(other) = find(ctx, &code, &item.name)?
            && other.id != item.id
        {
            return Err(Error::field(
                "name",
                format!(
                    "Професія «{}» з кодом {code} уже є в класифікаторі",
                    item.name
                ),
            ));
        }
        Ok(())
    }
}

/// Registers the catalog.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(ProfessionCatalog)
        .place("hr", 40)
        .typed::<Profession>()
        .invariants();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        for ok in ["3433", "1210.1", "1475.42"] {
            assert!(is_kp_code(ok), "{ok}");
        }
        for bad in ["34А3", "343", "1210.", "1210.123", "12101"] {
            assert!(!is_kp_code(bad), "{bad}");
        }
    }
}
