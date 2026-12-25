//! Reads the DPS forms of an incoming tax invoice and adjustment (J/F1201016, J/F1201216): the
//! files of an import (ZIP), and the fields of a form and its rows into [`Parsed`] ([`super`]
//! checks them and creates the documents).

use chrono::NaiveDate;
use regforms::PreviousForm;

use engine::core_catalogs::CounterpartyKind;
use engine::platform::zip::{Limits, ZipError, ZipReader};
use engine::typed::TypedRow;
use engine::vat::VatRate;
use kernel::NetAmount;

use super::*;
use crate::invoices::documents::rows::{self as doc_rows, InvoiceQty, InvoiceRow};
use crate::model::codes::{AdjustmentReason, RowReason};

/// The refusal of a request over its `limits` (1001 on the file it stopped at): the bounds, to
/// split the files.
fn too_large(limits: Limits, index: usize, file: &str) -> Error {
    const MIB: u64 = 1024 * 1024;
    Error::field(
        format!("files[{index}].base64"),
        format!(
            "Імпорт завеликий, зупинено на файлі «{file}». За один раз — до {} МБ і {} файлів \
             після розпакування, один файл — до {} МБ; архів з надмірним стисненням не \
             читається. Розділіть файли на кілька імпортів",
            limits.total_bytes / MIB,
            limits.entries,
            limits.entry_bytes / MIB,
        ),
    )
}

/// The files of a request, with each ZIP opened into its files; a file that cannot be read gets its
/// own error row. The `limits` apply to the whole request: its files and archives share them, so
/// many archives unpack no more than one does, and nothing of a request that exceeds them is
/// imported.
pub(super) fn expand_all(
    files: &[ImportFile],
    limits: Limits,
) -> Result<Vec<std::result::Result<ImportFile, Box<ImportRow>>>> {
    let mut left = limits;
    let mut out = Vec::new();
    for (i, file) in files.iter().enumerate() {
        let read = expand(file, left).map_err(|TooLarge| too_large(limits, i, &file.name))?;
        left.entries = left.entries.saturating_sub(read.files);
        left.total_bytes = left.total_bytes.saturating_sub(read.bytes);
        out.extend(read.rows);
    }
    Ok(out)
}

/// A file of the request exceeds what is left of its limits.
struct TooLarge;

/// What a file of the request gave, and what it took of the bounds.
struct Expanded {
    rows: Vec<std::result::Result<ImportFile, Box<ImportRow>>>,
    files: usize,
    bytes: u64,
}

/// Returns the files of `file` within what is `left` of the bounds; a ZIP (of the Електронний
/// кабінет, of M.E.Doc) gives its XML files.
fn expand(file: &ImportFile, left: Limits) -> std::result::Result<Expanded, TooLarge> {
    let size = |bytes: &[u8]| u64::try_from(bytes.len()).map_err(|_| TooLarge);
    if !file.bytes.starts_with(b"PK\x03\x04") {
        let bytes = size(&file.bytes)?;
        if left.entries == 0 || bytes > left.entry_bytes.min(left.total_bytes) {
            return Err(TooLarge);
        }
        return Ok(Expanded {
            rows: vec![Ok(file.clone())],
            files: 1,
            bytes,
        });
    }
    // A zip bomb is refused on the bytes it unpacks, before any of them is a document.
    let entries = engine::platform::zip::read_zip(&file.bytes, left).and_then(ZipReader::files);
    let (files, mut bytes) = match &entries {
        Ok(entries) => (entries.len(), 0),
        // An archive that does not read may have unpacked up to its damaged part: taken as unpacked
        // at the greatest ratio, or many damaged ones would unpack without a bound.
        Err(_) => (
            1,
            size(&file.bytes)?
                .saturating_mul(left.ratio)
                .min(left.entry_bytes),
        ),
    };
    for (_, entry) in entries.iter().flatten() {
        bytes += size(entry)?;
    }
    let rows = match entries {
        Ok(entries) => {
            let xml: Vec<_> = entries
                .into_iter()
                .filter(|(n, _)| n.to_ascii_lowercase().ends_with(".xml"))
                .map(|(n, bytes)| {
                    Ok(ImportFile {
                        name: format!("{}/{n}", file.name),
                        bytes,
                        registration_date: file.registration_date,
                    })
                })
                .collect();
            if xml.is_empty() {
                vec![Err(Box::new(ImportRow::new(&file.name).done(
                    ImportOutcome::Error,
                    Some("В архіві немає файлів XML".to_string()),
                )))]
            } else {
                xml
            }
        }
        Err(ZipError::TooLarge) => return Err(TooLarge),
        Err(ZipError::Corrupt | ZipError::Encrypted) => {
            vec![Err(Box::new(ImportRow::new(&file.name).done(
                ImportOutcome::Error,
                Some("Архів ZIP не прочитано: він пошкоджений або зашифрований".to_string()),
            )))]
        }
    };
    Ok(Expanded { rows, files, bytes })
}

/// A text field of a card, trimmed: `""` if blank; a malformed stored value is an error naming the
/// field.
pub(super) fn text_of(
    data: &Row,
    field: engine::typed::FieldId<String, impl Sized>,
) -> Result<String> {
    Ok(data
        .read(field)?
        .map(|s| s.trim().to_string())
        // saturate: a blank text of a card is blank (the doc above)
        .unwrap_or_default())
}

/// A date of the DPS documents: `ДДММРРРР` (`DGDate`).
pub(super) fn dps_date(text: Option<&str>) -> Option<NaiveDate> {
    // saturate: a text that is not a date is none: the caller reports the date as missing (HFILL, HPODFILL)
    NaiveDate::parse_from_str(text?.trim(), "%d%m%Y").ok()
}

/// The amount of the form with the given tag: a blank cell is zero (a form leaves a zero total
/// blank), and text that is not a number is an error of the file.
pub(super) fn amount(f: &PreviousForm, tag: &str) -> std::result::Result<Amount, String> {
    match f.text(tag).map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(Amount::ZERO),
        Some(t) => t
            .parse()
            .map_err(|_| format!("У файлі в полі {tag} не число: «{t}»")),
    }
}

/// The number in a non-blank cell of the table (`tag`, row `n`); text that is not a number is an
/// error of the file.
pub(super) fn decimal(
    f: &PreviousForm,
    tag: &str,
    n: u32,
) -> std::result::Result<Option<Decimal>, String> {
    let Some(t) = f.cell(tag, n) else {
        return Ok(None);
    };
    let t = t.trim();
    if t.is_empty() {
        return Ok(None);
    }
    t.parse()
        .map(Some)
        .map_err(|_| format!("У файлі в рядку {n} у полі {tag} не число: «{t}»"))
}

/// The number of a cell of the table, zero when it is blank (the forms do not write zeros).
fn cell(f: &PreviousForm, tag: &str, n: u32) -> std::result::Result<Decimal, String> {
    // saturate: a blank cell of a form is zero; a text that is not a number is an error above
    Ok(decimal(f, tag, n)?.unwrap_or(Decimal::ZERO))
}

/// The sum of the cells of a column in the rows `rows` ([`cell`]).
fn cells<'a>(
    f: &PreviousForm,
    tag: &str,
    rows: impl IntoIterator<Item = &'a u32>,
) -> std::result::Result<Decimal, String> {
    let mut sum = Decimal::ZERO;
    for n in rows {
        sum += cell(f, tag, *n)?;
    }
    Ok(sum)
}

/// The rate of a row of our documents for the code of графа 8 (`RXXXXG008`): 20, 7, 14, 901
/// (0 % export), 902 (0 % on the customs territory), 903 (exempt).
pub(super) fn rate_of(code: &str) -> Option<VatRate> {
    Some(match code.trim() {
        "20" => VatRate::Twenty,
        "7" => VatRate::Seven,
        "14" => VatRate::Fourteen,
        "901" => VatRate::ZeroExport,
        "902" => VatRate::ZeroDomestic,
        "903" => VatRate::Exempt,
        _ => return None,
    })
}

/// The number of a document of the seller: the sequential number and, after the fraction, the
/// code of п. 6 Порядку № 1307 (`HNUM1`; «5», «6», «7»).
pub(super) fn number_of(f: &PreviousForm, num: &str, code: &str) -> Option<String> {
    let n = f.text(num)?.trim().to_string();
    Some(
        match f.text(code).map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) => format!("{n}/{c}"),
            None => n,
        },
    )
}

/// A row of the table of a document from the cells `n` of the file: its description, code, VAT rate
/// and benefit code. The caller sets the quantity, the price and the amounts, and uses `sign` to
/// turn the signed change of an adjustment into its absolute value.
pub(super) fn table_row(f: &PreviousForm, n: u32) -> Result<Row> {
    let cell = |tag: &str| {
        f.cell(tag, n)
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    };
    let f = InvoiceRow::F;
    let mut row = Row::new();
    doc_rows::set_taken(
        &mut row,
        f.description,
        // saturate: a row without a description in the file has none (графа 3)
        cell("RXXXXG3S").unwrap_or_default(),
    );
    if let Some(code) = cell("RXXXXG4").or_else(|| cell("RXXXXG33")) {
        doc_rows::set_taken(&mut row, f.uktzed, code);
    }
    // saturate: a row without the code of the rate: blank, refused right below as an unknown code
    let rate_code = cell("RXXXXG008").unwrap_or_default();
    let rate = rate_of(&rate_code).ok_or_else(|| {
        Error::validation(format!(
            "Рядок {n}: невідомий код ставки ПДВ «{rate_code}» (графа 8: 20, 7, 14, 901, 902, 903)"
        ))
    })?;
    doc_rows::set_taken(&mut row, f.vat_rate, rate);
    if let Some(b) = cell("RXXXXG009") {
        doc_rows::set_taken(&mut row, f.benefit_code, b);
    }
    Ok(row)
}

/// A tax invoice or an adjustment read from a file.
pub(super) struct Parsed {
    pub(super) adjustment: bool,
    pub(super) number: String,
    pub(super) date: NaiveDate,
    pub(super) seller: String,
    pub(super) seller_ipn: String,
    pub(super) seller_tin: String,
    pub(super) seller_kind: CounterpartyKind,
    pub(super) buyer_ipn: String,
    pub(super) buyer: String,
    /// Sum with VAT and VAT of the file (розділ А), with the sign of an adjustment.
    pub(super) total: Amount,
    pub(super) vat: Amount,
    pub(super) rows: Vec<Row>,
    /// The adjusted tax invoice: (number, date).
    pub(super) adjusted: Option<(String, NaiveDate)>,
    /// `INCREASE` / `DECREASE` and the reason of an adjustment.
    pub(super) increase: bool,
    pub(super) reason: AdjustmentReason,
    /// Set for a change of the nomenclature (код причини 104): the rows keep their own signs and
    /// rates, the row of the invoice with «−» and the new rows with «+».
    pub(super) nomenclature: bool,
}

pub(super) fn parse(code: &str, f: &PreviousForm) -> std::result::Result<Parsed, String> {
    let adjustment = ADJUSTMENT_FORMS.contains(&code);
    let number =
        number_of(f, "HNUM", "HNUM1").ok_or("У файлі немає порядкового номера документа (HNUM)")?;
    let date = dps_date(f.text("HFILL")).ok_or("У файлі немає дати складання (HFILL)")?;
    // saturate: a tag the file does not have is blank; the checks of the import report a blank code
    let tin = f.text("HTINSEL").unwrap_or_default().trim().to_string();
    let seller_kind = match f.text("HKS").map(str::trim) {
        Some("2") => CounterpartyKind::Fop,
        _ if tin.len() == 10 => CounterpartyKind::Fop,
        _ => CounterpartyKind::Legal,
    };
    let mut p = Parsed {
        adjustment,
        number,
        date,
        // saturate: a tag the file does not have is blank; the checks of the import report a blank
        // code
        seller: f.text("HNAMESEL").unwrap_or_default().trim().to_string(),
        // saturate: a tag the file does not have is blank; the checks of the import report a blank
        // code
        seller_ipn: f.text("HKSEL").unwrap_or_default().trim().to_string(),
        seller_tin: tin,
        seller_kind,
        // saturate: a tag the file does not have is blank; the checks of the import report a blank
        // code
        buyer_ipn: f.text("HKBUY").unwrap_or_default().trim().to_string(),
        // saturate: a tag the file does not have is blank
        buyer: f.text("HNAMEBUY").unwrap_or_default().trim().to_string(),
        total: Amount::ZERO,
        vat: Amount::ZERO,
        rows: Vec::new(),
        adjusted: None,
        increase: false,
        reason: AdjustmentReason::Other,
        nomenclature: false,
    };
    let rownums: std::collections::BTreeSet<u32> = f
        .column("RXXXXG3S")
        .into_iter()
        .map(|(r, _)| r)
        .chain(f.column("RXXXXG010").into_iter().map(|(r, _)| r))
        .collect();
    if !adjustment {
        p.total = amount(f, "R04G11")?;
        p.vat = amount(f, "R03G11")?;
        for n in rownums {
            let mut row = table_row(f, n).map_err(|e| e.to_string())?;
            let r = InvoiceRow::F;
            let base = cell(f, "RXXXXG010", n)?;
            doc_rows::set(
                &mut row,
                r.amount,
                NetAmount::from_amount(Amount::new(base)),
            );
            if let Some(q) = decimal(f, "RXXXXG5", n)? {
                doc_rows::set(&mut row, r.qty, InvoiceQty::of(q));
            }
            if let Some(pr) = decimal(f, "RXXXXG6", n)? {
                doc_rows::set(&mut row, r.price, doc_rows::InvoicePrice::of(pr));
            }
            doc_rows::set(&mut row, r.vat, Amount::new(cell(f, "RXXXXG11_10", n)?));
            p.rows.push(row);
        }
        return Ok(p);
    }
    // розрахунок коригування: розділ А with the sign of the change (п. 23 Порядку № 1307)
    p.vat = amount(f, "R001G03")?;
    let base_sum = cells(f, "RXXXXG010", &rownums)?;
    p.total = Amount::new(base_sum) + p.vat;
    p.increase = if p.vat.is_zero() {
        base_sum > Decimal::ZERO
    } else {
        p.vat.is_positive()
    };
    let adjusted_number = number_of(f, "HPODNUM", "HPODNUM1")
        .ok_or("У файлі РК немає номера податкової накладної, що коригується (HPODNUM)")?;
    let adjusted_date = dps_date(f.text("HPODFILL"))
        .ok_or("У файлі РК немає дати податкової накладної, що коригується (HPODFILL)")?;
    p.adjusted = Some((adjusted_number, adjusted_date));
    // Collects the groups of correction (графа 2.2): the row of the invoice with «−» and the new
    // row make one change, and a row without a group is a separate change.
    let mut groups: Vec<(String, Vec<u32>)> = Vec::new();
    let mut index_of: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for n in &rownums {
        let g = f
            .cell("RXXXXG22", *n)
            .map(|t| t.trim().to_string())
            .unwrap_or_else(|| format!("row{n}"));
        let at = *index_of.entry(g.clone()).or_insert(groups.len());
        match groups.get_mut(at) {
            Some((_, v)) => v.push(*n),
            None => groups.push((g, vec![*n])),
        }
    }
    let first_code = f
        .column("RXXXXG21")
        .into_iter()
        .map(|(_, t)| t.trim().to_string())
        .next()
        // saturate: a file without the codes of the reasons (графа 21) gives a blank code, and the
        // reason is then «other»
        .unwrap_or_default();
    p.reason = match RowReason::parse(first_code.as_str()) {
        Some(RowReason::Price) => AdjustmentReason::Price,
        Some(RowReason::Qty) => AdjustmentReason::Qty,
        Some(RowReason::Return) => AdjustmentReason::Return,
        Some(RowReason::Error) => AdjustmentReason::Error,
        Some(RowReason::Nomenclature) => AdjustmentReason::Nomenclature,
        Some(
            RowReason::Consolidated1985
            | RowReason::Consolidated1991
            | RowReason::Consolidated2014
            | RowReason::FreeSupply,
        )
        | None => AdjustmentReason::Other,
    };
    // A change of the nomenclature (код 104) puts rows of different rates into one group, so each
    // row is kept as the file has it, with its sign (Порядок № 1307 п. 21, 23).
    if p.reason == AdjustmentReason::Nomenclature {
        p.nomenclature = true;
        let r = InvoiceRow::F;
        for n in &rownums {
            let mut row = table_row(f, *n).map_err(|e| e.to_string())?;
            let base = cell(f, "RXXXXG010", *n)?;
            doc_rows::set(
                &mut row,
                r.amount,
                NetAmount::from_amount(Amount::new(base)),
            );
            doc_rows::set(&mut row, r.vat, Amount::new(cell(f, "RXXXXG11_10", *n)?));
            if let Some(q) = decimal(f, "RXXXXG5", *n)? {
                doc_rows::set(&mut row, r.qty, InvoiceQty::of(q.abs()));
            }
            if let Some(pr) = decimal(f, "RXXXXG6", *n)? {
                doc_rows::set(&mut row, r.price, doc_rows::InvoicePrice::of(pr.abs()));
            }
            p.rows.push(row);
        }
        return Ok(p);
    }
    let sign = if p.increase {
        Decimal::ONE
    } else {
        -Decimal::ONE
    };
    for (_, ns) in groups {
        // saturate: a group has at least one row
        let last = *ns.last().unwrap_or(&0);
        let mut row = table_row(f, last).map_err(|e| e.to_string())?;
        let base = cells(f, "RXXXXG010", &ns)?;
        let vat = cells(f, "RXXXXG11_10", &ns)?;
        if (base * sign).is_sign_negative() && !base.is_zero() {
            return Err(
                "Рядки РК змінюють обсяг у різні боки: такий розрахунок коригування імпортується лише вручну"
                    .to_string(),
            );
        }
        let r = InvoiceRow::F;
        doc_rows::set(
            &mut row,
            r.amount,
            NetAmount::from_amount(Amount::new(base * sign)),
        );
        doc_rows::set(&mut row, r.vat, Amount::new(vat * sign));
        // The change of the quantity at one price (codes 102, 103): графа 7 with the sign.
        let qty = cells(f, "RXXXXG5", &ns)?;
        let mut prices = std::collections::BTreeSet::new();
        for n in &ns {
            if let Some(pr) = decimal(f, "RXXXXG6", *n)? {
                prices.insert(pr);
            }
        }
        if !qty.is_zero()
            && prices.len() == 1
            && let Some(&pr) = prices.iter().next()
        {
            doc_rows::set(&mut row, r.qty, InvoiceQty::of((qty * sign).abs()));
            doc_rows::set(&mut row, r.price, doc_rows::InvoicePrice::of(pr));
        }
        p.rows.push(row);
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write as _};

    use super::*;

    fn zip_of(parts: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in parts {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn file(name: &str, bytes: Vec<u8>) -> ImportFile {
        ImportFile {
            name: name.to_string(),
            bytes,
            registration_date: None,
        }
    }

    /// The names of the files a request gives, or the field and the text of its rejection.
    fn expanded(
        files: &[ImportFile],
        limits: Limits,
    ) -> std::result::Result<Vec<String>, (String, String)> {
        match expand_all(files, limits) {
            Ok(rows) => Ok(rows
                .into_iter()
                .map(|r| match r {
                    Ok(f) => f.name,
                    Err(row) => format!("{}: {}", row.file, row.message.unwrap_or_default()),
                })
                .collect()),
            Err(Error::Validation { messages }) => {
                let m = messages.first().unwrap();
                Err((m.field.clone(), m.message.clone()))
            }
            Err(e) => panic!("{e}"),
        }
    }

    /// Each archive is within the limits, but the archives of a request together are not: the
    /// request is rejected at the one that goes over, however many archives it has.
    #[test]
    fn the_archives_of_a_request_share_its_bounds() {
        let ten = Limits {
            total_bytes: 25,
            entries: 5,
            ..Limits::TAX_INVOICES
        };
        let archive = |n: u32| {
            file(
                &format!("{n}.zip"),
                zip_of(&[("a.xml", &[b'x'; 5]), ("b.xml", &[b'y'; 5])]),
            )
        };
        assert_eq!(
            expanded(&[archive(1), archive(2)], ten),
            Ok(vec![
                "1.zip/a.xml".into(),
                "1.zip/b.xml".into(),
                "2.zip/a.xml".into(),
                "2.zip/b.xml".into(),
            ])
        );
        // 30 bytes of 25
        let (field, text) = expanded(&[archive(1), archive(2), archive(3)], ten).unwrap_err();
        assert_eq!(field, "files[2].base64");
        assert!(text.contains("зупинено на файлі «3.zip»"), "{text}");
        // Six files of five, the bytes within the bounds.
        let small = |n: u32| {
            file(
                &format!("{n}.zip"),
                zip_of(&[("a.xml", b"x"), ("b.xml", b"y")]),
            )
        };
        assert_eq!(
            expanded(&[small(1), small(2), small(3)], ten)
                .unwrap_err()
                .0,
            "files[2].base64"
        );
    }

    /// Files given without an archive count against the same limits.
    #[test]
    fn plain_files_take_of_the_same_bounds() {
        let two = Limits {
            entries: 2,
            total_bytes: 10,
            ..Limits::TAX_INVOICES
        };
        let plain = |n: usize| file("a.xml", vec![b'x'; n]);
        assert_eq!(expanded(&[plain(5), plain(5)], two).unwrap().len(), 2);
        assert_eq!(
            expanded(&[plain(5), plain(6)], two).unwrap_err().0,
            "files[1].base64"
        );
        assert_eq!(
            expanded(&[plain(1), plain(1), plain(1)], two)
                .unwrap_err()
                .0,
            "files[2].base64"
        );
    }

    /// 64 MiB of zeros in 64 KiB: refused, and the files before it are not imported either.
    #[test]
    fn a_zip_bomb_refuses_the_request() {
        let zeros = vec![0u8; 64 * 1024 * 1024];
        let bomb = zip_of(&[("bomb.xml", &zeros)]);
        assert!(bomb.len() < 1024 * 1024, "{}", bomb.len());
        let (field, _) = expanded(
            &[file("a.xml", b"<a/>".to_vec()), file("bomb.zip", bomb)],
            Limits::TAX_INVOICES,
        )
        .unwrap_err();
        assert_eq!(field, "files[1].base64");
    }

    /// A damaged archive still gets its error row but counts against the limits.
    #[test]
    fn damaged_archives_take_of_the_bounds() {
        let limits = Limits {
            total_bytes: 1500,
            entry_bytes: 1000,
            ..Limits::TAX_INVOICES
        };
        let damaged = || file("bad.zip", b"PK\x03\x04 not an archive".to_vec());
        assert_eq!(
            expanded(&[damaged()], limits).unwrap(),
            vec!["bad.zip: Архів ZIP не прочитано: він пошкоджений або зашифрований"]
        );
        assert_eq!(
            expanded(&[damaged(), file("a.xml", vec![b'x'; 501])], limits)
                .unwrap_err()
                .0,
            "files[1].base64"
        );
    }
}
