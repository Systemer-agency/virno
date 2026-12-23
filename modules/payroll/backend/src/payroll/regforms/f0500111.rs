//! **F0500111** — «Податковий розрахунок сум доходу, нарахованого (сплаченого) на користь платників
//! податків — фізичних осіб, і сум утриманого з них податку, а також сум нарахованого єдиного
//! внеску для податкових агентів, які є фізичними особами — підприємцями та/або особами, які
//! провадять незалежну професійну діяльність» (наказ Мінфіну від 13.01.2015 № 4 у ред. наказу від
//! 07.05.2026 № 243, зі змінами наказу від 26.05.2026 № 284; реєстр електронних форм ДПС, ред.
//! 01.10.2026: «щоквартально протягом 40 днів після звітного кварталу», період — 1–4 квартал).
//!
//! It is quarterly, broken down by the months of the quarter (Порядок заповнення, розд. I п. 6:
//! «Звітним періодом є календарний квартал (з розбивкою по місяцях звітного кварталу)»; пп. «б»
//! п. 176.2 ПКУ у ред. Закону № 4536-IX), and is first filed for І квартал 2026 року (п. 4 пп. 2
//! наказу № 243):
//!
//! * the main part: рядки 09 (the number of employees) and the section «Нарахування заробітної
//!   плати (доходу) та єдиного внеску» by the months of the quarter: графи 1–3 = `G3`, `G4`, `G5`;
//! * **ФІЗ-Д1** (F0510111): a separate one for each month of the quarter (`HNM` 1–3), like Д1 of a
//!   legal entity;
//! * **ФІЗ-4ДФ** (F0510411): a separate one for each month (`HNM` 1–3), like 4ДФ of a legal entity;
//! * **ФІЗ-Д5** (F0510511): one per quarter, with the events of labour relations of all three
//!   months.
//!
//! The data of every month come from the same computation as the monthly J0500111 and the report
//! `payroll.tax_quarterly` ([`quarter_months`] → [`TaxCalc`]); this file only lays them out by the
//! form of an individual. A «Звітний новий» and a «Уточнюючий» keep only the rows that correct what
//! was filed: ФІЗ-Д1 and ФІЗ-4ДФ by [`super::corrective`] (as J0500111), ФІЗ-Д5 by
//! [`d5::correct_for_state`].

use std::collections::BTreeSet;

use engine::prelude::*;
use kernel::{Rounding, TaxPeriod};
use regforms::forms::{
    Dec2, F0500111, F0500111Required, F0510111, F0510111Required, F0510411, F0510411Required,
    F0510511, F0510511Required, Int,
};
use regforms::{Check, DocState, FieldSpec, FillRequest, Filled, FormData, FormPackage};

use crate::payroll::regforms::d5::{self, D5, D5Row};
use crate::payroll::regforms::tax_calc::{D1Row, DfRow, TaxCalc};

pub const FORM: &str = "F0500111";
pub const D1: &str = "F0510111";
pub const DF: &str = "F0510411";
pub const D5_FORM: &str = "F0510511";

/// The months of a quarter, each with the data of its tax calculation. The report
/// `payroll.tax_quarterly` and the form F0500111 read the same data.
pub fn quarter_months(
    ctx: &ReadCtx<'_>,
    org: &Id,
    quarter: TaxPeriod,
) -> Result<Vec<(Period, TaxCalc)>> {
    quarter
        .months()
        .map(|m| {
            Ok((
                m,
                crate::payroll::regforms::tax_calc::tax_calc(ctx, org, m)?,
            ))
        })
        .collect()
}

/// Розділ «Нарахування заробітної плати (доходу) та єдиного внеску» of a month (Порядок № 4 у
/// ред. № 243, розд. III підрозд. 1 п. 2).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Section1 {
    /// Рядки 1.1–1.5.
    pub r1: [Amount; 5],
    /// Рядок 2.1 is the income charged at 22 %, 2.2 the income at 8,41 % (persons with a
    /// disability), 2.3 the difference up to the minimum wage (графа 18 of ФІЗ-Д1).
    pub r21: Amount,
    pub r22: Amount,
    pub r23: Amount,
    /// Рядки 3.1, 3.2, 3.2.1 (інформаційно: 2.2 × 22 %), 3.3 (ЄСВ на різницю до мінімальної).
    pub r31: Amount,
    pub r32: Amount,
    pub r321: Amount,
    pub r33: Amount,
    /// Рядок 6.1 is the ЄСВ of the ФІЗ-Д1 rows with accrual type code 3 (decreases for earlier
    /// periods); 6.1.1 is the part of it at 8,41 %.
    pub r61: Amount,
    pub r611: Amount,
}

impl Section1 {
    /// Рядок 1 = 1.1 + 1.2 + 1.3 + 1.4 + 1.5 (the form leaves рядок 1.6 out of it).
    pub fn r1_total(&self) -> Amount {
        self.r1.iter().copied().sum()
    }

    /// Рядок 2 = 2.1 + 2.2 + 2.3.
    pub fn r2_total(&self) -> Amount {
        self.r21 + self.r22 + self.r23
    }

    /// Рядок 3 = 3.1 + 3.2 + 3.3: the column 20 total of the month's ФІЗ-Д1.
    pub fn r3_total(&self) -> Amount {
        self.r31 + self.r32 + self.r33
    }

    /// Рядок 7 = 3 + 4 − 6 (Порядок № 4: «додавання даних, зазначених у рядках 3, 4, та
    /// віднімання даних рядка 6»; рядок 4 програма не заповнює).
    pub fn r7(&self) -> Amount {
        self.r3_total() - self.r61
    }

    /// A month's section, built from its tax calculation with the same split as section I of
    /// J0500111 (rows 2.5 / 3.5 of the legal entity's form are rows 2.3 / 3.3 of the individual's).
    pub fn of(calc: &TaxCalc) -> Self {
        // Marks the rows charged at the rate for persons with a disability (ч. 13 ст. 8 Закону
        // № 2464-VI).
        let disabled = |r: &D1Row| r.disabled;
        // The rows of the period go to рядки 2, 3, and КТН 3 to рядок 6.1.
        let sum = |f: &dyn Fn(&D1Row) -> bool, g: &dyn Fn(&D1Row) -> Amount| -> Amount {
            calc.d1
                .iter()
                .filter(|r| !r.is_decrease() && f(r))
                .map(g)
                .sum()
        };
        let decrease = |f: &dyn Fn(&D1Row) -> bool| -> Amount {
            calc.d1
                .iter()
                .filter(|r| r.is_decrease() && f(r))
                .map(|r| r.esv)
                .sum()
        };
        let mut r1 = [Amount::ZERO; 5];
        for (i, code) in ["1.1", "1.2", "1.3", "1.4", "1.5"].iter().enumerate() {
            // saturate: the books have nothing for this key, so its cell in the form is 0
            r1[i] = calc.section1.get(*code).copied().unwrap_or(Amount::ZERO);
        }
        let r21 = sum(&|r| !disabled(r), &|r| r.within_max);
        let r22 = sum(&disabled, &|r| r.within_max);
        let r23 = sum(&|_| true, &|r| r.min_add);
        let esv_total = sum(&|_| true, &|r| r.esv);
        // The split: 3.3 = 2.3 × the rate; 3.2 is the ЄСВ of persons with a disability without its
        // part on the difference up to the minimum wage; 3.1 is the rest (rounded per person in
        // ФІЗ-Д1).
        let at_rate = |r: &D1Row| r.min_add.percent(r.rate, Rounding::Kopeck);
        let r33: Amount = sum(&|_| true, &at_rate);
        let r32 = sum(&disabled, &|r| r.esv) - sum(&disabled, &at_rate);
        Section1 {
            r1,
            r21,
            r22,
            r23,
            r31: esv_total - r32 - r33,
            r32,
            // The ПФУ shortfall caused by the reduced rate (п. 9-7 розд. VIII Закону № 2464-VI):
            // 2.2 × the month's rate of ч. 5 ст. 8 (22 %).
            r321: r22.percent(calc.esv_rate, Rounding::Kopeck),
            r33,
            r61: decrease(&|_| true),
            r611: decrease(&disabled),
        }
    }
}

/// The cell of a main part line for one month of the quarter: графа 1 is `G3`, 2 is `G4`, 3 is
/// `G5`.
macro_rules! of_month {
    ($m:expr, $g3:expr, $g4:expr, $g5:expr) => {
        match $m {
            1 => &mut $g3,
            2 => &mut $g4,
            _ => &mut $g5,
        }
    };
}

/// A month's ФІЗ-Д1 (the columns of the legal entity's Д1, Порядок № 4 розд. II підрозд. 2 п. 1;
/// графа 24 is 0).
fn d1_form(rows: &[D1Row], month_in_quarter: u32, number: u32) -> FormData {
    let d1 = F0510111::new(F0510111Required {
        HNM: Int::from(month_in_quarter),
        HNUM1: Int::from(number),
    });
    FormData::from(d1_annex!(d1, rows, None))
}

/// A month's ФІЗ-4ДФ (rows 04–07 as in the legal entity's 4ДФ, Порядок № 4 розд. III підрозд. 2
/// п. 2; `HNUM` is the number of the calculation; графа 10 is filled only in a «Звітний новий» and
/// a «Уточнюючий», as in the legal entity's 4ДФ).
fn df_form(rows: &[DfRow], month_in_quarter: u32, sequence: u32, state: DocState) -> FormData {
    let df = F0510411::new(F0510411Required {
        HNM: Int::from(month_in_quarter),
        HNUM: Int::from(sequence),
    });
    FormData::from(df_annex!(df, rows, state))
}

/// The quarter's ФІЗ-Д5 with the rows of its three months (the columns of the legal entity's Д5,
/// Порядок № 4 розд. III підрозд. 2 п. 3; графа 19 of the individual's form is not filled, like
/// графи 19, 20 of the legal entity's).
fn d5_form(rows: &[D5Row]) -> FormData {
    let d5 = F0510511::new(F0510511Required {
        HNUM1: Int::from(1u32),
    });
    FormData::from(d5_annex!(d5, rows, T1RXXXXG19))
}

/// The headcount lines of the main part by month of the quarter (rows 091, 091.1, 092), which only
/// a «Звітний новий» corrects (Порядок № 4, розд. III, підрозд. 3, п. 6 абз. 6).
const QUANTITIES: [&[&[&str]]; 3] = [
    &[&["R091G3"], &["R0911G3"], &["R092G3"]],
    &[&["R091G4"], &["R0911G4"], &["R092G4"]],
    &[&["R091G5"], &["R0911G5"], &["R092G5"]],
];

/// The months of the quarter for [`super::corrective::correct_for_state`]: the column of the main
/// part (`G3`–`G5`) and `HNM` of ФІЗ-Д1 / ФІЗ-4ДФ; рядок 06 — 061 (ФІЗ-Д1), 062 (ФІЗ-4ДФ).
fn corrective_codes(req: &FillRequest) -> super::corrective::Codes<'static> {
    let months = (1..=3u32)
        .zip(["G3", "G4", "G5"])
        .zip(QUANTITIES)
        .map(|((m, column), quantities)| super::corrective::Month {
            column,
            hnm: Some(m),
            quantities,
            empty_d1: FormData::from(F0510111::new(F0510111Required {
                HNM: Int::from(m),
                HNUM1: Int::from(1u32),
            })),
            empty_df: FormData::from(F0510411::new(F0510411Required {
                HNM: Int::from(m),
                HNUM: Int::from(req.sequence),
            })),
        })
        .collect();
    super::corrective::Codes {
        main: FORM,
        d1: D1,
        df: DF,
        months,
        r06_d1: "R061G3",
        r06_df: "R062G3",
        d1_number: Some("HNUM1"),
        rules: super::corrective::INDIVIDUAL,
    }
}

pub fn fill_f0500111(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let quarter_end = Period::of(req.period.last_day());
    let org = ctx.catalog_item(&req.org)?;
    if engine::core_catalogs::OrgKind::of(&org)? != engine::core_catalogs::OrgKind::Fop {
        return Err(Error::business(
            "Форма F0500111 — податковий розрахунок податкового агента — фізичної особи — підприємця (щокварталу). Юридична особа подає J0500111 щомісяця (пп. «б» п. 176.2 ПКУ)",
        ));
    }
    let months = quarter_months(ctx, &req.org, TaxPeriod::quarter_of(quarter_end))?;
    let mut main = F0500111::new(F0500111Required {
        HNUM: Int::from(req.sequence),
    });
    // Sets рядок 081, the employer; the individual's form has no other payer kinds.
    main.R081G3 = true;
    // ФІЗ-Д1 of all months come first, then ФІЗ-4ДФ, then ФІЗ-Д5 (C_DOC_CNT is the number among
    // forms of the same kind).
    let (mut d1s, mut dfs): (Vec<FormData>, Vec<FormData>) = (Vec::new(), Vec::new());
    let mut labour = D5::default();
    let (mut n_d1, mut n_df) = (0u32, 0u32);
    // Collects the findings of the rule `payroll.reports_match_ledger` for every month (under the
    // rule's code, not as a catalogue notice; a warning appears once per text).
    let mut filing = engine::invariants::Filing::default();
    let mut sex_unset: Vec<super::tax_calc::SexUnset> = Vec::new();
    let mut days_only_missing: Vec<String> = Vec::new();
    let mut empty = true;
    for (i, (p, calc)) in months.iter().enumerate() {
        // saturate: a document that names no period of its own applies to the month of the form or
        // of the document (the register's rule)
        let m = u32::try_from(i + 1).unwrap_or(1);
        let int = |v: i64| Some(Int::from(v));
        let d = |a: Amount| Some(Dec2::from(a));
        // Fills рядок 09: 091 is the average number of staff employees, 091.1 those among them with
        // a disability, 092 the number of employees who were accrued a salary.
        *of_month!(m, main.R091G3, main.R091G4, main.R091G5) = int(calc.average_staff);
        if calc.average_staff_disabled > 0 {
            *of_month!(m, main.R0911G3, main.R0911G4, main.R0911G5) =
                int(calc.average_staff_disabled);
        }
        *of_month!(m, main.R092G3, main.R092G4, main.R092G5) = int(calc.wage_persons);
        let s = Section1::of(calc);
        *of_month!(m, main.R0101G3, main.R0101G4, main.R0101G5) = d(s.r1_total());
        *of_month!(m, main.R01011G3, main.R01011G4, main.R01011G5) = d(s.r1[0]);
        *of_month!(m, main.R01012G3, main.R01012G4, main.R01012G5) = d(s.r1[1]);
        *of_month!(m, main.R01013G3, main.R01013G4, main.R01013G5) = d(s.r1[2]);
        *of_month!(m, main.R01014G3, main.R01014G4, main.R01014G5) = d(s.r1[3]);
        *of_month!(m, main.R01015G3, main.R01015G4, main.R01015G5) = d(s.r1[4]);
        *of_month!(m, main.R0102G3, main.R0102G4, main.R0102G5) = d(s.r2_total());
        *of_month!(m, main.R01021G3, main.R01021G4, main.R01021G5) = d(s.r21);
        *of_month!(m, main.R01022G3, main.R01022G4, main.R01022G5) = d(s.r22);
        *of_month!(m, main.R01023G3, main.R01023G4, main.R01023G5) = d(s.r23);
        *of_month!(m, main.R0103G3, main.R0103G4, main.R0103G5) = d(s.r3_total());
        *of_month!(m, main.R01031G3, main.R01031G4, main.R01031G5) = d(s.r31);
        *of_month!(m, main.R01032G3, main.R01032G4, main.R01032G5) = d(s.r32);
        *of_month!(m, main.R010321G3, main.R010321G4, main.R010321G5) = d(s.r321);
        *of_month!(m, main.R01033G3, main.R01033G4, main.R01033G5) = d(s.r33);
        *of_month!(m, main.R0107G3, main.R0107G4, main.R0107G5) = d(s.r7());
        if !s.r61.is_zero() {
            *of_month!(m, main.R0106G3, main.R0106G4, main.R0106G5) = d(s.r61);
            *of_month!(m, main.R01061G3, main.R01061G4, main.R01061G5) = d(s.r61);
            if !s.r611.is_zero() {
                *of_month!(m, main.R010611G3, main.R010611G4, main.R010611G5) = d(s.r611);
            }
        }
        if !calc.d1.is_empty() {
            n_d1 += 1;
            d1s.push(d1_form(&calc.d1, m, n_d1));
            empty = false;
        }
        if !calc.df.is_empty() {
            n_df += 1;
            dfs.push(df_form(&calc.df, m, req.sequence, req.state));
            empty = false;
        }
        let month_labour = d5::build(ctx, &req.org, *p)?;
        labour.rows.extend(month_labour.rows);
        labour.warnings.extend(month_labour.warnings);
        sex_unset.extend(calc.sex_unset.iter().cloned());
        if calc.payroll_missing {
            for r in calc.d1.iter().filter(|r| r.days_only) {
                let name = format!("{} {} {}", r.last_name, r.first_name, r.middle_name);
                days_only_missing.push(format!("{} — {}", p.label_ua(), name.trim()));
            }
        }
        // The annexes agree with the books (the gate of `payroll.reports_match_ledger`).
        filing.merge(crate::payroll::rules::reports::filing_problems(
            ctx, &req.org, *p,
        )?);
    }
    // рядок 06: наявність додатків і їх кількість (061 ФІЗ-Д1, 062 ФІЗ-4ДФ, 063 ФІЗ-Д5)
    if n_d1 > 0 {
        main.R061G3 = true;
        main.R061G4 = Some(Int::from(n_d1));
    }
    if n_df > 0 {
        main.R062G3 = true;
        main.R062G4 = Some(Int::from(n_df));
    }
    let mut annexes = d1s;
    annexes.extend(dfs);
    // In a «Звітний новий» / «Уточнюючий», ФІЗ-Д5 keeps only the rows that correct the filed ones
    // (Порядок № 4, розд. III: ФІЗ-Д5, рядки 012, 013; підрозд. 3, п. 6).
    if let Some(n) = d5::correct_for_state(ctx, req, FORM, D5_FORM, d5::MARK_FIZ_D5, &mut labour)? {
        labour.warnings.push(n);
    }
    if !labour.rows.is_empty() {
        main.R063G3 = true;
        main.R063G4 = Some(Int::from(1u32));
        annexes.push(d5_form(&labour.rows));
        empty = false;
    }
    let mut filled = Filled::new(main);
    for a in annexes {
        filled = filled.annex(a);
    }
    // In a «Звітний новий» / «Уточнюючий», each month's ФІЗ-Д1 and ФІЗ-4ДФ keep only the rows that
    // correct the filed ones, and the accruals section carries the difference (Порядок № 4,
    // розд. III, підрозд. 3, п. 6, 8–10; the same mechanism as in J0500111).
    super::corrective::correct_for_state(ctx, req, corrective_codes(req), &mut filled)?;
    // Each month checks its own Д5 rows, so a remark is added only once per text.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for n in &labour.warnings {
        if seen.insert(n.message()) {
            filled = filled.notice(n.clone());
        }
    }
    filing.sort_warnings();
    // Warns about the level of the code in р. 032 and ФІЗ-4ДФ (ЗІР № 44733).
    if let Some(w) = super::katottg::level_warning(&req.taxpayer.katottg) {
        filled = filled.notice(engine::notice::Notice::new(
            crate::payroll::rules::notices::PayrollFormNotice::KatottgLevel,
            w,
        ));
    }
    sex_unset.sort_by_cached_key(|p| (engine::catalog::uk_sort_key(&p.name), p.person));
    for n in super::tax_calc::sex_notices(&sex_unset, "У ФІЗ-Д1 (графа 06)") {
        filled = filled.notice(n);
    }
    filled = filled.filing(filing);
    if !days_only_missing.is_empty() {
        filled = filled.notice(engine::notice::Notice::new(crate::payroll::rules::notices::PayrollFormNotice::TaxReturnPayrollMissing, format!(
            "Не проведено нарахування зарплати за місяць: у ФІЗ-Д1 рядки без сум (лише дні у трудових відносинах) — {}. Якщо нарахування пропущено, проведіть його й сформуйте розрахунок знову",
            days_only_missing.join(", ")
        )));
    }
    if empty {
        // Порядок № 4 розд. I п. 7: розрахунок подається лише в разі нарахування доходів
        filled = filled.notice(engine::notice::Notice::new(crate::payroll::rules::notices::PayrollFormNotice::TaxReturnNoAccruals, format!(
            "За {} немає проведених нарахувань: розрахунок подається лише в разі нарахування доходів фізичним особам (Порядок № 4, розд. I п. 7)",
            req.period.label()
        )));
    }
    Ok(filled)
}

/// Package of F0500111 with the annexes ФІЗ-Д1, ФІЗ-4ДФ and ФІЗ-Д5. Filed quarterly from the first
/// quarter of 2026 (п. 4 пп. 2 наказу № 243: «перший раз подається за І квартал 2026 року»), within
/// 40 calendar days after the quarter (Порядок № 4 розд. I п. 6; пп. 49.18.2 ПКУ).
pub fn f0500111_package() -> FormPackage {
    let mut p = FormPackage::new(FORM)
        .title("Податковий розрахунок сум доходу, нарахованого (сплаченого) на користь фізичних осіб, і сум утриманого з них податку, а також сум нарахованого єдиного внеску (ФОП, щокварталу)")
        .norm("наказ Мінфіну від 13.01.2015 № 4 у ред. наказу від 07.05.2026 № 243 (зі змінами наказу № 284): для податкових агентів — фізичних осіб — підприємців; щокварталу з розбивкою за місяцями, 40 днів після кварталу; перший раз — за І квартал 2026 року")
        .periods(&[regforms::InYear::Quarter])
        .valid_from(kernel::period!(2026, 3))
        .annex(D1)
        .annex(DF)
        .annex(D5_FORM)
        // The lines of the main part by the months of the quarter (графи 3, 4, 5, not the first
        // month alone); the other lines come with the descriptions of the payroll forms.
        .graphs(
            FORM,
            &[
                ("3", "1-й місяць кварталу"),
                ("4", "2-й місяць кварталу"),
                ("5", "3-й місяць кварталу"),
            ],
        );
    for g in ["3", "4", "5"] {
        p = p
            .field(FieldSpec::new(&format!("R0101G{g}"), "1", "Сума нарахованого доходу").graph(g))
            .field(FieldSpec::new(&format!("R0103G{g}"), "3", "Нарахований єдиний внесок").graph(g))
            .field(FieldSpec::new(&format!("R0107G{g}"), "7", "Єдиний внесок до сплати").graph(g));
    }
    for (g, n) in [("G3", "1"), ("G4", "2"), ("G5", "3")] {
        for (expr, text) in [
            (
                format!("R0101{g} = R01011{g} + R01012{g} + R01013{g} + R01014{g} + R01015{g}"),
                format!("Рядок 1 = сума рядків 1.1–1.5 ({n}-й місяць кварталу)"),
            ),
            (
                format!("R0102{g} = R01021{g} + R01022{g} + R01023{g}"),
                format!("Рядок 2 = сума рядків 2.1–2.3 ({n}-й місяць кварталу)"),
            ),
            (
                format!("R0103{g} = R01031{g} + R01032{g} + R01033{g}"),
                format!("Рядок 3 = сума рядків 3.1–3.3 ({n}-й місяць кварталу)"),
            ),
            (
                format!("R010321{g} = round(R01022{g} * 0.22, 2)"),
                format!("Рядок 3.2.1 = рядок 2.2 × 22 % ({n}-й місяць кварталу)"),
            ),
            (
                format!("R0107{g} = R0103{g} + R0104{g} - R0106{g}"),
                format!("Рядок 7 = рядок 3 + рядок 4 − рядок 6 ({n}-й місяць кварталу)"),
            ),
        ] {
            p = p.check(Check::new(&expr, &text));
        }
    }
    crate::payroll::regforms::j0500111::annex_columns(p, D1, DF, D5_FORM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_is_consistent_with_the_xsd() {
        assert_eq!(f0500111_package().problems(), Vec::<String>::new());
    }

    #[test]
    fn the_months_of_the_quarter_are_the_columns_g3_g5() {
        let mut main = F0500111::new(F0500111Required {
            HNUM: Int::from(1u32),
        });
        for m in 1..=3u32 {
            *of_month!(m, main.R092G3, main.R092G4, main.R092G5) = Some(Int::from(m * 10));
        }
        let data = FormData::from(main);
        for (tag, v) in [("R092G3", 10u32), ("R092G4", 20), ("R092G5", 30)] {
            assert_eq!(
                data.get(tag),
                Some(&regforms::values::FieldValue::Number(Decimal::from(v)))
            );
        }
    }
}
