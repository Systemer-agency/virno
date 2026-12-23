//! «Декларація платника єдиного податку — ФОП» (ДЄ-) and «Декларація платника єдиного податку
//! третьої групи (юридичної особи)» (ДЮ-), наказ Мінфіну від 19.06.2015 № 578 у ред. наказу від
//! 31.01.2025 № 57.
//!
//! Posting writes no entries: a posted declaration marked filed is a snapshot of the filed rows.
//! Whether it is filed, with the date and the receipt, is not a field of the document: the journal
//! of submissions keeps it (`regforms::filing`; the mark is set by
//! `regforms.filing.set {document}`, and the document shows it as `extra.filing`). The next period
//! takes rows 13 and 24 (J0103509: 09 and 20) from it, and a clarifying declaration compares with
//! it (rows 15–20, 26–29; J0103509: 13–18, 22–25). A filed declaration cannot be changed or
//! unposted: corrections are made by a new «уточнююча» / «звітна нова» document (п. 50.1 ПКУ).

pub mod print {
    pub mod fop_declaration_form;
}
mod fill;
mod meta;
pub mod model;

pub use fill::{fill_document, period_of, rows_of};
pub use meta::DOC_TYPES;
pub use model::{
    DeclDocType, DeclForm, DeclarationHeader, DeclarationTables, DeclarationTotals, FopDeclaration,
    LegalDeclaration,
};

use engine::app::{ItemRef, Menu};
use engine::document::Phase;
use engine::field_states::FieldState;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use engine::typed::{DocDraft, DocInvariants, FieldId, FieldSet, FieldValue, Kind, TypedRow};

use crate::domain::declaration::Meaning;
use crate::queries::declaration;

pub struct DeclarationDoc {
    pub legal: bool,
}

impl DeclarationDoc {
    pub fn code(&self) -> &'static str {
        if self.legal {
            LegalDeclaration::CODE
        } else {
            FopDeclaration::CODE
        }
    }
}

/// The stored rows of a table part; empty if there are none.
fn table_rows<'a>(doc: &'a Document, table: &str) -> &'a [Row] {
    // saturate: a draft without the table has no rows
    doc.tables.get(table).map_or(&[], Vec::as_slice)
}

/// Whether a declaration is filed with the ДПС: posted and marked in the journal of submissions
/// (`regforms::filing`, the only home of the fact «подано»).
pub fn is_filed(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    Ok(doc.is_posted() && regforms::filing::document_filed(ctx, doc)?)
}

/// The declaration as a report (`regforms::filing::FiledDocuments`): its form, its cumulative
/// period and its state («звітна» 1, «звітна нова» 2, «уточнююча» 3; наказ № 729). A draft without
/// a form or period, and a «довідково» declaration, is not a report.
pub fn report_of(doc: &Document) -> Result<Option<regforms::filing::DocFiling>> {
    let h = DeclarationHeader::F;
    let (Some((year, period)), Some(form), Some(kind)) = (
        period_of(doc)?,
        stored_field(doc, h.form)?,
        stored_field(doc, h.doc_type)?,
    ) else {
        return Ok(None);
    };
    let state = match kind {
        DeclDocType::Report => regforms::DocState::Original,
        DeclDocType::ReportNew => regforms::DocState::New,
        DeclDocType::Clarifying => regforms::DocState::Clarifying,
        DeclDocType::Reference => return Ok(None),
    };
    let year = crate::domain::calendar::year_field(year, h.year.name(), "Некоректний рік")?;
    Ok(period
        .tax_period(year)
        .map(|p| regforms::filing::DocFiling {
            form: form.code().to_string(),
            period: regforms::ReportPeriod::from(p),
            state,
        }))
}

/// A header field of a stored declaration; `None` if blank. A value that cannot be read is an error
/// naming the document and the value: it is a code the type does not know, which saving rejects
/// (`doc.save`, error 1001), so only a damaged database or one of another format holds it. Read as
/// blank, it would silently turn a filed declaration into «не подано» (unposted, edited, left out
/// of the next period and of the clarifying one) or move it out of its period.
pub fn stored_field<T: FieldValue>(
    doc: &Document,
    field: FieldId<T, impl Sized>,
) -> Result<Option<T>> {
    doc.header.read(field).map_err(|e| {
        Error::business(format!(
            "Декларація {} від {}: {e}. Значення в базі пошкоджене: перевірте базу або відновіть її з резервної копії",
            doc.number,
            kernel::format_date_ua(doc.date)
        ))
    })
}

pub const FILL_COMMAND: &str = "fop.declaration.fill";
/// Why the state and the rows of a filed declaration are read-only (`fieldStates.<field>.hint`):
/// an error of a filed declaration is corrected by a new one (п. 50.1 ПКУ).
const FILED_HINT: &str =
    "Декларацію подано до ДПС: змінюється уточнюючою або звітною новою декларацією (п. 50.1 ПКУ)";

impl DocumentType for DeclarationDoc {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta(self.legal)
    }

    fn fill_command(&self) -> Option<&'static str> {
        Some(FILL_COMMAND)
    }

    fn fill_check(&self, ctx: &dyn engine::InteractiveReads, doc: &Document) -> Result<()> {
        fill::fill_check(ctx, doc)
    }

    fn new_draft(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        // Takes the last reporting period finished by the date of the draft. The client dates a new
        // document with the working period (as for payroll documents), not with the server's today.
        // A working month that ends a quarter counts as that quarter.
        let on = if doc.date == Date::default() {
            ctx.today()
        } else {
            doc.date
        };
        let p = Period::of(on);
        let prev_q_end = if p.is_quarter_end() && on == p.last_day() {
            p
        } else {
            p.quarter_start().prev()
        };
        let p = crate::domain::decl_period::DeclPeriod::of_month(prev_q_end.month())
            // saturate: the end of a quarter is a month of a period: the fallback to the year is unreachable
            .unwrap_or(crate::domain::decl_period::DeclPeriod::Year);
        let h = DeclarationHeader::F;
        doc.header.write(h.year, i64::from(prev_q_end.year()));
        doc.header.write(h.period_type, p);
        Ok(())
    }

    /// A declaration that is not filed yet always shows the current data; a filed one keeps
    /// the rows it was filed with.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let h = DeclarationHeader::F;
        let rows = DeclarationTables::F.rows.name();
        let stored = filed_unchanged(ctx, doc)?;
        if stored.is_none() {
            match fill_document(ctx, doc) {
                Ok(_) => {
                    doc.header.unset(h.fill_problem);
                }
                Err(Error::Business(m)) => {
                    doc.tables.insert(rows.to_string(), Vec::new());
                    doc.header.write(h.fill_problem, m);
                }
                Err(Error::Validation { .. }) => {}
                Err(e) => return Err(e),
            }
        }
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        let total = doc.header.read(h.payable)?.unwrap_or_default();
        doc.totals.write(DeclarationTotals::F.total, total);
        Ok(())
    }

    /// A declaration posted as filed with the ДПС keeps the rows and the state it was filed with:
    /// `fill` refuses to change them (п. 50.1 ПКУ: an error is corrected by a new declaration,
    /// [`FILED_HINT`]).
    fn view(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        let filed = match ctx.document_opt(&doc.id)? {
            Some(d) => is_filed(ctx, &d)?,
            None => false,
        };
        if filed {
            out.state(
                DeclarationTables::F.rows.name(),
                FieldState::read_only().with_hint(FILED_HINT),
            );
        }
        Ok(())
    }

    /// [`Phase::Commit`] checks the declaration's state against its date (`correction_on_its_day`:
    /// «звітна нова» before the deadline, «уточнююча» after it), from the document itself.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit => correction_on_its_day(doc, out),
            // A declaration filed with the ДПС is not unposted (п. 50.1 ПКУ; its «подано» mark is
            // the filing record of `regforms::filing`, read by the document's key). The form sees
            // this rejection, so it does not offer «Скасувати проведення».
            Phase::Withdraw if is_filed(ctx, doc)? => Err(Error::business(format!(
                "Декларацію {} позначено поданою до ДПС: скасувати її проведення не можна. Для виправлення складіть «звітну нову» (до граничного строку) або уточнюючу декларацію (п. 50.1 ПКУ); якщо декларацію насправді не подано — спершу зніміть позначку «подано»",
                doc.number
            ))),
            Phase::Edit | Phase::Withdraw => Ok(()),
        }
    }

    /// Posting warnings that compare the declaration with the books (the opening data, the filed
    /// declaration of the previous period, a fresh fill, the current data of a filed one). They
    /// read the history and other documents, so they are warnings of posting, not of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit if out.shows_warnings() => {}
            Phase::Commit | Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        let h = DeclarationHeader::read_draft(&doc.header);
        let t = DeclarationTables::F;
        let rows = t.rows.name();
        let year = doc.header.read(DeclarationHeader::F.year)?;
        // A year out of the calendar is the error of the invariants, no warnings for it.
        let (Some(Ok(year)), Some(p)) = (
            year.map(|y| {
                crate::domain::calendar::year_field(y, DeclarationHeader::F.year.name(), "")
            }),
            h.value.period_type,
        ) else {
            return Ok(());
        };
        let h = h.value;
        if let Some(n) = crate::queries::opening::missing_warning(ctx, &doc.org, year)? {
            out.notice(n.at(rows));
        }
        // Warns when 3 % without VAT stays in force beyond the window of its cancellation within
        // the declaration period: its income is taxed at 3 % only if the register keeps that rate
        // (пп. 5 п. 293.8 ПКУ).
        if let Some(o) = engine::tax_profile::status_doc::overdue_rate3(
            ctx,
            &doc.org,
            year.first_day(),
            p.end(year),
        )? {
            out.notice(o.notice(ctx)?.at(rows));
        }
        // Annex 1 of the annual declaration with the months before the start taken by default.
        if !crate::documents::stored_rows(doc, t.esv_annex).is_empty()
            && let Some(m) = crate::queries::opening::esv_default_warning(ctx, &doc.org, year)?
        {
            out.notice(m.at(t.esv_annex.name()));
        }
        let filing = regforms::filing::document_filing(ctx, doc)?;
        if !filing.as_ref().is_some_and(|f| f.filed) {
            // The filed declaration of the previous period, whose rows this one takes, no longer
            // matches the data: file its clarifying declaration first.
            if h.doc_type != Some(DeclDocType::Clarifying)
                && let Some(n) = declaration::stale_previous(ctx, &doc.org, year, p)?
            {
                out.notice(n.at(rows));
            }
            // A declaration not filed yet shows the data of the moment it was written: a change
            // back-dated in the books afterwards makes it stale until it is written or filled
            // again.
            if doc.tables.get(rows).is_none_or(Vec::is_empty) {
                return Ok(());
            }
            let mut fresh = doc.clone();
            if engine::unless_refused(fill_document(ctx, &mut fresh))?.is_none() {
                return Ok(());
            }
            let (saved, now) = (rows_of(doc)?, rows_of(&fresh)?);
            let mut diffs = Vec::new();
            let (tax_row, levy_row) = (
                now.code(Meaning::TaxPayable),
                now.code(Meaning::LevyPayable),
            );
            for (s, n) in saved.lines().into_iter().zip(now.lines()) {
                let (code, a, b) = (n.code, s.value, n.value);
                if a != b && (code == tax_row || code == levy_row || diffs.len() < 3) {
                    diffs.push(format!(
                        "ряд. {code}: у декларації {}, за даними обліку {}",
                        kernel::format_amount_ua(a),
                        kernel::format_amount_ua(b)
                    ));
                }
            }
            if !diffs.is_empty() {
                out.notice(
                    Notice::new(
                        FopNotice::DeclarationChangedAfterSave,
                        format!(
                            "Дані обліку змінилися після запису декларації ({}): натисніть «Заповнити за даними обліку» або запишіть декларацію ще раз; друкується вже за даними обліку",
                            diffs.join("; ")
                        ),
                    )
                    .at(rows),
                );
            }
            return Ok(());
        }
        if let Some(m) = filed_correction(ctx, doc, year, p, h.submit_by, filing.as_ref())? {
            out.notice(Notice::new(FopNotice::DeclarationFiledCorrection, m).at(rows));
        }
        Ok(())
    }

    /// A filed declaration judges its saved version, since it is not posted again. So «Дані
    /// змінилися після подання» is the document's kept verdict: the form shows it (`doc.get`), and
    /// it is judged again only when a class of the data it read changes (documents of money and
    /// income of the period, the journal of submissions).
    fn judges(&self) -> bool {
        true
    }

    fn judge(&self, ctx: &dyn PostingReads, doc: &Document) -> Result<engine::DocJudgement> {
        let h = DeclarationHeader::read_draft(&doc.header);
        let year = doc.header.read(DeclarationHeader::F.year)?;
        let (Some(Ok(year)), Some(p)) = (
            year.map(|y| {
                crate::domain::calendar::year_field(y, DeclarationHeader::F.year.name(), "")
            }),
            h.value.period_type,
        ) else {
            return Ok(engine::DocJudgement::default());
        };
        let filing = regforms::filing::document_filing(ctx, doc)?;
        if !filing.as_ref().is_some_and(|f| f.filed) {
            return Ok(engine::DocJudgement::default());
        }
        Ok(engine::DocJudgement {
            stale_calculation: filed_correction(
                ctx,
                doc,
                year,
                p,
                h.value.submit_by,
                filing.as_ref(),
            )?
            // Answers the same question as the posting (`check`), with the same code.
            .map(|text| {
                Notice::on(
                    FopNotice::DeclarationFiledCorrection,
                    FieldError::new(DeclarationTables::F.rows.name(), text),
                )
                .into_field_error()
            }),
            ..Default::default()
        })
    }

    /// What the document shows of its filing: the state of its report in the journal of
    /// submissions and its own part in it (`extra.filing`).
    fn extra_json(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
    ) -> Result<Option<serde_json::Value>> {
        /// `extra` of a declaration: its filing.
        #[derive(serde::Serialize)]
        struct FilingExtra {
            filing: regforms::filing::DocumentFiling,
        }
        regforms::filing::document_filing(ctx, doc)?
            .map(|filing| {
                serde_json::to_value(FilingExtra { filing })
                    .map_err(|e| Error::internal(format!("стан подання декларації: {e}")))
            })
            .transpose()
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        Ok(MovementSet::new())
    }
}

/// The structural invariants of both declarations (`engine::typed::DocInvariants`): the year of the
/// reporting period, the filled rows and the date of filing. One document type serves both kinds
/// ([`DeclarationDoc`]), so each kind registers the same checks; the pipeline runs them on posting
/// with the generic checks, all errors at once (1001).
fn check_declaration(
    header: &<DeclarationHeader as FieldSet>::Draft,
    tables: &<DeclarationTables as engine::typed::TableSet>::Draft,
    e: &mut Vec<FieldError>,
) {
    let f = DeclarationHeader::F;
    let h = header;
    if !h.year.is_some_and(|y| (2015..=2100).contains(&y)) {
        e.push(FieldError::new(
            f.year.name(),
            "Вкажіть рік звітного періоду",
        ));
    }
    if tables.rows.is_empty() {
        let text = match h.fill_problem.as_deref() {
            Some(why) if !why.is_empty() => why.to_string(),
            Some(_) | None => "Декларацію не заповнено: перевірте рік і звітний період".to_string(),
        };
        e.push(FieldError::new(DeclarationTables::F.rows.name(), text));
    }
}

/// «Звітна нова» and «уточнююча» stay on their sides of the last day of filing. A «звітна нова»
/// exists only up to the last day (п. 50.1 ПКУ, last paragraph: without the penalty). That a
/// clarifying one is rejected up to that day is not the Code's wording but the reading of the DPS
/// (ЗІР 129.02 № 36985, 107.01.07 № 40669), the same rule as for the VAT correction (1006 with
/// advice to file a «звітна нова»). A declaration that corrects a filed one and is dated up to the
/// last day `submit_by` replaces it as a «звітна нова»; after that day it is a clarifying one. The
/// date of a declaration is the day it is made for filing.
fn correction_on_its_day(doc: &Document, out: &mut DocChecks) -> Result<()> {
    let f = DeclarationHeader::F;
    let (Some(kind), Some(by)) = (
        stored_field(doc, f.doc_type)?,
        stored_field(doc, f.submit_by)?,
    ) else {
        return Ok(());
    };
    let wanted = regforms::filing::correction(by, doc.date);
    let by_ua = kernel::format_date_ua(by);
    let on = kernel::format_date_ua(doc.date);
    match (kind, wanted) {
        (DeclDocType::Clarifying, regforms::DocState::New) => {
            out.error(FieldError::new(
                f.doc_type.name(),
                format!(
                    "Декларація від {on} — до граничного строку подання ({by_ua}): помилку поданої декларації виправляє «звітна нова», без штрафу (п. 50.1 ПКУ); уточнююча подається після строку (ЗІР 107.01.07)"
                ),
            ));
        }
        (DeclDocType::ReportNew, regforms::DocState::Clarifying) => {
            out.error(FieldError::new(
                f.doc_type.name(),
                format!(
                    "«Звітна нова» декларація подається до граничного строку подання ({by_ua}). Після нього (декларація від {on}) помилку виправляє уточнююча декларація (п. 50.1 ПКУ)"
                ),
            ));
        }
        _ => {}
    }
    Ok(())
}

/// [`check_declaration`] for each kind of the declaration.
macro_rules! declaration_invariants {
    ($($kind:ty),* $(,)?) => {$(
        impl DocInvariants for $kind {
            type Reading = DocDraft<$kind>;

            fn check_reads(
                doc: &Self::Reading,
                _ctx: &dyn engine::PostingReads,
                errors: &mut Vec<FieldError>,
            ) -> Result<()> {
                doc.strict_problems()?;
                check_declaration(&doc.header, &doc.tables, errors);
                Ok(())
            }
        }
    )*};
}

declaration_invariants!(FopDeclaration, LegalDeclaration);

/// Registers both declaration types with their invariants and the print form of the declaration.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(DeclarationDoc { legal: false })
        .typed::<FopDeclaration>()
        .invariants();
    m.menu(Menu::place(
        ItemRef::of::<FopDeclaration>(),
        meta::placement(false),
    ));
    m.document(DeclarationDoc { legal: true })
        .typed::<LegalDeclaration>()
        .invariants();
    m.menu(Menu::place(
        ItemRef::of::<LegalDeclaration>(),
        meta::placement(true),
    ));
    print::fop_declaration_form::register(m);
    // Both declarations mark their filing with a mark of the document in the journal of
    // submissions.
    for doc_type in [FopDeclaration::CODE, LegalDeclaration::CODE] {
        m.contribute::<regforms::filing::FiledDocuments>(regforms::filing::FiledDocument {
            doc_type,
            of: std::sync::Arc::new(|_, doc| report_of(doc)),
        });
    }
}

/// The refusal of a change of a declaration filed with the ДПС (п. 50.1 ПКУ).
fn filed_text(stored: &Document) -> String {
    format!(
        "Декларацію {} подано до ДПС: її не змінюють. Для виправлення складіть нову декларацію з типом «уточнююча» або «звітна нова» (п. 50.1 ПКУ)",
        stored.number
    )
}

/// The stored version of `doc`, if it is filed with the ДПС (fill runs before the document is
/// written). A change to the rows of a filed declaration is rejected (п. 50.1 ПКУ). The filing is
/// not a field of the document; the journal of submissions keeps it.
fn filed_unchanged(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Document>> {
    let rows = DeclarationTables::F.rows.name();
    let stored = match ctx.document_opt(&doc.id)? {
        Some(d) if is_filed(ctx, &d)? => d,
        _ => return Ok(None),
    };
    if table_rows(&stored, rows) != table_rows(doc, rows) {
        return Err(Error::business(filed_text(&stored)));
    }
    Ok(Some(stored))
}

/// «Дані змінилися після подання» of the filed declaration `doc`: the filed tax and levy rows are
/// compared with the current data. A difference needs a correction, a «звітна нова» until the last
/// day of filing and a clarifying one after it (п. 50.1 ПКУ, the same rule as in the journal of
/// submissions). `None` if the data are as filed, or if a later filed declaration of the period (a
/// «звітна нова» or a clarifying one) corrects this one.
fn filed_correction(
    ctx: &dyn PostingReads,
    doc: &Document,
    year: kernel::Year,
    p: crate::domain::decl_period::DeclPeriod,
    submit_by: Option<Date>,
    filing: Option<&regforms::filing::DocumentFiling>,
) -> Result<Option<String>> {
    if filing.is_some_and(|f| f.superseded) {
        return Ok(None);
    }
    let now = declaration::declaration_current(ctx, &doc.org, year, p)?;
    let filed = rows_of(doc)?;
    let mut diffs = Vec::new();
    for m in [Meaning::TaxPayable, Meaning::LevyPayable] {
        let (code, a, b) = (now.rows.code(m), filed.get(m), now.get(m));
        if a != b {
            diffs.push(format!(
                "ряд. {code}: подано {}, за даними обліку {}",
                kernel::format_amount_ua(a),
                kernel::format_amount_ua(b)
            ));
        }
    }
    if diffs.is_empty() {
        return Ok(None);
    }
    // The check reads no business date: the rule (`regforms::filing::correction`) is named with its
    // day.
    let before = match submit_by {
        Some(by) => format!(
            ", а до граничного строку подання {} — «звітна нова»",
            kernel::format_date_ua(by)
        ),
        None => String::new(),
    };
    Ok(Some(format!(
        "Дані змінилися після подання: потрібна уточнююча декларація ({}){before} (п. 50.1 ПКУ)",
        diffs.join("; ")
    )))
}
