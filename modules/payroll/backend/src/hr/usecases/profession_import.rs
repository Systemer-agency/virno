//! `hr.profession.import {file, edition, linkPositions?}`: imports the Класифікатор професій ДК
//! 003:2010 from the accountant's CSV file (`code;name`, UTF-8 or windows-1251, base64). Lines with
//! an invalid code are returned in `errors` and the rest are imported; positions with the same
//! classifier code get the profession.

use engine::access::CatAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, Messages};

use crate::hr::model::catalogs::profession::{ImportError, ImportResult, decode, import};

/// The params of a notice about a line of the file; the answer reads them back.
#[derive(serde::Serialize, serde::Deserialize)]
struct LineOfFile {
    line: u32,
}

engine::input! {
    #[derive(Debug)]
    pub struct ProfessionsImportInput {
        file: ["required", "string"],
        edition: ["required", "string"],
        linkPositions: "boolean",
    }
}

engine::receipt! {
    /// What `hr.profession.import` wrote: the counts, and the rejected lines with their reasons,
    /// which the response cannot read again after the commit (`params.line` is the line of the
    /// file).
    pub struct Imported {
        pub created: u32,
        pub updated: u32,
        pub skipped: u32,
        pub errors: Messages,
        pub linked_positions: u32,
    }
}

impl Imported {
    /// Builds the receipt of the import `r`.
    fn of(r: ImportResult) -> Result<Imported> {
        Ok(Imported {
            created: r.created,
            updated: r.updated,
            skipped: r.skipped,
            errors: Messages::new(
                r.errors
                    .into_iter()
                    .map(|e| {
                        Ok(FieldError::new("file", e.message)
                            .with_params(&LineOfFile { line: e.line })?)
                    })
                    .collect::<Result<_>>()?,
            ),
            linked_positions: r.linked_positions,
        })
    }

    /// The [`ImportResult`] that the method returns.
    fn result(&self) -> Result<ImportResult> {
        Ok(ImportResult {
            created: self.created,
            updated: self.updated,
            skipped: self.skipped,
            errors: self
                .errors
                .iter()
                .map(|n| {
                    let LineOfFile { line } = n.params_as()?;
                    Ok(ImportError {
                        line,
                        message: n.message.clone(),
                    })
                })
                .collect::<Result<_>>()?,
            linked_positions: self.linked_positions,
        })
    }
}

pub struct ProfessionImport;

impl Command for ProfessionImport {
    const NAME: &'static str = "hr.profession.import";
    /// The import creates the cards of «Класифікатор професій».
    const ACCESS: Access =
        Access::cat::<crate::hr::model::catalogs::profession::Profession>(CatAction::Create);
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Імпорту класифікатора професій з файлу на екрані ще немає (обмеження довідки «Кадри»): професії додають у довіднику по одній; файл — через API",
    );
    const DESCRIPTION: &'static str = "Імпорт класифікатора професій ДК 003:2010 з файлу CSV (колонки «код;назва», UTF-8 або windows-1251, base64)";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("file", "Файл"),
        ("edition", "Редакція класифікатора"),
        ("linkPositions", "Зв'язати посади"),
    ];
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Import);
    /// The classifier is a catalog (and the links of the positions to it): data, not the books.
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = ProfessionsImportInput;
    type Output = Imported;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<ImportResult>()
    }

    fn respond(&self, done: &Imported, _ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(done.result()?)?)
    }

    fn execute(&self, input: ProfessionsImportInput, ctx: &mut WriteCtx<'_>) -> Result<Imported> {
        let text = decode(&input.file)?;
        import(
            ctx,
            &text,
            input.edition.trim(),
            input.link_positions.is_none_or(|b| b),
        )
        .and_then(Imported::of)
    }
}
