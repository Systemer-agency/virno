//! The single tax declaration computed from the data: the rows
//! (`domain::declaration`), the military levy of groups 1–2 with the months of row 22, annex 1
//! (ЄСВ), КВЕД, the number of employees, the flags 8.1 / 8.2 and the deadlines. Rows 13 / 24
//! (J0103509 — 09 / 20) come from the filed declaration of the previous period or are computed.
//!
//! Every function computes from the data (income book, statuses, holidays, ЄСВ bases), never
//! from the accruals already posted, so a re-run of a closing step gives the same result.

use engine::core_catalogs::OrgKind;
use engine::kinds::Kved;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use engine::typed::{Ref, TypedRow};
use kernel::OnDate;
use kernel::{Percent, Year, dates};

use crate::documents::fop_declaration::model::{
    DeclKvedLine, DeclarationHeader, DeclarationTables,
};
use crate::documents::fop_declaration::{DeclDocType, period_of, stored_field};
use schemars::JsonSchema;
use serde::Serialize;

use crate::documents::fop_declaration::DeclForm;
use crate::documents::{FOP_DECLARATION, LEGAL_DECLARATION};
use crate::domain::calendar::{self, DeclarationDeadlines, jan1};
use crate::domain::decl_period::DeclPeriod;
use crate::domain::declaration::{
    Columns, DeclRows, Meaning, fop_rows, legal_columns, split_columns,
};
use crate::model::declaration_rows::{fop, legal as legal_line};
use crate::model::rates::YearRates;
use crate::model::status::{self, System, Timeline};
use crate::queries::esv::{EsvMonth, esv_month};
use crate::queries::fixed_month::fixed_month_as_of;
use crate::queries::income::{income_by_rows, income_by_rows_as_of};
use crate::queries::limit::limit_state;
use crate::queries::opening::{self, Opening};
use crate::queries::staff;

/// How the J0103509 columns of rows 09 / 20 for the previous period were found: exactly (computed
/// from the data), or split by assumption ([`split_columns`]) from the sum of the filed
/// declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColumnSplit {
    #[default]
    Exact,
    Assumed,
}

/// A single tax declaration computed from the data.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FopDeclaration")]
pub struct Declaration {
    pub year: i32,
    /// The cumulative reporting period: `Q1`, `H1`, `M9`, `YEAR`.
    #[serde(serialize_with = "code_of")]
    #[schemars(with = "String")]
    pub period: DeclPeriod,
    pub period_label: String,
    /// `F0103309` (quarterly), `F0103407` (annual, groups 1–2), `J0103509` (legal entity).
    #[serde(serialize_with = "code_of")]
    #[schemars(with = "String")]
    pub form: DeclForm,
    pub legal: bool,
    /// For a legal entity, the edition of the form of the order № 578 for the period (the norm
    /// `fop.legal_declaration_form` on its last day). `None` for a FOP, or for a period before the
    /// first edition chekchek knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    /// The form rows: code → amount.
    #[schemars(with = "std::collections::BTreeMap<String, Amount>")]
    pub rows: DeclRows,
    /// The same rows in the order of the form, with their content.
    pub lines: Vec<DeclLine>,
    /// «Х» of row 22 by month (groups 1–2).
    pub ml_months: Vec<u32>,
    /// Розд. II / III: «Щомісячні авансові внески єдиного податку» of groups 1–2 by quarter
    /// (`R02G1…G4`, `R03G1…G4`) — the advances accrued for the months of the quarter, whether
    /// paid or not (пп. 296.5.2, п. 295.1 ПКУ). Absent for the 3rd group and a legal
    /// entity.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub advances: Vec<FixedAdvance>,
    /// J0103509: the columns of the rows — графа 3 (3 %) and графа 4 (5 %); a row of `rows` is
    /// their sum.
    #[serde(skip)]
    #[schemars(skip)]
    pub columns: Columns,
    /// J0103509: rows 09 / 20 of the filed declaration (the sum of the columns) were split into
    /// the columns by assumption ([`split_columns`]).
    #[serde(skip)]
    #[schemars(skip)]
    pub column_split: ColumnSplit,
    /// Annex 1 (ЄСВ), only in the annual declaration and at termination.
    pub esv: Vec<EsvMonth>,
    /// Row 10: the КВЕД codes with income, main first, as `(code, name, main)`.
    pub kveds: Vec<(String, String, bool)>,
    /// Row 9 / `HNACTL`: the largest number of employees in a month of the period.
    pub employees: i64,
    pub termination: bool,
    pub to_general: bool,
    /// Where rows 13 / 24 (J0103509 — 09 / 20) come from: the filed declaration (`snapshot`), the
    /// opening data of a payer who started accounting in chekchek after 1 January (`opening`,
    /// document «Вступні дані єдиного податку»), or computed (`computed`); `none` is the first
    /// period of the year.
    #[schemars(with = "String")]
    pub prev_source: PrevSource,
    /// The tax and the levy of a period that ended before the start of accounting, as the payer
    /// declared them (document «Вступні дані єдиного податку»): they replace the computed values in
    /// the accruals of the next period and in the tax calendar.
    #[serde(skip)]
    #[schemars(skip)]
    pub declared: Option<(Amount, Amount)>,
    /// The last day to file by the law (п. 49.18 ПКУ).
    pub deadline: Date,
    /// The day it can still be filed: the deadline moved off a day off (п. 49.20 ПКУ).
    pub submit: Date,
    /// The last day to pay.
    pub pay: Date,
    /// The tax status on the last day of the period.
    pub status: Option<String>,
}

/// The single tax advances of group 1 or 2 accrued for the months of a quarter (розд. II / III of a
/// FOP's declaration, графи 1–4 «I–IV квартал»).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "FopDeclarationAdvance")]
pub struct FixedAdvance {
    /// 1 or 2.
    pub group: u8,
    /// 1–4.
    pub quarter: u32,
    pub amount: Amount,
}

/// A row of the declaration form.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "FopDeclarationLine")]
pub struct DeclLine {
    pub code: String,
    pub label: String,
    pub value: Amount,
}

/// Where rows 13 / 24 (J0103509 — 09 / 20) of the previous period come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PrevSource {
    /// The first period of the year: there is no previous one.
    None,
    /// The filed declaration of the previous period.
    Snapshot,
    /// The opening data (document «Вступні дані єдиного податку»).
    Opening,
    /// Computed from the data.
    Computed,
}

/// The code of a value of a list, as the JSON had it when the field was text.
fn code_of<T: engine::typed::FieldEnum, S: serde::Serializer>(
    v: &T,
    s: S,
) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_str(v.code())
}

impl Declaration {
    /// The amount of a line with a meaning of its own (its number follows the form).
    pub fn get(&self, m: Meaning) -> Amount {
        self.rows.get(m)
    }

    /// The single tax of the 3rd group accrued quarterly (rows 09–11 without the 15 % of groups
    /// 1–2, which is accrued monthly): for a FOP, `round(07 × 15 %) + 10 + 11`; for a legal entity,
    /// row 08 of J0103509 (06 + 07, with the double rate of п. 293.5 ПКУ in row 07).
    pub fn g3_tax(&self, rates: &YearRates) -> Amount {
        if let Some((tax, _)) = self.declared {
            return tax;
        }
        match &self.rows {
            DeclRows::Legal(r) => r.get(&legal_line::R08),
            DeclRows::Fop(r) => {
                YearRates::tax(r.get(&fop::R07), rates.rate_excess)
                    + r.get(&fop::R10)
                    + r.get(&fop::R11)
            }
        }
    }

    /// Military levy of the 3rd group accrued for the period, cumulative from the start of the
    /// year: F0103309 row 23, J0103509 row 19.
    pub fn levy_accrued(&self) -> Amount {
        if let Some((_, levy)) = self.declared {
            return levy;
        }
        self.rows.get(Meaning::LevyAccrued)
    }
}

/// The КВЕД of row 10 computed from the income of `from..=end`: the activities of the income book
/// records (a blank one is the main one), main first. Without income it is the main activity of the
/// status.
fn computed_kveds(
    ctx: &dyn engine::BoundedReads,
    timeline: &Timeline,
    income_kveds: &[Option<Ref<Kved>>],
    from: Date,
    end: Date,
) -> Result<Vec<(String, String, bool)>> {
    let periods = timeline.periods(from, end);
    let main = periods.last().and_then(|(_, _, s)| s.main_kved());
    let mut ids: Vec<Ref<Kved>> = Vec::new();
    for k in income_kveds {
        if let Some(id) = k.or(main)
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    }
    if ids.is_empty()
        && let Some(id) = main
    {
        ids.push(id);
    }
    ids.sort_by_key(|id| Some(*id) != main);
    let mut kveds = Vec::new();
    for id in ids {
        // The error names an activity whose card cannot be read: row 10 without it would make the
        // return wrong.
        let item = ctx.catalog_item(&id.id())?;
        kveds.push((item.code.clone(), item.name.clone(), Some(id) == main));
    }
    Ok(kveds)
}

/// The КВЕД of row 10 for a period, computed from the data without a document's edits (the list the
/// declaration document merges its table with).
pub fn used_kveds(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
) -> Result<Vec<(String, String, bool)>> {
    let timeline = Timeline::load(ctx, org)?;
    let (from, end) = (jan1(year), period.end(year));
    let inc = income_by_rows(ctx, org, &timeline, from, end)?;
    computed_kveds(ctx, &timeline, &inc.kveds, from, end)
}

/// The table «kveds» of the latest declaration document of a period (not deleted, not a
/// reference one), when it has edits of the accountant ([`apply_kved_edits`]).
fn kved_edit_rows(
    ctx: &dyn PostingReads,
    org: &Id,
    doc_type: &str,
    year: Year,
    p: DeclPeriod,
) -> Result<Option<Vec<Row>>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.to_string()]),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut found = None;
    for d in docs {
        let Some(full) = ctx.document_opt(&d.id)? else {
            continue;
        };
        if !of_period(&full, year, p)? || doc_type_of(&full)? == Some(DeclDocType::Reference) {
            continue;
        }
        let rows = crate::documents::stored_rows(&full, DeclarationTables::F.kveds).to_vec();
        let mut edited = false;
        for r in &rows {
            if r.read_or_default(DeclKvedLine::F.excluded)?
                || r.read_or_default(DeclKvedLine::F.manual)?
            {
                edited = true;
                break;
            }
        }
        found = edited.then_some(rows);
    }
    Ok(found)
}

/// Whether a declaration document belongs to the year and the period (a stored value that does not
/// read is an error, [`stored_field`]).
fn of_period(doc: &Document, year: Year, p: DeclPeriod) -> Result<bool> {
    Ok(period_of(doc)? == Some((i64::from(year.get()), p)))
}

/// The type of a declaration document (none if blank; a stored value that does not read is an
/// error, [`stored_field`]).
fn doc_type_of(doc: &Document) -> Result<Option<DeclDocType>> {
    stored_field(doc, DeclarationHeader::F.doc_type)
}

/// Row 10 after the accountant's edits in the declaration document («діяльність велася» is wider
/// than «є дохід», and the Електронний кабінет lets the payer remove rows). Rows marked `excluded`
/// are left out; rows added by hand (`manual`, a КВЕД without income in the period) are kept.
/// `computed` is the КВЕД of the income, main first. A blank mark is «ні» and a blank text is
/// empty; a damaged value is an error of its field.
pub fn apply_kved_edits(
    computed: &[(String, String, bool)],
    rows: &[Row],
) -> Result<Vec<(String, String, bool)>> {
    let k = DeclKvedLine::F;
    let mut excluded: Vec<String> = Vec::new();
    for r in rows {
        if r.read_or_default(k.excluded)? {
            excluded.push(r.read_or_default(k.code)?);
        }
    }
    let mut out: Vec<(String, String, bool)> = computed
        .iter()
        .filter(|(c, _, _)| !excluded.contains(c))
        .cloned()
        .collect();
    for r in rows {
        let code: String = r.read_or_default(k.code)?;
        if r.read_or_default(k.manual)?
            && !r.read_or_default(k.excluded)?
            && !code.is_empty()
            && !out.iter().any(|(c, _, _)| *c == code)
        {
            out.push((code, r.read_or_default(k.name)?, false));
        }
    }
    Ok(out)
}

/// Rows of the filed declaration of a period (document `fop.declaration` with status `filed`).
fn filed_rows(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    doc_type: &str,
    year: Year,
    p: DeclPeriod,
) -> Result<Option<DeclRows>> {
    // Read the posted declarations dated from the first day of the year onwards (a declaration for
    // a period of the year is dated in that year or later) through the index of documents by
    // period.
    let docs = ctx.documents_of_period(org, doc_type, year.first_day(), kernel::dates::OPEN_END)?;
    let mut found: Option<DeclRows> = None;
    for d in docs {
        let Some(full) = ctx.document_opt(&d.id)? else {
            continue;
        };
        if !of_period(&full, year, p)?
            || !crate::documents::fop_declaration::is_filed(ctx, &full)?
            || doc_type_of(&full)? == Some(DeclDocType::Reference)
        {
            continue;
        }
        found = Some(crate::documents::fop_declaration::rows_of(&full)?); // the latest filed (clarifying) declaration wins
    }
    Ok(found)
}

/// Computes the declaration of a period.
///
/// This is the reporting («звітна») declaration of the period: a refund of an advance of the period
/// recorded after the period ends is not in it. Such a refund reduces the income of the period
/// through a clarifying declaration («шляхом подання уточнюючої декларації»; ЗІР 107.01.07 № 44167:
/// an advance refunded before the declaration is filed is still income of the period of its
/// receipt). [`declaration_current`] computes with all the data (the clarifying declaration).
pub fn declaration(
    ctx: &dyn PostingReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
) -> Result<Declaration> {
    let edits = kved_edits(ctx, org, year, period)?;
    declaration_with(
        ctx,
        org,
        year,
        period,
        Cut::filed(Some(period.end(year)), edits),
    )
}

/// The declaration of a period with all the data known today, the later refunds of its
/// advances included: the clarifying declaration and the check of a filed one.
pub fn declaration_current(
    ctx: &dyn PostingReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
) -> Result<Declaration> {
    let edits = kved_edits(ctx, org, year, period)?;
    declaration_with(ctx, org, year, period, Cut::filed(None, edits))
}

/// [`declaration_current`] for a clarifying declaration, [`declaration`] otherwise.
pub fn declaration_for(
    ctx: &dyn PostingReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
    clarifying: bool,
) -> Result<Declaration> {
    if clarifying {
        declaration_current(ctx, org, year, period)
    } else {
        declaration(ctx, org, year, period)
    }
}

/// [`declaration_for`] for the form of a declaration document (`fill`: bounded reads). The КВЕД of
/// the period come without the edits of the declaration documents: the form merges the edits of its
/// own document (`fop_declaration::fill_document`).
pub fn declaration_of_form(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
    clarifying: bool,
) -> Result<Declaration> {
    let known_through = (!clarifying).then(|| period.end(year));
    declaration_with(ctx, org, year, period, Cut::filed(known_through, None))
}

/// The accountant's КВЕД edits in the declaration document of the period (in any status,
/// [`kved_edit_rows`]); the ДПС forms, the print form and the preview use them.
fn kved_edits(
    ctx: &dyn PostingReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
) -> Result<Option<Vec<Row>>> {
    let doc_type = if status::org_kind(ctx, org)? == OrgKind::Legal {
        LEGAL_DECLARATION
    } else {
        FOP_DECLARATION
    };
    kved_edit_rows(ctx, org, doc_type, year, period)
}

/// The declaration computed entirely from the data (rows 13 and 24 recomputed, not taken from a
/// filed declaration): the closing steps base their accruals on it.
pub fn declaration_computed(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
) -> Result<Declaration> {
    declaration_with(ctx, org, year, period, Cut::computed(None))
}

/// [`declaration_computed`] with the data as they stood at the end of `known_through`: refunds of
/// the advances of the period recorded later are left out (such a refund reduces the income of the
/// period of the receipt). The closing steps compute with it, so re-running a closing step gives
/// the same result whatever was recorded afterwards.
pub fn declaration_as_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    period: DeclPeriod,
    known_through: Date,
) -> Result<Declaration> {
    declaration_with(ctx, org, year, period, Cut::computed(Some(known_through)))
}

/// What a declaration is computed from. `use_filed` takes rows 13 / 24 (J0103509 — 09 / 20) from a
/// filed declaration; `known_through` limits the refunds of advances to those recorded up to that
/// day (`None` takes them all); `kved_edits` are the КВЕД edits of the declaration document of the
/// period ([`kved_edits`]).
#[derive(Debug, Clone, PartialEq)]
struct Cut {
    use_filed: bool,
    known_through: Option<Date>,
    kved_edits: Option<Vec<Row>>,
}

impl Cut {
    fn filed(known_through: Option<Date>, kved_edits: Option<Vec<Row>>) -> Self {
        Cut {
            use_filed: true,
            known_through,
            kved_edits,
        }
    }

    fn computed(known_through: Option<Date>) -> Self {
        Cut {
            use_filed: false,
            known_through,
            kved_edits: None,
        }
    }
}

fn declaration_with(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
    cut: Cut,
) -> Result<Declaration> {
    let known_through = cut.known_through;
    let timeline = Timeline::load(ctx, org)?;
    let legal = status::org_kind(ctx, org)? == OrgKind::Legal;
    let from = jan1(year);
    let end = period.end(year);
    let rates = YearRates::load(ctx, year)?;
    let inc = income_by_rows_as_of(ctx, org, &timeline, from, end, known_through)?;
    let quarterly = timeline.quarterly_year(year);
    let form = if legal {
        DeclForm::J0103509
    } else if quarterly {
        DeclForm::F0103309
    } else {
        DeclForm::F0103407
    };
    let opening = opening::of_year(ctx, org, year)?;
    let (prev, prev_source, prev_computed) =
        prev_rows(ctx, org, legal, year, period, &cut, opening.as_ref())?;
    // J0103509 is filed by columns (3 % / 5 %), and the filed declaration keeps the sum of a row,
    // so rows 08 / 19 of the previous period are split by the columns computed from the data.
    let mut columns = Columns::default();
    let mut columns_assumed = false;
    let mut rows = if legal {
        let five = !(inc.d5 + inc.double5).is_zero() || (inc.d3 + inc.double3).is_zero();
        let mut prev_cols = Columns::default();
        if let Some(p) = prev.as_ref() {
            let p = p.legal_rows()?;
            // `prev_rows` computes the columns of the previous period of a legal entity always
            let computed = prev_computed.as_ref().ok_or_else(|| {
                Error::internal(
                    "графи попереднього періоду декларації юридичної особи не розраховано",
                )
            })?;
            for line in [legal_line::R08, legal_line::R19] {
                let (v, assumed) = split_columns(p.get(&line), computed.get(&line), five);
                columns_assumed |= assumed;
                prev_cols.set(line, v);
            }
        }
        columns = legal_columns(&inc, &rates, prev.as_ref().map(|_| &prev_cols));
        DeclRows::Legal(columns.rows())
    } else {
        let prev = prev.as_ref().map(DeclRows::fop_rows).transpose()?;
        DeclRows::Fop(fop_rows(&inc, &rates, prev))
    };
    // A period that ended before the start of accounting: its tax and levy are those of the
    // declaration the payer filed (document «Вступні дані єдиного податку»), not recomputed.
    let declared = opening
        .as_ref()
        .filter(|o| o.prev_period == Some(period))
        .map(|o| (o.single_tax, o.military_levy));
    if let Some(o) = opening.as_ref().filter(|_| declared.is_some()) {
        rows.set_accrued(o.single_tax, o.military_levy);
    }
    // ВЗ 1–2 груп (ряд. 22) і позначки місяців
    let mut ml_months = Vec::new();
    let mut ml_total = Amount::ZERO;
    let mut advances: Vec<FixedAdvance> = Vec::new();
    if !legal {
        let mut accrued: Vec<(u32, Amount)> = Vec::new();
        for p in period.months(year) {
            let m = p.month();
            let Some(f) = fixed_month_as_of(ctx, org, &timeline, p, known_through)?
                // For a month before the start of the books, the advances and the levy are facts
                // from the opening data, because the annual declaration covers the whole year (row
                // 22 = 864,70 × 12; розд. II / III cover every quarter).
                .or_before_start(|f| crate::queries::fixed_month::before_start_month(&f))
            else {
                continue;
            };
            if !f.military_levy.is_zero() {
                accrued.push((m, f.military_levy));
            }
            // розд. II / III: авансові внески, нараховані за місяці кварталу, незалежно від
            // сплати (пп. 296.5.2, п. 295.1 ПКУ)
            if !f.single_tax.is_zero() {
                let quarter = m.div_ceil(3);
                match advances
                    .iter_mut()
                    .find(|a| a.group == f.group && a.quarter == quarter)
                {
                    Some(a) => a.amount += f.single_tax,
                    None => advances.push(FixedAdvance {
                        group: f.group,
                        quarter,
                        amount: f.single_tax,
                    }),
                }
            }
        }
        // Row 22 and the «Х» marks cover the months for which the military levy is accrued, whether
        // paid or not. For groups 1–2 the object of the levy is a monthly amount, the tax authority
        // charges the advances, and non-payment carries a fine of 50 % of the rate (пп. 2 пп. 1.2,
        // пп. 1.11 п. 16¹ підрозд. 10 розд. XX ПКУ; row 22 of the form reads «× кількість місяців
        // перебування на першій, другій групах»). The obligation «за періоди, за які був сплачений»
        // (абз. 4 пп. 1.12) applies only to territories of combat actions, where the levy of the
        // month is already 0 under the status exemption (there is no «сплачені місяці» option).
        for (m, a) in accrued {
            ml_months.push(m);
            ml_total += a;
        }
    }
    if let DeclRows::Fop(r) = &mut rows {
        r.set(fop::R22, ml_total);
    }
    // Annex 1 and row 21 appear in the annual declaration and at termination.
    let termination = timeline.records.iter().any(|s| {
        s.reason == Some(status::StatusReason::Termination)
            && s.termination_date
                .is_some_and(|d| year.contains(d) && d <= end)
    });
    // Row 8.2, the transition to the general system: it is mandatory after the limit is exceeded,
    // or comes from a status in force from the day after the end of the period or earlier.
    let after_end = dates::next_day(end);
    let to_general =
        timeline.records.iter().any(|s| {
            s.system == System::General && s.valid_from > from && s.valid_from <= after_end
        }) || exceeded_in(ctx, org, &timeline, &rates, year, end)?;
    let mut esv = Vec::new();
    if !legal && (period == DeclPeriod::Year || termination) {
        // A provisional decision: a month of an earlier stretch of the year on the single tax
        // (before a transition to the general system or a termination) was declared with its own
        // annex 1, so annex 1 and row 21 take the last stretch only.
        let last_run = timeline.last_single_run(crate::domain::calendar::jan1(year), end);
        let earlier_stretch = |p: Period| {
            last_run.is_some_and(|(run_from, _)| {
                p.last_day() < run_from
                    && timeline
                        .periods(p.first_day(), p.last_day())
                        .iter()
                        .any(|(_, _, s)| s.is_single())
            })
        };
        for p in period.months(year).filter(|p| !earlier_stretch(*p)) {
            // A month before accounting started comes from «Вступні дані єдиного податку», because
            // annex 1 and row 21 cover the whole year (п. 296.3 ПКУ, ч. 8 ст. 9 Закону № 2464-VI).
            let month = if let Some(o) = opening.as_ref().and_then(|o| o.esv_of(p)) {
                Some(crate::queries::esv::opening_month(ctx, o)?)
            } else {
                esv_month(ctx, org, &timeline, p)?
            };
            if let Some(mut e) = month {
                // The month of the state registration of the 1st or the 2nd group is on the general
                // system (пп. 298.1.2 абз. 1 ПКУ). Its contribution, when there was income and a
                // base, is accrued and paid. Annex 1, though, covers only the period on the
                // simplified system with category code 6 (наказ № 578, додаток 1, п. 8, примітка
                // 11; row 21 is its total). This month belongs in annex ЄСВ1 of the declaration of
                // property and income (code 5, наказ № 859 розд. IV п. 6 пп. 7, 12), which chekchek
                // does not prepare, so the row of annex 1 stays empty.
                if timeline
                    .records
                    .iter()
                    .any(|s| s.fixed_group_registration_month(p))
                {
                    e.base = Amount::ZERO;
                    e.esv = Amount::ZERO;
                    e.days = 0;
                    e.share = kernel::Share::ZERO;
                    e.exempt = Some(crate::domain::esv::REGISTRATION_MONTH.to_string());
                }
                esv.push(e);
            }
        }
    }
    if let DeclRows::Fop(r) = &mut rows {
        let r21: Amount = esv.iter().map(|e| e.esv).fold(Amount::ZERO, |a, b| a + b);
        r.set(fop::R21, r21);
    }
    // The КВЕД of row 10 «Види підприємницької діяльності у звітному періоді» (in J0103509, розд. I
    // row 4). The row is named «у звітному періоді» (наказ № 578 у ред. № 57), so it lists only the
    // activities actually carried on in the reporting period (cumulative from 1 January). These are
    // the КВЕД of the income book records (the field «Вид діяльності» of a receipt or a manual
    // record; without it, the main activity of the status), including activities outside the status
    // (15 %, п. 293.4 ПКУ), with the main one first. Without income for the period, the main
    // activity is listed (unverified: the requirements of Електронного кабінету for an empty row
    // 10). For rows the accountant adds or removes in the declaration document, see
    // [`apply_kved_edits`].
    let mut kveds = computed_kveds(ctx, &timeline, &inc.kveds, from, end)?;
    // Apply the accountant's edits in the declaration document of the period ([`kved_edits`]).
    if let Some(rows) = &cut.kved_edits {
        kveds = apply_kved_edits(&kveds, rows)?;
    }
    let list = staff::employments(ctx, org, from, end)?;
    let mut employees = 0;
    for p in period.months(year) {
        employees = employees.max(staff::max_simultaneous(&list, p.first_day(), p.last_day()));
    }
    // The 10 days for payment count from the unmoved deadline unless the policy says otherwise.
    let count = crate::model::policy::payment_count(ctx, org, end)?;
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    let dl: DeclarationDeadlines = if form == DeclForm::F0103407 {
        calendar::annual(&cal, year, count)?
    } else {
        calendar::quarterly(&cal, end, count)?
    };
    let lines = rows
        .lines()
        .into_iter()
        .map(|l| DeclLine {
            code: l.code.to_string(),
            label: l.label.to_string(),
            value: l.value,
        })
        .collect();
    Ok(Declaration {
        lines,
        year: year.get(),
        period,
        period_label: period.label_of(year),
        form,
        legal,
        edition: if legal {
            crate::model::rates::FOP_LEGAL_DECLARATION_FORM
                .version(ctx, end)?
                .map(|(f, _)| f.edition().to_string())
        } else {
            None
        },
        rows,
        ml_months,
        advances,
        columns,
        column_split: if columns_assumed {
            ColumnSplit::Assumed
        } else {
            ColumnSplit::Exact
        },
        esv,
        kveds,
        employees,
        termination,
        to_general,
        prev_source,
        declared,
        deadline: dl.deadline,
        submit: dl.submit,
        pay: dl.pay,
        status: timeline
            .on(end)
            .map(OnDate::into_value)
            .map(|s| s.label_on(ctx, end))
            .transpose()?,
    })
}

/// Whether the filed declaration of the previous period of the year no longer matches the data: its
/// tax (row 12; J0103509 — 08) or levy (23; J0103509 — 19), which rows 13 / 24 (09 / 20) of this
/// declaration take, differ from the data, for example because a refund of an advance received in
/// that period reduced its income (ЗІР 107.01.07 № 42109). The result is a message for the
/// accountant to file the clarifying declaration of that period first, so that the rows of the
/// previous period are taken from it; `None` if they match or no declaration was filed.
pub fn stale_previous(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    year: Year,
    period: DeclPeriod,
) -> Result<Option<Notice>> {
    let Some(p) = period.prev() else {
        return Ok(None);
    };
    let legal = status::org_kind(ctx, org)? == OrgKind::Legal;
    let doc_type = if legal {
        LEGAL_DECLARATION
    } else {
        FOP_DECLARATION
    };
    let Some(filed) = filed_rows(ctx, org, doc_type, year, p)? else {
        return Ok(None);
    };
    let now = declaration_computed(ctx, org, year, p)?;
    let rows = if legal { "09 і 20" } else { "13 і 24" };
    let mut diffs = Vec::new();
    for (m, what) in [
        (Meaning::TaxAccrued, "податок"),
        (Meaning::LevyAccrued, "військовий збір"),
    ] {
        let (code, a, b) = (now.rows.code(m), filed.get(m), now.get(m));
        if a != b {
            diffs.push(format!(
                "{what} (ряд. {code}) — подано {}, за даними обліку {}",
                kernel::format_amount_ua(a),
                kernel::format_amount_ua(b)
            ));
        }
    }
    if diffs.is_empty() {
        return Ok(None);
    }
    Ok(Some(Notice::new(
        FopNotice::DeclarationPreviousChanged,
        format!(
            "Рядки {rows} беруться з останньої поданої декларації за {label}, а дані того періоду змінилися: {}. Якщо зміна — повернення авансу, отриманого в тому періоді, вона зменшує дохід того періоду (пп. 5 п. 292.11 ПКУ; ЗІР 107.01.07 № 42109): спершу подайте уточнюючу декларацію за {label} (п. 50.1 ПКУ), тоді рядки {rows} візьмуться з неї; інакше зміну буде враховано і в цій декларації, і в уточнюючій",
            diffs.join("; "),
            label = p.label_of(year)
        ),
    )))
}

/// Rows of the previous declaration period of the year: from the filed declaration (`snapshot`)
/// or computed from the data (`computed`); the first period has none.
fn prev_rows(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    legal: bool,
    year: Year,
    period: DeclPeriod,
    cut: &Cut,
    opening: Option<&Opening>,
) -> Result<(Option<DeclRows>, PrevSource, Option<Columns>)> {
    let (use_filed, known_through) = (cut.use_filed, cut.known_through);
    let doc_type = if legal {
        LEGAL_DECLARATION
    } else {
        FOP_DECLARATION
    };
    let Some(p) = period.prev() else {
        return Ok((None, PrevSource::None, None));
    };
    // A previous reporting declaration that was not filed is computed as the data stood at the end
    // of its period; a closing step and the current data keep their own cut-off.
    let known_through = if use_filed {
        known_through.map(|_| p.end(year))
    } else {
        known_through
    };
    // A legal entity needs the columns of the previous period computed from the data (J0103509 is
    // filed by columns), whatever the source of its totals.
    let computed = if legal {
        Some(declaration_with(
            ctx,
            org,
            year,
            p,
            Cut::computed(known_through),
        )?)
    } else {
        None
    };
    let columns = computed.as_ref().map(|d| d.columns.clone());
    Ok(match filed_rows(ctx, org, doc_type, year, p)? {
        Some(f) if use_filed => (Some(f), PrevSource::Snapshot, columns),
        _ => match opening.filter(|o| o.prev_period == Some(p)) {
            // The previous period ended before the start of accounting: rows 12 / 23 of the
            // declaration the payer filed for it (document «Вступні дані єдиного податку»).
            Some(o) => (Some(o.prev_rows(legal)), PrevSource::Opening, columns),
            None => {
                let rows = match computed {
                    Some(d) => d.rows,
                    None => declaration_with(ctx, org, year, p, Cut::computed(known_through))?.rows,
                };
                (Some(rows), PrevSource::Computed, columns)
            }
        },
    })
}

/// The limit of the group was exceeded within the year up to a date (forced transition,
/// row 8.2 of the annual declaration).
fn exceeded_in(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    rates: &YearRates,
    year: Year,
    end: Date,
) -> Result<bool> {
    Ok(limit_state(ctx, org, timeline, rates, year, end)?
        .exceeded_on
        .is_some())
}

/// The monthly declaration of the 2 % regime (п. 9 підрозд. 8 розд. XX ПКУ; the form of the
/// Ministry of Finance order of 26.04.2022 № 124): row 01 is the income of the month, and row 02 is
/// row 01 × the rate of the norm `fop.g3_rate_martial`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "FopMartialDeclaration")]
#[serde(rename_all = "camelCase")]
pub struct MartialDeclaration {
    pub year: i32,
    pub month: u32,
    pub legal: bool,
    /// The form and its order.
    pub edition: String,
    /// Row 01 — the income, row 02 — the tax.
    #[schemars(with = "std::collections::BTreeMap<String, Amount>")]
    pub rows: std::collections::BTreeMap<String, Amount>,
    pub rate: Percent,
}

/// The order behind the form of the monthly declaration of the 2 % regime.
pub const MARTIAL_EDITION: &str = "наказ Мінфіну від 26.04.2022 № 124 (декларація платника єдиного податку за ставкою 2 відсотки, податковий період — місяць)";

/// The income of the month `period` charged at 2 % and its tax. `None` means the month is outside
/// the regime (no version of the norm on its first day).
pub fn martial_month(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    period: Period,
) -> Result<Option<(Amount, Percent, Amount)>> {
    let Some(rate) = crate::model::rates::FOP_G3_RATE_MARTIAL.on(ctx, period.first_day())? else {
        return Ok(None);
    };
    let income = crate::queries::income::income_by_rows(
        ctx,
        org,
        timeline,
        period.first_day(),
        period.last_day(),
    )?
    .d2;
    Ok(Some((income, rate, YearRates::tax(income, rate))))
}

/// [`MartialDeclaration`] of a month.
pub fn martial_declaration(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    period: Period,
) -> Result<MartialDeclaration> {
    let timeline = Timeline::load(ctx, org)?;
    let Some((income, rate, tax)) = martial_month(ctx, org, &timeline, period)? else {
        return Err(Error::field(
            "month",
            format!(
                "{} — не місяць режиму 2 % (п. 9 підрозд. 8 розд. XX ПКУ діяв з 01.04.2022 по 31.07.2023)",
                period.label_ua()
            ),
        ));
    };
    let legal = crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal;
    let mut rows = std::collections::BTreeMap::new();
    rows.insert("01".to_string(), income);
    rows.insert("02".to_string(), tax);
    Ok(MartialDeclaration {
        year: period.year(),
        month: period.month(),
        legal,
        edition: MARTIAL_EDITION.to_string(),
        rows,
        rate,
    })
}
