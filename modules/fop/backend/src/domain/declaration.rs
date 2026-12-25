//! Pure arithmetic of the single tax declaration rows: the period's income by rows 01–07, and the
//! tax and military levy rows of F0103309 / F0103407 (a FOP) and J0103509 (a legal entity of the
//! 3rd group). The data come from `queries::declaration`.

use std::collections::BTreeMap;

use engine::kinds::Kved;
use engine::prelude::*;
use engine::typed::Ref;
use kernel::FormLine;
use serde::{Serialize, Serializer};

use crate::model::declaration_rows::{
    DeclarationBlank, FopDeclarationForm, LegalDeclarationForm, fop, legal,
};
use crate::model::rates::YearRates;
use crate::model::status::{Group, RateClass};
use crate::registers::fop_income::IncomeKind;

/// The amounts of the lines of one declaration form. A line the declaration does not fill (rows
/// 15–20 of a reporting one, a line of another section) is blank on the form, that is, 0
/// ([`Lines::get`]).
pub struct Lines<F: DeclarationBlank>(BTreeMap<FormLine<F>, Amount>);

impl<F: DeclarationBlank> Lines<F> {
    pub fn new() -> Self {
        Lines(BTreeMap::new())
    }

    /// The amount of a line; a line not filled is blank on the form, that is, 0.
    pub fn get(&self, line: &FormLine<F>) -> Amount {
        // saturate: a line the declaration does not fill is blank on the form, that is, 0
        self.0.get(line).copied().unwrap_or(Amount::ZERO)
    }

    pub fn set(&mut self, line: FormLine<F>, v: Amount) {
        self.0.insert(line, v);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The accrued tax and levy (rows 12 and 23 of F0103309, 08 and 19 of J0103509), which the next
    /// period takes as its rows of the previous period.
    pub fn accrued(tax: Amount, levy: Amount) -> Self {
        let mut l = Self::new();
        l.set(F::TAX_ACCRUED, tax);
        l.set(F::LEVY_ACCRUED, levy);
        l
    }

    /// Reads the lines stored by code (the «rows» table of a declaration document); a code the form
    /// does not have is an error.
    pub fn parse(rows: impl IntoIterator<Item = (Option<String>, Amount)>) -> Result<Self> {
        let mut l = Self::new();
        for (code, v) in rows {
            // saturate: not silent: a blank code fails the parse below with an error
            let code = code.unwrap_or_default();
            let line = FormLine::<F>::parse(&code).map_err(|e| {
                Error::internal(format!("рядок декларації «{code}»: {}", e.message()))
            })?;
            l.set(line, v);
        }
        Ok(l)
    }

    /// The lines of the form in its order, with their content and amount.
    pub fn lines(&self) -> impl Iterator<Item = (&'static FormLine<F>, &'static str, Amount)> + '_ {
        F::ROWS
            .iter()
            .map(|(line, label)| (line, *label, self.get(line)))
    }
}

impl<F: DeclarationBlank> Default for Lines<F> {
    fn default() -> Self {
        Self::new()
    }
}

impl<F: DeclarationBlank> Clone for Lines<F> {
    fn clone(&self) -> Self {
        Lines(self.0.clone())
    }
}

impl<F: DeclarationBlank> PartialEq for Lines<F> {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl<F: DeclarationBlank> std::fmt::Debug for Lines<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_map().entries(self.0.iter()).finish()
    }
}

impl<F: DeclarationBlank> Serialize for Lines<F> {
    /// Serializes as a plain map of code → amount.
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.0.serialize(s)
    }
}

impl<F: DeclarationBlank> FromIterator<(FormLine<F>, Amount)> for Lines<F> {
    fn from_iter<I: IntoIterator<Item = (FormLine<F>, Amount)>>(iter: I) -> Self {
        Lines(iter.into_iter().collect())
    }
}

/// The lines of F0103309 / F0103407.
pub type FopRows = Lines<FopDeclarationForm>;
/// The lines of J0103509.
pub type LegalRows = Lines<LegalDeclarationForm>;

/// The rows of a declaration by form: a FOP files F0103309 / F0103407, a legal entity of the 3rd
/// group J0103509; the numbers of their lines differ.
#[derive(Debug, Clone, PartialEq)]
pub enum DeclRows {
    Fop(FopRows),
    Legal(LegalRows),
}

/// A line of the form as the preview, the print form and the document show it.
#[derive(Debug, Clone, PartialEq)]
pub struct LineView {
    /// The key of the line (`01`), the one in the data and the API.
    pub code: &'static str,
    /// The number of the line as printed on the form (J0103509: `1`), the one the accountant sees.
    pub number: &'static str,
    pub label: &'static str,
    pub value: Amount,
    /// An income line of the period ([`DeclarationBlank::INCOME`]).
    pub income: bool,
}

fn views<F: DeclarationBlank>(l: &Lines<F>) -> Vec<LineView> {
    l.lines()
        .map(|(line, label, value)| LineView {
            code: line.as_str(),
            number: line.printed(),
            label,
            value,
            income: F::INCOME.contains(line),
        })
        .collect()
}

/// A line with a specific meaning, whose number differs between the two forms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meaning {
    TaxAccrued,
    LevyAccrued,
    TaxPayable,
    LevyPayable,
}

fn line_of<F: DeclarationBlank>(m: Meaning) -> FormLine<F> {
    match m {
        Meaning::TaxAccrued => F::TAX_ACCRUED,
        Meaning::LevyAccrued => F::LEVY_ACCRUED,
        Meaning::TaxPayable => F::TAX_PAYABLE,
        Meaning::LevyPayable => F::LEVY_PAYABLE,
    }
}

impl DeclRows {
    /// The empty rows of the organization's form.
    pub fn empty(legal: bool) -> Self {
        if legal {
            DeclRows::Legal(Lines::new())
        } else {
            DeclRows::Fop(Lines::new())
        }
    }

    /// J0103509 of a legal entity.
    pub fn is_legal(&self) -> bool {
        matches!(self, DeclRows::Legal(_))
    }

    pub fn is_empty(&self) -> bool {
        match self {
            DeclRows::Fop(l) => l.is_empty(),
            DeclRows::Legal(l) => l.is_empty(),
        }
    }

    /// The rows stored by code in a declaration document; `legal` chooses the form.
    pub fn parse(
        legal: bool,
        rows: impl IntoIterator<Item = (Option<String>, Amount)>,
    ) -> Result<Self> {
        Ok(if legal {
            DeclRows::Legal(Lines::parse(rows)?)
        } else {
            DeclRows::Fop(Lines::parse(rows)?)
        })
    }

    /// The accrued tax and levy on the form that `legal` selects ([`Lines::accrued`]).
    pub fn accrued(legal: bool, tax: Amount, levy: Amount) -> Self {
        if legal {
            DeclRows::Legal(Lines::accrued(tax, levy))
        } else {
            DeclRows::Fop(Lines::accrued(tax, levy))
        }
    }

    /// The amount of the line of a given meaning.
    pub fn get(&self, m: Meaning) -> Amount {
        match self {
            DeclRows::Fop(l) => l.get(&line_of(m)),
            DeclRows::Legal(l) => l.get(&line_of(m)),
        }
    }

    /// The number of the line of a given meaning on this form.
    pub fn code(&self, m: Meaning) -> String {
        match self {
            DeclRows::Fop(_) => line_of::<FopDeclarationForm>(m).to_string(),
            DeclRows::Legal(_) => line_of::<LegalDeclarationForm>(m).to_string(),
        }
    }

    /// Sets the tax and the levy accrued from another source (the declaration the payer filed
    /// before the start of accounting).
    pub fn set_accrued(&mut self, tax: Amount, levy: Amount) {
        match self {
            DeclRows::Fop(l) => {
                l.set(FopDeclarationForm::TAX_ACCRUED, tax);
                l.set(FopDeclarationForm::LEVY_ACCRUED, levy);
            }
            DeclRows::Legal(l) => {
                l.set(LegalDeclarationForm::TAX_ACCRUED, tax);
                l.set(LegalDeclarationForm::LEVY_ACCRUED, levy);
            }
        }
    }

    /// The lines of the blank in its order.
    pub fn lines(&self) -> Vec<LineView> {
        match self {
            DeclRows::Fop(l) => views(l),
            DeclRows::Legal(l) => views(l),
        }
    }

    /// The lines of J0103509; an error for rows of another form.
    pub fn legal_rows(&self) -> Result<&LegalRows> {
        match self {
            DeclRows::Legal(l) => Ok(l),
            DeclRows::Fop(_) => Err(Error::internal(
                "рядки декларації ФОП там, де очікувалась декларація юридичної особи (J0103509)",
            )),
        }
    }

    /// The lines of F0103309 / F0103407; an error for rows of another form.
    pub fn fop_rows(&self) -> Result<&FopRows> {
        match self {
            DeclRows::Fop(l) => Ok(l),
            DeclRows::Legal(_) => Err(Error::internal(
                "рядки декларації юридичної особи там, де очікувалась декларація ФОП (F0103309 / F0103407)",
            )),
        }
    }
}

impl Serialize for DeclRows {
    /// Serializes as a map of code → amount of the lines of its form.
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            DeclRows::Fop(l) => l.serialize(s),
            DeclRows::Legal(l) => l.serialize(s),
        }
    }
}

/// The income of a range by the declaration rows 01–07, by the group of the status on the date of
/// each record.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IncomeByRows {
    /// Row 01 / 02: 1 група — у межах ліміту / за 15 %.
    pub g1: Amount,
    pub g1_15: Amount,
    /// Row 03 / 04: 2 група.
    pub g2: Amount,
    pub g2_15: Amount,
    /// Row 05 / 06 / 07: 3 група — 3 % / 5 % / 15 %.
    pub d3: Amount,
    pub d5: Amount,
    pub d15: Amount,
    /// Row 07 of a legal entity: income at the double rates 2 × 3 % / 2 × 5 % (п. 293.5 ПКУ;
    /// пп. 296.5.4 — «обсяг доходу, що оподаткований за подвійною ставкою»).
    pub double3: Amount,
    pub double5: Amount,
    /// The same double-rate income split by its reason, rows 02 / 03 / 04 of J0103509: over the
    /// limit (пп. 3 п. 291.4 ПКУ), in a non-monetary form (п. 291.6), or from activities that give
    /// no right to the simplified system (record kind `VIOLATION`).
    pub double_excess: Amount,
    pub double_payment: Amount,
    pub double_activity: Amount,
    /// The part of the three reasons above at the double rate of 5 % (графа 4 of J0103509); the
    /// rest is at the double rate of 3 % (графа 3).
    pub double_excess5: Amount,
    pub double_payment5: Amount,
    pub double_activity5: Amount,
    /// FOP on the general system (not in the single tax declaration).
    pub general: Amount,
    /// Income of the months of military service (п. 25 підрозд. 10 розд. XX ПКУ): not taxed and not
    /// in the rows of the declaration.
    pub mobilized: Amount,
    /// Income of the months of the 2 % regime (п. 9 підрозд. 8 розд. XX ПКУ): reported in the
    /// monthly declaration of the regime, not in the rows of the quarterly one.
    pub d2: Amount,
    /// Passive income for reference (not income).
    pub passive: Amount,
    /// VAT of the receipts (3 % payers).
    pub vat: Amount,
    /// The КВЕД of the records with income (empty means the main KVED of the status).
    pub kveds: Vec<Option<Ref<Kved>>>,
}

impl IncomeByRows {
    pub fn total(&self) -> Amount {
        self.g1
            + self.g1_15
            + self.g2
            + self.g2_15
            + self.d3
            + self.d5
            + self.d15
            + self.double3
            + self.double5
    }

    /// Adds the signed income `v` of a record of the income book to its rows, by the record's rate
    /// class and the status group on its date. A legal entity's double-rate income is also split by
    /// its reason, that is by the record kind (rows 02–04 of J0103509).
    pub fn add(
        &mut self,
        kind: IncomeKind,
        class: Option<RateClass>,
        group: Option<Group>,
        v: Amount,
    ) {
        match (class, group) {
            (Some(RateClass::General), _) => self.general += v,
            (Some(RateClass::Mobilized), _) => self.mobilized += v,
            (Some(RateClass::R15), Some(Group::G1)) => self.g1_15 += v,
            (Some(RateClass::R15), Some(Group::G2)) => self.g2_15 += v,
            (Some(RateClass::R15), _) => self.d15 += v,
            (Some(RateClass::Double3 | RateClass::Double5), _) => {
                if class == Some(RateClass::Double3) {
                    self.double3 += v;
                } else {
                    self.double5 += v;
                }
                let five = class == Some(RateClass::Double5);
                let (all, of5) = match kind {
                    IncomeKind::NonMonetary => {
                        (&mut self.double_payment, &mut self.double_payment5)
                    }
                    IncomeKind::Violation => {
                        (&mut self.double_activity, &mut self.double_activity5)
                    }
                    // Over the limit: the other kinds of income.
                    IncomeKind::Sale
                    | IncomeKind::Other
                    | IncomeKind::FreeGoods
                    | IncomeKind::Manual
                    | IncomeKind::Refund
                    | IncomeKind::Passive
                    | IncomeKind::AgentFee => (&mut self.double_excess, &mut self.double_excess5),
                };
                *all += v;
                if five {
                    *of5 += v;
                }
            }
            (Some(RateClass::R3), _) => self.d3 += v,
            (Some(RateClass::R5), _) => self.d5 += v,
            // п. 9 підрозд. 8 розд. XX ПКУ: a month of the 2 % regime is a separate tax period and
            // is not in the quarterly declaration (пп. 9.6, 9-1.4.1).
            (Some(RateClass::R2), _) => self.d2 += v,
            (_, Some(Group::G1)) => self.g1 += v,
            (_, Some(Group::G2)) => self.g2 += v,
            _ => self.general += v,
        }
    }
}

/// The rows 01–14.2 and 23–25 of F0103309 / F0103407 (a FOP). Rows 13 and 24 are rows 12 and 23 of
/// the previous period of the year (`prev`; `None` for the first one).
pub fn fop_rows(inc: &IncomeByRows, rates: &YearRates, prev: Option<&FopRows>) -> FopRows {
    let mut rows = FopRows::new();
    rows.set(fop::R01, inc.g1);
    rows.set(fop::R02, inc.g1_15);
    rows.set(fop::R03, inc.g2);
    rows.set(fop::R04, inc.g2_15);
    rows.set(fop::R05, inc.d3);
    rows.set(fop::R06, inc.d5);
    rows.set(fop::R07, inc.d15);
    rows.set(fop::R08, inc.total());
    // ряд. 09 = (02 + 04 + 07) × 15 % (за XSD і бланком)
    let r09 = YearRates::tax(inc.g1_15 + inc.g2_15 + inc.d15, rates.rate_excess);
    let r10 = YearRates::tax(inc.d3, rates.rate_vat);
    let r11 = YearRates::tax(inc.d5, rates.rate_novat);
    let r12 = r09 + r10 + r11;
    rows.set(fop::R09, r09);
    rows.set(fop::R10, r10);
    rows.set(fop::R11, r11);
    rows.set(fop::R12, r12);
    // ВЗ 3 групи — 1 % доходу за ст. 292, рядки 05–07 (п. 16¹ підрозд. 10 розд. XX ПКУ, пп. 3
    // пп. 1.2, пп. 3 пп. 1.3)
    let r23 = YearRates::tax(inc.d3 + inc.d5 + inc.d15, rates.military_levy_rate);
    // saturate: the first period of the year has no previous one, so rows 13 and 24 are 0
    let (r13, r24) = prev.map_or((Amount::ZERO, Amount::ZERO), |r| {
        (r.get(&fop::R12), r.get(&fop::R23))
    });
    rows.set(fop::R13, r13);
    rows.set(fop::R14_1, r12 - r13);
    rows.set(fop::R14_2, Amount::ZERO);
    rows.set(fop::R14, r12 - r13);
    rows.set(fop::R23, r23);
    rows.set(fop::R24, r24);
    rows.set(fop::R25, r23 - r24);
    rows
}

/// The two columns of a J0103509 row: графа 3 is for the 3 % rate (a VAT payer), графа 4 for the 5
/// % rate (наказ № 578 у ред. № 57, розд. II, III, V).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Columns(BTreeMap<FormLine<LegalDeclarationForm>, (Amount, Amount)>);

impl Columns {
    /// The columns of a line. A line that is not computed (розд. IV, rows 22–25 of a reporting
    /// declaration) is blank on the form, so both are 0.
    pub fn get(&self, line: &FormLine<LegalDeclarationForm>) -> (Amount, Amount) {
        let blank = (Amount::ZERO, Amount::ZERO);
        // saturate: a line that is not computed is blank on the form, so both columns are 0
        self.0.get(line).copied().unwrap_or(blank)
    }

    pub fn set(&mut self, line: FormLine<LegalDeclarationForm>, v: (Amount, Amount)) {
        self.0.insert(line, v);
    }

    /// The rows: each the sum of its two columns.
    pub fn rows(&self) -> LegalRows {
        self.0
            .iter()
            .map(|(line, (g3, g4))| (line.clone(), *g3 + *g4))
            .collect()
    }
}

/// The lines of J0103509 filed by the two columns (графи 3 і 4): розд. II, III, V.
pub const COLUMN_ROWS: [FormLine<LegalDeclarationForm>; 15] = [
    legal::R01,
    legal::R02,
    legal::R03,
    legal::R04,
    legal::R05,
    legal::R06,
    legal::R07,
    legal::R08,
    legal::R09,
    legal::R10,
    legal::R11,
    legal::R12,
    legal::R19,
    legal::R20,
    legal::R21,
];

/// Rows 01–12, 19–21 of J0103509 (a legal entity of the 3rd group) by the form of наказ № 578 у
/// ред. наказу № 57: розд. II is income, розд. III the single tax, розд. V the military levy. Rows
/// 13–18 and 22–25 belong only to a clarifying declaration. Row 11 (МПЗ) belongs only to owners and
/// tenants of agricultural land (п. 297¹ ПКУ); it is not supported and is 0. Rows 09 and 20 are
/// rows 08 and 19 of the previous period of the year (`prev`, which is `None` in the first period).
/// A row is the sum of its two columns ([`legal_columns`]).
pub fn legal_rows(inc: &IncomeByRows, rates: &YearRates, prev: Option<&Columns>) -> LegalRows {
    legal_columns(inc, rates, prev).rows()
}

/// The columns of rows 01–12, 19–21 of J0103509: графа 3 (3 %) and графа 4 (5 %). Each row of the
/// form is computed by column («рядок 1 х С», «(рядок 2 + рядок 3 + рядок 4) х С х 2», «рядок 5 х 1
/// %»). Rows 09 and 20 are the columns of rows 08 and 19 of the previous period of the year
/// (`prev`).
pub fn legal_columns(inc: &IncomeByRows, rates: &YearRates, prev: Option<&Columns>) -> Columns {
    let pair = |a: Amount, b: Amount| (a, b);
    let sum = |x: (Amount, Amount), y: (Amount, Amount)| (x.0 + y.0, x.1 + y.1);
    let diff = |x: (Amount, Amount), y: (Amount, Amount)| (x.0 - y.0, x.1 - y.1);
    // Row 01 is the income at the normal rate (графа 3 is 3 %, графа 4 is 5 %). Rows 02–04 are the
    // income at the double rate on the grounds of п. 293.5 ПКУ (пп. 296.5.4). Row 05 = 01 + 02 +
    // 03 + 04.
    let r01 = pair(inc.d3, inc.d5);
    let r02 = pair(inc.double_excess - inc.double_excess5, inc.double_excess5);
    let r03 = pair(
        inc.double_payment - inc.double_payment5,
        inc.double_payment5,
    );
    let r04 = pair(
        inc.double_activity - inc.double_activity5,
        inc.double_activity5,
    );
    let r05 = sum(sum(r01, r02), sum(r03, r04));
    // Row 06 = 01 × С and row 07 = (02 + 03 + 04) × С × 2, by column (п. 293.3, 293.5 ПКУ).
    let r06 = pair(
        YearRates::tax(inc.d3, rates.rate_vat),
        YearRates::tax(inc.d5, rates.rate_novat),
    );
    let r07 = pair(
        YearRates::double_tax(inc.double3, rates.rate_vat),
        YearRates::double_tax(inc.double5, rates.rate_novat),
    );
    let r08 = sum(r06, r07);
    // Row 19 = 05 × 1 %, by column: the military levy of a legal entity of the 3rd group from
    // 01.01.2025 (п. 16¹ підрозд. 10 розд. XX ПКУ, пп. 3 пп. 1.1–1.3; footnote 4 of the form).
    let r19 = pair(
        YearRates::tax(r05.0, rates.military_levy_rate),
        YearRates::tax(r05.1, rates.military_levy_rate),
    );
    // Rows 09 and 20 are what was accrued for the previous reporting period of the year (rows 08
    // and 19 of its declaration). The first period of the year has none, so they are 0.
    let zero = (Amount::ZERO, Amount::ZERO);
    // saturate: the first period of the year has no previous period, so rows 09 and 20 are 0
    let (r09, r20) = prev.map_or((zero, zero), |c| (c.get(&legal::R08), c.get(&legal::R19)));
    let r10 = diff(r08, r09);
    let r11 = zero;
    let mut cols = Columns::default();
    for (line, v) in [
        (legal::R01, r01),
        (legal::R02, r02),
        (legal::R03, r03),
        (legal::R04, r04),
        (legal::R05, r05),
        (legal::R06, r06),
        (legal::R07, r07),
        (legal::R08, r08),
        (legal::R09, r09),
        (legal::R10, r10),
        (legal::R11, r11),
        (legal::R12, sum(r10, r11)),
        (legal::R19, r19),
        (legal::R20, r20),
        (legal::R21, diff(r19, r20)),
    ] {
        cols.set(line, v);
    }
    cols
}

/// Splits a total of the previous period (rows 08 / 19 of the filed declaration, which keeps the
/// sum of the two columns) into the columns of J0103509. It follows the columns computed from the
/// data when they add up to the total. If only one computed column has data, the total goes into
/// that column (a payer has one rate in a period). If the data have none, it goes into the column
/// `five` (the rate of the payer). Only when both computed columns have values and their sum
/// differs is the difference put into the column `five` by assumption. The second value returned is
/// then `true`, and the accountant checks the split.
pub fn split_columns(
    total: Amount,
    computed: (Amount, Amount),
    five: bool,
) -> ((Amount, Amount), bool) {
    let zero = Amount::ZERO;
    let d = total - (computed.0 + computed.1);
    if d.is_zero() {
        return (computed, false);
    }
    match (computed.0.is_zero(), computed.1.is_zero()) {
        (true, false) => ((zero, total), false),
        (false, true) => ((total, zero), false),
        (true, true) if five => ((zero, total), false),
        (true, true) => ((total, zero), false),
        (false, false) if five => ((computed.0, computed.1 + d), true),
        (false, false) => ((computed.0 + d, computed.1), true),
    }
}

#[cfg(test)]
mod tests {
    use kernel::Percent;

    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// The rates of 2026 that the rows use: 3 % / 5 % / 15 %, and the military levy of the 3rd
    /// group, 1 %.
    fn rates() -> YearRates {
        YearRates {
            year: 2026,
            min_wage: a("8647"),
            subsistence: a("3328"),
            limits: [a("1444049"), a("7211598"), a("10091049")],
            max_fixed_rate: [a("332.80"), a("1729.40")],
            military_levy_monthly: a("864.70"),
            rate_vat: Percent::from_int(3),
            rate_novat: Percent::from_int(5),
            rate_excess: Percent::from_int(15),
            military_levy_rate: Percent::from_int(1),
            max_employees: [0, 10],
        }
    }

    fn rows<F: DeclarationBlank>(r: &Lines<F>, codes: &[&str]) -> Vec<Amount> {
        codes
            .iter()
            .map(|c| r.get(&FormLine::parse(c).unwrap()))
            .collect()
    }

    #[test]
    fn row_products_round_to_kopecks() {
        // FOP-1: 98 595,67 × 5 % = 4 929,7835 → 4 929,78; × 1 % = 985,9567 → 985,96
        let d5: Amount = "98595.67".parse().unwrap();
        assert_eq!(
            YearRates::tax(d5, Percent::from_int(5)),
            "4929.78".parse().unwrap()
        );
        assert_eq!(
            YearRates::tax(d5, Percent::from_int(1)),
            "985.96".parse().unwrap()
        );
    }

    #[test]
    fn records_go_to_the_rows_of_their_rate_and_group() {
        let mut inc = IncomeByRows::default();
        inc.add(
            IncomeKind::Sale,
            Some(RateClass::R15),
            Some(Group::G1),
            a("10"),
        );
        inc.add(IncomeKind::Sale, None, Some(Group::G2), a("20"));
        inc.add(
            IncomeKind::NonMonetary,
            Some(RateClass::Double5),
            Some(Group::G3),
            a("30"),
        );
        inc.add(
            IncomeKind::Violation,
            Some(RateClass::Double3),
            Some(Group::G3),
            a("40"),
        );
        inc.add(IncomeKind::Sale, Some(RateClass::General), None, a("50"));
        assert_eq!((inc.g1_15, inc.g2), (a("10"), a("20")));
        assert_eq!((inc.double5, inc.double_payment), (a("30"), a("30")));
        assert_eq!((inc.double3, inc.double_activity), (a("40"), a("40")));
        assert_eq!(inc.general, a("50"));
        // 01 … 07 and the double rates; the general system is not in the declaration
        assert_eq!(inc.total(), a("100"));
    }

    /// FOP-1, 3rd group, 5 %: an income of 98 595,67 gives row 11 = 4 929,78 and row 23 = 985,96.
    /// With row 12 = 1 000,00 and row 23 = 200,00 for the previous period, row 14 = 4 929,78 −
    /// 1 000,00 = 3 929,78 and row 25 = 985,96 − 200,00 = 785,96.
    #[test]
    fn rows_of_a_fop_take_the_previous_period() {
        let inc = IncomeByRows {
            d5: a("98595.67"),
            ..Default::default()
        };
        let first = fop_rows(&inc, &rates(), None);
        assert_eq!(
            rows(
                &first,
                &["06", "08", "11", "12", "13", "14", "23", "24", "25"]
            ),
            [
                a("98595.67"),
                a("98595.67"),
                a("4929.78"),
                a("4929.78"),
                Amount::ZERO,
                a("4929.78"),
                a("985.96"),
                Amount::ZERO,
                a("985.96")
            ]
        );
        let prev = FopRows::accrued(a("1000"), a("200"));
        let next = fop_rows(&inc, &rates(), Some(&prev));
        assert_eq!(
            rows(&next, &["13", "14.1", "14", "24", "25"]),
            [a("1000"), a("3929.78"), a("3929.78"), a("200"), a("785.96")]
        );
    }

    /// J0103509, 5 %: an income of 600 000,00 and 100,00 over the limit give row 05 = 600 100,00;
    /// row 06 = 30 000,00; row 07 = 100,00 × 5 % × 2 = 10,00; row 08 = 30 010,00; row 19 =
    /// 600 100,00 × 1 % = 6 001,00.
    #[test]
    fn rows_of_a_legal_entity_double_the_rate_of_the_excess() {
        let inc = IncomeByRows {
            d5: a("600000"),
            double5: a("100"),
            double_excess: a("100"),
            ..Default::default()
        };
        let r = legal_rows(&inc, &rates(), None);
        assert_eq!(
            rows(
                &r,
                &["01", "02", "05", "06", "07", "08", "10", "12", "19", "21"]
            ),
            [
                a("600000"),
                a("100"),
                a("600100"),
                a("30000"),
                a("10"),
                a("30010"),
                a("30010"),
                a("30010"),
                a("6001"),
                a("6001")
            ]
        );
        let mut prev = Columns::default();
        prev.set(legal::R08, (Amount::ZERO, a("30000")));
        prev.set(legal::R19, (Amount::ZERO, a("6000")));
        let r = legal_rows(&inc, &rates(), Some(&prev));
        assert_eq!(
            rows(&r, &["09", "10", "20", "21"]),
            [a("30000"), a("10"), a("6000"), a("1")]
        );
    }

    /// J0103509 by column: at 3 %, an income of 1 000,00 and 200,00 not in money; at 5 %, 2 000,00
    /// and 300,00 over the limit. Графа 3: 06 = 30,00, 07 = 200,00 × 6 % = 12,00, 19 = 1 200,00 × 1
    /// % = 12,00; графа 4: 06 = 100,00, 07 = 300,00 × 10 % = 30,00, 19 = 2 300,00 × 1 % = 23,00. A
    /// row is the sum of the columns.
    #[test]
    fn columns_of_a_legal_entity_by_rate() {
        let mut inc = IncomeByRows {
            d3: a("1000"),
            d5: a("2000"),
            ..Default::default()
        };
        inc.add(
            IncomeKind::NonMonetary,
            Some(RateClass::Double3),
            Some(Group::G3),
            a("200"),
        );
        inc.add(
            IncomeKind::Sale,
            Some(RateClass::Double5),
            Some(Group::G3),
            a("300"),
        );
        let c = legal_columns(&inc, &rates(), None);
        assert_eq!(c.get(&legal::R01), (a("1000"), a("2000")));
        assert_eq!(c.get(&legal::R02), (Amount::ZERO, a("300")));
        assert_eq!(c.get(&legal::R03), (a("200"), Amount::ZERO));
        assert_eq!(c.get(&legal::R05), (a("1200"), a("2300")));
        assert_eq!(c.get(&legal::R06), (a("30"), a("100")));
        assert_eq!(c.get(&legal::R07), (a("12"), a("30")));
        assert_eq!(c.get(&legal::R08), (a("42"), a("130")));
        assert_eq!(c.get(&legal::R19), (a("12"), a("23")));
        let r = legal_rows(&inc, &rates(), None);
        assert_eq!(
            rows(&r, &["05", "08", "19"]),
            [a("3500"), a("172"), a("35")]
        );
    }

    /// A filed row 08 = 30 000,00 (the sum of the columns). With the computed columns (0;
    /// 31 000,00) the whole sum goes into графа 4; with (0; 0), into the column of the payer's
    /// rate; with (100,00; 200,00) the difference goes into the column of the rate, marked as an
    /// assumption.
    #[test]
    fn a_filed_total_is_split_into_the_columns() {
        let z = Amount::ZERO;
        assert_eq!(
            split_columns(a("30000"), (z, a("31000")), true),
            ((z, a("30000")), false)
        );
        assert_eq!(split_columns(a("50"), (z, z), false), ((a("50"), z), false));
        assert_eq!(
            split_columns(a("300"), (a("100"), a("200")), true),
            ((a("100"), a("200")), false)
        );
        assert_eq!(
            split_columns(a("350"), (a("100"), a("200")), true),
            ((a("100"), a("250")), true)
        );
    }
}
