//! Builds J0217026 «Уточнюючий розрахунок податкових зобов'язань з ПДВ у зв'язку з виправленням
//! самостійно виявлених помилок» (F0217026 for an individual) from a posted `vat.correction` (наказ
//! Мінфіну № 21 у ред. наказу № 400, форма і розд. VI Порядку).
//!
//! | Tag | Value |
//! |---|---|
//! | `HZY`, `HZM` | the reporting period: the month of the calculation (the period of the file) |
//! | `HZYP`, `HZMP` | the period being clarified |
//! | `HVPP` | the indicators of the period were clarified before (рядок 031) |
//! | `R…G{A,B}4`, `R…G{A,B}`, `R…G{A,B}6` | columns 4, 5, 6 of every line of the return (zeros are not written) |
//! | `R181GB6` | the fine (розд. VI п. 7) |
//! | `R182G3`, `R182GB6` | line 18.2: the unpaid liabilities and their reduction (column 6 has the sign «−», unverified) |
//! | `R191G3` | the amount of п. 200¹.3 ПКУ when the calculation is filed |
//! | `HD1`, `HD2`, `HD3` | the annexes filed with it |
//!
//! In the head, `C_DOC_STAN` = 3 («уточнюючий») for the calculation and its annexes, the period is
//! the reporting period of the calculation (`HZY` / `HZM`), and `C_DOC_CNT` is the order number of
//! the calculation among the calculations of the month («(перевірити)» against a file of the DPS;
//! наказ № 729 names the state and the reporting period, and the Порядок № 21 has no special rule).
//!
//! The annexes (розд. VI п. 8) carry `HZU`, the clarified period in `HZYP` / `HZMP` and only the
//! rows that change: the filed row with the sign «−», then the correct one. Their totals are the
//! sums of these rows. Д3 gives the correct indicators.

use engine::ModuleBuilder;
use engine::prelude::*;
use regforms::forms::{Dec0, FormCode, Int, J0200526, J0215226, J0217026, Tag};
use regforms::{DocState, FillRequest, Filled, FormData, FormPackage};

use super::j0200126::{annex_d1, annex_d3, codes_of, put_layers};
use engine::typed::{AnyDocRef, FieldSet};

use crate::vat_return::documents::vat_correction::{
    LINES_TABLE, VAT_CORRECTION, VatCorrectionHeader, d2_rows_of,
};
use crate::vat_return::domain::lines::*;
use crate::vat_return::domain::tables::{
    TableRow, TableSpec, column_sum, merge, put_rows, storno, table_rows,
};
use crate::vat_return::queries::declaration::{DeclLine, round};
use crate::vat_return::queries::filed::{D1_FORMS, Filed};

pub const FORM: &str = "J0217026";
pub const FORM_F: &str = "F0217026";

/// Columns 4, 5 and 6 of the return lines in J0217026, as `(line, column A, column B)`. Column A of
/// line 19.1 is only `R191G3`, the amount of п. 200¹.3 ПКУ when the calculation is filed.
///
/// Line 15 of the return (`R150G…` of J0200126: the decrease of the tax credit under пп. 192.1.1
/// ПКУ on a return of goods without a registered adjustment, Порядок № 21 розд. V п. 4 пп. 4) is
/// line **15.1** of the clarifying calculation (`R151G…`; the form of наказ № 400 has the same
/// text). Line 15.2 (`R152G…`) is what line 15 was before наказ № 400: the recalculation of the
/// share for non-current assets bought before 01.07.2015. The program does not fill it, because it
/// files no returns for the periods before 10.2024 (`package_of` is valid from 2024-10).
/// `tests::every_line_of_the_return_has_its_columns` checks that every line of the return with a
/// tag in J0200126 is listed here.
type Columns = Option<[Tag<Dec0>; 3]>;
const COLUMNS: &[(Line, Columns, Columns)] = &[
    (
        L1_1,
        Some([J0217026::R11GA4, J0217026::R11GA, J0217026::R11GA6]),
        Some([J0217026::R11GB4, J0217026::R11GB, J0217026::R11GB6]),
    ),
    (
        L1_2,
        Some([J0217026::R12GA4, J0217026::R12GA, J0217026::R12GA6]),
        Some([J0217026::R12GB4, J0217026::R12GB, J0217026::R12GB6]),
    ),
    (
        L1_3,
        Some([J0217026::R13GA4, J0217026::R13GA, J0217026::R13GA6]),
        Some([J0217026::R13GB4, J0217026::R13GB, J0217026::R13GB6]),
    ),
    (
        L2_1,
        Some([J0217026::R21GA4, J0217026::R21GA, J0217026::R21GA6]),
        None,
    ),
    (
        L2_2,
        Some([J0217026::R22GA4, J0217026::R22GA, J0217026::R22GA6]),
        None,
    ),
    (
        L2_3_1,
        Some([J0217026::R231GA4, J0217026::R231GA, J0217026::R231GA6]),
        None,
    ),
    (
        L2_3_2,
        Some([J0217026::R232GA4, J0217026::R232GA, J0217026::R232GA6]),
        Some([J0217026::R232GB4, J0217026::R232GB, J0217026::R232GB6]),
    ),
    (
        L2_3_3,
        Some([J0217026::R233GA4, J0217026::R233GA, J0217026::R233GA6]),
        Some([J0217026::R233GB4, J0217026::R233GB, J0217026::R233GB6]),
    ),
    (
        L3,
        Some([J0217026::R30GA4, J0217026::R30GA, J0217026::R30GA6]),
        None,
    ),
    (
        L4_1,
        Some([J0217026::R41GA4, J0217026::R41GA, J0217026::R41GA6]),
        Some([J0217026::R41GB4, J0217026::R41GB, J0217026::R41GB6]),
    ),
    (
        L4_1_1,
        Some([J0217026::R411GA4, J0217026::R411GA, J0217026::R411GA6]),
        Some([J0217026::R411GB4, J0217026::R411GB, J0217026::R411GB6]),
    ),
    (
        L4_2,
        Some([J0217026::R42GA4, J0217026::R42GA, J0217026::R42GA6]),
        Some([J0217026::R42GB4, J0217026::R42GB, J0217026::R42GB6]),
    ),
    (
        L4_2_1,
        Some([J0217026::R421GA4, J0217026::R421GA, J0217026::R421GA6]),
        Some([J0217026::R421GB4, J0217026::R421GB, J0217026::R421GB6]),
    ),
    (
        L4_3,
        Some([J0217026::R43GA4, J0217026::R43GA, J0217026::R43GA6]),
        Some([J0217026::R43GB4, J0217026::R43GB, J0217026::R43GB6]),
    ),
    (
        L4_3_1,
        Some([J0217026::R431GA4, J0217026::R431GA, J0217026::R431GA6]),
        Some([J0217026::R431GB4, J0217026::R431GB, J0217026::R431GB6]),
    ),
    (
        L5,
        Some([J0217026::R50GA4, J0217026::R50GA, J0217026::R50GA6]),
        None,
    ),
    (
        L5_1,
        Some([J0217026::R51GA4, J0217026::R51GA, J0217026::R51GA6]),
        None,
    ),
    (
        L5_1_1,
        Some([J0217026::R511GA4, J0217026::R511GA, J0217026::R511GA6]),
        None,
    ),
    (
        L6_1,
        Some([J0217026::R61GA4, J0217026::R61GA, J0217026::R61GA6]),
        Some([J0217026::R61GB4, J0217026::R61GB, J0217026::R61GB6]),
    ),
    (
        L6_2,
        Some([J0217026::R62GA4, J0217026::R62GA, J0217026::R62GA6]),
        Some([J0217026::R62GB4, J0217026::R62GB, J0217026::R62GB6]),
    ),
    (
        L7_1,
        Some([J0217026::R71GA4, J0217026::R71GA, J0217026::R71GA6]),
        Some([J0217026::R71GB4, J0217026::R71GB, J0217026::R71GB6]),
    ),
    (
        L9,
        None,
        Some([J0217026::R90GB4, J0217026::R90GB, J0217026::R90GB6]),
    ),
    (
        L10_1,
        Some([J0217026::R101GA4, J0217026::R101GA, J0217026::R101GA6]),
        Some([J0217026::R101GB4, J0217026::R101GB, J0217026::R101GB6]),
    ),
    (
        L10_2,
        Some([J0217026::R102GA4, J0217026::R102GA, J0217026::R102GA6]),
        Some([J0217026::R102GB4, J0217026::R102GB, J0217026::R102GB6]),
    ),
    (
        L10_3,
        Some([J0217026::R103GA4, J0217026::R103GA, J0217026::R103GA6]),
        Some([J0217026::R103GB4, J0217026::R103GB, J0217026::R103GB6]),
    ),
    (
        L10_4,
        Some([J0217026::R104GA4, J0217026::R104GA, J0217026::R104GA6]),
        None,
    ),
    (
        L11_1,
        Some([J0217026::R111GA4, J0217026::R111GA, J0217026::R111GA6]),
        Some([J0217026::R111GB4, J0217026::R111GB, J0217026::R111GB6]),
    ),
    (
        L11_2,
        Some([J0217026::R112GA4, J0217026::R112GA, J0217026::R112GA6]),
        Some([J0217026::R112GB4, J0217026::R112GB, J0217026::R112GB6]),
    ),
    (
        L11_3,
        Some([J0217026::R113GA4, J0217026::R113GA, J0217026::R113GA6]),
        Some([J0217026::R113GB4, J0217026::R113GB, J0217026::R113GB6]),
    ),
    (
        L13_1,
        Some([J0217026::R131GA4, J0217026::R131GA, J0217026::R131GA6]),
        Some([J0217026::R131GB4, J0217026::R131GB, J0217026::R131GB6]),
    ),
    (
        L13_2,
        Some([J0217026::R132GA4, J0217026::R132GA, J0217026::R132GA6]),
        Some([J0217026::R132GB4, J0217026::R132GB, J0217026::R132GB6]),
    ),
    (
        L14,
        Some([J0217026::R140GA4, J0217026::R140GA, J0217026::R140GA6]),
        Some([J0217026::R140GB4, J0217026::R140GB, J0217026::R140GB6]),
    ),
    (
        L15,
        Some([J0217026::R151GA4, J0217026::R151GA, J0217026::R151GA6]),
        Some([J0217026::R151GB4, J0217026::R151GB, J0217026::R151GB6]),
    ),
    (
        L16,
        None,
        Some([J0217026::R160GB4, J0217026::R160GB, J0217026::R160GB6]),
    ),
    (
        L16_1,
        None,
        Some([J0217026::R161GB4, J0217026::R161GB, J0217026::R161GB6]),
    ),
    (
        L16_2,
        None,
        Some([J0217026::R162GB4, J0217026::R162GB, J0217026::R162GB6]),
    ),
    (
        L17,
        None,
        Some([J0217026::R170GB4, J0217026::R170GB, J0217026::R170GB6]),
    ),
    (
        L18,
        None,
        Some([J0217026::R180GB4, J0217026::R180GB, J0217026::R180GB6]),
    ),
    (
        L19,
        None,
        Some([J0217026::R190GB4, J0217026::R190GB, J0217026::R190GB6]),
    ),
    (
        L19_1,
        None,
        Some([J0217026::R191GB4, J0217026::R191GB, J0217026::R191GB6]),
    ),
    (
        L20,
        None,
        Some([J0217026::R200GB4, J0217026::R200GB, J0217026::R200GB6]),
    ),
    (
        L20_1,
        None,
        Some([J0217026::R201GB4, J0217026::R201GB, J0217026::R201GB6]),
    ),
    (
        L20_2,
        None,
        Some([J0217026::R202GB4, J0217026::R202GB, J0217026::R202GB6]),
    ),
    (
        L20_2_1,
        None,
        Some([J0217026::R2021GB4, J0217026::R2021GB, J0217026::R2021GB6]),
    ),
    (
        L20_2_2,
        None,
        Some([J0217026::R2022GB4, J0217026::R2022GB, J0217026::R2022GB6]),
    ),
    (
        L20_3,
        None,
        Some([J0217026::R203GB4, J0217026::R203GB, J0217026::R203GB6]),
    ),
    (
        L21,
        None,
        Some([J0217026::R210GB4, J0217026::R210GB, J0217026::R210GB6]),
    ),
];

/// Which rows of a table a total row of Д1 sums.
#[derive(Debug, Clone, Copy)]
enum Rows {
    All,
    /// The rows whose key column `.0` is empty.
    KeyEmpty(usize),
    /// The rows whose key column `.0` is filled.
    KeyFilled(usize),
}

impl Rows {
    fn takes(self, row: &TableRow) -> bool {
        match self {
            Rows::All => true,
            Rows::KeyEmpty(i) => row.key[i].is_empty(),
            Rows::KeyFilled(i) => !row.key[i].is_empty(),
        }
    }
}

/// A total row of a Д1 table: one tag per value column of the table (`None` if the total row of the
/// form has «х» in that column), and the rows it sums.
struct TotalRow {
    tags: &'static [Option<&'static str>],
    rows: Rows,
}

/// The key column of table 2.1 «ознака здійснення операцій з придбання необоротних активів»,
/// графа 5.
const T21_ASSETS: usize = 4;
/// The key column of table 2.2 «ознака здійснення операцій з придбання необоротних активів»,
/// графа 3.2.
const T22_ASSETS: usize = 3;
/// The key column of table 2.2 «інший документ (рядок 15 декларації)», графа 3.4 (month).
const T22_OTHER_DOCUMENT: usize = 6;

/// The totals of table 2.2 of Д1 that have no rows of their own: «Усього за послугами, отриманими
/// від нерезидента на митній території України: переноситься до рядка 13.1 / 13.2 декларації». The
/// calculation gives their change (the corrected values less the filed ones).
const D1_ROWLESS_TOTALS: &[&str] = &[
    J0200526::R0223G4.name(),
    J0200526::R0223G5.name(),
    J0200526::R0223G8.name(),
    J0200526::R0224G4.name(),
    J0200526::R0224G6.name(),
    J0200526::R0224G8.name(),
];

/// The tables of Д1 compared row by row, with their total rows (Порядок № 21 розд. VI п. 8: the
/// filed row with «−», then the correct one, with every column of the row, so the key is every text
/// column of the form).
const D1_TABLES: &[(TableSpec, &[TotalRow])] = &[
    (
        TableSpec {
            key: &[
                J0200526::T111RXXXXG2.name(),
                J0200526::T111RXXXXG3D.name(),
                J0200526::T111RXXXXG4S.name(),
                J0200526::T111RXXXXG5.name(),
            ],
            values: &[
                J0200526::T111RXXXXG6.name(),
                J0200526::T111RXXXXG7.name(),
                J0200526::T111RXXXXG8.name(),
                J0200526::T111RXXXXG9.name(),
            ],
        },
        &[TotalRow {
            tags: &[
                Some(J0200526::R0111G6.name()),
                Some(J0200526::R0111G7.name()),
                Some(J0200526::R0111G8.name()),
                Some(J0200526::R0111G9.name()),
            ],
            rows: Rows::All,
        }],
    ),
    (
        TableSpec {
            key: &[
                J0200526::T21RXXXXG2.name(),
                J0200526::T21RXXXXG31.name(),
                J0200526::T21RXXXXG32.name(),
                J0200526::T21RXXXXG4.name(),
                J0200526::T21RXXXXG5.name(),
            ],
            values: &[
                J0200526::T21RXXXXG6.name(),
                J0200526::T21RXXXXG7.name(),
                J0200526::T21RXXXXG8.name(),
                J0200526::T21RXXXXG9.name(),
                J0200526::T21RXXXXG10.name(),
            ],
        },
        &[
            TotalRow {
                tags: &[
                    Some(J0200526::R021G6.name()),
                    Some(J0200526::R021G7.name()),
                    Some(J0200526::R021G8.name()),
                    Some(J0200526::R021G9.name()),
                    Some(J0200526::R021G10.name()),
                ],
                rows: Rows::All,
            },
            // «у тому числі: придбання … необоротних активів» (графа 9 — «х»)
            TotalRow {
                tags: &[
                    Some(J0200526::R0211G6.name()),
                    Some(J0200526::R0211G7.name()),
                    Some(J0200526::R0211G8.name()),
                    None,
                    Some(J0200526::R0211G10.name()),
                ],
                rows: Rows::KeyFilled(T21_ASSETS),
            },
        ],
    ),
    (
        // графи 3.1 (period of the corrected tax invoice), 3.2 (non-current assets), 3.3 (the
        // adjustment, line 14), 3.4 (another document, line 15)
        TableSpec {
            key: &[
                J0200526::T22RXXXXG2.name(),
                J0200526::T22RXXXXG311.name(),
                J0200526::T22RXXXXG312.name(),
                J0200526::T22RXXXXG32.name(),
                J0200526::T22RXXXXG331.name(),
                J0200526::T22RXXXXG332.name(),
                J0200526::T22RXXXXG341.name(),
                J0200526::T22RXXXXG342.name(),
            ],
            values: &[
                J0200526::T22RXXXXG4.name(),
                J0200526::T22RXXXXG5.name(),
                J0200526::T22RXXXXG6.name(),
                J0200526::T22RXXXXG7.name(),
                J0200526::T22RXXXXG8.name(),
            ],
        },
        // «Усього …, у тому числі: переноситься до рядка 14 декларації» (`R022…`) and «… до рядка
        // 15 декларації» (`R0220…`) are the two total rows of the form of Д1 (наказ № 400); it has
        // no total of both.
        &[
            TotalRow {
                tags: &[
                    Some(J0200526::R022G4.name()),
                    Some(J0200526::R022G5.name()),
                    Some(J0200526::R022G6.name()),
                    Some(J0200526::R022G7.name()),
                    Some(J0200526::R022G8.name()),
                ],
                rows: Rows::KeyEmpty(T22_OTHER_DOCUMENT),
            },
            TotalRow {
                tags: &[
                    Some(J0200526::R0220G4.name()),
                    Some(J0200526::R0220G5.name()),
                    Some(J0200526::R0220G6.name()),
                    Some(J0200526::R0220G7.name()),
                    Some(J0200526::R0220G8.name()),
                ],
                rows: Rows::KeyFilled(T22_OTHER_DOCUMENT),
            },
            // «у тому числі: придбання … необоротних активів» (графа 7 — «х»)
            TotalRow {
                tags: &[
                    Some(J0200526::R0221G4.name()),
                    Some(J0200526::R0221G5.name()),
                    Some(J0200526::R0221G6.name()),
                    None,
                    Some(J0200526::R0221G8.name()),
                ],
                rows: Rows::KeyFilled(T22_ASSETS),
            },
        ],
    ),
];

/// The package of the form `code`.
pub fn package_of(code: &str) -> FormPackage {
    let decl = codes_of(code);
    let package = FormPackage::new(code)
        .title("Уточнюючий розрахунок податкових зобов'язань з ПДВ")
        .norm("Наказ Мінфіну від 28.01.2016 № 21 у ред. наказу від 09.08.2024 № 400 (розд. VI Порядку); п. 50.1 ПКУ")
        .periods(&[regforms::InYear::Month])
        .valid_from(kernel::period!(2024, 10))
        .per_document(VAT_CORRECTION)
        .head_state(DocState::Clarifying)
        .foreign_annex(decl.d1.as_str())
        .foreign_annex(decl.d2.as_str())
        .foreign_annex(decl.d3.as_str());
    crate::invoices::regforms::filed_by_vat_payers(package, code)
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(package_of(FORM), fill));
    m.contribute::<regforms::RegForms>(regforms::registry::form(package_of(FORM_F), fill));
}

/// Rounds an amount of the calculation to whole hryvnias: «Усі показники у податковій звітності
/// проставляються у гривнях без копійок з відповідним округленням за загальновстановленими
/// правилами» (п. 4 розд. III Порядку № 21), half away from zero, applied to the absolute value
/// (`regforms::round_amount_uah`). The sums that the accountant types with kopecks arrive here
/// unrounded (р. 18.2 «зменшити залишок на суму»: 1 000,50 → 1 001, not 1 000 as rounding to even
/// would give; scenario `vat-corrections/ur-18-2-entered-half-hryvnia`).
fn whole(a: Amount) -> Decimal {
    regforms::round_amount_uah(a)
}

fn put(d: &mut FormData, tag: &str, a: Amount) {
    if !a.is_zero() {
        d.set(tag, whole(a));
    }
}

/// Rounds a non-zero amount to whole hryvnias, half away from zero (a zero is not written): п. 4
/// розд. III Порядку № 21, «за загальними правилами округлення» (unverified).
fn uah_cell(a: Amount) -> Option<Dec0> {
    (!a.is_zero()).then(|| Dec0::round_uah(whole(a)))
}

/// A whole-hryvnia column of the form, zeros not written.
fn put_tag(d: &mut FormData, tag: Tag<Dec0>, a: Amount) {
    if let Some(v) = uah_cell(a) {
        d.put(tag, v);
    }
}

/// The order number of the calculation among the posted calculations of its month.
fn order_in_month(ctx: &ReadCtx<'_>, doc: &Document) -> Result<u32> {
    let p = Period::of(doc.date);
    let all = ctx.all_documents(&DocFilter {
        org: Some(doc.org),
        types: Some(vec![VAT_CORRECTION.into()]),
        from: Some(p.first_day()),
        to: Some(p.last_day()),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let n = all
        .iter()
        .filter(|d| d.is_posted() && (d.date, d.seq) <= (doc.date, doc.seq))
        .count();
    // saturate: a count of documents fits u32
    Ok(u32::try_from(n.max(1)).unwrap_or(1))
}

/// The lines of the document as lines of the return (column 5).
fn lines_after(doc: &Document) -> Result<Vec<DeclLine>> {
    let mut out = Vec::new();
    for r in doc.table(LINES_TABLE)? {
        let Some(def) = r.code.as_ref().and_then(def_of) else {
            continue;
        };
        out.push(DeclLine {
            code: def.line.to_string(),
            label: def.label.to_string(),
            base: r.base_after,
            vat: r.vat_after,
            tag_base: def.tag_base.map(|t| t.name().to_string()),
            tag_vat: def.tag_vat.map(|t| t.name().to_string()),
            exact_base: None,
            exact_vat: None,
        });
    }
    Ok(out)
}

/// Sets the marks of an annex of the calculation (розд. VI п. 8): «уточнюючий», the date and the
/// clarified period. Д1, Д2 and Д3 have the same tags of the same types, so the typed tags of Д1
/// serve all three.
fn mark_annex(d: &mut FormData, period: Period, date: Date) {
    d.put(J0200526::HZU, true);
    d.put(J0200526::HFILL, date);
    d.put(J0200526::HZYP, Int::from(period.year()));
    d.put(J0200526::HZMP, Int::from(period.month()));
}

pub fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    crate::invoices::regforms::require_legal_entity(req)?;
    let doc = crate::invoices::regforms::source_document(
        ctx,
        req,
        VAT_CORRECTION,
        "Уточнюючий розрахунок з ПДВ",
    )?;
    // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic check
    // on save reports a malformed field
    let h = VatCorrectionHeader::read_draft(&doc.header).value;
    let fig = &h.figures;
    let period: Period = h.period.ok_or_else(|| {
        Error::field(
            "document",
            "В уточнюючому розрахунку не вказано період, що уточнюється",
        )
    })?;
    let c = codes_of(&req.form);
    let mut d = FormData::new(req.form.as_str()).with_doc_count(order_in_month(ctx, &doc)?);
    d.put(J0217026::HZYP, period.year().into());
    d.put(J0217026::HZMP, period.month().into());
    // saturate: an unset flag means not corrected before
    if fig.already_corrected.unwrap_or(false) {
        d.put(J0217026::HVPP, true);
    }
    let mut diff: std::collections::BTreeMap<Line, Amount> = Default::default();
    let mut r19_after = Amount::ZERO;
    for r in doc.table(LINES_TABLE)? {
        let Some(code) = r.code else {
            continue;
        };
        let Some((_, a, b)) = COLUMNS.iter().find(|(l, _, _)| *l == code) else {
            continue;
        };
        if code == L19 {
            r19_after = r.vat_after;
        }
        if let Some([before, after, change]) = a {
            put_tag(&mut d, *before, r.base_before);
            put_tag(&mut d, *after, r.base_after);
            put_tag(&mut d, *change, r.base_diff);
        }
        if let Some([before, after, change]) = b {
            put_tag(&mut d, *before, r.vat_before);
            put_tag(&mut d, *after, r.vat_after);
            put_tag(&mut d, *change, r.vat_diff);
        }
        diff.insert(code, r.vat_diff);
    }
    // saturate: a figure not entered is zero
    let get = |a: Option<Amount>| a.unwrap_or(Amount::ZERO);
    if r19_after.is_positive() {
        put_tag(&mut d, J0217026::R191G3, get(fig.sea_amount_used));
    }
    put_tag(&mut d, J0217026::R181GB6, get(fig.penalty));
    let reduction = get(fig.liability_reduction_applied);
    let unpaid = get(fig.unpaid_liabilities);
    if diff.get(&L18).is_some_and(|a| a.is_negative()) {
        put_tag(&mut d, J0217026::R182G3, unpaid);
        put_tag(&mut d, J0217026::R182GB6, -reduction);
    }
    d.put(J0217026::HFILL, doc.date);
    let mut annexes = Vec::new();
    // Д1: the rows that change
    let filed = Filed::load(ctx, &req.org, Some(AnyDocRef(doc.id)))?;
    let after = lines_after(&doc)?;
    // Gets the dates of the clarified return period (a quarter for a ФОП).
    let span = crate::vat_return::queries::declaration::span_of(ctx, &req.org, period)?;
    let corrected = annex_d1(ctx, req, &after, &span, c.d1, doc.date)?;
    let filed_d1 = filed.annexes_of(period, D1_FORMS, false);
    let mut d1 = FormData::new(c.d1.as_str());
    let mut any = false;
    for (spec, totals) in D1_TABLES {
        let before = merge(filed_d1.iter().flat_map(|f| table_rows(f, *spec)));
        let now = merge(table_rows(&corrected, *spec));
        let rows = storno(&before, &now);
        if rows.is_empty() {
            continue;
        }
        any = true;
        put_rows(&mut d1, *spec, &rows);
        for total in *totals {
            let taken: Vec<TableRow> = rows
                .iter()
                .filter(|r| total.rows.takes(r))
                .cloned()
                .collect();
            for (i, tag) in total.tags.iter().enumerate() {
                if let Some(tag) = tag {
                    put(&mut d1, tag, round(column_sum(&taken, i)));
                }
            }
        }
    }
    for tag in D1_ROWLESS_TOTALS {
        let filed_total: Amount = filed_d1.iter().map(|f| Amount::new(f.number(tag))).sum();
        let change = Amount::new(corrected.number(tag)) - filed_total;
        if !change.is_zero() {
            any = true;
            put(&mut d1, tag, change);
        }
    }
    if any {
        mark_annex(&mut d1, period, doc.date);
        d.put(J0217026::HD1, true);
        annexes.push(d1);
    }
    // Д2: the storno rows of the layers kept in the document
    let layers = d2_rows_of(&doc)?;
    let changed = |c: &Line| diff.get(c).is_some_and(|a| !a.is_zero());
    if !layers.is_empty() || [L19, L20_1, L20_2, L21].iter().any(changed) {
        let mut f2 = J0215226::new();
        put_layers(&mut f2, &layers, &req.taxpayer.ipn);
        let sum = |f: fn(&crate::vat_return::domain::layers::Layer) -> Amount| -> Option<Dec0> {
            uah_cell(round(layers.iter().map(f).sum()))
        };
        f2.R01G6 = sum(|l| l.amount);
        f2.R01G8 = sum(|l| l.debt_offset);
        f2.R01G9 = sum(|l| l.refund);
        f2.R01G10 = sum(|l| l.carry);
        let mut d2 = f2.into_data(c.d2);
        mark_annex(&mut d2, period, doc.date);
        d.put(J0217026::HD2, true);
        annexes.push(d2);
    }
    // Д3: the correct indicators when line 20.2 changes
    if changed(&L20_2) {
        let s = crate::vat_return::registers::settings::load(ctx, &req.org, period)?;
        let mut d3 = annex_d3(ctx, &s, &after, period, c.d3)?;
        mark_annex(&mut d3, period, doc.date);
        d.put(J0217026::HD3, true);
        annexes.push(d3);
    }
    let mut filled = Filled::new(d);
    for a in annexes {
        filled = filled.annex(a);
    }
    // Takes the shortfall against the payments, including those entered after the calculation was
    // saved, as the warning at its posting does (not the figure stored at the save, so a paid
    // calculation gets no warning).
    let shortfall = crate::vat_return::documents::vat_correction::payment_shortfall(ctx, &doc)?;
    if shortfall.is_positive() {
        filled = filled.notice(engine::notice::Notice::new(
            crate::rules::VatNotice::CorrectionPaymentShortfall,
            format!(
                "Перед поданням уточнюючого розрахунку сплатіть суму недоплати і штраф (п. 50.1 ПКУ): не сплачено {}",
                crate::model::rates::money(shortfall)
            ),
        ));
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_matches_the_schema() {
        assert_eq!(package_of(FORM).problems(), Vec::<String>::new());
        assert_eq!(package_of(FORM_F).problems(), Vec::<String>::new());
    }

    /// Every total row of Д1 has one tag per value column, and table 2.2 splits its totals by графа
    /// 3.4 (line 15), the column that `T22_OTHER_DOCUMENT` names.
    #[test]
    fn d1_totals_match_their_tables() {
        for (spec, totals) in D1_TABLES {
            for t in *totals {
                assert_eq!(t.tags.len(), spec.values.len(), "{:?}", t.tags);
            }
        }
        let (t21, _) = &D1_TABLES[1];
        assert_eq!(t21.key[T21_ASSETS], "T21RXXXXG5");
        let (t22, _) = &D1_TABLES[2];
        assert_eq!(t22.key[T22_OTHER_DOCUMENT], "T22RXXXXG341");
        assert_eq!(t22.key[T22_ASSETS], "T22RXXXXG32");
    }

    /// Returns the tag of column 5 of a line in J0217026 by its tag in J0200126. The name is the
    /// same, except that line 15 of the return is line 15.1 of the calculation (`R150G…` →
    /// `R151G…`).
    fn clarified_tag(decl: &str) -> String {
        match decl.strip_prefix("R150G") {
            Some(rest) => format!("R151G{rest}"),
            None => decl.to_string(),
        }
    }

    /// Every line of the return with a column in J0200126 has columns 4–6 here: a line missing from
    /// `COLUMNS` silently drops out of the calculation's XML. Column 5 is the line's tag in the
    /// return. Column A of line 19.1 is `R191G3`, written separately (`fill`).
    #[test]
    fn every_line_of_the_return_has_its_columns() {
        let mut problems = Vec::new();
        for def in LINES {
            let Some((_, a, b)) = COLUMNS.iter().find(|(l, _, _)| *l == def.line) else {
                problems.push(format!("рядок {}: немає в COLUMNS", def.line));
                continue;
            };
            let column_a = if def.line == L19_1 {
                None
            } else {
                def.tag_base
            };
            for (side, decl, ur) in [("А", column_a, a), ("Б", def.tag_vat, b)] {
                match (decl, ur) {
                    (None, None) => {}
                    (Some(t), Some([_, after, _])) => {
                        if after.name() != clarified_tag(t.name()) {
                            problems.push(format!(
                                "рядок {} колонка {side}: {} в УР, {} у декларації",
                                def.line,
                                after.name(),
                                t.name()
                            ));
                        }
                    }
                    (Some(t), None) => problems.push(format!(
                        "рядок {} колонка {side}: {} у декларації, граф в УР немає",
                        def.line,
                        t.name()
                    )),
                    (None, Some(_)) => problems.push(format!(
                        "рядок {} колонка {side}: графи в УР, тегу в декларації немає",
                        def.line
                    )),
                }
            }
        }
        assert_eq!(problems, Vec::<String>::new());
        for line in CREDIT.iter().chain(LIABILITIES) {
            assert!(COLUMNS.iter().any(|(l, _, _)| l == line), "рядок {line}");
        }
    }
}
