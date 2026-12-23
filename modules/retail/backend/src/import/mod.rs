//! Exchange with the external systems a shop works with. There is one importer so far, for the
//! Z-reports exported by a PRRO service ([`z_reports`]): the method `retail.zReport.import` and the
//! processor «Імпорт Z-звітів ПРРО».
//!
//! It is not in `setup/`: that folder holds what the module creates once in a database (the seeder,
//! the step of the wizard), while the import is a daily operation of the accountant. It is not in
//! the folder of the Z-report either: the importer is an adapter of an external format (parsing,
//! recognition of the goods, idempotency by the fiscal numbers) that creates documents through the
//! public document API. The document type does not depend on it, and importers for other PRRO
//! services will sit next to it.

pub mod z_reports;

pub use z_reports::{
    CreatedZReport, FileTotals, ImportResult, Imported, Skipped, SkippedZReport, ZReportFigures,
    ZReportsImported, import_z_reports,
};
