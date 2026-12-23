//! «Розрахунок коригування кількісних і вартісних показників до податкової накладної»
//! (`vat.adjustment`, додаток 2 до податкової накладної) is the default print form of
//! `vat.tax_adjustment`. It reproduces the official form of додаток 2 to the form of the tax
//! invoice (наказ Міністерства фінансів України від 31.12.2015 № 1307 у редакції наказу № 400 від
//! 09.08.2024, зі змінами наказу № 418 від 28.08.2024; in force from 01.10.2024). The layout comes
//! from the form on zakon.rada.gov.ua (z0137-16, редакція від 01.10.2024) and the PDF of the DPS
//! archive (`J1201216.pdf` of `j1201016.arj`), both checked.
//!
//! Every cell of the form is a tag of J1201216 ([`LAYOUT`]) and takes its value from
//! [`crate::invoices::regforms::j1201216::values`], the function that also fills the file for ЄРПН:
//! * the top left table: `HERPN0` / `HERPN`, who registers it in ЄРПН (a decrease of the
//!   liabilities of a VAT-payer buyer is registered by the buyer, п. 192.1 абз. 5 ПКУ), `R01G1` «До
//!   зведеної податкової накладної», `R03G10S` «До податкової накладної, складеної на операції,
//!   звільнені від оподаткування», `HORIG1` / `HTYPR` «Не підлягає наданню отримувачу (покупцю) з
//!   причини», the export block (`R001G1D`…`R002G2S`);
//! * «Розрахунок коригування кількісних і вартісних показників» `HFILL` № `HNUM` / `HNUM1` «до
//!   податкової накладної» від `HPODFILL` № `HPODNUM` / `HPODNUM1` / `HPODNUM2`;
//! * the parties as on the tax invoice;
//! * «Розділ А», rows I–X with signs; «Розділ Б», графи 1.1–14 per п. 23 Порядку (the row of the
//!   invoice with «−» and the new row with the corrected indicators form one group);
//! * the statement, the information on the registered tax invoice (`R0301G…`) and on the registered
//!   adjustment (`R0302G…`) of reason type 20, the person who drew up the calculation (`HBOS`,
//!   `HKBOS`), and footnotes 1–9 with `R003G10S`.
//!
//! Reference lines are printed below the form, apart from it: the total of the adjustment in words,
//! the ЄРПН state of the calculation and of the invoice, the documents in the books, the kind and
//! the reason of the adjustment, and the position of the person who drew it up.

use engine::core_catalogs::{OrgKind, OrganizationData};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Kind as _, TypedRow};

use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use print::data;
use print::words;

use crate::invoices::documents::TAX_ADJUSTMENT;
use crate::invoices::print::blank::{
    self, ADJUSTMENT_GRIF, Cell, Graph, Kind, Layout, SectionRow, TAX_INVOICE_EDITIONS,
};
use crate::invoices::print::common::{self, VAT_TYP};
use crate::invoices::regforms::{Purpose, j1201216};
use regforms::forms::{Column, Dec2, J1201216 as K, Tag};

/// Code of the form.
pub const VAT_ADJUSTMENT_FORM: &str = "vat.adjustment";

const TEMPLATE: &str = include_str!("../../../../../templates/vat_adjustment.typ");

/// The template of the form (the tests check that it shows every cell of [`LAYOUT`]).
pub const VAT_ADJUSTMENT_TEMPLATE: &str = TEMPLATE;

/// «Розрахунок коригування» (додаток 2).
pub struct VatAdjustmentForm;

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

/// The form of додаток 2, element by element, with the tags of J1201216.
pub const LAYOUT: Layout = Layout {
    form: j1201216::FORM,
    cells: &[
        c(
            K::HERPN0,
            Kind::Mark,
            "Підлягає реєстрації в ЄРПН постачальником (продавцем)",
        ),
        c(
            K::HERPN,
            Kind::Mark,
            "Підлягає реєстрації в ЄРПН отримувачем (покупцем)",
        ),
        c(K::R01G1, Kind::Int, "До зведеної податкової накладної"),
        c(
            K::R03G10S,
            Kind::Text,
            "До податкової накладної, складеної на операції, звільнені від оподаткування",
        ),
        c(
            K::HORIG1,
            Kind::Mark,
            "Не підлягає наданню отримувачу (покупцю) з причини",
        ),
        c(
            K::HTYPR,
            Kind::Text,
            "(зазначається відповідний тип причини)",
        ),
        c(K::R001G1D, Kind::Date, "договір (контракт): дата"),
        c(K::R001G2S, Kind::Text, "договір (контракт): номер"),
        c(K::R001G3, Kind::Mark, "відмітка про форвардний контракт"),
        c(K::R002G1D, Kind::Date, "митна декларація: дата"),
        c(K::R002G2S, Kind::Text, "митна декларація: номер"),
        c(K::HFILL, Kind::Date, "дата складання"),
        c(K::HNUM, Kind::Int, "порядковий номер"),
        c(K::HNUM1, Kind::Int, "порядковий номер: код після «/»"),
        c(
            K::HPODFILL,
            Kind::Date,
            "до податкової накладної: дата складання",
        ),
        c(
            K::HPODNUM,
            Kind::Int,
            "до податкової накладної: порядковий номер",
        ),
        c(
            K::HPODNUM1,
            Kind::Int,
            "до податкової накладної: код після «/»",
        ),
        c(
            K::HPODNUM2,
            Kind::Int,
            "до податкової накладної: номер філії",
        ),
        c(
            K::HNAMESEL,
            Kind::Text,
            "Постачальник (продавець): найменування",
        ),
        c(
            K::HKSEL,
            Kind::Text,
            "Постачальник: індивідуальний податковий номер",
        ),
        c(K::HNUM2, Kind::Int, "Постачальник: номер філії"),
        c(
            K::HTINSEL,
            Kind::Text,
            "Постачальник: податковий номер платника податку",
        ),
        c(K::HKS, Kind::Int, "Постачальник: код"),
        c(
            K::HNAMEBUY,
            Kind::Text,
            "Отримувач (покупець): найменування",
        ),
        c(
            K::HKBUY,
            Kind::Text,
            "Отримувач: індивідуальний податковий номер",
        ),
        c(K::HFBUY, Kind::Int, "Отримувач: номер філії"),
        c(
            K::HTINBUY,
            Kind::Text,
            "Отримувач: податковий номер платника податку",
        ),
        c(K::HKB, Kind::Int, "Отримувач: код"),
        c(
            K::R0301G1D,
            Kind::Date,
            "податкова накладна (тип причини 20): дата складання",
        ),
        c(
            K::R0301G2,
            Kind::Int,
            "податкова накладна: порядковий номер",
        ),
        c(K::R0301G3, Kind::Int, "податкова накладна: код після «/»"),
        c(K::R0301G4, Kind::Int, "податкова накладна: номер філії"),
        c(
            K::R0301G5,
            Kind::Int,
            "реєстраційний номер податкової накладної",
        ),
        c(
            K::R0302G1D,
            Kind::Date,
            "розрахунок коригування (тип причини 20): дата складання",
        ),
        c(
            K::R0302G2,
            Kind::Int,
            "розрахунок коригування: порядковий номер",
        ),
        c(
            K::R0302G3,
            Kind::Int,
            "розрахунок коригування: код після «/»",
        ),
        c(K::R0302G4, Kind::Int, "розрахунок коригування: номер філії"),
        c(
            K::R0302G5,
            Kind::Int,
            "реєстраційний номер розрахунку коригування",
        ),
        c(K::HBOS, Kind::Text, "Власне ім'я ПРІЗВИЩЕ (за наявності)"),
        c(
            K::HKBOS,
            Kind::Text,
            "реєстраційний номер облікової картки платника податків",
        ),
        c(
            K::R003G10S,
            Kind::Text,
            "виноска 8: норми звільнення без коду пільги",
        ),
    ],
    section_a: &[
        a(
            1,
            "Сума коригування податкового зобов'язання та податкового кредиту (-) (+), у тому числі:",
            K::R001G03,
        ),
        a(
            2,
            "сума коригування податкового зобов'язання та податкового кредиту за основною ставкою (-) (+)",
            K::R02G9,
        ),
        a(
            3,
            "сума коригування податкового зобов'язання та податкового кредиту за ставкою 7 % (-) (+)",
            K::R02G111,
        ),
        a(
            4,
            "сума коригування податкового зобов'язання та податкового кредиту за ставкою 14 % (-) (+)",
            K::R03G14,
        ),
        a(
            5,
            "Усього підлягають коригуванню обсяги постачання без урахування податку на додану вартість, що оподатковуються за основною ставкою (-) (+) (код ставки 20)",
            K::R01G9,
        ),
        a(
            6,
            "Усього підлягають коригуванню обсяги постачання без урахування податку на додану вартість, що оподатковуються за ставкою 7 % (-) (+) (код ставки 7)",
            K::R01G111,
        ),
        a(
            7,
            "Усього підлягають коригуванню обсяги постачання без урахування податку на додану вартість, що оподатковуються за ставкою 14 % (-) (+) (код ставки 14)",
            K::R01G14,
        ),
        a(
            8,
            "Усього підлягають коригуванню обсяги постачання без урахування податку на додану вартість, що оподатковуються за ставкою 0 % (-) (+) (код ставки 901)",
            K::R006G03,
        ),
        a(
            9,
            "Усього підлягають коригуванню обсяги постачання без урахування податку на додану вартість, що оподатковуються за ставкою 0 % (-) (+) (код ставки 902)",
            K::R007G03,
        ),
        a(
            10,
            "Усього підлягають коригуванню обсяги операцій, звільнених від оподаткування (-) (+) (код ставки 903)",
            K::R01G11,
        ),
    ],
    graphs: &[
        g("1.2", K::RXXXXG001, Kind::Int),
        g("2.1", K::RXXXXG21, Kind::Text),
        g("2.2", K::RXXXXG22, Kind::Int),
        g("3", K::RXXXXG3S, Kind::Text),
        g("4.1", K::RXXXXG4, Kind::Text),
        g("4.2.1", K::RXXXXG32, Kind::Mark),
        g("4.2.2", K::RXXXXG322, Kind::Mark),
        g("4.3", K::RXXXXG33, Kind::Text),
        g("5", K::RXXXXG4S, Kind::Text),
        g("6", K::RXXXXG105_2S, Kind::Text),
        g("7", K::RXXXXG5, Kind::Qty),
        g("8", K::RXXXXG6, Kind::Price),
        g("9", K::RXXXXG7, Kind::Price),
        g("10", K::RXXXXG8, Kind::Qty),
        g("11", K::RXXXXG008, Kind::Text),
        g("12", K::RXXXXG009, Kind::Text),
        g("13", K::RXXXXG010, Kind::Amount),
        g("14", K::RXXXXG11_10, Kind::Vat),
    ],
};

/// The form code for the organization of `doc`: F1201216 for an individual entrepreneur, J1201216
/// otherwise (both have the same printed form).
fn form_of(ctx: &PrintCtx<'_>, doc: &Document) -> Result<&'static str> {
    let org = ctx.catalog_item_of(Organization::CODE, &doc.org)?;
    Ok(
        if org.data.read(OrganizationData::F.kind)? == Some(OrgKind::Fop) {
            j1201216::FORM_F
        } else {
            j1201216::FORM
        },
    )
}

impl PrintForm for VatAdjustmentForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(VAT_ADJUSTMENT_FORM, "Розрахунок коригування")
            .document(TAX_ADJUSTMENT)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Розрахунок коригування» друкується з документа",
            ));
        };
        let title = "Розрахунок коригування";
        let values = j1201216::values(ctx, doc, form_of(ctx, doc)?, Purpose::Print)?;
        // The edition of додаток 2 follows the date of the calculation.
        let (_, edition_note) = blank::edition_on(TAX_INVOICE_EDITIONS, doc.date);
        let h = TaxAdjustmentHeader::F;
        let invoice = match doc.header.read(h.tax_invoice)? {
            Some(ti) => ctx.document_opt(&ti.id())?,
            None => None,
        };
        let (invoice_doc, invoice_erpn, in_books) = match &invoice {
            Some(i) => (
                i.number.clone(),
                common::erpn_line(ctx, i)?,
                common::party_in_books(
                    ctx,
                    i.header
                        .read(TaxInvoiceHeader::F.counterparty)?
                        .map(|c| c.id()),
                    i.date,
                    &values.form.HKBUY,
                )?,
            ),
            // For a tax invoice of the previous program, only the number is shown, because the
            // books hold nothing on it.
            None => match crate::invoices::documents::tax_adjustment::previous_invoice(doc)? {
                Some(p) => (p.number, Default::default(), Default::default()),
                None => Default::default(),
            },
        };
        // The change of the amount due: Σ графи 13 and 14 (the rows of the invoice with «−» and the
        // corrected rows).
        let f = &values.form;
        let vat = Amount::new(f.RXXXXG11_10.iter().map(|(_, v)| v.decimal()).sum());
        let total = Amount::new(f.RXXXXG010.iter().map(|(_, v)| v.decimal()).sum()) + vat;
        let source = match doc.header.read(h.source_document)? {
            Some(d) => ctx.repr(&d.id().to_string())?,
            None => String::new(),
        };
        let composer = common::composer(ctx, doc)?;

        let mut frame = data::document_frame(ctx, doc, title);
        frame["landscape"] = json!(true);
        let mut data = LAYOUT.data(&values.data());
        data["frame"] = frame;
        data["grif"] = json!(ADJUSTMENT_GRIF);
        data["reference"] = json!([
            [
                "Загальна сума коригування з ПДВ",
                format!("{}, {}", words::words_uah(total), words::vat_words_uah(vat))
            ],
            [
                "Стан розрахунку коригування в ЄРПН",
                common::erpn_line(ctx, doc)?
            ],
            ["Стан податкової накладної в ЄРПН", invoice_erpn],
            ["Номер документа в обліку", doc.number.clone()],
            ["Податкова накладна в обліку", invoice_doc],
            [
                "Вид коригування",
                doc.header
                    .read(h.kind)?
                    // saturate: a draft without the kind prints blank
                    .map_or(String::new(), |k| k.label().to_string())
            ],
            [
                "Причина коригування",
                doc.header
                    .read(h.reason)?
                    // saturate: a draft without the reason prints blank
                    .map_or(String::new(), |k| k.label().to_string())
            ],
            ["Договір", common::contract_text(ctx, doc)?],
            ["Документ-підстава", source],
            ["Покупець за даними обліку", in_books],
            [
                "Особа, яка склала розрахунок коригування",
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
