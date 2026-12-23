//! «Податкова накладна» (`vat.tax_invoice`) is the default print form of an issued tax invoice. It
//! reproduces the official form approved by наказ Міністерства фінансів України від 31.12.2015
//! № 1307 in the edition of наказ № 400 від 09.08.2024 (зі змінами наказу № 418 від 28.08.2024), in
//! force from 01.10.2024 ([`blank::TAX_INVOICE_EDITIONS`]). The layout comes from the form on
//! zakon.rada.gov.ua (z0137-16, редакція від 01.10.2024) and the PDF of the DPS archive
//! `j1201016.arj` (XSD J1201016, the same tags), both checked.
//!
//! Every cell of the form is a tag of J1201016 ([`LAYOUT`]) and takes its value from
//! [`crate::invoices::regforms::j1201016::values`], the function that fills the file for ЄРПН, so
//! the paper copy shows exactly what is registered:
//! * the top left table: `R01G1` «Зведена податкова накладна» (code 1–4), `R03G10S` «Складена на
//!   операції, звільнені від оподаткування» («Без ПДВ»), `HORIG1` / `HTYPR` «Не підлягає наданню
//!   отримувачу (покупцю) з причини» and the reason type, «Інформація про операцію з вивезення
//!   товарів за межі митної території України»: the contract (`R001G1D`, `R001G2S`, `R001G3` —
//!   forward contract) and the customs declaration (`R002G1D`, `R002G2S`);
//! * the approval stamp (grif) in the top right corner;
//! * «Податкова накладна», `HFILL` «дата складання», `HNUM` / `HNUM1` «порядковий номер» and the
//!   code after «/» (5, 6, 7 of footnote 1);
//! * «Постачальник (продавець)» and «Отримувач (покупець)»: name, ІПН, номер філії, податковий
//!   номер and its «код» (ознака джерела, footnote 5);
//! * «Розділ А», rows I–XII; «Розділ Б», графи 1–11 with 3.2.1 «імпорт» and 3.2.2 «власна
//!   сільськогосподарська продукція»;
//! * the statement of the form, `HBOS` / `HKBOS`: the official (authorized) person or the
//!   individual (legal representative), «Власне ім'я ПРІЗВИЩЕ» and the РНОКПП; footnotes 1–8 with
//!   `R003G10S` (the norm of an exemption without a code).
//!
//! Reference lines that are not details of the official form are printed below it, apart from it
//! and marked as such: the total in words, the ЄРПН state, the number of the document in the books,
//! the contract, the first event, the position of the person who drew up the invoice, and the buyer
//! as kept in the books when the form names a conditional one.

use engine::core_catalogs::{OrgKind, OrganizationData};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Kind as _, TypedRow};

use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use print::data;
use print::words;

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::print::blank::{
    self, Cell, Graph, Kind, Layout, SectionRow, TAX_INVOICE_EDITIONS,
};
use crate::invoices::print::common::{self, VAT_TYP};
use crate::invoices::regforms::{Purpose, j1201016};
use regforms::forms::{Column, Dec2, J1201016 as J, Tag};

/// Code of the form.
pub const TAX_INVOICE_FORM: &str = "vat.tax_invoice";

const TEMPLATE: &str = include_str!("../../../../../templates/tax_invoice.typ");

/// The template of the form (the tests check that it shows every cell of [`LAYOUT`]).
pub const TAX_INVOICE_TEMPLATE: &str = TEMPLATE;

/// «Податкова накладна».
pub struct TaxInvoiceForm;

const fn c<T>(tag: Tag<T>, kind: Kind, label: &'static str) -> Cell {
    Cell {
        tag: tag.name(),
        kind,
        label,
    }
}

/// A summary row of the section «А» numbered `no` (1–12, printed in Roman numerals).
const fn a(no: u8, label: &'static str, tag: Tag<Dec2>) -> SectionRow {
    // The rows are constants: a number outside 1–12 fails the build.
    assert!(matches!(no, 1..=12), "a summary row is numbered 1–12");
    let no = match engine::format::roman(no) {
        Some(numeral) => numeral,
        None => "",
    };
    SectionRow {
        no,
        label,
        tag: tag.name(),
    }
}

const fn g<T>(no: &'static str, tag: Tag<Column<T>>, kind: Kind) -> Graph {
    Graph {
        no,
        tag: tag.name(),
        kind,
    }
}

/// The form of the tax invoice, element by element, with the tags of J1201016.
pub const LAYOUT: Layout = Layout {
    form: j1201016::FORM,
    cells: &[
        c(J::R01G1, Kind::Int, "Зведена податкова накладна"),
        c(
            J::R03G10S,
            Kind::Text,
            "Складена на операції, звільнені від оподаткування",
        ),
        c(
            J::HORIG1,
            Kind::Mark,
            "Не підлягає наданню отримувачу (покупцю) з причини",
        ),
        c(
            J::HTYPR,
            Kind::Text,
            "(зазначається відповідний тип причини)",
        ),
        c(J::R001G1D, Kind::Date, "договір (контракт): дата"),
        c(J::R001G2S, Kind::Text, "договір (контракт): номер"),
        c(J::R001G3, Kind::Mark, "відмітка про форвардний контракт"),
        c(J::R002G1D, Kind::Date, "митна декларація: дата"),
        c(J::R002G2S, Kind::Text, "митна декларація: номер"),
        c(J::HFILL, Kind::Date, "дата складання"),
        c(J::HNUM, Kind::Int, "порядковий номер"),
        c(J::HNUM1, Kind::Int, "порядковий номер: код після «/»"),
        c(
            J::HNAMESEL,
            Kind::Text,
            "Постачальник (продавець): найменування",
        ),
        c(
            J::HKSEL,
            Kind::Text,
            "Постачальник: індивідуальний податковий номер",
        ),
        c(J::HNUM2, Kind::Int, "Постачальник: номер філії"),
        c(
            J::HTINSEL,
            Kind::Text,
            "Постачальник: податковий номер платника податку",
        ),
        c(J::HKS, Kind::Int, "Постачальник: код"),
        c(
            J::HNAMEBUY,
            Kind::Text,
            "Отримувач (покупець): найменування",
        ),
        c(
            J::HKBUY,
            Kind::Text,
            "Отримувач: індивідуальний податковий номер",
        ),
        c(J::HFBUY, Kind::Int, "Отримувач: номер філії"),
        c(
            J::HTINBUY,
            Kind::Text,
            "Отримувач: податковий номер платника податку",
        ),
        c(J::HKB, Kind::Int, "Отримувач: код"),
        c(J::HBOS, Kind::Text, "Власне ім'я ПРІЗВИЩЕ (за наявності)"),
        c(
            J::HKBOS,
            Kind::Text,
            "реєстраційний номер облікової картки платника податків",
        ),
        c(
            J::R003G10S,
            Kind::Text,
            "виноска 8: норми звільнення без коду пільги",
        ),
    ],
    section_a: &[
        a(
            1,
            "Загальна сума коштів, що підлягають сплаті, з урахуванням податку на додану вартість",
            J::R04G11,
        ),
        a(
            2,
            "Загальна сума податку на додану вартість, у тому числі:",
            J::R03G11,
        ),
        a(
            3,
            "загальна сума податку на додану вартість за основною ставкою",
            J::R03G7,
        ),
        a(
            4,
            "загальна сума податку на додану вартість за ставкою 7 %",
            J::R03G109,
        ),
        a(
            5,
            "загальна сума податку на додану вартість за ставкою 14 %",
            J::R03G14,
        ),
        a(
            6,
            "Усього обсяги постачання за основною ставкою (код ставки 20)",
            J::R01G7,
        ),
        a(
            7,
            "Усього обсяги постачання за ставкою 7 % (код ставки 7)",
            J::R01G109,
        ),
        a(
            8,
            "Усього обсяги постачання за ставкою 14 % (код ставки 14)",
            J::R01G14,
        ),
        a(
            9,
            "Усього обсяги постачання при експорті товарів за ставкою 0 % (код ставки 901)",
            J::R01G9,
        ),
        a(
            10,
            "Усього обсяги постачання на митній території України за ставкою 0 % (код ставки 902)",
            J::R01G8,
        ),
        a(
            11,
            "Усього обсяги операцій, звільнених від оподаткування (код ставки 903)",
            J::R01G10,
        ),
        a(12, "Дані щодо зворотної (заставної) тари", J::R02G11),
    ],
    graphs: &[
        g("2", J::RXXXXG3S, Kind::Text),
        g("3.1", J::RXXXXG4, Kind::Text),
        g("3.2.1", J::RXXXXG32, Kind::Mark),
        g("3.2.2", J::RXXXXG322, Kind::Mark),
        g("3.3", J::RXXXXG33, Kind::Text),
        g("4", J::RXXXXG4S, Kind::Text),
        g("5", J::RXXXXG105_2S, Kind::Text),
        g("6", J::RXXXXG5, Kind::Qty),
        g("7", J::RXXXXG6, Kind::Price),
        g("8", J::RXXXXG008, Kind::Text),
        g("9", J::RXXXXG009, Kind::Text),
        g("10", J::RXXXXG010, Kind::Amount),
        g("11", J::RXXXXG11_10, Kind::Vat),
    ],
};

/// The form code for the organization of `doc`: F1201016 for an individual entrepreneur, J1201016
/// otherwise (both have the same printed form).
pub fn form_of(ctx: &PrintCtx<'_>, doc: &Document) -> Result<&'static str> {
    let org = ctx.catalog_item_of(Organization::CODE, &doc.org)?;
    Ok(
        if org.data.read(OrganizationData::F.kind)? == Some(OrgKind::Fop) {
            j1201016::FORM_F
        } else {
            j1201016::FORM
        },
    )
}

impl PrintForm for TaxInvoiceForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(TAX_INVOICE_FORM, "Податкова накладна")
            .document(TAX_INVOICE)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Податкова накладна» друкується з документа",
            ));
        };
        let title = "Податкова накладна";
        let values = j1201016::values(ctx, doc, form_of(ctx, doc)?, Purpose::Print)?;
        let (edition, edition_note) = blank::edition_on(TAX_INVOICE_EDITIONS, doc.date);

        let total = blank::amount(values.form.R04G11);
        let vat = blank::amount(values.form.R03G11);
        let h = TaxInvoiceHeader::F;
        let source = match doc
            .header
            .read(h.source_document)?
            .map(|d| d.id())
            .or(doc.based_on)
        {
            Some(id) => ctx.repr(&id.to_string())?,
            None => String::new(),
        };
        let first_event = doc
            .header
            .read(h.first_event)?
            // saturate: a draft without the first event prints blank
            .map_or(String::new(), |k| k.label().to_string());
        let composer = common::composer(ctx, doc)?;
        let in_books = common::party_in_books(
            ctx,
            doc.header.read(h.counterparty)?.map(|c| c.id()),
            doc.date,
            &values.form.HKBUY,
        )?;

        let mut frame = data::document_frame(ctx, doc, title);
        frame["landscape"] = json!(true);
        let mut data = LAYOUT.data(&values.data());
        data["frame"] = frame;
        data["grif"] = json!(edition.grif);
        data["reference"] = json!([
            [
                "Загальна сума коштів з ПДВ",
                format!("{}, {}", words::words_uah(total), words::vat_words_uah(vat))
            ],
            ["Стан у ЄРПН", common::erpn_line(ctx, doc)?],
            ["Номер документа в обліку", doc.number.clone()],
            ["Договір", common::contract_text(ctx, doc)?],
            ["Перша подія", first_event],
            ["Документ першої події", source],
            ["Покупець за даними обліку", in_books],
            [
                "Особа, яка склала податкову накладну",
                composer["position"].clone()
            ],
            ["Редакція бланка", edition_note],
        ]);
        Ok(
            PrintSource::new(TEMPLATE, data, data::document_file_name(title, doc))
                .with_file("/vat.typ", VAT_TYP),
        )
    }
}
