//! `localtax.luxuryCar.import {year, file, replace?}`: imports the Ministry of Economy's list of
//! passenger cars for a tax year (пп. 267.2.1 ПКУ: the Ministry publishes it on its site by 1
//! February) into the catalog `localtax.luxury_car_entry`.
//!
//! The file is a CSV (UTF-8, the separator `;` or `,`, a header row) with the columns «марка»,
//! «модель», «рік випуску», «об'єм циліндрів двигуна» and «тип пального», found by their headers.
//! Rows without a brand or a model are skipped, with the reason.

use crate::model::catalogs::LuxuryEntry;

/// The params of a notice about a line of the file (numbered from 1); the answer reads them back.
#[derive(Serialize, serde::Deserialize)]
struct LineOfFile {
    line: usize,
}
use base64::Engine as _;
use engine::access::CatAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, Messages};
use schemars::JsonSchema;
use serde::Serialize;

use crate::model::catalogs::LUXURY_ENTRY;
use engine::typed::TypedRow;

use crate::model::catalogs::luxury_car_entry::{LuxuryEntryData, LuxuryFuel};

engine::input! {
    #[derive(Debug)]
    pub struct LuxuryImportInput {
        year: ["required", "positive_integer"],
        file: ["required", "string"],
        fileName: "string",
        replace: [{"default": false}, "boolean"],
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LuxuryImportSkipped")]
pub struct Skipped {
    pub line: usize,
    pub reason: String,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LuxuryImportResult")]
pub struct ImportResult {
    pub added: usize,
    pub removed: usize,
    pub skipped: Vec<Skipped>,
}

engine::receipt! {
    /// What `localtax.luxuryCar.import` wrote: the counts and the skipped lines with their reasons,
    /// which the response cannot read again after the commit (`params.line` is the line of the
    /// file).
    pub struct Imported {
        pub added: usize,
        pub removed: usize,
        pub skipped: Messages,
    }
}

impl Imported {
    /// The response: [`ImportResult`].
    fn result(&self) -> Result<ImportResult> {
        Ok(ImportResult {
            added: self.added,
            removed: self.removed,
            skipped: self
                .skipped
                .iter()
                .map(|n| {
                    let LineOfFile { line } = n.params_as()?;
                    Ok(Skipped {
                        line,
                        reason: n.message.clone(),
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
}

pub struct LuxuryCarImport;

/// The fuel of a text of the list (`бензин`, `дизель`, `електро`, `гібрид` …).
fn fuel_of(text: &str) -> Option<LuxuryFuel> {
    let t = text.to_lowercase();
    let has = |s: &str| t.contains(s);
    let petrol = has("бенз");
    let diesel = has("диз");
    let electric = has("елек") || has("гібр");
    let gas = has("газ");
    Some(match (petrol, diesel, electric, gas) {
        (true, _, true, _) => LuxuryFuel::PetrolElectric,
        (_, true, true, _) => LuxuryFuel::DieselElectric,
        (true, _, _, true) => LuxuryFuel::PetrolGas,
        (_, true, _, true) => LuxuryFuel::DieselGas,
        (true, ..) => LuxuryFuel::Petrol,
        (_, true, ..) => LuxuryFuel::Diesel,
        (_, _, true, _) => LuxuryFuel::Electric,
        (_, _, _, true) => LuxuryFuel::Gas,
        (false, false, false, false) => return None,
    })
}

fn split(line: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c == sep && !quoted => out.push(std::mem::take(&mut cur).trim().to_string()),
            c => cur.push(c),
        }
    }
    out.push(cur.trim().to_string());
    out
}

impl Command for LuxuryCarImport {
    const NAME: &'static str = "localtax.luxuryCar.import";
    /// The method creates entries of the Мінекономіки car list, so it needs `CREATE` of the
    /// catalog.
    const ACCESS: Access = Access::cat::<LuxuryEntry>(CatAction::Create);
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Імпорту переліку легкових автомобілів з файлу на екрані ще немає (обмеження довідки «Місцеві податки»): записи додають у довіднику по одному; файл — через API",
    );
    const DESCRIPTION: &'static str = "Імпорт переліку легкових автомобілів на податковий рік (CSV) у довідник «Перелік автомобілів (транспортний податок)»";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("year", "Податковий рік"),
        ("file", "Файл переліку"),
        ("fileName", "Ім'я файлу"),
        ("replace", "Замінити перелік року"),
    ];
    /// The group «Імпорт» comes from the verb. The import fills a catalog, so its effect is data
    /// (as in `hr.profession.import`), not the ledger as for the other imports.
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = LuxuryImportInput;
    type Output = Imported;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<ImportResult>()
    }

    fn respond(&self, done: &Imported, _ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(done.result()?)?)
    }

    fn execute(&self, input: LuxuryImportInput, ctx: &mut WriteCtx<'_>) -> Result<Imported> {
        let year = super::year(input.year)?;
        let list_year = year;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(input.file.trim())
            .map_err(|_| Error::field("file", "Файл має бути переданий у base64"))?;
        let text = String::from_utf8(bytes).map_err(|_| {
            Error::field(
                "file",
                "Файл переліку має бути CSV у кодуванні UTF-8 (збережіть таблицю як «CSV UTF-8»)",
            )
        })?;
        let text = text.trim_start_matches('\u{feff}');
        engine::platform::text_list::check_length("file", text)?;
        let mut lines = text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty());
        let Some((_, header)) = lines.next() else {
            return Err(Error::field("file", "Файл порожній"));
        };
        let sep = if header.matches(';').count() >= header.matches(',').count() {
            ';'
        } else {
            ','
        };
        let head: Vec<String> = split(header, sep)
            .iter()
            .map(|h| h.to_lowercase())
            .collect();
        let col = |names: &[&str]| {
            head.iter()
                .position(|h| names.iter().any(|n| h.contains(n)))
        };
        let (Some(brand), Some(model)) = (col(&["марка"]), col(&["модель"])) else {
            return Err(Error::field(
                "file",
                "У першому рядку файлу немає колонок «Марка» і «Модель»",
            ));
        };
        let made = col(&["рік"]);
        // term-exception: apostrof-typohrafskyi: the headings of the ministry's file, as typed there
        let cc = col(&["об'єм", "об’єм", "обєм", "куб"]);
        let fuel = col(&["пальн"]);
        let source = format!(
            "{} (імпорт {})",
            input
                .file_name
                .clone()
                .unwrap_or_else(|| "перелік Мінекономіки".into()),
            kernel::format_date_ua(ctx.today())
        );
        let mut removed = 0;
        if input.replace {
            let existing = ctx.read().catalog_items(LUXURY_ENTRY, None)?;
            for e in existing {
                if e.data.read(LuxuryEntryData::F.year)? == Some(year) {
                    ctx.mark_catalog_deleted(LUXURY_ENTRY, &e.id, true)?;
                    removed += 1;
                }
            }
        }
        let mut added = 0;
        let mut skipped = Vec::new();
        for (i, line) in lines {
            let cells = split(line, sep);
            // saturate: a column the file does not have is blank
            let get = |c: Option<usize>| c.and_then(|c| cells.get(c)).cloned().unwrap_or_default();
            let (b, m) = (get(Some(brand)), get(Some(model)));
            if b.is_empty() || m.is_empty() {
                skipped.push(
                    FieldError::new("file", "немає марки або моделі")
                        .with_params(&LineOfFile { line: i + 1 })?,
                );
                continue;
            }
            // saturate: a cell that is not a number is none: the line is reported as not read
            let num = |s: String| s.replace([' ', '\u{a0}'], "").parse::<i64>().ok();
            let entry = LuxuryEntryData {
                year: list_year,
                brand: b.clone(),
                model: m.clone(),
                manufacture_year: num(get(made)),
                engine_cc: num(get(cc)),
                fuel: fuel_of(&get(fuel)),
                origin: Some(source.clone()),
            };
            // The keys in the order the import wrote them before the structures.
            let f = LuxuryEntryData::F;
            let mut data = Row::new();
            data.write(f.year, entry.year);
            data.write(f.brand, entry.brand.clone());
            data.write(f.model, entry.model.clone());
            data.write_opt(f.origin, entry.origin.clone());
            data.write_opt(f.manufacture_year, entry.manufacture_year);
            data.write_opt(f.engine_cc, entry.engine_cc);
            data.write_opt(f.fuel, entry.fuel);
            ctx.create_catalog_item(LUXURY_ENTRY, "", &format!("{b} {m}"), Value::Object(data))?;
            added += 1;
        }
        Ok(Imported {
            added,
            removed,
            skipped: Messages::new(skipped),
        })
    }
}
