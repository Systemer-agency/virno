//! «Заява зі скаргою (Д6)» as a structure: the header [`ComplaintHeader`] and the Д6 table
//! [`ComplaintTables`]. The form metadata is generated from them.

use engine::kinds::Counterparty;
use engine::links::Mentions;
use engine::meta::{PartyMeta, PartyRole};
use engine::prelude::*;
use engine::typed::{AnyDoc, DocFields, DocTables, FieldEnum, Link, Ref};

engine::document_kind!(
    /// «Заява зі скаргою на продавця / покупця (Д6)» (`vat.complaint`). Posting makes no movements;
    /// the return for the month of its date includes it as annex Д6.
    pub Complaint = "vat.complaint"
);
engine::typed_document!(Complaint => header = ComplaintHeader, tables = ComplaintTables);

/// The kind of the document a row complains about (графа 2 of Д6).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComplaintKind {
    #[value(code = "TAX_INVOICE", label = "Податкова накладна")]
    TaxInvoice,
    #[value(code = "ADJUSTMENT", label = "Розрахунок коригування")]
    Adjustment,
}

/// A Д6 row's party: the seller (supplier) for a tax invoice complained about, the buyer for an
/// adjustment (п. 201.10 ПКУ: the buyer complains about the seller who did not register a tax
/// invoice, the seller about the buyer who did not register a decreasing adjustment).
fn complaint_party(f: FieldMeta) -> FieldMeta {
    f.party(
        PartyMeta::by_row_field(ComplaintRow::F.kind.name())
            .on(ComplaintKind::TaxInvoice.code(), PartyRole::SUPPLIER)
            .on(ComplaintKind::Adjustment.code(), PartyRole::BUYER)
            .settles(),
    )
}

/// The header of the application.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ComplaintHeader {
    #[field(label = "Копії документів, аркушів")]
    pub sheets: Option<i64>,
}

/// A row of the table of Д6: a tax invoice or an adjustment the application complains about.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ComplaintRow {
    #[field(label = "Назва документа (графа 2)")]
    pub kind: ComplaintKind,
    /// The seller of a tax invoice or the buyer of an adjustment (графа 3 of Д6); the kind of the
    /// row's document picks the role (`PartyMeta::by_row_field`).
    #[field(
        label = "Контрагент (продавець / покупець, графа 3)",
        meta = complaint_party
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(label = "ІПН (графа 4)")]
    pub ipn: Option<String>,
    #[field(label = "Дата ПН / РК (графа 5)")]
    pub doc_date: Date,
    #[field(label = "Номер ПН / РК (графа 6)")]
    pub doc_number: Option<String>,
    #[field(label = "Обсяг постачання / коригування без ПДВ (графа 7)", default)]
    pub base: Amount,
    #[field(label = "Сума ПДВ / коригування ПЗ і ПК (графа 8)", default)]
    pub vat: Amount,
    #[field(label = "Опис помилок або порушення строків (графа 9)", ctor = text)]
    pub description: String,
    #[field(label = "Документ в обліку", read_only)]
    pub source_document: Option<Link<Mentions, AnyDoc>>,
}

/// The table of the application.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ComplaintTables {
    #[table(label = "Документи, на які подається скарга")]
    pub rows: Vec<ComplaintRow>,
}
