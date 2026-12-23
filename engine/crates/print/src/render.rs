//! Renders a [`PrintSource`] to PDF, using Typst as a library.
//!
//! A form's virtual file system holds `/main.typ` (the form template), `/lib.typ` (shared blocks,
//! [`LIB_TYP`]), `/data.json` (the form data) and the source's extra files. Fonts are the embedded
//! Liberation Sans faces (`fonts/`, SIL OFL 1.1); system fonts are never used. Fonts, the standard
//! library and `lib.typ` are parsed once per process. The output is deterministic: no timestamps, a
//! stable document identifier, the same bytes for the same source.

use std::sync::LazyLock;

use engine::{Error, PrintSource, Result};
use typst::diag::{FileError, FileResult, Severity, SourceDiagnostic, Warned};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World, WorldExt};
use typst_layout::PagedDocument;

/// The shared Typst library of print forms (`#import "/lib.typ": *`).
pub const LIB_TYP: &str = include_str!("../typ/lib.typ");

/// Name of the embedded font family (`set text(font: …)` in `lib.typ`).
pub const FONT_FAMILY: &str = "Liberation Sans";

const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../fonts/LiberationSans-Regular.ttf"),
    include_bytes!("../fonts/LiberationSans-Bold.ttf"),
    include_bytes!("../fonts/LiberationSans-Italic.ttf"),
    include_bytes!("../fonts/LiberationSans-BoldItalic.ttf"),
];

struct Fonts {
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static FONTS: LazyLock<Fonts> = LazyLock::new(|| {
    let fonts: Vec<Font> = FONT_FILES
        .iter()
        .flat_map(|data| Font::iter(Bytes::new(*data)))
        .collect();
    Fonts {
        book: LazyHash::new(FontBook::from_fonts(&fonts)),
        fonts,
    }
});

static LIBRARY: LazyLock<LazyHash<Library>> = LazyLock::new(|| LazyHash::new(Library::default()));

/// The id of a file of the world; a path Typst does not take as virtual (`..` above the root)
/// is an internal error naming it.
fn file_id(path: &str) -> Result<FileId> {
    let vpath = VirtualPath::new(path).map_err(|e| {
        Error::internal(format!(
            "некоректний шлях файлу друкованої форми {path}: {e:?}"
        ))
    })?;
    Ok(RootedPath::new(VirtualRoot::Project, vpath).intern())
}

/// The id of a constant file of the world: `/main.typ`, `/data.json`, `/lib.typ`.
#[expect(
    clippy::panic,
    reason = "a constant absolute path without `..` is always a virtual path; every render goes through these three"
)]
fn const_file_id(path: &'static str) -> FileId {
    file_id(path).unwrap_or_else(|e| panic!("{e}"))
}

static MAIN_ID: LazyLock<FileId> = LazyLock::new(|| const_file_id("/main.typ"));
static DATA_ID: LazyLock<FileId> = LazyLock::new(|| const_file_id("/data.json"));
static LIB_SOURCE: LazyLock<Source> =
    LazyLock::new(|| Source::new(const_file_id("/lib.typ"), LIB_TYP.to_string()));

/// A rendered PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub pdf: Vec<u8>,
    pub pages: usize,
    /// Typst warnings (missing glyphs, unknown fonts …); empty for a correct template.
    pub warnings: Vec<String>,
}

struct PrintWorld {
    main: Source,
    data: Bytes,
    files: Vec<Source>,
}

impl World for PrintWorld {
    fn library(&self) -> &LazyHash<Library> {
        &LIBRARY
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &FONTS.book
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            return Ok(self.main.clone());
        }
        if id == LIB_SOURCE.id() {
            return Ok(LIB_SOURCE.clone());
        }
        if id == *DATA_ID {
            return Err(FileError::NotSource);
        }
        self.files
            .iter()
            .find(|s| s.id() == id)
            .cloned()
            .ok_or_else(|| not_found(id))
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == *DATA_ID {
            return Ok(self.data.clone());
        }
        self.source(id)
            .map(|s| Bytes::from_string(s.text().to_string()))
    }

    fn font(&self, index: usize) -> Option<Font> {
        FONTS.fonts.get(index).cloned()
    }

    fn today(&self, _offset: Option<Duration>) -> Option<Datetime> {
        // Forms print the dates of their data; the current date would break determinism.
        None
    }
}

fn not_found(id: FileId) -> FileError {
    FileError::NotFound(id.vpath().get_with_slash().into())
}

impl PrintWorld {
    fn describe(&self, diag: &SourceDiagnostic) -> String {
        let place = diag.span.id().and_then(|id| {
            let source = self.source(id).ok()?;
            let range = self.range(diag.span)?;
            let (line, col) = source.lines().byte_to_line_column(range.start)?;
            Some(format!(
                "{}:{}:{}",
                id.vpath().get_with_slash(),
                line + 1,
                col + 1
            ))
        });
        let hints: Vec<String> = diag
            .hints
            .iter()
            .map(|h| format!(" (підказка: {})", h.v))
            .collect();
        match place {
            Some(p) => format!("{p}: {}{}", diag.message, hints.concat()),
            None => format!("{}{}", diag.message, hints.concat()),
        }
    }
}

/// Renders a print source to PDF. Template errors are internal errors (−32603) naming the file,
/// line and column of the template.
pub fn render(source: &PrintSource) -> Result<Rendered> {
    crate::templates::record(source);
    let mut files = Vec::with_capacity(source.files.len());
    for (path, text) in &source.files {
        if !path.starts_with('/') || *path == "/lib.typ" || *path == "/main.typ" {
            return Err(Error::internal(format!(
                "некоректний шлях додаткового файлу друкованої форми: {path}"
            )));
        }
        files.push(Source::new(file_id(path)?, (*text).to_string()));
    }
    let world = PrintWorld {
        main: Source::new(*MAIN_ID, source.template.to_string()),
        data: Bytes::new(serde_json::to_vec(&{
            // The internal mark «(перевірити)» is not printed
            let mut data = source.data.clone();
            crate::marks::strip_unverified(&mut data);
            data
        })?),
        files,
    };
    let Warned { output, warnings } = typst::compile::<PagedDocument>(&world);
    let warnings: Vec<String> = warnings
        .iter()
        .filter(|w| w.severity == Severity::Warning)
        .map(|w| world.describe(w))
        .collect();
    for w in &warnings {
        tracing::warn!(file = %source.file_name, "попередження шаблону друкованої форми: {w}");
    }
    let mut document = output.map_err(|errors| {
        let text: Vec<String> = errors.iter().map(|e| world.describe(e)).collect();
        Error::internal(format!(
            "не вдалося сформувати друковану форму «{}»: {}",
            source.file_name,
            text.join("; ")
        ))
    })?;
    // The browser's PDF viewer shows the PDF title as the tab title. The frame of a form sets it
    // (`set document(title: …)` in `lib.typ`); a template without the frame gets the file name of
    // the form.
    let info = document.info_mut();
    if info.title.as_deref().is_none_or(|t| t.trim().is_empty()) {
        info.title = Some(pdf_title_of_file(&source.file_name).into());
    }
    let options = typst_pdf::PdfOptions {
        ident: Smart::Custom(source.file_name.clone()),
        creator: Smart::Custom(Some("chekchek".to_string())),
        timestamp: None,
        tagged: false,
        ..Default::default()
    };
    let pdf = typst_pdf::pdf(&document, &options).map_err(|errors| {
        let text: Vec<String> = errors.iter().map(|e| world.describe(e)).collect();
        Error::internal(format!(
            "не вдалося записати PDF «{}»: {}",
            source.file_name,
            text.join("; ")
        ))
    })?;
    // Drop memoized results of older compilations: a long-running server renders many forms.
    typst::comemo::evict(10);
    Ok(Rendered {
        pages: document.pages().len(),
        pdf,
        warnings,
    })
}

/// `Видаткова накладна РН-000012 від 15.03.2026.pdf` → `Видаткова накладна РН-000012 від
/// 15.03.2026`: the title of a PDF whose template sets none.
fn pdf_title_of_file(file_name: &str) -> String {
    let name = file_name.trim();
    let stem = name
        .len()
        .checked_sub(4)
        .and_then(|i| name.split_at_checked(i))
        .filter(|(_, ext)| ext.eq_ignore_ascii_case(".pdf"))
        // saturate: a file name without the .pdf extension is used as the title unchanged
        .map_or(name, |(stem, _)| stem);
    stem.trim().to_string()
}
