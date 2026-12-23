//! Periodic information register `cash.bank_payment_export` «Вивантаження платежів у клієнт-банк»:
//! a record per export of a payment instruction («Списання з банківського рахунку») into a file for
//! the client-bank (`cash.bankPayments.export`), written on the day of the export, when the
//! exported payments are marked. It changes nothing in the books: a repeated export warns that the
//! document was exported already, and the journal shows the state «Вивантажено в клієнт-банк»
//! (`DocumentType::business_state` of the type).

use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldEnum, InfoRecordValue, RegisterRecord};

/// The format of the client-bank file.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExportFormat {
    #[value(code = "ONE_C", label = "«1С — Клієнт банку» (1CClientBankExchange)")]
    OneC,
    #[value(code = "CSV", label = "CSV за шаблоном банку")]
    Csv,
}

/// An export of a payment instruction: the document is the dimension, the period — the day of
/// the export.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "cash.bank_payment_export",
    label = "Вивантаження платежів у клієнт-банк",
    info, overlap = exclusive, class = closing_input,
    org_scoped,
    slice_key(&["doc"])
)]
pub struct ExportRecord {
    #[dim(label = "Документ")]
    pub doc: AnyDocRef,
    #[value(label = "Формат файла")]
    pub format: Option<ExportFormat>,
}

/// Register code.
pub const EXPORT_REGISTER: &str = ExportRecord::CODE;

pub fn def() -> InfoRegisterDef {
    ExportRecord::info_def()
}

/// The day and format of the last export of the document `doc`; `None` if it has never been
/// exported.
pub fn last_export(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    doc: AnyDocRef,
) -> Result<Option<(Date, Option<ExportFormat>)>> {
    let id = doc.id().to_string();
    let Some(r) = ctx.info_history(EXPORT_REGISTER, Some(org), &[&id])?.pop() else {
        return Ok(None);
    };
    let rec = ExportRecord::from_record(&r)?;
    Ok(Some((r.period, rec.format)))
}
