//! **J0500111** is the «Податковий розрахунок сум доходу, нарахованого (сплаченого) на користь
//! платників податків — фізичних осіб, і сум утриманого з них податку, а також сум нарахованого
//! єдиного внеску» (наказ Мінфіну від 13.01.2015 № 4 у ред. наказу від 07.05.2026 № 243, з
//! 17.07.2026; monthly for legal entities, first period July 2026) with the annexes **Д1**
//! (J0510111), **4ДФ** (J0510411) and **Д5** (J0510511, [`crate::payroll::regforms::d5`]). The main
//! part covers only the ESV. In it, розділ I is about the insured persons (рядки 1–7); розділ II
//! (`R0201G3…R02014G3`) about the money allowance of the military, the police and the like; розділ
//! III (`R0301G3…R0307G3`) about foster parents and the spouse of a diplomat (Порядок № 4 у ред.
//! № 243, розд. II, підрозд. 1, пп. 3, 4; zakon.rada.gov.ua z0751-26). An employer with an ordinary
//! staff leaves both empty. The PDFO and the military levy are reported per person in 4ДФ (розділ
//! I, графи 3а–5, the «Усього» total), not in the main part (the XSD element names R02…, R03…
//! resemble the PDFO and levy sections of the editions before 2025).
//!
//! **J0500110** is the same report in the edition of наказ МФУ від 24.01.2025 № 39 (зі змінами
//! наказу № 53) for January 2025 – June 2026 ([`j0500110_package`]), with the annexes Д1
//! (J0510110), 4ДФ (J0510410) and Д5 (J0510510). It carries the same data with that edition's
//! header lines (ESV payer kind in рядок 09, headcount in рядок 10).

use engine::kinds::Tax;
use engine::prelude::*;
use regforms::forms::{
    Dec2, Int, J0500110, J0500110Required, J0500111, J0500111Required, J0510110, J0510111,
    J0510410, J0510410Required, J0510411, J0510411Required, J0510510, J0510511,
};
use regforms::{Check, FieldSpec, FillRequest, Filled, FormPackage, PayTerm};

use crate::payroll::regforms::payer::{PayerKind, payer_kind};
use crate::payroll::regforms::tax_calc::TaxCalc;

/// An edition of the payroll tax report: the main form's code and the header lines that moved
/// between editions. Д1, 4ДФ and Д5 have the same fields in both editions (the XSDs differ only in
/// the documentation, `C_DOC_VER`, the position of `HFIL`, the totals of 4ДФ section II and the
/// pattern of the Д5 profession code), so the same macros ([`super::annexes`]) fill each edition's
/// form structures (`regforms::forms::J0510111`, `J0510110` …).
struct Edition {
    main: &'static str,
    /// The same edition's form for an individual (a ФОП who is a tax agent).
    individual: &'static str,
    /// Its annexes Д1, 4ДФ, Д5.
    d1: &'static str,
    df: &'static str,
    d5: &'static str,
    /// The quantitative lines of the main part (Порядок № 4, розд. II, підрозд. 3, п. 7 абз. 6),
    /// by group ([`super::corrective::Month::quantities`]).
    quantities: &'static [&'static [&'static str]],
    /// The edition of наказ № 39 (J0500110, periods 01.2025–06.2026): the ESV payer kind in
    /// рядок 09 (R091G3…R095G3) and the headcount in рядок 10 (R101G3…R108G3).
    previous: bool,
}

/// J0500111 — наказ МФУ № 4 у ред. наказу від 07.05.2026 № 243, from 07.2026.
const EDITION_243: Edition = Edition {
    main: "J0500111",
    individual: "F0500111",
    d1: "J0510111",
    df: "J0510411",
    d5: "J0510511",
    quantities: &[&["R091G3"], &["R0911G3"], &["R092G3"]],
    previous: false,
};

/// J0500110 — наказ МФУ № 4 у ред. наказу від 24.01.2025 № 39 (зі змінами наказу від
/// 30.01.2025 № 53), 01.2025–06.2026.
const EDITION_39: Edition = Edition {
    main: "J0500110",
    individual: "F0500110",
    d1: "J0510110",
    df: "J0510410",
    d5: "J0510510",
    // рядок 103 = 106 + 107
    quantities: &[
        &["R101G3"],
        &["R1011G3"],
        &["R102G3"],
        &["R103G3", "R106G3", "R107G3"],
    ],
    previous: true,
};

pub fn fill_j0500111(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    fill_tax_report(ctx, req, &EDITION_243)
}

/// Fills the previous edition of the report (J0500110), for January 2025 – June 2026, with the same
/// data as J0500111 and the header lines of наказ № 39.
pub fn fill_j0500110(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    fill_tax_report(ctx, req, &EDITION_39)
}

fn fill_tax_report(ctx: &ReadCtx<'_>, req: &FillRequest, ed: &Edition) -> Result<Filled> {
    let p = Period::of(req.period.last_day());
    let org = ctx.catalog_item(&req.org)?;
    // This is the form of a legal entity (C_DOC J05, J0500111 / J0500110). An individual
    // entrepreneur who is a tax agent files the individual's form F0500111 (наказ № 4 у ред. наказу
    // № 243; F0500110 у ред. наказу № 39), registered in [`super::f0500111`]; from the edition of
    // № 243 it is filed quarterly with the months of the quarter (пп. «б» п. 176.2 ПКУ у ред.
    // Закону № 4536-IX: «крім фізичних осіб — підприємців»). The J file must not be exported under
    // the РНОКПП of a ФОП.
    if engine::core_catalogs::OrgKind::of(&org)? == engine::core_catalogs::OrgKind::Fop {
        return Err(Error::business(format!(
            "Форма {} — податковий розрахунок юридичної особи. Фізична особа — підприємець подає форму фізичної особи {} (у редакції наказу № 243 — щокварталу з розбивкою за місяцями; пп. «б» п. 176.2 ПКУ): сформуйте F0500111 за квартал",
            ed.main, ed.individual
        )));
    }
    let calc = TaxCalc::build(ctx, &req.org, p)?;
    let mut labour = crate::payroll::regforms::d5::build(ctx, &req.org, p)?;
    // A «Звітний новий» / «Уточнюючий» Д5 keeps only the rows that correct the filed ones.
    if let Some(w) =
        super::d5::correct_for_state(ctx, req, ed.main, ed.d5, super::d5::MARK_D5, &mut labour)?
    {
        labour.warnings.push(w);
    }
    let payer = payer_kind(ctx, &org, p)?;
    // Д1's графа 24 follows `payroll.new_workplace_mark_months`.
    let new_workplace = crate::payroll::regforms::d5::new_workplace_hires(ctx, &req.org)?;
    let has_d1 = !calc.d1.is_empty();
    let has_df = !calc.df.is_empty();
    let has_d5 = !labour.rows.is_empty();
    let sequence = Int::from(req.sequence);
    // Each edition has its own form structures: the same elements, other XSD types.
    let mut filled = if ed.previous {
        let mut main = J0500110::new(J0500110Required {
            HNUM: sequence.clone(),
        });
        section_one!(main, calc, has_d1, has_df, has_d5);
        // Per наказ № 39, розділ III, п. 1, рядок 09 is the payer kind (091…095) and рядок 10 the
        // headcount: 101 the average number of staff employees, 101.1 those with a disability, 102
        // the number of staff employees on the list on the last day of the month, 103 the insured
        // persons with an accrued salary, 106 / 107 the women / men among them. That рядок 103 =
        // 106 + 107 comes from a ПФУ explanation quoted by 7eminar: the Порядок and the form list
        // 103–107 without «у тому числі», so the source does not say whether 106 / 107 split 103
        // alone or 103–105; 104 and 105 are not filled, so both readings agree (unverified:
        // роз'яснення ДПС).
        match payer {
            PayerKind::Employer => main.R091G3 = true,
            PayerKind::Budget => main.R092G3 = true,
            PayerKind::UtogUtos => main.R093G3 = true,
            PayerKind::DisabledNgo => main.R094G3 = true,
            PayerKind::DiiaCity => main.R095G3 = true,
        }
        main.R101G3 = Some(Int::from(calc.average_staff));
        if calc.average_staff_disabled > 0 {
            main.R1011G3 = Some(Int::from(calc.average_staff_disabled));
        }
        main.R102G3 = Some(Int::from(calc.staff_on_last_day));
        main.R103G3 = Some(Int::from(calc.wage_persons));
        main.R106G3 = Some(Int::from(calc.wage_women));
        main.R107G3 = Some(Int::from(calc.wage_men));
        let mut f = Filled::new(main);
        if has_d1 {
            f = f.annex(d1_annex!(
                J0510110::default(),
                calc.d1,
                Some((&new_workplace, p))
            ));
        }
        if has_df {
            let df = J0510410::new(J0510410Required {
                HNUM: sequence.clone(),
            });
            f = f.annex(df_annex!(df, calc.df, req.state));
        }
        if has_d5 {
            f = f.annex(d5_annex!(J0510510::default(), labour.rows, T1RXXXXG20));
        }
        f
    } else {
        let mut main = J0500111::new(J0500111Required {
            HNUM: sequence.clone(),
        });
        section_one!(main, calc, has_d1, has_df, has_d5);
        match payer {
            PayerKind::Employer => main.R081G3 = true,
            PayerKind::Budget => main.R082G3 = true,
            PayerKind::UtogUtos => main.R083G3 = true,
            PayerKind::DisabledNgo => main.R084G3 = true,
            PayerKind::DiiaCity => main.R085G3 = true,
        }
        main.R091G3 = Some(Int::from(calc.average_staff));
        if calc.average_staff_disabled > 0 {
            main.R0911G3 = Some(Int::from(calc.average_staff_disabled));
        }
        main.R092G3 = Some(Int::from(calc.wage_persons));
        // Порядок № 4 у ред. № 243, розд. II, підрозд. 1, розділ I: «рядок 3.2.1 — сума єдиного
        // внеску розрахована як добуток значення рядка 2.2 та 22 %. Розраховується інформаційно
        // відповідно до пункту 9-7 розділу VIII «Прикінцеві та перехідні положення» Закону, для
        // визначення недоотриманої Пенсійним фондом України суми коштів в результаті застосування
        // пільгової ставки», and рядки 3.3.1 / 3.4.1 likewise from рядки 2.3 / 2.4
        // (zakon.rada.gov.ua z0111-15, ред. від 17.07.2026). These rows are informational: they are
        // not part of рядок 3 («сума рядків 3.1, 3.2, 3.3, 3.4, 3.5») and do not change the amounts
        // to pay. Рядки 2.3 (5,3 %) and 2.4 (5,5 %) are the rates of enterprises of public
        // organizations of persons with disabilities; the program never charges at them, so 3.3.1
        // and 3.4.1 are empty along with them. In the edition of наказ № 39 (J0500110), рядок 3.2.1
        // means something else, the ESV of the enterprises of УТОГ / УТОС only, not of an ordinary
        // employer, so it is not filled there.
        main.R010321G3 = Some(Dec2::from(super::f0500111::Section1::of(&calc).r321));
        let mut f = Filled::new(main);
        if has_d1 {
            f = f.annex(d1_annex!(
                J0510111::default(),
                calc.d1,
                Some((&new_workplace, p))
            ));
        }
        if has_df {
            let df = J0510411::new(J0510411Required {
                HNUM: sequence.clone(),
            });
            f = f.annex(df_annex!(df, calc.df, req.state));
        }
        if has_d5 {
            f = f.annex(d5_annex!(J0510511::default(), labour.rows, T1RXXXXG20));
        }
        f
    };
    // For the returns «Звітного нового» / «Уточнюючого», Д1 and 4ДФ keep only the rows that correct
    // the filed ones, and the main part carries the difference (Порядок № 4, розд. II, підрозд. 3,
    // п. 7, 10, 11).
    let (empty_d1, empty_df) = if ed.previous {
        (
            regforms::FormData::from(J0510110::default()),
            regforms::FormData::from(J0510410::new(J0510410Required {
                HNUM: sequence.clone(),
            })),
        )
    } else {
        (
            regforms::FormData::from(J0510111::default()),
            regforms::FormData::from(J0510411::new(J0510411Required {
                HNUM: sequence.clone(),
            })),
        )
    };
    super::corrective::correct_for_state(
        ctx,
        req,
        super::corrective::Codes {
            main: ed.main,
            d1: ed.d1,
            df: ed.df,
            months: vec![super::corrective::Month {
                column: "G3",
                hnm: None,
                quantities: ed.quantities,
                empty_d1,
                empty_df,
            }],
            r06_d1: "R061G3",
            r06_df: "R064G3",
            d1_number: None,
            rules: super::corrective::LEGAL_ENTITY,
        },
        &mut filled,
    )?;
    for n in labour.warnings.iter().chain(&calc.df_notices) {
        filled = filled.notice(n.clone());
    }
    // Warns about the level of the code in р. 032 and 4ДФ (ЗІР № 44733).
    if let Some(w) = super::katottg::level_warning(&req.taxpayer.katottg) {
        filled = filled.notice(engine::notice::Notice::new(
            crate::payroll::rules::notices::PayrollFormNotice::KatottgLevel,
            w,
        ));
    }
    // The individual's card records the sex; the РНОКПП only suggests it.
    let rows_text = if ed.previous {
        "У Д1 (графа 06) і в рядках 106 / 107"
    } else {
        "У Д1 (графа 06)"
    };
    // An individual of unknown sex must not be counted as a man with only a warning: the return
    // would reach the ДПС with an invented figure. The sex is a fact of the individual's card, and
    // without it (and without a valid РНОКПП to suggest it) the return is not exported until the
    // accountant sets it. Each notice leads to the card.
    for n in super::tax_calc::sex_notices(&calc.sex_unset, rows_text) {
        filled = filled.notice(n);
    }
    // Checks that the annexes agree with the books, using the filing gate of
    // `payroll.reports_match_ledger`: a blocking finding rejects the export, a warning becomes a
    // remark of the package, and both carry the rule's code.
    filled = filled.filing(crate::payroll::rules::reports::filing_problems(
        ctx, &req.org, p,
    )?);
    let days_only: Vec<String> = calc
        .d1
        .iter()
        .filter(|r| r.days_only)
        .map(|r| {
            format!("{} {} {}", r.last_name, r.first_name, r.middle_name)
                .trim()
                .to_string()
        })
        .collect();
    if calc.payroll_missing && !days_only.is_empty() {
        filled = filled.notice(engine::notice::Notice::new(crate::payroll::rules::notices::PayrollFormNotice::TaxReturnPayrollMissing, format!(
            "За {} не проведено нарахування зарплати за місяць: у Д1 рядки без сум (лише дні у трудових відносинах) — {}. Якщо нарахування пропущено, проведіть його й сформуйте розрахунок знову",
            p.label_ua(),
            days_only.join(", ")
        )));
    }
    if calc.d1.is_empty() && calc.df.is_empty() && !has_d5 {
        filled = filled.notice(engine::notice::Notice::new(
            crate::payroll::rules::notices::PayrollFormNotice::TaxReturnNoAccruals,
            format!(
                "За {} немає проведених нарахувань: розрахунок буде нульовим",
                p.label_ua()
            ),
        ));
    }
    Ok(filled)
}

/// Arithmetic controls of the annexes Д1 and 4ДФ of editions `d1` / `df`: the «Усього» row
/// (`R01G…`) is the sum of its column in розділ I (Порядок № 4 у ред. № 243, розд. II, підрозд. 2:
/// п. 1 for Д1, п. 4 for 4ДФ). The builder writes both from the same rows, so the controls catch a
/// file edited by hand or a defect, and «Перевірити» names the column.
fn annex_total_checks(mut p: FormPackage, d1: &str, df: &str) -> FormPackage {
    for (col, label) in [
        ("G16", "16 (нарахована заробітна плата)"),
        ("G17", "17 (у межах максимальної величини)"),
        ("G18", "18 (до мінімального страхового внеску)"),
        ("G20", "20 (єдиний внесок)"),
    ] {
        p = p.check(Check::new(
            &format!("{d1}.R01{col} = sum({d1}.T1RXXXX{col})"),
            &format!("Додаток Д1: «Усього» графи {label} = сума графи"),
        ));
    }
    for (col, label) in [
        ("G03A", "3а (нарахований дохід)"),
        ("G03", "3 (виплачений дохід)"),
        ("G04A", "4а (ПДФО нарахований)"),
        ("G04", "4 (ПДФО перерахований)"),
        ("G5A", "5а (військовий збір нарахований)"),
        ("G5", "5 (військовий збір перерахований)"),
    ] {
        p = p.check(Check::new(
            &format!("{df}.R01{col} = sum({df}.T1RXXXX{col})"),
            &format!("Додаток 4ДФ: «Усього» графи {label} = сума графи розділу I"),
        ));
    }
    p
}

/// Shows the 4ДФ totals on the main part's form, because the month's PDFO and military levy are in
/// the annex, not in розділи II, III of the main part.
fn df_total_fields(p: FormPackage, df: &str) -> FormPackage {
    p.graphs(
        df,
        &[
            ("3а", "Сума нарахованого доходу"),
            ("4а", "Сума нарахованого податку"),
            ("4", "Сума перерахованого податку"),
            ("5а", "Сума нарахованого військового збору"),
            ("5", "Сума перерахованого військового збору"),
        ],
    )
    .field_of(
        df,
        FieldSpec::new(
            "R01G03A",
            "Усього",
            "Нараховано доходу фізичним особам (усі ознаки доходу)",
        )
        .graph("3а"),
    )
    .field_of(
        df,
        FieldSpec::new(
            "R01G04A",
            "Усього",
            "ПДФО нарахований (розділ «ПДФО» — у додатку 4ДФ)",
        )
        .graph("4а"),
    )
    .field_of(
        df,
        FieldSpec::new("R01G04", "Усього", "ПДФО перерахований").graph("4"),
    )
    .field_of(
        df,
        FieldSpec::new(
            "R01G5A",
            "Усього",
            "Військовий збір нарахований (у додатку 4ДФ)",
        )
        .graph("5а"),
    )
    .field_of(
        df,
        FieldSpec::new("R01G5", "Усього", "Військовий збір перерахований").graph("5"),
    )
}

/// The columns of the Д1, 4ДФ and Д5 tables with the form's column numbers and names (Порядок № 4,
/// розд. II, підрозд. 2, пп. 1, 4, 5), so the «Показники» screen and the package printout name each
/// column as the form does, not by its XSD tag. The names follow the column descriptions in the
/// Порядок (unverified: the exact heading wording on the form of наказ № 243).
const D1_COLUMNS: &[(&str, &str, &str)] = &[
    (
        "T1RXXXXG5",
        "гр. 05",
        "Громадянин України (1 — так, 0 — ні)",
    ),
    ("T1RXXXXG6", "гр. 06", "Стать (1 — жінка, 0 — чоловік)"),
    ("T1RXXXXG7S", "гр. 07", "РНОКПП або серія й номер паспорта"),
    ("T1RXXXXG8", "гр. 08", "Код категорії застрахованої особи"),
    ("T1RXXXXG9", "гр. 09", "Код типу нарахувань"),
    (
        "T1RXXXXG101",
        "гр. 10",
        "Місяць, за який проведено нарахування",
    ),
    (
        "T1RXXXXG102",
        "гр. 10",
        "Рік, за який проведено нарахування",
    ),
    ("T1RXXXXG111S", "гр. 11", "Прізвище"),
    ("T1RXXXXG112S", "гр. 11", "Ім'я"),
    ("T1RXXXXG113S", "гр. 11", "По батькові"),
    (
        "T1RXXXXG12",
        "гр. 12",
        "Календарних днів тимчасової непрацездатності",
    ),
    (
        "T1RXXXXG13",
        "гр. 13",
        "Календарних днів без збереження заробітної плати",
    ),
    (
        "T1RXXXXG14",
        "гр. 14",
        "Календарних днів перебування у трудових відносинах",
    ),
    (
        "T1RXXXXG15",
        "гр. 15",
        "Календарних днів відпустки у зв'язку з вагітністю та пологами",
    ),
    (
        "T1RXXXXG16",
        "гр. 16",
        "Загальна сума нарахованої заробітної плати (доходу)",
    ),
    (
        "T1RXXXXG17",
        "гр. 17",
        "Сума заробітної плати (доходу) у межах максимальної величини",
    ),
    (
        "T1RXXXXG18",
        "гр. 18",
        "Різниця між мінімальною і фактично нарахованою заробітною платою",
    ),
    ("T1RXXXXG20", "гр. 20", "Сума нарахованого єдиного внеску"),
    (
        "T1RXXXXG21",
        "гр. 21",
        "Ознака основного місця роботи (1 — так, 0 — ні)",
    ),
    (
        "T1RXXXXG22",
        "гр. 22",
        "Ознака неповного робочого часу (1 — так, 0 — ні)",
    ),
    (
        "T1RXXXXG23",
        "гр. 23",
        "Ознака наявності спецстажу (1 — так, 0 — ні)",
    ),
    (
        "T1RXXXXG24",
        "гр. 24",
        "Ознака нового робочого місця (1 — так, 0 — ні)",
    ),
    // «Звітний новий» / «Уточнюючий» (`corrective`)
    (
        "T1RXXXXG25",
        "гр. 25",
        "Ознака (0 — рядок на введення, 1 — на виключення)",
    ),
];

const DF_COLUMNS: &[(&str, &str, &str)] = &[
    ("T1RXXXXG02", "гр. 2", "РНОКПП або серія й номер паспорта"),
    ("T1RXXXXG03A", "гр. 3а", "Сума нарахованого доходу"),
    ("T1RXXXXG03", "гр. 3", "Сума виплаченого доходу"),
    ("T1RXXXXG04A", "гр. 4а", "Сума нарахованого ПДФО"),
    ("T1RXXXXG04", "гр. 4", "Сума перерахованого ПДФО"),
    (
        "T1RXXXXG5A",
        "гр. 5а",
        "Сума нарахованого військового збору",
    ),
    (
        "T1RXXXXG5",
        "гр. 5",
        "Сума перерахованого військового збору",
    ),
    ("T1RXXXXG05", "гр. 6", "Ознака доходу"),
    ("T1RXXXXG06D", "гр. 7", "Дата прийняття на роботу"),
    ("T1RXXXXG07D", "гр. 8", "Дата звільнення з роботи"),
    ("T1RXXXXG08", "гр. 9", "Ознака податкової соціальної пільги"),
    (
        "T1RXXXXG09",
        "гр. 10",
        "Ознака (0 — рядок на введення, 1 — на вилучення)",
    ),
];

const D5_COLUMNS: &[(&str, &str, &str)] = &[
    (
        "T1RXXXXG5",
        "гр. 05",
        "Громадянин України (1 — так, 0 — ні)",
    ),
    (
        "T1RXXXXG6",
        "гр. 06",
        "Працює й за трудовим договором (для категорії 3)",
    ),
    ("T1RXXXXG7", "гр. 07", "Категорія особи"),
    ("T1RXXXXG8S", "гр. 08", "РНОКПП або серія й номер паспорта"),
    ("T1RXXXXG91S", "гр. 09", "Прізвище"),
    ("T1RXXXXG92S", "гр. 09", "Ім'я"),
    ("T1RXXXXG93S", "гр. 09", "По батькові"),
    ("T1RXXXXG101D", "гр. 10", "Дата початку"),
    ("T1RXXXXG102D", "гр. 10", "Дата закінчення"),
    (
        "T1RXXXXG11",
        "гр. 11",
        "Внутрішнє сумісництво (для категорії 2)",
    ),
    (
        "T1RXXXXG12",
        "гр. 12",
        "Переведення, призначення на іншу посаду, переміщення (1 — так)",
    ),
    ("T1RXXXXG13S", "гр. 13", "Професійна назва роботи"),
    ("T1RXXXXG14S", "гр. 14", "Код класифікатора професій"),
    ("T1RXXXXG15S", "гр. 15", "Назва посади"),
    ("T1RXXXXG16S", "гр. 16", "Назва, номер і дата документа"),
    (
        "T1RXXXXG17S",
        "гр. 17",
        "Підстава припинення трудових відносин (стаття, пункт закону)",
    ),
    (
        "T1RXXXXG18D",
        "гр. 18",
        "Дата створення нового робочого місця",
    ),
];

/// Describes the table columns of the annexes `d1`, `df`, `d5` ([`D1_COLUMNS`], [`DF_COLUMNS`],
/// [`D5_COLUMNS`]) as on their forms: a table is identified by the prefix of its tags (`T1RXXXX…`
/// is таблиця 1), each column by its number on the form. The forms' table names come with the
/// payroll form descriptions.
pub(crate) fn annex_columns(mut p: FormPackage, d1: &str, df: &str, d5: &str) -> FormPackage {
    // «Ознака (0,1)» of a «Звітний новий» / «Уточнюючий» is графа 20 of Д5 and графа 19 of ФІЗ-Д5
    // (footnote 10 / 9 of the forms).
    let (mark, mark_graph) = if d5 == super::f0500111::D5_FORM {
        (super::d5::MARK_FIZ_D5, "гр. 19")
    } else {
        (super::d5::MARK_D5, "гр. 20")
    };
    let mark_label = "Ознака (0 — рядок на введення, 1 — на виключення)";
    for (code, columns) in [(d1, D1_COLUMNS), (df, DF_COLUMNS), (d5, D5_COLUMNS)] {
        let mut all: Vec<(&str, &str, &str)> = columns.to_vec();
        if code == d5 {
            all.push((mark, mark_graph, mark_label));
        }
        let mut tables: std::collections::BTreeMap<String, regforms::TableSpec> =
            std::collections::BTreeMap::new();
        for (tag, graph, label) in all {
            let n: String = tag
                .trim_start_matches('T')
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            let graph = graph.trim_start_matches("гр. ");
            let table = tables
                .remove(&n)
                .unwrap_or_else(|| regforms::TableSpec::new(&n, &format!("Таблиця {n}")));
            tables.insert(n, table.column(FieldSpec::column(tag, graph, label)));
        }
        for table in tables.into_values() {
            p = p.table_of(code, table);
        }
    }
    p
}

/// Package of J0500111 with the annexes Д1, 4ДФ and Д5. Filed monthly: пп. «б» п. 176.2 ПКУ (ред.
/// Закону № 4536-IX, з 01.01.2026) says «для інших податкових агентів, крім фізичних осіб -
/// підприємців …, - у строки, встановлені цим Кодексом для податкового місяця» (a ФОП employer
/// files quarterly with the months of the quarter, `payroll.tax_quarterly`). Наказ № 243 (z0751-26)
/// was published in «Офіційний вісник України» on 17.06.2026 (№ 49, ст. 3332) and entered into
/// force 30 days later, on 17.07.2026 (п. 6). Under п. 4 пп. 1 the report «перший раз подається за
/// місяць, в якому цей наказ набрав чинності», that is, July 2026 (zakon.rada.gov.ua). In the
/// reporting calendar, ПДФО and ВЗ withheld from the month's income are due by the last day for
/// paying a monthly return (п. 168.1.5, 57.1 ПКУ; those withheld at a payout are due on its day,
/// п. 168.1.2, but the calendar shows the month's last day, **(unverified)**), and the ЄСВ accrued
/// for the month by the 20th of the next month (ч. 8 ст. 9 Закону № 2464-VI).
pub fn j0500111_package() -> FormPackage {
    let p = FormPackage::new("J0500111")
        .pays(Tax::PDFO, PayTerm::AfterFiling)
        .pays(Tax::MILITARY_LEVY, PayTerm::AfterFiling)
        .pays(Tax::ESV, PayTerm::DayOfNextMonth(engine::norms::keys::ESV_PAYMENT_DAY))
        .title("Податковий розрахунок сум доходу, нарахованого (сплаченого) на користь фізичних осіб, і сум утриманого з них податку, а також сум нарахованого єдиного внеску")
        .norm("наказ Мінфіну від 13.01.2015 № 4 у ред. наказу від 07.05.2026 № 243 (набрав чинності 17.07.2026; перший раз — за липень 2026); щомісячно — пп. «б» п. 176.2 ПКУ")
        .periods(&[regforms::InYear::Month])
        .valid_from(kernel::period!(2026, 7))
        .annex("J0510111")
        .annex("J0510411")
        .annex("J0510511")
        .field(FieldSpec::new("R0101G3", "1", "Сума нарахованого доходу"))
        .field(FieldSpec::new("R0102G3", "2", "Дохід у межах максимальної величини"))
        .field(FieldSpec::new("R0103G3", "3", "Нарахований єдиний внесок"))
        .field(FieldSpec::new("R0107G3", "7", "Єдиний внесок до сплати"))
        .check(Check::new(
            "R0101G3 = R01011G3 + R01012G3 + R01013G3 + R01014G3 + R01015G3",
            "Рядок 1 = сума рядків 1.1–1.5",
        ))
        .field(FieldSpec::new("R010321G3", "3.2.1", "Єдиний внесок за ставкою 22 % на дохід рядка 2.2 (інформаційно)"))
        // Порядок № 4 у ред. № 243, розд. II, підрозд. 1, розділ I, says «рядок 2 — сума рядків
        // 2.1, 2.2, 2.3, 2.4, 2.5» and «рядок 3 — розраховується як сума рядків 3.1, 3.2, 3.3, 3.4,
        // 3.5»; 3.2.1, 3.3.1 and 3.4.1 are informational and are not part of рядок 3.
        .check(Check::new(
            "R0102G3 = R01021G3 + R01022G3 + R01023G3 + R01024G3 + R01025G3",
            "Рядок 2 = сума рядків 2.1–2.5",
        ))
        .check(Check::new(
            "R0103G3 = R01031G3 + R01032G3 + R01033G3 + R01034G3 + R01035G3",
            "Рядок 3 = сума рядків 3.1–3.5 (без інформаційних 3.2.1, 3.3.1, 3.4.1)",
        ))
        // Each of рядки 3.2.1, 3.3.1, 3.4.1 is the «добуток значення рядка 2.2 [2.3, 2.4] та 22 %»
        // (п. 9-7 розд. VIII Закону № 2464-VI). One kopeck of tolerance is allowed, because in a
        // «Звітний новий» these rows are differences of rounded products (розд. II, підрозд. 3,
        // п. 10 пп. 1).
        .check(Check::new(
            "abs(R010321G3 - round(R01022G3 * 0.22, 2)) <= 0.01",
            "Рядок 3.2.1 = рядок 2.2 × 22 % (інформаційно, п. 9-7 розд. VIII Закону № 2464-VI)",
        ))
        .check(Check::new(
            "abs(R010331G3 - round(R01023G3 * 0.22, 2)) <= 0.01",
            "Рядок 3.3.1 = рядок 2.3 × 22 % (інформаційно, п. 9-7 розд. VIII Закону № 2464-VI)",
        ))
        .check(Check::new(
            "abs(R010341G3 - round(R01024G3 * 0.22, 2)) <= 0.01",
            "Рядок 3.4.1 = рядок 2.4 × 22 % (інформаційно, п. 9-7 розд. VIII Закону № 2464-VI)",
        ))
        .check(Check::new(
            "R0107G3 = R0103G3 + R0104G3 - R0106G3",
            "Рядок 7 = рядок 3 + рядок 4 − рядок 6",
        ))
        .check(Check::new(
            "R0106G3 = R01061G3 + R01062G3",
            "Рядок 6 = сума рядків 6.1, 6.2",
        ))
        // The Д1 «Усього» is the sum of all its rows, including the КТН 3 rows (рядок 6.1). In a
        // «Звітний новий» / «Уточнюючий», a row marked «1» (графа 25) excludes the filed one, with
        // a minus sign (Порядок № 4, розд. II, підрозд. 3, п. 10 пп. 1); the КТН 2 rows of a
        // «Уточнюючого» go to рядок 4.1, the КТН 3 ones to рядок 6.1.
        .check(Check::new(
            "R0103G3 + R01041G3 + R01061G3 = sumsigned(J0510111.T1RXXXXG20, T1RXXXXG25)",
            "Рядок 3 + рядок 4.1 + рядок 6.1 = сума графи 20 додатка Д1 (рядки з кодом типу нарахувань 2 — у рядку 4.1, з кодом 3 — у рядку 6.1; рядок з ознакою «1» — з мінусом)",
        ))
        // Порядок № 4, розд. II підрозд. 1, рядок 2: «Дорівнює сумі відповідних показників граф 17
        // та 18 додатка Д1 до Розрахунку ЮО за звітний період». Rows of earlier periods with КТН 2,
        // 3 (рядки 4.1, 6.1) and 11, 12 (донараховано / зменшено під час перевірки) do not belong
        // to the reporting period; all other rows of Д1 do, so the equality is exact.
        .check(Check::new(
            "R0102G3 = sumsigned(J0510111.T1RXXXXG17, T1RXXXXG25, T1RXXXXG9, 2, 3, 11, 12) + sumsigned(J0510111.T1RXXXXG18, T1RXXXXG25, T1RXXXXG9, 2, 3, 11, 12)",
            "Рядок 2 = сума граф 17 і 18 рядків додатка Д1 за звітний період (без рядків з кодом типу нарахувань 2, 3, 11, 12; рядок з ознакою «1» — з мінусом)",
        ));
    let p = annex_columns(p, "J0510111", "J0510411", "J0510511");
    df_total_fields(annex_total_checks(p, "J0510111", "J0510411"), "J0510411")
}

/// Package of J0500110, the report's edition for January 2025 – June 2026, with the annexes Д1
/// (J0510110), 4ДФ (J0510410) and Д5 (J0510510). Under наказ № 39 it «перший раз подається за
/// січень 2025 року» (п. 3, у ред. наказу № 53). Наказ № 243 «перший раз подається за місяць, в
/// якому цей наказ набрав чинності» (п. 4 пп. 1); it was published in the «Офіційний вісник
/// України» on 17.06.2026 (№ 49, ст. 3332) and entered into force 30 days later, on 17.07.2026
/// (п. 6), so J0500111 starts with July 2026 and this edition ends with June 2026. A clarifying
/// report for a period of this edition is also filed in it. In 2025 every tax agent filed monthly:
/// пп. «б» п. 176.2 ПКУ у ред. Закону № 4015-IX (з 01.01.2025, п. 1 розд. II) says «подавати у
/// строки, встановлені цим Кодексом для податкового місяця» (verified).
pub fn j0500110_package() -> FormPackage {
    let p = FormPackage::new("J0500110")
        .pays(Tax::PDFO, PayTerm::AfterFiling)
        .pays(Tax::MILITARY_LEVY, PayTerm::AfterFiling)
        .pays(Tax::ESV, PayTerm::DayOfNextMonth(engine::norms::keys::ESV_PAYMENT_DAY))
        .title("Податковий розрахунок сум доходу, нарахованого (сплаченого) на користь фізичних осіб, і сум утриманого з них податку, а також сум нарахованого єдиного внеску (ред. до 06.2026)")
        .norm("наказ Мінфіну від 13.01.2015 № 4 у ред. наказу від 24.01.2025 № 39 (зі змінами наказу від 30.01.2025 № 53); за періоди з 01.2025 до 06.2026; щомісячно — пп. «б» п. 176.2 ПКУ в ред. Закону № 4015-IX з 01.01.2025")
        .periods(&[regforms::InYear::Month])
        .valid_from(kernel::period!(2025, 1))
        .valid_to(kernel::period!(2026, 6))
        .annex("J0510110")
        .annex("J0510410")
        .annex("J0510510")
        .field(FieldSpec::new("R0101G3", "1", "Сума нарахованого доходу"))
        .field(FieldSpec::new("R0102G3", "2", "Дохід у межах максимальної величини"))
        .field(FieldSpec::new("R0103G3", "3", "Нарахований єдиний внесок"))
        .field(FieldSpec::new("R0107G3", "7", "Єдиний внесок до сплати"))
        .field(FieldSpec::new("R101G3", "101", "Середньооблікова кількість штатних працівників"))
        .field(FieldSpec::new("R103G3", "103", "Застраховані особи, яким нараховано заробітну плату"))
        .check(Check::new(
            "R0101G3 = R01011G3 + R01012G3 + R01013G3 + R01014G3 + R01015G3",
            "Рядок 1 = сума рядків 1.1–1.5",
        ))
        .check(Check::new(
            "R0102G3 = R01021G3 + R01022G3 + R01023G3 + R01024G3 + R01025G3",
            "Рядок 2 = сума рядків 2.1–2.5",
        ))
        .check(Check::new(
            "R0103G3 = R01031G3 + R01032G3 + R01033G3 + R01034G3 + R01035G3 + R01036G3",
            "Рядок 3 = сума рядків 3.1–3.6",
        ))
        .check(Check::new(
            "R0107G3 = R0103G3 + R0104G3 - R0106G3",
            "Рядок 7 = рядок 3 + рядок 4 − рядок 6",
        ))
        .check(Check::new(
            "R103G3 = R106G3 + R107G3",
            "Рядок 103 = рядок 106 + рядок 107",
        ))
        // In a «Звітний новий» / «Уточнюючий», a row marked «1» (графа 25) excludes the filed one,
        // with a minus sign (Порядок № 4, розд. II, підрозд. 3, п. 10 пп. 1); the КТН 2 rows of a
        // «Уточнюючого» go to рядок 4.1, the КТН 3 ones to рядок 6.1.
        .check(Check::new(
            "R0103G3 + R01041G3 + R01061G3 = sumsigned(J0510110.T1RXXXXG20, T1RXXXXG25)",
            "Рядок 3 + рядок 4.1 + рядок 6.1 = сума графи 20 додатка Д1 (рядки з кодом типу нарахувань 2 — у рядку 4.1, з кодом 3 — у рядку 6.1; рядок з ознакою «1» — з мінусом)",
        ))
        // Порядок № 4, розд. II підрозд. 1, рядок 2: «Дорівнює сумі відповідних показників граф 17
        // та 18 додатка Д1 до Розрахунку ЮО за звітний період». Rows of earlier periods with КТН 2,
        // 3 (рядки 4.1, 6.1) and 11, 12 (донараховано / зменшено під час перевірки) do not belong
        // to the reporting period; all other rows of Д1 do, so the equality is exact.
        .check(Check::new(
            "R0102G3 = sumsigned(J0510110.T1RXXXXG17, T1RXXXXG25, T1RXXXXG9, 2, 3, 11, 12) + sumsigned(J0510110.T1RXXXXG18, T1RXXXXG25, T1RXXXXG9, 2, 3, 11, 12)",
            "Рядок 2 = сума граф 17 і 18 рядків додатка Д1 за звітний період (без рядків з кодом типу нарахувань 2, 3, 11, 12; рядок з ознакою «1» — з мінусом)",
        ));
    let p = annex_columns(p, "J0510110", "J0510410", "J0510510");
    df_total_fields(annex_total_checks(p, "J0510110", "J0510410"), "J0510410")
}

#[cfg(test)]
mod tests {
    use super::*;
    use regforms::FormData;

    /// The annex tables name their columns as the form does, not by the XSD tags.
    #[test]
    fn the_columns_of_the_annexes_have_the_numbers_and_names_of_the_graphs() {
        for (p, d1, df, d5) in [
            (j0500111_package(), "J0510111", "J0510411", "J0510511"),
            (j0500110_package(), "J0510110", "J0510410", "J0510510"),
        ] {
            let spec = |code: &str, tag: &str| {
                p.specs(code)
                    .iter()
                    .find(|s| s.tag == tag)
                    .cloned()
                    .unwrap_or_else(|| panic!("{code}.{tag}"))
            };
            let kp = spec(d5, "T1RXXXXG14S");
            assert_eq!(kp.graph_code(), Some("14"));
            assert_eq!(kp.label, "Код класифікатора професій");
            assert_eq!(spec(df, "T1RXXXXG05").graph_code(), Some("6"));
            assert_eq!(spec(df, "T1RXXXXG03A").graph_code(), Some("3а"));
            assert_eq!(spec(d1, "T1RXXXXG20").graph_code(), Some("20"));
        }
    }

    #[test]
    fn packages_are_consistent_with_the_xsd() {
        assert_eq!(j0500110_package().problems(), Vec::<String>::new());
        assert_eq!(j0500111_package().problems(), Vec::<String>::new());
    }

    /// «Перевірити» catches a 4ДФ whose row «Усього» differs from its rows (a
    /// file edited by hand), and passes the consistent one.
    #[test]
    fn the_controls_compare_the_totals_of_4df_with_its_rows() {
        use regforms::checks::Scope;
        let main = FormData::new("J0500111");
        let mut df = FormData::new("J0510411");
        df.cell("T1RXXXXG04A", 1, Amount::new(Decimal::new(2075000, 2)))
            .cell("T1RXXXXG04A", 2, Amount::new(Decimal::new(900000, 2)));
        df.set("R01G04A", Amount::new(Decimal::new(2075000, 2)));
        let failures = |df: &FormData| -> Vec<String> {
            let scope = Scope::new(&main).with(df);
            j0500111_package()
                .checks
                .iter()
                .filter_map(|c| c.run(&scope).unwrap())
                .map(|f| f.message)
                .collect()
        };
        let bad = failures(&df);
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains("графи 4а"), "{bad:?}");
        assert!(bad[0].contains("20750 ≠ 29750"), "{bad:?}");
        df.set("R01G04A", Amount::new(Decimal::new(2975000, 2)));
        assert_eq!(failures(&df), Vec::<String>::new());
    }

    /// Рядок 2 of section I equals the sum of columns 17 and 18 of the Д1 rows for the reporting
    /// period: a КТН 3 row (a decrease for the previous month) is not part of it, and the check
    /// catches an understated рядок 2 (a «≤» inequality would let it through).
    #[test]
    fn row_2_equals_columns_17_18_of_the_reporting_period() {
        use regforms::checks::Scope;
        let a = |cents: i64| Amount::new(Decimal::new(cents, 2));
        let mut d1 = FormData::new("J0510111");
        // 02.2026 з КТН 3: 2 000,00 без мінуса; 03.2026: 18 000,00 і доплата до МЗП 500,00
        d1.cell("T1RXXXXG9", 1, "3")
            .cell("T1RXXXXG17", 1, a(200000))
            .cell("T1RXXXXG17", 2, a(1800000))
            .cell("T1RXXXXG18", 2, a(50000));
        d1.set("R01G17", a(2000000)).set("R01G18", a(50000));
        let failures = |row2: Amount| -> Vec<String> {
            let mut main = FormData::new("J0500111");
            main.set("R0102G3", row2).set("R01021G3", row2);
            let scope = Scope::new(&main).with(&d1);
            j0500111_package()
                .checks
                .iter()
                .filter_map(|c| c.run(&scope).unwrap())
                .map(|f| f.message)
                .collect()
        };
        // 18 000,00 + 500,00 = 18 500,00: the КТН 3 row is outside рядок 2.
        assert_eq!(failures(a(1850000)), Vec::<String>::new());
        // заниження: 10 000,00 замість 18 500,00
        let bad = failures(a(1000000));
        assert_eq!(bad.len(), 1, "{bad:?}");
        assert!(bad[0].contains("10000 ≠ 18500"), "{bad:?}");
        // Including the КТН 3 row, 20 500,00 is also an error.
        assert_eq!(failures(a(2050000)).len(), 1);
    }
}
