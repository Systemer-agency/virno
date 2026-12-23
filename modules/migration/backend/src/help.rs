//! The «Структура файлів» section of the help page `engine/docs/help/25-migration.md` lists the
//! sheets, their columns and which of them are required, the value formats, the other headers the
//! program recognizes, an example row and where the table is in BAS / 1С. It is generated from
//! `dict/columns.yaml` and `dict/values.yaml`, the same data that recognition reads, so the page
//! never lags behind the code. On the page it sits between [`BEGIN`] and [`END`]; the test of this
//! module fails when it differs, and `MIGRATION_DOC_UPDATE=1` rewrites it:
//!
//! ```sh
//! MIGRATION_DOC_UPDATE=1 cargo test -p mod-migration help::
//! ```

use indexmap::IndexMap;

use crate::dict::{FieldDef, KindDef, dict};

/// The first line of the generated section.
pub const BEGIN: &str = "<!-- generated:migration-files begin — не редагуйте вручну: розділ згенеровано з modules/migration/backend/src/dict/columns.yaml і values.yaml; оновити: MIGRATION_DOC_UPDATE=1 cargo test -p mod-migration help:: -->";
/// The last line of the generated section.
pub const END: &str = "<!-- generated:migration-files end -->";

/// The formats of `columns.yaml` (`format:`) and how a value is written.
const FORMATS: &[(&str, &str, &str)] = &[
    (
        "text",
        "текст",
        "будь-який текст; пробіли на краях відкидаються",
    ),
    (
        "code",
        "код",
        "лише цифри, краще як текст: нулі на початку зберігаються. Числову клітинку Excel, що їх утратила (00123456 → 123456), програма доповнює нулями до 8 цифр (ЄДРПОУ) або 10 (РНОКПП); пробіли всередині відкидаються",
    ),
    (
        "date",
        "дата",
        "ДД.ММ.РРРР (як у BAS, також «01.03.2025 0:00:00»), ДД.ММ.РР, РРРР-ММ-ДД або дата Excel",
    ),
    (
        "amount",
        "сума",
        "до 2 знаків після коми; кома або крапка; пробіли між тисячами допускаються (1 500,00); мінус — від'ємна сума",
    ),
    (
        "qty",
        "кількість",
        "до 3 знаків після коми; кома або крапка",
    ),
    ("integer", "ціле число", "без знаків після коми"),
    ("number", "число", "кома або крапка (наприклад, 0,5 ставки)"),
    ("bool", "так / ні", ""),
    (
        "iban",
        "IBAN",
        "UA + 27 знаків, пробіли всередині допускаються; нерезидента — IBAN його країни (15–34 знаки). Контрольна сума перевіряється (mod 97)",
    ),
    (
        "account",
        "рахунок",
        "код рахунку або субрахунку BAS, 2–6 цифр; назва після коду допускається («92 Адміністративні витрати»)",
    ),
    (
        "currency",
        "валюта",
        "літерний (USD) або цифровий (840) код ISO 4217 чи назва валюти; гривня — порожньо, «грн» або «UAH»",
    ),
    (
        "unit",
        "одиниця",
        "назва одиниці (шт, кг, л, послуга) або код КСПОВО; невідома одиниця створюється",
    ),
    (
        "values",
        "перелік",
        "одне зі значень у колонці «Примітка»; регістр літер не важливий",
    ),
];

/// The section «Структура файлів» (without the markers).
pub fn files_structure() -> String {
    let d = dict();
    let values = values_file();
    let mut out = String::new();
    out.push_str("### Формати значень {#files-formats}\n\n");
    out.push_str("| Формат | Як записувати |\n|---|---|\n");
    for (code, name, how) in FORMATS {
        let how = if *code == "bool" {
            format!(
                "«Так» або «Ні»; також {}",
                quoted(
                    values
                        .get("booleans")
                        .map(|g| {
                            g.values()
                                .flat_map(|v| v.iter().skip(1).take(4).cloned())
                                .collect::<Vec<_>>()
                        })
                        // saturate: a field without values lists none
                        .unwrap_or_default()
                        .iter()
                        .map(String::as_str)
                )
            )
        } else {
            (*how).to_string()
        };
        out.push_str(&format!("| {name} | {} |\n", cell(&how)));
    }
    for (code, kind) in &d.kinds {
        out.push('\n');
        out.push_str(&kind_section(code, kind, &values));
    }
    out
}

fn kind_section(code: &str, kind: &KindDef, values: &Values) -> String {
    let mut out = format!("### {} {{#files-{code}}}\n\n", kind.label);
    if let Some(e) = &kind.export {
        out.push_str(&format!("**Де взяти в BAS / 1С.** {e}.\n\n"));
    }
    let required: Vec<String> = kind
        .required
        .iter()
        .map(|r| {
            r.split('|')
                .map(|f| format!("«{}»", header_of(kind, f)))
                .collect::<Vec<_>>()
                .join(" або ")
        })
        .collect();
    out.push_str(&format!(
        "**Обов'язкові колонки:** {}. Аркуш розпізнається за заголовками колонок (рядок заголовків — один з перших 30 рядків); порядок колонок і зайві колонки не важливі.\n\n",
        required.join(", ")
    ));
    out.push_str(
        "| Колонка | Обов'язкова | Формат | Також розпізнається | Примітка |\n|---|---|---|---|---|\n",
    );
    for (field, def) in &kind.fields {
        let needed = kind
            .required
            .iter()
            .any(|r| r.split('|').any(|f| f == field));
        // saturate: a field without its format is text
        let format = def.format.as_deref().unwrap_or("text");
        let (format_name, allowed) = match format.strip_prefix("values:") {
            Some(dict_name) => ("перелік", allowed_values(values, dict_name)),
            None => (
                FORMATS
                    .iter()
                    .find(|(c, _, _)| *c == format)
                    .map(|(_, n, _)| *n)
                    // saturate: a format outside the list shows as text
                    .unwrap_or("текст"),
                None,
            ),
        };
        let note = [def.note.clone(), allowed.map(|a| format!("значення: {a}"))]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("; ");
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            cell(&first_header(def)),
            if needed { "так" } else { "" },
            format_name,
            cell(
                &def.headers
                    .iter()
                    .skip(1)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            cell(&note),
        ));
    }
    if !kind.example.is_empty() {
        out.push_str("\nПриклад рядка:\n\n");
        let headers: Vec<String> = kind
            .example
            .keys()
            .map(|f| cell(&header_of(kind, f)))
            .collect();
        out.push_str(&format!("| {} |\n", headers.join(" | ")));
        out.push_str(&format!("|{}\n", "---|".repeat(headers.len())));
        let row: Vec<String> = kind.example.values().map(|v| cell(v)).collect();
        out.push_str(&format!("| {} |\n", row.join(" | ")));
    }
    out
}

/// The note on a header cell of the template (`migration.template.get`): whether the column is
/// required, the format and the note of `columns.yaml`, the same as in the row of the help page.
pub fn field_hint(kind: &KindDef, field: &str) -> String {
    let Some(def) = kind.fields.get(field) else {
        return String::new();
    };
    let needed = kind
        .required
        .iter()
        .any(|r| r.split('|').any(|f| f == field));
    // saturate: a field without its format is text
    let format = def.format.as_deref().unwrap_or("text");
    let values = values_file();
    let (name, how) = match format.strip_prefix("values:") {
        // saturate: a dictionary without values lists none
        Some(d) => ("перелік", allowed_values(&values, d).unwrap_or_default()),
        None => FORMATS
            .iter()
            .find(|(c, _, _)| *c == format)
            .map(|(_, n, h)| (*n, (*h).to_string()))
            // saturate: a format outside the list shows as text
            .unwrap_or(("текст", String::new())),
    };
    let mut parts = vec![if needed {
        "Обов'язкова.".to_string()
    } else {
        "Необов'язкова.".to_string()
    }];
    parts.push(if how.is_empty() {
        format!("Формат: {name}.")
    } else {
        format!("Формат: {name} — {how}.")
    });
    if let Some(n) = &def.note {
        parts.push(format!("{}.", capitalize(n)));
    }
    parts.join(" ")
}

fn first_header(def: &FieldDef) -> String {
    def.headers
        .first()
        .cloned()
        .unwrap_or_else(|| def.label.clone())
}

fn header_of(kind: &KindDef, field: &str) -> String {
    kind.fields
        .get(field)
        .map(first_header)
        .unwrap_or_else(|| field.to_string())
}

/// `values.yaml` as written: dictionary → code → values.
type Values = IndexMap<String, IndexMap<String, Vec<String>>>;

fn values_file() -> Values {
    let raw: IndexMap<String, serde_yaml::Value> =
        // saturate: the dictionary is embedded at build time and parsed by the help tests; a blank
        // one lists nothing
        serde_yaml::from_str(include_str!("dict/values.yaml")).unwrap_or_default();
    raw.into_iter()
        .filter_map(|(k, v)| {
            let groups: IndexMap<String, Vec<String>> = serde_yaml::from_value(v).ok()?;
            Some((k, groups))
        })
        .collect()
}

/// The first value of each code of a dictionary: «Юридична особа», «Фізична особа».
fn allowed_values(values: &Values, dict_name: &str) -> Option<String> {
    let groups = values.get(dict_name)?;
    // «з комісіонером» (→ «Інше» with a warning) and the methods of МНМА without a
    // counterpart are known values, not choices
    let shown: Vec<String> = groups
        .iter()
        .filter(|(code, _)| !matches!(code.as_str(), "commission" | "unsupported"))
        .filter_map(|(_, v)| v.first())
        .map(|v| capitalize(v))
        .collect();
    Some(quoted(shown.iter().map(String::as_str)))
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

fn quoted<'a>(values: impl Iterator<Item = &'a str>) -> String {
    values
        .map(|v| format!("«{v}»"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// A table cell: no pipes, no line breaks.
fn cell(s: &str) -> String {
    s.replace('|', "/").replace('\n', " ")
}

/// The page with the generated section replaced; `None` if the page has no markers.
pub fn replace_section(page: &str) -> Option<String> {
    let (before, rest) = page.split_once(BEGIN)?;
    let (_, after) = rest.split_once(END)?;
    Some(format!(
        "{before}{BEGIN}\n\n{}\n{END}{after}",
        files_structure()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page_path() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../engine/docs/help/25-migration.md")
    }

    /// The help page shows the structure of the files the recognition reads.
    #[test]
    fn the_help_page_is_fresh() {
        let path = page_path();
        let page = std::fs::read_to_string(&path).expect("engine/docs/help/25-migration.md");
        let fresh = replace_section(&page).expect("the page has the markers of the section");
        if std::env::var_os("MIGRATION_DOC_UPDATE").is_some() {
            std::fs::write(&path, &fresh).expect("write the help page");
            return;
        }
        assert!(
            page == fresh,
            "the section «Структура файлів» of engine/docs/help/25-migration.md is stale: run MIGRATION_DOC_UPDATE=1 cargo test -p mod-migration help::"
        );
    }

    #[test]
    fn every_field_has_a_known_format() {
        let values = values_file();
        for (kind, def) in &dict().kinds {
            for (field, f) in &def.fields {
                let format = f.format.as_deref().unwrap_or("text");
                match format.strip_prefix("values:") {
                    Some(name) => assert!(
                        values.contains_key(name),
                        "{kind}.{field}: no dictionary «{name}» in values.yaml"
                    ),
                    None => assert!(
                        FORMATS.iter().any(|(c, _, _)| *c == format),
                        "{kind}.{field}: unknown format «{format}»"
                    ),
                }
            }
            for f in def.example.keys() {
                assert!(def.fields.contains_key(f), "{kind}: example of «{f}»");
            }
        }
    }

    /// The example rows are real rows: recognition reads them as the same kind.
    #[test]
    fn the_examples_are_recognized() {
        for (kind, def) in &dict().kinds {
            if def.example.is_empty() {
                continue;
            }
            let headers: Vec<String> = def.example.keys().map(|f| header_of(def, f)).collect();
            let row: Vec<String> = def.example.values().cloned().collect();
            let csv = format!("{}\n{}\n", headers.join(";"), row.join(";"));
            let wb = crate::read::read_file("t.csv", csv.as_bytes()).unwrap();
            let s = crate::sheet::recognize(0, "t.csv", 0, &wb.sheets[0], None);
            assert_eq!(
                s.kind.map(|k| k.code()),
                Some(kind.as_str()),
                "{kind}: {:?}",
                s.errors
            );
            assert!(s.errors.is_empty(), "{kind}: {:?}", s.errors);
            assert_eq!(s.rows.len().max(s.balances.len()), 1, "{kind}");
        }
    }
}
