//! Fills the annexes Д1, 4ДФ, Д5 and розділ I of the payroll tax report from the structures of the
//! forms (`regforms::forms`, generated from the XSD). The editions of наказ № 39 (J0500110 …) and
//! № 243 (J0500111 …) and the forms of an individual entrepreneur (F0500111 …) are different
//! structures with the same elements, so one filling, a macro over the structure, serves them all
//! (a column that the XSD of an edition does not have does not compile).

/// Розділ I of the main part (рядки 1–7) and the marks of the annexes (рядки 06.1, 06.4, 06.5):
/// the same elements in J0500110 and J0500111.
macro_rules! section_one {
    ($main:ident, $calc:expr, $has_d1:expr, $has_df:expr, $has_d5:expr) => {{
        use ::regforms::forms::{Dec2, Int};
        let one = || Some(Int::from(1u32));
        if $has_d1 {
            $main.R061G3 = true;
            $main.R061G4 = one();
        }
        if $has_df {
            $main.R064G3 = true;
            $main.R064G4 = one();
        }
        if $has_d5 {
            $main.R065G3 = true;
            $main.R065G4 = one();
        }
        let s = $crate::payroll::regforms::f0500111::Section1::of(&$calc);
        let d = |a: ::kernel::Amount| Some(Dec2::from(a));
        $main.R01011G3 = d(s.r1[0]);
        $main.R01012G3 = d(s.r1[1]);
        $main.R01013G3 = d(s.r1[2]);
        $main.R01014G3 = d(s.r1[3]);
        $main.R01015G3 = d(s.r1[4]);
        $main.R0101G3 = d(s.r1_total());
        // The rows of the reporting period go to рядки 2, 3. 2.5 is 2.3 of the individual's form;
        // 3.5 = 2.5 × 22 %; 3.1 / 3.2 take the rest by rate (rounded by person in Д1).
        $main.R0102G3 = d(s.r2_total());
        $main.R01021G3 = d(s.r21);
        $main.R01022G3 = d(s.r22);
        $main.R01025G3 = d(s.r23);
        $main.R0103G3 = d(s.r3_total());
        $main.R01031G3 = d(s.r31);
        $main.R01032G3 = d(s.r32);
        $main.R01035G3 = d(s.r33);
        // Порядок № 4, розд. II підрозд. 1: «рядок 6.1 — заповнюється у разі самостійного
        // виявлення платником єдиного внеску завищення відображених сум єдиного внеску
        // (нарахованого) у попередніх звітних періодах … Зменшення нарахованої суми єдиного
        // внеску в рядку 6.1 проводиться на підставі даних з графи 20 додатку Д1 … з кодом типу
        // нарахувань 3»; «рядок 6.1.1 — … (8,41 %)»; «рядок 6 — зазначається сума рядків 6.1,
        // 6.2»; «рядок 7 — … розраховується шляхом додавання даних, зазначених у рядках 3, 4, та
        // віднімання даних рядка 6»
        if !s.r61.is_zero() {
            $main.R0106G3 = d(s.r61);
            $main.R01061G3 = d(s.r61);
            if !s.r611.is_zero() {
                $main.R010611G3 = d(s.r611);
            }
        }
        $main.R0107G3 = d(s.r7());
    }};
}

/// Writes the rows of a month into annex Д1 (ESV by person × category × month of action × accrual
/// type), the structure `$d1` (J0510110, J0510111, F0510111). `$new_workplace` holds the first day
/// on a new workplace by employee and the month of the report (графа 24); with `None` the column is
/// 0 (ФІЗ-Д1).
macro_rules! d1_annex {
    ($d1:expr, $rows:expr, $new_workplace:expr) => {{
        use ::regforms::forms::{Dec2, Int};
        let mut d1 = $d1;
        let (mut t16, mut t17, mut t18, mut t20) = (
            ::kernel::Amount::ZERO,
            ::kernel::Amount::ZERO,
            ::kernel::Amount::ZERO,
            ::kernel::Amount::ZERO,
        );
        let flag = |b: bool| Int::from(u32::from(b));
        let new_workplace: Option<(&::std::collections::BTreeMap<Id, $crate::payroll::regforms::d5::NewWorkplace>, Period)> =
            $new_workplace;
        for (n, r) in (1_u32..).zip($rows.iter()) {
            d1.T1RXXXXG5.set(n, flag(r.citizen));
            d1.T1RXXXXG6.set(n, flag(r.female));
            d1.T1RXXXXG7S.set(n, r.rnokpp.as_str());
            d1.T1RXXXXG8.set(n, Int::code(r.category.as_str()));
            if !r.accrual_type.is_empty() {
                d1.T1RXXXXG9.set(n, Int::code(r.accrual_type.as_str()));
            }
            if let Some(a) = r.action {
                d1.T1RXXXXG101.set(n, Int::from(a.month()));
                d1.T1RXXXXG102.set(n, Int::from(a.year()));
            }
            d1.T1RXXXXG111S.set(n, r.last_name.as_str());
            d1.T1RXXXXG112S.set(n, r.first_name.as_str());
            if !r.middle_name.is_empty() {
                d1.T1RXXXXG113S.set(n, r.middle_name.as_str());
            }
            for (col, v) in [
                (&mut d1.T1RXXXXG12, r.sick_days),
                (&mut d1.T1RXXXXG13, r.unpaid_days),
                (&mut d1.T1RXXXXG14, r.employed_days),
                (&mut d1.T1RXXXXG15, r.maternity_days),
            ] {
                if v > 0 {
                    col.set(n, Int::from(v));
                }
            }
            // A row without sums (the person is in labour relations, nothing is accrued) has графи
            // 16, 17, 18, 20 empty (Порядок № 4, Д1: «дані про суми заробітної плати (за їх
            // наявності)»; ЗІР 201.06 № 44669). A row of КТН 14 or 13 has only the difference up to
            // the minimum wage, in графи 18, 20 (Порядок № 4, перелік КТН, коди 13, 14).
            let difference_only = matches!(r.accrual_type.as_str(), "13" | "14");
            if !r.days_only {
                if !difference_only {
                    d1.T1RXXXXG16.set(n, Dec2::from(r.accrued));
                    d1.T1RXXXXG17.set(n, Dec2::from(r.within_max));
                }
                if !r.min_add.is_zero() {
                    d1.T1RXXXXG18.set(n, Dec2::from(r.min_add));
                }
                d1.T1RXXXXG20.set(n, Dec2::from(r.esv));
            }
            d1.T1RXXXXG21.set(n, flag(r.main));
            d1.T1RXXXXG22.set(n, flag(r.part_time));
            d1.T1RXXXXG23.set(n, Int::from(0u32));
            let on_new_workplace = new_workplace.is_some_and(|(m, p)| {
                m.get(&r.employee)
                    .is_some_and(|start| $crate::payroll::regforms::d5::new_workplace_in(*start, p))
            });
            d1.T1RXXXXG24.set(n, flag(on_new_workplace));
            t16 += r.accrued;
            t17 += r.within_max;
            t18 += r.min_add;
            t20 += r.esv;
        }
        d1.R01G16 = Some(Dec2::from(t16));
        d1.R01G17 = Some(Dec2::from(t17));
        d1.R01G18 = Some(Dec2::from(t18));
        d1.R01G20 = Some(Dec2::from(t20));
        d1
    }};
}

/// Writes the rows of a month into annex 4ДФ (income, PDFO and military levy by person × income
/// code), the structure `$df` (J0510410, J0510411, F0510411), for a calculation of the state
/// `$state` ([`::regforms::DocState`]).
///
/// Графа 10 «Ознака (0,1)» (`T1RXXXXG09`) is filled only in a «Звітний новий» and a «Уточнюючий»:
/// «у графі 10 «Ознака (0,1)» відображається ознака «0», якщо рядок потрібно ввести, чи ознака «1»,
/// якщо рядок потрібно виключити. Графа 10 заповнюється лише для «Звітного нового» та «Уточнюючого»
/// Розрахунків ЮО» (Порядок № 4 у ред. № 243, розд. II, підрозд. 2, п. 4; ФІЗ-4ДФ — за тим самим
/// пунктом, розд. III, підрозд. 2, п. 2; zakon.rada.gov.ua z0111-15, ред. від 17.07.2026, звірено).
/// A «Звітний» leaves it empty. The corrective of a legal entity marks its rows itself
/// ([`super::corrective`]); here the rows are all «0» (to be entered).
macro_rules! df_annex {
    ($df:expr, $rows:expr, $state:expr) => {{
        use ::regforms::forms::{Dec2, Int};
        let mut df = $df;
        let rows: &[$crate::payroll::regforms::tax_calc::DfRow] = &$rows;
        let state: ::regforms::DocState = $state;
        // A closed list: a new state of the calculation does not compile without a decision.
        let enter_mark = match state {
            ::regforms::DocState::Original => false,
            ::regforms::DocState::New | ::regforms::DocState::Clarifying => true,
        };
        let persons = |code: &str| {
            Int::from(
                rows.iter()
                    .filter(|r| r.income_code == code)
                    .map(|r| r.rnokpp.clone())
                    .collect::<::std::collections::BTreeSet<_>>()
                    .len(),
            )
        };
        df.R00G01I = Some(persons("101"));
        df.R00G02I = Some(persons("102"));
        let mut tot = [::kernel::Amount::ZERO; 6];
        for (n, r) in (1_u32..).zip(rows.iter()) {
            df.T1RXXXXG02.set(n, r.rnokpp.as_str());
            df.T1RXXXXG03A.set(n, Dec2::from(r.accrued));
            df.T1RXXXXG03.set(n, Dec2::from(r.paid));
            df.T1RXXXXG04A.set(n, Dec2::from(r.pdfo_accrued));
            df.T1RXXXXG04.set(n, Dec2::from(r.pdfo_paid));
            df.T1RXXXXG5A.set(n, Dec2::from(r.ml_accrued));
            df.T1RXXXXG5.set(n, Dec2::from(r.ml_paid));
            df.T1RXXXXG05.set(n, Int::code(&r.income_code.code()));
            if let Some(d) = r.hired {
                df.T1RXXXXG06D.set(n, d);
            }
            if let Some(d) = r.dismissed {
                df.T1RXXXXG07D.set(n, d);
            }
            if !r.psp_code.is_empty() {
                df.T1RXXXXG08.set(n, r.psp_code.as_str());
            }
            if enter_mark {
                df.T1RXXXXG09.set(n, Int::from(0u32));
            }
            for (j, v) in [
                r.accrued,
                r.paid,
                r.pdfo_accrued,
                r.pdfo_paid,
                r.ml_accrued,
                r.ml_paid,
            ]
            .into_iter()
            .enumerate()
            {
                tot[j] += v;
            }
        }
        df.R01G03A = Some(Dec2::from(tot[0]));
        df.R01G03 = Some(Dec2::from(tot[1]));
        df.R01G04A = Some(Dec2::from(tot[2]));
        df.R01G04 = Some(Dec2::from(tot[3]));
        df.R01G5A = Some(Dec2::from(tot[4]));
        df.R01G5 = Some(Dec2::from(tot[5]));
        df
    }};
}

/// Writes the rows of a month into annex Д5 (labour relations, Порядок № 4, розділ II, підрозділ 2,
/// п. 5), the structure `$d5` (J0510510, J0510511, F0510511). `$mark` is the column «Ознака (0,1)»
/// of the form (графа 20 of Д5, графа 19 of ФІЗ-Д5).
macro_rules! d5_annex {
    ($d5:expr, $rows:expr, $mark:ident) => {{
        use ::regforms::forms::Int;
        let mut d5 = $d5;
        let rows: &[$crate::payroll::regforms::d5::D5Row] = &$rows;
        let flag = |b: bool| Int::from(u32::from(b));
        for (n, r) in (1_u32..).zip(rows.iter()) {
            d5.T1RXXXXG5.set(n, flag(r.citizen));
            if let Some(v) = r.also_employee {
                d5.T1RXXXXG6.set(n, flag(v));
            }
            d5.T1RXXXXG7.set(n, Int::from(r.category));
            d5.T1RXXXXG8S.set(n, r.rnokpp.as_str());
            d5.T1RXXXXG91S.set(n, r.last_name.as_str());
            d5.T1RXXXXG92S.set(n, r.first_name.as_str());
            if !r.middle_name.is_empty() {
                d5.T1RXXXXG93S.set(n, r.middle_name.as_str());
            }
            if let Some(d) = r.start {
                d5.T1RXXXXG101D.set(n, d);
            }
            if let Some(d) = r.end {
                d5.T1RXXXXG102D.set(n, d);
            }
            if let Some(v) = r.internal_combo {
                d5.T1RXXXXG11.set(n, flag(v));
            }
            d5.T1RXXXXG12.set(n, flag(r.transfer));
            for (col, v) in [
                (&mut d5.T1RXXXXG13S, &r.profession),
                (&mut d5.T1RXXXXG14S, &r.profession_code),
                (&mut d5.T1RXXXXG15S, &r.position),
                (&mut d5.T1RXXXXG16S, &r.document),
                (&mut d5.T1RXXXXG17S, &r.termination),
            ] {
                if !v.is_empty() {
                    col.set(n, v.as_str());
                }
            }
            if let Some(d) = r.new_workplace {
                d5.T1RXXXXG18D.set(n, d);
            }
            // «Ознака (0,1)» is for a «Звітний новий» / «Уточнюючий» only (`d5::corrections`).
            if let Some(m) = r.mark {
                d5.$mark.set(n, Int::from(m.code()));
            }
        }
        d5
    }};
}
