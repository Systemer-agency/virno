//! Shared data builders of the trade print forms: printed lines of goods and services with amounts
//! without VAT, the lines table, VAT totals, contracts, references to base documents and party
//! details.

use crate::documents::common::TradeHeader;
use engine::core_catalogs::{
    ContractData, ItemData, UnitData, VAT_NOT_OBJECT, VAT_ZERO_EXPORT, WarehouseData,
};
use engine::people::Signatory;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Col, Table};
use print::{format, lang, words};

use crate::documents::codes;
use kernel::{CurAmount, Currency};

use crate::documents::common::{UAH, VatMode};

/// One printed line: amounts without VAT.
#[derive(Debug, Clone)]
pub(crate) struct PrintLine {
    pub name: String,
    pub unit: String,
    pub qty: Qty,
    /// Price without VAT (for prices with VAT: the net amount divided by the quantity).
    pub price: Price,
    pub net: Amount,
    pub vat: Amount,
    pub total: Amount,
    /// VAT rate code (`20`, `7`, `0`, `exempt`).
    pub rate: String,
    /// The English names of the item and of its unit (empty: the Ukrainian ones are used).
    pub name_en: String,
    pub unit_en: String,
}

/// Name and unit of an item.
pub(crate) fn item_name_unit(ctx: &PrintCtx<'_>, item: Option<Id>) -> Result<(String, String)> {
    let Some(id) = item else {
        return Ok((String::new(), String::new()));
    };
    let item = ctx.catalog_item(&id)?;
    let unit = match item.data.read(ItemData::F.unit)? {
        Some(u) => ctx.repr(&u.id().to_string())?,
        None => String::new(),
    };
    Ok((item.name, unit))
}

/// The English names of an item and its unit: `nameEn` of the cards; a seeded unit
/// without one by its code (`pcs`, `kg`, `l`, `service`).
pub(crate) fn item_names_en(ctx: &PrintCtx<'_>, item: Option<Id>) -> Result<(String, String)> {
    let Some(id) = item else {
        return Ok((String::new(), String::new()));
    };
    let item = ctx.catalog_item(&id)?;
    let unit = match item.data.read(ItemData::F.unit)? {
        Some(u) => match ctx.catalog_item_opt(&u.id())? {
            Some(u) => {
                // saturate: a unit without an English name gives blank; its code is tried right
                // below
                let en = u.data.read(UnitData::F.name_en)?.unwrap_or_default();
                let en = en.trim().to_string();
                if en.is_empty() {
                    match u.code.as_str() {
                        "pcs" | "kg" | "l" | "service" => u.code.clone(),
                        _ => String::new(),
                    }
                } else {
                    en
                }
            }
            None => String::new(),
        },
        None => String::new(),
    };
    // saturate: an item without the English name prints none
    let name_en = item.data.read(ItemData::F.name_en)?.unwrap_or_default();
    Ok((name_en.trim().to_string(), unit))
}

/// A row of a goods / services table (fields of `docs::line_fields`).
pub(crate) fn read_line(ctx: &PrintCtx<'_>, row: &Row, mode: VatMode) -> Result<PrintLine> {
    let (name, unit) = item_name_unit(ctx, row.get_id("item")?)?;
    let (name_en, unit_en) = if ctx.language().has_en() {
        item_names_en(ctx, row.get_id("item")?)?
    } else {
        (String::new(), String::new())
    };
    let qty = row.get_qty("qty")?;
    let total = row.get_amount("total")?;
    let vat = row.get_amount("vat")?;
    let net = total - vat;
    let price = if mode == VatMode::Included && !vat.is_zero() {
        // saturate: a line of zero quantity prints no unit price (zero)
        net.unit_price(qty).unwrap_or_default()
    } else {
        row.get_price("price")?
    };
    Ok(PrintLine {
        name,
        unit,
        qty,
        price,
        net,
        vat,
        total,
        rate: row.text_at(crate::documents::model::LineFields::F.vat_rate)?,
        name_en,
        unit_en,
    })
}

/// Lines of the given tables of a document, in table order.
pub(crate) fn read_tables(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    tables: &[&str],
    mode: VatMode,
) -> Result<Vec<PrintLine>> {
    let mut lines = Vec::new();
    for table in tables {
        for row in doc.rows(table) {
            lines.push(read_line(ctx, row, mode)?);
        }
    }
    Ok(lines)
}

/// Sums of printed lines, in the currency of the document (of its contract).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sums {
    pub net: Amount,
    pub vat: Amount,
    pub total: Amount,
    pub currency: Currency,
}

impl Sums {
    pub fn of(lines: &[PrintLine], currency: Currency) -> Self {
        let mut s = Sums {
            net: Amount::ZERO,
            vat: Amount::ZERO,
            total: Amount::ZERO,
            currency,
        };
        for l in lines {
            s.net += l.net;
            s.vat += l.vat;
            s.total += l.total;
        }
        s
    }

    /// The total with VAT in the document currency.
    pub fn total_cur(&self) -> CurAmount {
        CurAmount::new(self.total, self.currency)
    }

    /// The VAT in the document currency.
    pub fn vat_cur(&self) -> CurAmount {
        CurAmount::new(self.vat, self.currency)
    }
}

/// `, USD` after column titles of a foreign-currency document (nothing for hryvnias).
pub(crate) fn currency_suffix(currency: Currency) -> String {
    if currency.is_uah() {
        String::new()
    } else {
        format!(", {currency}")
    }
}

/// The lines table «№, Товар (робота, послуга), Од. вим., Кількість, Ціна, Сума»: prices and
/// amounts without VAT for documents with VAT.
pub(crate) fn lines_table(
    lines: &[PrintLine],
    name_title: &str,
    with_vat: bool,
    currency: Currency,
) -> Table {
    lines_table_in(
        PrintLanguage::Uk,
        lines,
        (name_title, ""),
        with_vat,
        currency,
    )
}

/// [`lines_table`] in the language `l`: the column titles, and the item and unit names in English
/// (`nameEn`) under the Ukrainian ones in a bilingual form. `name_title` is (Ukrainian, English).
pub(crate) fn lines_table_in(
    l: PrintLanguage,
    lines: &[PrintLine],
    name_title: (&str, &str),
    with_vat: bool,
    currency: Currency,
) -> Table {
    let cur = currency_suffix(currency);
    let (price_title, sum_title) = if with_vat {
        (
            lang::t(
                l,
                &format!("Ціна без ПДВ{cur}"),
                &format!("Price excl. VAT{cur}"),
            ),
            lang::t(
                l,
                &format!("Сума без ПДВ{cur}"),
                &format!("Amount excl. VAT{cur}"),
            ),
        )
    } else {
        (
            lang::t(l, &format!("Ціна{cur}"), &format!("Price{cur}")),
            lang::t(l, &format!("Сума{cur}"), &format!("Amount{cur}")),
        )
    };
    let mut table = Table::new(vec![
        Col::center("№"),
        Col::text(&lang::t(l, name_title.0, name_title.1), 1),
        Col::center(&lang::t(l, "Од. вим.", "Unit")),
        Col::number(&lang::t(l, "Кількість", "Quantity")),
        Col::number(&price_title),
        Col::number(&sum_title),
    ]);
    for (i, line) in lines.iter().enumerate() {
        let l_ = l;
        let l = line;
        table.row(vec![
            (i + 1).to_string(),
            lang::lines(l_, &l.name, &l.name_en),
            lang::lines(l_, &l.unit, &l.unit_en),
            lang::qty(l_, l.qty),
            lang::price(l_, l.price),
            lang::amount(l_, l.net),
        ]);
    }
    table.fit_width(data::PORTRAIT_WIDTH_MM);
    table
}

/// `ПДВ 20%` when every line with VAT has the same rate, else `ПДВ`.
pub(crate) fn vat_label(lines: &[PrintLine]) -> String {
    let mut rates: Vec<&str> = lines
        .iter()
        .filter(|l| !l.vat.is_zero())
        .map(|l| l.rate.as_str())
        .collect();
    rates.sort_unstable();
    rates.dedup();
    match rates.as_slice() {
        [one] => format!("ПДВ {one}%"),
        // An export of goods has every line at the zero rate (пп. 195.1.1 ПКУ).
        [] if !lines.is_empty() && lines.iter().all(|l| l.rate == VAT_ZERO_EXPORT) => {
            "ПДВ 0% (експорт)".to_string()
        }
        _ => "ПДВ".to_string(),
    }
}

/// The single rate of the lines with VAT (`"20"`), `0_export` for an export at the zero rate, or
/// `""` for several rates: the rate of the VAT clause (`engine::vat::vat_clause`).
pub(crate) fn single_rate(lines: &[PrintLine]) -> String {
    let mut rates: Vec<&str> = lines
        .iter()
        .filter(|l| !l.vat.is_zero())
        .map(|l| l.rate.as_str())
        .collect();
    rates.sort_unstable();
    rates.dedup();
    match rates.as_slice() {
        [one] => (*one).to_string(),
        [] if !lines.is_empty() && lines.iter().all(|l| l.rate == VAT_ZERO_EXPORT) => {
            VAT_ZERO_EXPORT.to_string()
        }
        _ => String::new(),
    }
}

/// Totals under the lines table: without VAT, VAT and with VAT, or a single «Усього» line.
pub(crate) fn totals(lines: &[PrintLine], sums: Sums, with_vat: bool) -> Value {
    totals_in(PrintLanguage::Uk, lines, sums, with_vat)
}

/// [`totals`] in the language `l`.
pub(crate) fn totals_in(
    l: PrintLanguage,
    lines: &[PrintLine],
    sums: Sums,
    with_vat: bool,
) -> Value {
    if with_vat {
        let vat = vat_label(lines);
        let vat_en = vat.replace("ПДВ", "VAT").replace("(експорт)", "(export)");
        json!([
            [
                lang::t(l, "Разом без ПДВ", "Total excl. VAT"),
                lang::amount(l, sums.net)
            ],
            [lang::t(l, &vat, &vat_en), lang::amount(l, sums.vat)],
            [
                lang::t(l, "Усього з ПДВ", "Total incl. VAT"),
                lang::amount(l, sums.total)
            ],
        ])
    } else {
        json!([[lang::t(l, "Усього", "Total"), lang::amount(l, sums.total)]])
    }
}

/// The VAT line of a supply that is not an object of VAT: the place of supply of the services is
/// outside the customs territory of Ukraine (п. 186.3 ПКУ, ст. 196; engine/docs/help/26-diia-city.md
/// «Друковані форми»).
pub(crate) const NOT_OBJECT_TEXT: &str = "Без ПДВ (не є об'єктом оподаткування, п. 186.3 ПКУ)";

/// Whether every printed line is at the rate «Не є об'єктом оподаткування».
pub(crate) fn all_not_object(lines: &[PrintLine]) -> bool {
    !lines.is_empty() && lines.iter().all(|l| l.rate == VAT_NOT_OBJECT)
}

/// Whether the form prints VAT columns and totals: yes for a document with VAT, unless none of its
/// lines is an object of VAT; then there is no VAT to print, not even a zero one.
pub(crate) fn prints_vat(mode: VatMode, lines: &[PrintLine]) -> bool {
    mode != VatMode::None && !all_not_object(lines)
}

/// The VAT treatment of a printed trade document (`engine::vat::vat_treatment`): the
/// seller is the supplier of a purchase, otherwise the organization.
pub(crate) fn vat_treatment_of(
    ctx: &ReadCtx<'_>,
    doc: &Document,
) -> Result<engine::vat::Treatment> {
    engine::vat::vat_treatment(
        ctx,
        doc,
        crate::documents::common::vat_side(ctx.app(), &doc.doc_type),
        "contract",
    )
}

/// The phrase for a document printed without VAT, by its cause (`engine::vat::no_vat_text`): «без
/// ПДВ» for a seller who is not a VAT payer; «без ПДВ (звільнено від оподаткування ПДВ, <basis>)»
/// under a contract without VAT; «без ПДВ» when the user chose the mode themselves.
pub(crate) fn no_vat_phrase(ctx: &ReadCtx<'_>, doc: &Document) -> Result<String> {
    Ok(engine::vat::no_vat_text(&vat_treatment_of(ctx, doc)?).unwrap_or_else(|| "без ПДВ".into()))
}

/// The VAT line of a supply that is not an object of VAT in English.
pub(crate) const NOT_OBJECT_TEXT_EN: &str =
    "Without VAT (not subject to VAT, paragraph 186.3 of the Tax Code of Ukraine)";

/// The phrase of a document printed without VAT in English ([`no_vat_phrase`]).
pub(crate) fn no_vat_phrase_en(ctx: &ReadCtx<'_>, doc: &Document) -> Result<String> {
    Ok(engine::vat::no_vat_text_en(&vat_treatment_of(ctx, doc)?)
        .unwrap_or_else(|| "without VAT".into()))
}

/// The VAT lines under the amount in words in the language `l` (Ukrainian, English), as
/// [`vat_words`]; `no_vat` holds the (Ukrainian, English) phrases for no VAT.
pub(crate) fn vat_words_in(
    l: PrintLanguage,
    lines: &[PrintLine],
    sums: Sums,
    with_vat: bool,
    no_vat: (&str, &str),
) -> Vec<String> {
    let (uk, en) = if all_not_object(lines) {
        (NOT_OBJECT_TEXT.to_string(), NOT_OBJECT_TEXT_EN.to_string())
    } else if with_vat {
        (
            words::vat_words(sums.vat_cur()),
            words::vat_words_en(sums.vat_cur()),
        )
    } else {
        (no_vat.0.to_string(), no_vat.1.to_string())
    };
    lang::paragraphs(l, uk, en)
}

/// The VAT line under the amount in words: «у т. ч. ПДВ: …», the phrase without VAT `no_vat`
/// ([`no_vat_phrase`]), or for supplies that are not an object of VAT [`NOT_OBJECT_TEXT`].
pub(crate) fn vat_words(lines: &[PrintLine], sums: Sums, with_vat: bool, no_vat: &str) -> String {
    if all_not_object(lines) {
        NOT_OBJECT_TEXT.to_string()
    } else if with_vat {
        words::vat_words(sums.vat_cur())
    } else {
        no_vat.to_string()
    }
}

/// Short currency name for texts: `грн` for hryvnias, the code otherwise (the customs
/// declaration, by the code of its contract).
pub(crate) fn currency_short(currency: &str) -> &str {
    if currency == UAH || currency.is_empty() {
        "грн"
    } else {
        currency
    }
}

/// The contract of the field `field` as printed: «Договір № … від …» by its number and date
/// (`engine::core_catalogs::contract_caption`), the name of a contract without a
/// number.
pub(crate) fn contract_text(ctx: &PrintCtx<'_>, doc: &Document, field: &str) -> Result<String> {
    let Some(id) = doc.header.get_id(field)? else {
        return Ok(String::new());
    };
    let item = ctx.catalog_item(&id)?;
    // «Основний договір» without a number and a date is no document to refer to
    if !engine::settlements::main_contract::printed(&item)? {
        return Ok(String::new());
    }
    engine::core_catalogs::contract_caption_of(&item)
}

/// The contract of the field `field` in English: «Contract No. FD-2026/01 dated
/// 20.12.2025» from its number and date, else its name.
pub(crate) fn contract_text_en(ctx: &PrintCtx<'_>, doc: &Document, field: &str) -> Result<String> {
    let Some(id) = doc.header.get_id(field)? else {
        return Ok(String::new());
    };
    let item = ctx.catalog_item(&id)?;
    if !engine::settlements::main_contract::printed(&item)? {
        return Ok(String::new());
    }
    contract_item_en(&item)
}

/// The contract card in English: «Contract No. FD-2026/01 dated 20.12.2025» (its name, if it has no
/// number). With «Назва англійською» (`nameEn`), that name with the number and the date it does not
/// carry yet: «Service Agreement No. FD-2026/01 dated 20.12.2025», as the Ukrainian part prints
/// «Договір № … від …» ([`contract_text`]).
pub(crate) fn contract_item_en(item: &CatalogItem) -> Result<String> {
    let f = ContractData::F;
    // saturate: a contract card without a number prints none
    let number = item.data.read(f.number)?.unwrap_or_default();
    let number = number.trim();
    // saturate: a contract card without the English name prints the default text
    let name_en = item.data.read(f.name_en)?.unwrap_or_default();
    let name_en = name_en.trim();
    let date = item.data.read(f.date)?;
    let mut text = if !name_en.is_empty() {
        let mut t = name_en.to_string();
        let latin = lang::number_en(number);
        if !number.is_empty() && !t.contains(number) && !t.contains(&latin) {
            t.push_str(&format!(" No. {latin}"));
        }
        t
    } else if number.is_empty() {
        item.name.clone()
    } else {
        format!("Contract No. {}", lang::number_en(number))
    };
    if let Some(d) = date
        && !text.contains(" dated ")
    {
        text.push_str(&format!(" dated {}", format::date(d)));
    }
    Ok(text)
}

/// The contract in the language `l`: «Договір № … від …», «Contract No. … dated …» or both.
pub(crate) fn contract_text_in(
    l: PrintLanguage,
    ctx: &PrintCtx<'_>,
    doc: &Document,
    field: &str,
) -> Result<String> {
    let uk = if l.has_uk() {
        contract_text(ctx, doc, field)?
    } else {
        String::new()
    };
    let en = if l.has_en() {
        contract_text_en(ctx, doc, field)?
    } else {
        String::new()
    };
    Ok(lang::lines(l, &uk, &en))
}

/// The default language of a document's forms for its counterparty: «Мова документів» of the
/// contract in `contract_field`, else of the counterparty, else bilingual for a nonresident
/// (`engine::print_party::document_language`).
pub(crate) fn document_language(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    contract_field: &str,
) -> Result<PrintLanguage> {
    engine::print_party::document_language(
        ctx,
        doc.header.read(TradeHeader::F.counterparty)?,
        doc.header
            .get_id(contract_field)?
            .map(engine::typed::Ref::new),
    )
}

/// Currency of the contract in the field `field` (UAH without one).
pub(crate) fn contract_currency(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    field: &str,
) -> Result<Currency> {
    let Some(id) = doc.header.get_id(field)? else {
        return Ok(Currency::UAH);
    };
    engine::fx::contract_currency_of(ctx, &id)
}

/// Details of the catalog item in the header field `field`, if set.
pub(crate) fn party_of(ctx: &PrintCtx<'_>, doc: &Document, field: &str) -> Result<Option<Party>> {
    match doc.header.get_id(field)? {
        Some(id) => Ok(Some(ctx.party(&id, doc.date)?)),
        None => Ok(None),
    }
}

/// The payment term: the `dueDate` field, else the document date plus the payment days of the
/// contract (when there are any).
pub(crate) fn due_date(ctx: &PrintCtx<'_>, doc: &Document) -> Result<String> {
    if let Some(d) = doc.header.read(TradeHeader::F.due_date)? {
        return Ok(format::date(d));
    }
    let read: &ReadCtx<'_> = ctx;
    Ok(crate::documents::common::contract_due_date(read, doc)?
        .map(|(d, _)| format::date(d))
        // saturate: no date: the text names none
        .unwrap_or_default())
}

/// The name of a warehouse, if the document has goods, with its materially responsible person on
/// the date of the document (the employee record on the card).
pub(crate) fn warehouse_of(
    ctx: &PrintCtx<'_>,
    doc: &Document,
) -> Result<(String, Option<Signatory>)> {
    match doc.header.read(TradeHeader::F.warehouse)? {
        Some(w) => {
            let item = ctx.catalog_item(&w.id())?;
            let mvo = item.data_draft::<WarehouseData>().strict()?.responsible;
            Ok((item.name, engine::people::signatory_of(ctx, mvo, doc.date)?))
        }
        None => Ok((String::new(), None)),
    }
}

/// The signature of a warehouse's materially responsible person for the role `role`: the position
/// on the date and the name from the person card.
pub(crate) fn storekeeper_signature(role: &str, responsible: Option<&Signatory>) -> Value {
    data::signatory_signature(role, responsible)
}

/// Printed name of a document type in references («Підстава: Видаткова накладна № …»): the
/// title of its main print form for trade documents, the type label otherwise.
pub(crate) fn printed_type_name(ctx: &PrintCtx<'_>, doc_type: &str) -> String {
    match doc_type {
        codes::CUSTOMER_INVOICE => "Рахунок на оплату".to_string(),
        codes::SALES_INVOICE => "Видаткова накладна".to_string(),
        codes::PURCHASE_RECEIPT => "Прибуткова накладна".to_string(),
        codes::CUSTOMER_RETURN | codes::SUPPLIER_RETURN => "Накладна на повернення".to_string(),
        codes::DEBT_OFFSET => "Акт взаємозаліку".to_string(),
        codes::SALES_ADJUSTMENT => "Акт коригування вартості поставки".to_string(),
        other => ctx
            .app()
            .document_meta(other)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| other.to_string()),
    }
}

/// `Видаткова накладна № РН-000001 від 10.03.2026` for a referenced document; a purchase
/// receipt also gets the number and date of the supplier's own document.
pub(crate) fn document_reference(ctx: &PrintCtx<'_>, id: &Id) -> Result<String> {
    let Some(doc) = ctx.document_opt(id)? else {
        return Ok(String::new());
    };
    let mut text = data::document_caption(&printed_type_name(ctx, &doc.doc_type), &doc);
    if doc.doc_type == codes::PURCHASE_RECEIPT {
        let incoming = incoming_document(&doc)?;
        if !incoming.is_empty() {
            text.push_str(&format!(" (накладна постачальника {incoming})"));
        }
    }
    Ok(text)
}

/// The supplier's own document of a purchase receipt: `№ 145 від 05.03.2026`.
pub(crate) fn incoming_document(doc: &Document) -> Result<String> {
    let h = crate::documents::purchase_receipt::PurchaseReceiptHeader::F;
    // saturate: a receipt without the supplier's number prints none
    let number = doc.header.read(h.supplier_number)?.unwrap_or_default();
    let date = doc.header.read(h.supplier_date)?;
    let mut text = String::new();
    if !number.trim().is_empty() {
        text.push_str(&format!("№ {}", number.trim()));
    }
    if let Some(d) = date {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&format!("від {}", format::date(d)));
    }
    Ok(text)
}

/// The signature of the organization's head for the role `role`: «Директор», or «Фізична особа —
/// підприємець» for an individual entrepreneur (`print::data::head_signature`; a ФОП has no
/// position of a director, ЦКУ ст. 50, 51) (unverified).
pub(crate) fn director_signature(role: &str, org: &Party) -> Value {
    data::head_signature(role, org)
}

/// The signature of the organization's chief accountant for the role `role`; `None` for an
/// individual entrepreneur with no accountant on the organization card: a ФОП keeps the records
/// personally and has no chief accountant (Закон № 996-XIV, ст. 8 — організація бухгалтерського
/// обліку власником; ст. 9 ч. 2 — підписують особи, відповідальні за операцію) (unverified). A
/// legal entity always gets the line (left blank to fill in by hand when unknown).
pub(crate) fn accountant_signature(role: &str, org: &Party) -> Option<Value> {
    if data::is_entrepreneur(org) && org.accountant.trim().is_empty() {
        return None;
    }
    Some(data::signature(
        role,
        "Головний бухгалтер",
        &org.accountant_name,
    ))
}

/// The four signatures of a two-sided act (two columns: our side on the left, the
/// counterparty on the right): the heads, then the chief accountants. The counterparty signs by
/// hand (its lines stay blank). A side without a chief accountant (an individual entrepreneur,
/// [`accountant_signature`]) gets blank lines instead of «Головний бухгалтер»; the row of the
/// accountants is left out when neither side has one.
pub(crate) fn act_signatures(our_role: &str, org: &Party, their_role: &str, cp: &Party) -> Value {
    let ours = director_signature(our_role, org);
    let theirs = data::signature(their_role, "", &engine::kernel::SignatoryName::BLANK);
    let our_accountant = accountant_signature("", org);
    let their_accountant = if data::is_entrepreneur(cp) {
        None
    } else {
        Some(data::signature(
            "",
            "Головний бухгалтер",
            &engine::kernel::SignatoryName::BLANK,
        ))
    };
    if our_accountant.is_none() && their_accountant.is_none() {
        return json!([ours, theirs]);
    }
    let blank = || data::signature("", "", &engine::kernel::SignatoryName::BLANK);
    json!([
        ours,
        theirs,
        our_accountant.unwrap_or_else(blank),
        their_accountant.unwrap_or_else(blank),
    ])
}

/// [`act_signatures`] in the language `l`; the roles are (Ukrainian, English).
pub(crate) fn act_signatures_in(
    l: PrintLanguage,
    our_role: (&str, &str),
    org: &Party,
    their_role: (&str, &str),
    cp: &Party,
) -> Value {
    let ours = lang::head_signature(l, our_role.0, our_role.1, org);
    let theirs = lang::blank_signature(l, their_role.0, their_role.1);
    let our_accountant = lang::accountant_signature(l, "", "", org);
    let their_accountant = if data::is_entrepreneur(cp) {
        None
    } else {
        Some(data::signature(
            "",
            &lang::lines(l, "Головний бухгалтер", "Chief Accountant"),
            &engine::kernel::SignatoryName::BLANK,
        ))
    };
    if our_accountant.is_none() && their_accountant.is_none() {
        return json!([ours, theirs]);
    }
    let blank = || data::signature("", "", &engine::kernel::SignatoryName::BLANK);
    json!([
        ours,
        theirs,
        our_accountant.unwrap_or_else(blank),
        their_accountant.unwrap_or_else(blank),
    ])
}

/// Footnote of the signature marked with `*`.
pub(crate) const RESPONSIBLE_NOTE: &str =
    "* Відповідальний за здійснення господарської операції і правильність її оформлення";

/// [`RESPONSIBLE_NOTE`] in English.
pub(crate) const RESPONSIBLE_NOTE_EN: &str =
    "* Responsible for the business transaction and the correctness of its documentation";

/// The power-of-attorney line under the signature of the receiving party.
pub(crate) const POWER_OF_ATTORNEY: &str = "за довіреністю № ____________ від ____________________";

/// [`POWER_OF_ATTORNEY`] in English.
pub(crate) const POWER_OF_ATTORNEY_EN: &str =
    "under power of attorney No. ____________ dated ____________________";

/// «за договором поставки № П-1 від 15.12.2025» for the contract text «Договір поставки № П-1 від
/// 15.12.2025» (the leading word is not repeated); «за контрактом № E-7» for «Контракт № E-7»;
/// «за договором <text>» otherwise. Empty for an empty text.
pub(crate) fn under_contract(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    for (word, phrase) in [("Договір", "за договором"), ("Контракт", "за контрактом")]
    {
        if let Some(rest) = text.strip_prefix(word)
            && (rest.is_empty() || rest.starts_with(' '))
        {
            return format!("{phrase}{rest}");
        }
    }
    format!("за договором {text}")
}

#[cfg(test)]
mod tests {
    use super::{Party, accountant_signature, act_signatures, director_signature, under_contract};
    use serde_json::json;

    /// An organization: a ФОП (`signatory` «ФОП …», as `PrintCtx::organization_in` fills it)
    /// or a legal entity, with or without a chief accountant in the card.
    fn org(fop: bool, accountant: &str) -> Party {
        Party {
            kind: engine::print::PartyKind::Organization,
            person: Some(if fop {
                engine::print::PartyPerson::Entrepreneur
            } else {
                engine::print::PartyPerson::Legal
            }),
            name: if fop {
                "ФОП Тестова Олена Іванівна"
            } else {
                "ТОВ «Приклад»"
            }
            .into(),
            director: "Тестова Олена Іванівна".into(),
            accountant: accountant.into(),
            // as `PrintCtx::organization_in` fills them
            director_name: engine::kernel::SignatoryName::of("Тестова Олена Іванівна"),
            accountant_name: engine::kernel::SignatoryName::of(accountant),
            signatory: if fop {
                "ФОП Олена ТЕСТОВА"
            } else {
                "Олена ТЕСТОВА"
            }
            .into(),
            ..Default::default()
        }
    }

    fn counterparty(kind: &str) -> Party {
        Party {
            kind: kind.into(),
            // Who the party is, as `PrintCtx::party` identifies it.
            person: Some(if kind == "FOP" {
                engine::print::PartyPerson::Entrepreneur
            } else {
                engine::print::PartyPerson::Legal
            }),
            ..Default::default()
        }
    }

    /// РН, рахунок і акт ФОП не підписує «Директор» і в рахунку немає рядка «Головний
    /// бухгалтер»: бухгалтера в картці ФОП немає.
    #[test]
    fn an_entrepreneur_signs_without_a_director_and_a_chief_accountant() {
        let fop = org(true, "");
        assert_eq!(
            director_signature("Від постачальника*", &fop),
            json!({"role": "Від постачальника*", "position": "Фізична особа — підприємець",
                   "name": "Олена ТЕСТОВА"})
        );
        assert_eq!(accountant_signature("Головний бухгалтер", &fop), None);
        // A ФОП with an accountant in the card keeps the line.
        assert_eq!(
            accountant_signature("", &org(true, "Шевченко Марія Петрівна")),
            Some(json!({"role": "", "position": "Головний бухгалтер", "name": "Марія ШЕВЧЕНКО"}))
        );
        // A legal entity: «Директор»; the accountant line is printed even when unknown (blank).
        let legal = org(false, "");
        assert_eq!(
            director_signature("Керівник", &legal)["position"],
            "Директор"
        );
        assert_eq!(
            accountant_signature("", &legal),
            Some(json!({"role": "", "position": "Головний бухгалтер", "name": ""}))
        );
    }

    #[test]
    fn two_sided_acts_of_an_entrepreneur() {
        let blank = json!({"role": "", "position": "", "name": ""});
        // A ФОП and a legal counterparty: blank lines on our side, and the counterparty's chief
        // accountant stays in its column.
        let s = act_signatures("Від ФОП", &org(true, ""), "Від ТОВ", &counterparty("LEGAL"));
        assert_eq!(s[0]["position"], "Фізична особа — підприємець");
        assert_eq!(s[1], json!({"role": "Від ТОВ", "position": "", "name": ""}));
        assert_eq!(s[2], blank);
        assert_eq!(s[3]["position"], "Головний бухгалтер");
        // Two entrepreneurs: no row of accountants at all.
        let s = act_signatures("Від ФОП", &org(true, ""), "Від ФОП 2", &counterparty("FOP"));
        assert_eq!(s.as_array().map(Vec::len), Some(2));
        // A legal entity and a ФОП counterparty: our chief accountant, and blank lines opposite.
        let s = act_signatures(
            "Від ТОВ",
            &org(false, "Шевченко Марія Петрівна"),
            "Від ФОП",
            &counterparty("FOP"),
        );
        assert_eq!(s[0]["position"], "Директор");
        assert_eq!(s[2]["name"], "Марія ШЕВЧЕНКО");
        assert_eq!(s[3], blank);
    }

    #[test]
    fn contract_phrases() {
        assert_eq!(
            under_contract("Договір поставки № П-1 від 15.12.2025"),
            "за договором поставки № П-1 від 15.12.2025"
        );
        assert_eq!(under_contract("Контракт № E-7"), "за контрактом № E-7");
        assert_eq!(
            under_contract("№ 12 від 01.02.2026"),
            "за договором № 12 від 01.02.2026"
        );
        assert_eq!(
            under_contract("Договірна ціна"),
            "за договором Договірна ціна"
        );
        assert_eq!(under_contract(""), "");
    }
}
