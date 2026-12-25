//! «Річний перерахунок частки ПДВ (п. 199.4)» as a structure: the header [`ShareRecalcHeader`] and
//! the table of the year's consolidated tax invoices [`ShareRecalcTables`]. The shares of ст. 199
//! ПКУ are [`VatCreditCoef`] (0–100 %, two decimals, column 6 of table 1 of Д5). The form metadata
//! is generated from them.

use engine::links::Mentions;
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, FieldName, Link};
use kernel::{VatCreditCoef, Year};

use crate::invoices::documents::tax_invoice::TaxInvoice;

engine::document_kind!(
    /// «Річний перерахунок частки ПДВ (п. 199.4 ПКУ)» (`vat.share_recalculation`). Posting books Дт
    /// 949 Кт 641 (ПДВ) by every row (a decrease as a red storno). The fill command computes the
    /// rows from the books of the year; saving does not.
    pub ShareRecalculation = "vat.share_recalculation"
);
engine::typed_document!(ShareRecalculation => header = ShareRecalcHeader, tables = ShareRecalcTables);

/// The header of the recalculation.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ShareRecalcHeader {
    #[field(
        label = "Рік перерахунку",
        ctor = int,
        read_only,
        computed,
        hint = "Рік дати документа (п. 199.4 ПКУ)",
        facet = "Податки"
    )]
    pub year: Option<Year>,
    #[field(
        label = "Загальний обсяг постачання року до початку обліку в програмі",
        hint = "Лише якщо облік у програмі почато пізніше 1 січня: графа 4 т. 1 Д5 (рядки 1.1–1.3, 2.1, 3, 5, 7.1 декларацій) за місяці року до початку обліку — з попередньої програми. П. 199.4 ПКУ рахує частку за обсягами всього року",
        facet = "Податки"
    )]
    pub prior_total_volume: Option<Amount>,
    #[field(
        label = "Оподатковувані операції року до початку обліку в програмі",
        hint = "Графа 5 т. 1 Д5 (рядки 1.1–1.3, 2.1, 3, 7.1 декларацій) за ті самі місяці",
        facet = "Податки"
    )]
    pub prior_taxable_volume: Option<Amount>,
    #[field(
        label = "Оподатковувані операції року (графа 5 т. 1 Д5)",
        read_only,
        computed,
        hint = "Рядки 1.1–1.3, 2.1, 3, 7.1 декларацій року і обсяги до початку обліку",
        facet = "Податки"
    )]
    pub taxable_volume: Option<Amount>,
    #[field(
        label = "Загальний обсяг постачання року (графа 4 т. 1 Д5)",
        read_only,
        computed,
        hint = "Те саме і рядок 5 декларацій року, з обсягами до початку обліку",
        facet = "Податки"
    )]
    pub total_volume: Option<Amount>,
    #[field(
        label = "Фактична частка оподатковуваних операцій, %",
        ctor = decimal,
        read_only,
        computed,
        hint = "Графа 5 × 100 / графа 4",
        facet = "Податки"
    )]
    pub actual_share: Option<VatCreditCoef>,
    #[field(
        label = "Частка неоподатковуваних операцій, %",
        ctor = decimal,
        read_only,
        computed,
        hint = "100 − фактична частка",
        facet = "Податки"
    )]
    pub untaxed_share: Option<VatCreditCoef>,
    #[field(
        label = "Коригування податкових зобов'язань",
        read_only,
        computed,
        hint = "Сума рядків таблиці"
    )]
    pub vat_delta: Option<Amount>,
    /// Why part of the credit of the year is not recalculated: the purchases without their use.
    /// «Заповнити» computes it with the plan (it reads the purchases of the year), and the form
    /// shows it as the warning of the table.
    #[field(no_meta)]
    pub unmarked_note: Option<String>,
}

impl ShareRecalcHeader {
    /// The header fields the program computes.
    pub fn computed() -> [FieldName; 6] {
        let f = Self::F;
        [
            f.year.into(),
            f.taxable_volume.into(),
            f.total_volume.into(),
            f.actual_share.into(),
            f.untaxed_share.into(),
            f.vat_delta.into(),
        ]
    }
}

/// A row of the recalculation: one consolidated tax invoice of type 08 code 2 and one VAT rate.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ShareRecalcRow {
    #[field(label = "Зведена ПН (тип 08 чи 09, код 2)", read_only)]
    pub tax_invoice: Option<Link<Mentions, TaxInvoice>>,
    /// The code of the rate as the register `vat.invoices` keeps it (`20`, `0_export`).
    #[field(label = "Ставка ПДВ", read_only)]
    pub vat_rate: Option<String>,
    #[field(label = "Придбання: обсяг без ПДВ", read_only, default)]
    pub purchase_base: Amount,
    #[field(label = "Придбання: ПДВ", read_only, default)]
    pub purchase_vat: Amount,
    #[field(
        label = "Частка оподатковуваних операцій, за якою нараховано ПЗ, %",
        ctor = decimal,
        read_only
    )]
    pub applied_share: Option<VatCreditCoef>,
    #[field(label = "Нараховано: обсяг", read_only, default)]
    pub charged_base: Amount,
    #[field(label = "Нараховано: ПДВ", read_only, default)]
    pub charged_vat: Amount,
    #[field(label = "За фактичною часткою: обсяг", read_only, default)]
    pub recalc_base: Amount,
    #[field(label = "За фактичною часткою: ПДВ", read_only, default)]
    pub recalc_vat: Amount,
    #[field(label = "Коригування обсягу", read_only, default)]
    pub base_delta: Amount,
    #[field(label = "Коригування ПЗ", read_only, default)]
    pub vat_delta: Amount,
}

/// The table of the consolidated tax invoices of the year.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ShareRecalcTables {
    #[table(label = "Зведені податкові накладні за ст. 199 ПКУ")]
    pub invoices: Vec<ShareRecalcRow>,
}
