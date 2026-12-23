//! Fills a declaration from the data: the rows (and, for a clarifying one, the rows of the
//! correction against the filed one, п. 50.1 ПКУ), КВЕД, annex 1, the form and the deadlines.

use engine::prelude::*;
use engine::typed::{FieldSet, Kind, Ref, TypedRow};
use kernel::Rounding;

use super::is_filed;
use super::model::{
    DeclDocType, DeclKvedLine, DeclRowLine, DeclarationHeader, DeclarationTables, EsvAnnexLine,
    LegalDeclaration,
};
use crate::documents::put_flag;
use crate::domain::decl_period::DeclPeriod;
use crate::domain::declaration::{DeclRows, Lines, Meaning};
use crate::model::declaration_rows::DeclarationBlank;
use crate::queries::declaration::{self, Declaration};

/// The rows of a declaration document, in the form of its type.
pub fn rows_of(doc: &Document) -> Result<DeclRows> {
    let rows = doc.table_draft(DeclarationTables::F.rows).strict()?;
    // A row keeps its amount even when it is 0 (`fill_document`); a blank one is 0.
    DeclRows::parse(
        doc.doc_type == LegalDeclaration::CODE,
        rows.into_iter()
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            .map(|r| (r.code, r.value.unwrap_or(Amount::ZERO))),
    )
}

/// The correction rows of a clarifying declaration against the filed one (п. 50.1 ПКУ). For the
/// single tax payable: the filed amount, the current one, the increase, the decrease, the 3 % fine
/// (`penalty`) and 0 in the last line of the section. For the military levy payable: the filed
/// amount, the current one, the increase, the decrease.
fn correct<F: DeclarationBlank>(
    rows: &mut Lines<F>,
    filed: &Lines<F>,
    penalty: impl Fn(Amount) -> Amount,
) {
    let (was, now) = (filed.get(&F::TAX_PAYABLE), rows.get(&F::TAX_PAYABLE));
    let more = (now - was).max_of(Amount::ZERO);
    let less = (was - now).max_of(Amount::ZERO);
    for (line, v) in
        F::TAX_CORRECTION
            .into_iter()
            .zip([was, now, more, less, penalty(more), Amount::ZERO])
    {
        rows.set(line, v);
    }
    let (was, now) = (filed.get(&F::LEVY_PAYABLE), rows.get(&F::LEVY_PAYABLE));
    for (line, v) in F::LEVY_CORRECTION.into_iter().zip([
        was,
        now,
        (now - was).max_of(Amount::ZERO),
        (was - now).max_of(Amount::ZERO),
    ]) {
        rows.set(line, v);
    }
}

/// The year and period of a stored declaration document; `None` if not filled. A value that cannot
/// be read is an error ([`super::stored_field`]).
pub fn period_of(doc: &Document) -> Result<Option<(i64, DeclPeriod)>> {
    let h = DeclarationHeader::F;
    Ok(
        match (
            super::stored_field(doc, h.year)?,
            super::stored_field(doc, h.period_type)?,
        ) {
            (Some(y), Some(p)) => Some((y, p)),
            _ => None,
        },
    )
}

/// The filed declaration that a clarifying one corrects: the latest posted «Подано» document of the
/// same period other than this one. It is searched among the type's posted declarations dated from
/// the first day of the declaration's year on (a declaration of a period of the year is dated in it
/// or later), through the period index of documents (the form checks it).
fn filed_before(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Id>> {
    let period = period_of(doc)?;
    let year = year_of(doc)?;
    let from = year.first_day();
    let mut found = None;
    for d in ctx.documents_of_period(&doc.org, &doc.doc_type, from, kernel::dates::OPEN_END)? {
        if d.id != doc.id && is_filed(ctx, &d)? && period_of(&d)? == period {
            found = Some(d.id);
        }
    }
    Ok(found)
}

/// The year of the declaration; a blank or wrong one is an error of its field.
fn year_of(doc: &Document) -> Result<kernel::Year> {
    let f = DeclarationHeader::F;
    crate::domain::calendar::year_of_field(
        doc.header.read(f.year)?,
        f.year.name(),
        "Некоректний рік",
    )
}

/// The error for a form of the other kind of organization (наказ № 578: a ФОП files F0103309 /
/// F0103407, a legal entity J0103509); `None` if the form matches its kind.
fn other_kind(legal: bool, doc: &Document) -> Option<&'static str> {
    if legal == (doc.doc_type == LegalDeclaration::CODE) {
        return None;
    }
    Some(if legal {
        "Організація — юридична особа: складіть «Декларацію платника єдиного податку (юридична особа)» (форма J0103509)"
    } else {
        "Організація — фізична особа — підприємець: складіть «Декларацію платника єдиного податку» (форма F0103309 або F0103407)"
    })
}

/// The error for a clarifying declaration with no filed one for its period (п. 50.1 ПКУ).
fn no_filed(p: DeclPeriod, year: kernel::Year) -> String {
    format!(
        "За {} немає поданої декларації: уточнююча складається після звітної (п. 50.1 ПКУ)",
        p.label_of(year)
    )
}

/// What a fill of a declaration needs, checked: the year and the period, whether it is a
/// clarifying one and the filed declaration it corrects.
struct Ready {
    year: kernel::Year,
    period: DeclPeriod,
    clarifying: bool,
    /// The filed declaration of the period a clarifying one corrects.
    filed: Option<Id>,
}

/// The checks of every fill of a declaration, in one place for «Заповнити за даними обліку»
/// ([`fill_check`]) and [`fill_document`] (the form, the print, a new draft). The year and period
/// are given (a blank or unknown one is the error of its field). The form is that of the
/// organization's kind (наказ № 578: a ФОП files F0103309 / F0103407, a legal entity J0103509, by
/// its card). A clarifying declaration has the filed one of its period (п. 50.1 ПКУ; by the headers
/// of the type's declarations).
fn ready(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Ready> {
    let f = DeclarationHeader::F;
    let year = year_of(doc)?;
    // An unknown code is the error of its field («недопустиме значення»), not «Оберіть звітний
    // період» and not a reporting declaration.
    let period = doc
        .header
        .read(f.period_type)?
        .ok_or_else(|| Error::field(f.period_type.name(), "Оберіть звітний період"))?;
    let legal =
        crate::model::status::org_kind(ctx, &doc.org)? == engine::core_catalogs::OrgKind::Legal;
    if let Some(text) = other_kind(legal, doc) {
        return Err(Error::business(text));
    }
    // A clarifying declaration uses all the data (the later refunds of advances of the period); a
    // reporting one shows the period as it stood at its end.
    let clarifying = doc.header.read(f.doc_type)? == Some(DeclDocType::Clarifying);
    let filed = if clarifying {
        Some(filed_before(ctx, doc)?.ok_or_else(|| Error::business(no_filed(period, year)))?)
    } else {
        None
    };
    Ok(Ready {
        year,
        period,
        clarifying,
        filed,
    })
}

/// Whether «Заповнити за даними обліку» can run on `doc`, the declared cheap check of the type
/// (`DocumentType::fill_check`): the checks of every fill ([`ready`]) pass and the declaration is
/// not filed with the ДПС yet (п. 50.1 ПКУ: a filed one is not changed; the stored document is read
/// by its key).
pub(super) fn fill_check(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<()> {
    ready(ctx, doc)?;
    if let Some(stored) = ctx.document_opt(&doc.id)?
        && is_filed(ctx, &stored)?
    {
        return Err(Error::business(super::filed_text(&stored)));
    }
    Ok(())
}

/// Fills the document from the data: rows, КВЕД, annex 1, form, deadlines.
pub fn fill_document(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<Declaration> {
    let f = DeclarationHeader::F;
    let Ready {
        year,
        period: p,
        clarifying,
        filed,
    } = ready(ctx, doc)?;
    let mut d = declaration::declaration_of_form(ctx, &doc.org, year, p, clarifying)?;
    if let Some(filed) = filed {
        let filed = rows_of(&ctx.document(&filed)?)?;
        // п. 50.1 ПКУ: штраф — частка суми недоплати (норма ядра tax_self_correction_penalty_rate
        // на дату уточнюючої декларації); з 01.08.2023 до припинення воєнного стану не
        // застосовується (пп. 69.38 підрозд. 10 розд. XX ПКУ — параметр законодавства
        // `tax_self_correction_relief` на ту саму дату)
        let rate = engine::norms::keys::TAX_SELF_CORRECTION_PENALTY_RATE
            .on(ctx, doc.date)?
            .as_percent();
        let exempt = engine::norms::keys::TAX_SELF_CORRECTION_RELIEF.in_force(ctx, doc.date)?;
        let penalty = |more: Amount| {
            if exempt {
                Amount::ZERO
            } else {
                more.percent(rate, Rounding::Kopeck)
            }
        };
        // F0103309: розд. ЄП — рядки 15–20, ВЗ — 26–29; J0103509: розд. IV — рядки 13–18,
        // розд. V — 22–25 (бланк наказу № 578 у ред. № 57)
        match (&mut d.rows, &filed) {
            (DeclRows::Fop(rows), DeclRows::Fop(filed)) => correct(rows, filed, penalty),
            (DeclRows::Legal(rows), DeclRows::Legal(filed)) => correct(rows, filed, penalty),
            (DeclRows::Fop(_) | DeclRows::Legal(_), DeclRows::Fop(_) | DeclRows::Legal(_)) => {
                return Err(Error::internal(
                    "подана декларація має бланк іншого виду, ніж уточнююча",
                ));
            }
        }
    }
    let lines = d.rows.lines();
    for (l, view) in d.lines.iter_mut().zip(&lines) {
        l.value = view.value;
    }
    let t = DeclarationTables::F;
    let rows: Vec<DeclRowLine> = lines
        .iter()
        .map(|l| DeclRowLine {
            code: Some(l.code.to_string()),
            line_number: Some(l.number.to_string()),
            label: Some(l.label.to_string()),
            value: l.value,
        })
        .collect();
    write_rows(doc, t.rows.name(), &rows, |row, r| {
        // The value is written also when it is zero, as the stored rows have it.
        row.write(DeclRowLine::F.value, r.value);
    });
    // Row 10 is the КВЕД of the period's income merged with the accountant's edits: a row marked
    // «Не включати» stays excluded after a refill, and a row added by hand (a КВЕД picked in the
    // column «КВЕД») stays in.
    let computed = declaration::used_kveds(ctx, &doc.org, year, p)?;
    // saturate(input): `fill_document` reads the input of a form, a card or a draft before it is
    // saved; the generic check on saving names a malformed field
    let old = doc.table_draft(t.kveds).value;
    let excluded = |code: &str| {
        old.iter()
            // saturate: a row without a code matches no code
            .any(|r| r.excluded == Some(true) && r.code.as_deref().unwrap_or("") == code)
    };
    let mut table: Vec<DeclKvedLine> = computed
        .iter()
        .map(|(c, n, m)| DeclKvedLine {
            kved: None,
            code: Some(c.clone()),
            name: Some(n.clone()),
            main: *m,
            excluded: excluded(c),
            manual: false,
        })
        .collect();
    for r in &old {
        // A row added by hand is one with a picked КВЕД, or a manual row kept from an earlier fill.
        let picked: Option<Ref<engine::kinds::Kved>> = r.kved;
        let item = match picked {
            Some(id) => ctx.catalog_item_opt(&id.id())?,
            None => None,
        };
        let (code, name) = match item {
            Some(item) => (item.code.clone(), item.name.clone()),
            None if r.manual == Some(true) => (
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                r.code.clone().unwrap_or_default(),
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                r.name.clone().unwrap_or_default(),
            ),
            None => continue,
        };
        if code.is_empty() || computed.iter().any(|(c, _, _)| *c == code) {
            continue;
        }
        if table
            .iter()
            .any(|t| t.code.as_deref() == Some(code.as_str()))
        {
            continue;
        }
        table.push(DeclKvedLine {
            kved: picked,
            code: Some(code),
            name: Some(name),
            main: false,
            excluded: r.excluded == Some(true),
            manual: true,
        });
    }
    let mut rows: Vec<Row> = Vec::new();
    for line in &table {
        let k = DeclKvedLine::F;
        let mut row = Row::new();
        line.write(&mut row);
        // Writes the flags even when false, and keeps the key blank in a row without a picked КВЕД,
        // as stored rows do.
        if line.kved.is_none() && line.manual {
            row.insert(k.kved.name().to_string(), Value::Null);
        }
        put_flag(&mut row, k.main, line.main);
        put_flag(&mut row, k.excluded, line.excluded);
        put_flag(&mut row, k.manual, line.manual);
        rows.push(row);
    }
    d.kveds = declaration::apply_kved_edits(&computed, &rows)?;
    doc.tables.insert(t.kveds.name().to_string(), rows);
    let annex: Vec<Row> = d
        .esv
        .iter()
        .map(|e| {
            let a = EsvAnnexLine::F;
            let mut row = Row::new();
            row.write(a.month, i64::from(e.period.month()));
            row.write(a.days, i64::from(e.days));
            row.write(a.base, e.base);
            row.write(a.esv, e.esv);
            row
        })
        .collect();
    doc.header.write(f.form, d.form);
    // J0103509 has no annex 1 of ЄСВ за себе and no marks 8.1 / 8.2 (наказ № 578 у ред. № 57), so
    // the legal entity type has no such fields (`super::meta`).
    if doc.doc_type != LegalDeclaration::CODE {
        doc.tables.insert(t.esv_annex.name().to_string(), annex);
        let termination = d.termination || doc.header.read_or_default(f.termination)?;
        put_flag(&mut doc.header, f.termination, termination);
        let to_general = d.to_general || doc.header.read_or_default(f.to_general)?;
        put_flag(&mut doc.header, f.to_general, to_general);
    }
    doc.header.write(f.payable, d.get(Meaning::TaxPayable));
    doc.header
        .write(f.military_levy, d.get(Meaning::LevyPayable));
    doc.header.write(f.submit_by, d.submit);
    doc.header.write(f.pay_by, d.pay);
    Ok(d)
}

/// Writes the rows of a table part as structures, each over an empty row, with `extra` for what
/// the structure leaves out.
fn write_rows<T: FieldSet>(
    doc: &mut Document,
    table: &str,
    rows: &[T],
    extra: impl Fn(&mut Row, &T),
) {
    let out: Vec<Row> = rows
        .iter()
        .map(|r| {
            let mut row = Row::new();
            r.write(&mut row);
            extra(&mut row, r);
            row
        })
        .collect();
    doc.tables.insert(table.to_string(), out);
}
