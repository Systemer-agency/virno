//! Profit tax return (J0100130, main lines and appendix РІ) for a year, or for a cumulative period
//! of a quarterly payer (ПКУ ст. 137). It is the report `closing.profit_tax_declaration` for the
//! report viewer and the RPC method `profitTax.declaration.get`, with the DPS XML built by
//! `regforms` ([`crate::regforms::j0100130`], XSD J0100130).
//!
//! The lines follow the current form (наказ Мінфіну від 20.10.2015 № 897 у ред. наказу від
//! 20.02.2023 № 101) in whole hryvnias: 01 income, 02 financial result before taxation, 03 РІ
//! differences (appendix РІ: 1.1.1, 1.1.2, 1.2.1 АМ, 1.2.2, 2.1.1, 2.1.2, 2.2.1, 2.2.2, 3.2.4;
//! appendix АМ: the tax depreciation by tax group, «АМ А3» … «АМ 1.2.1»), 04 object of taxation, 06
//! tax, 17 tax of the period, 18 tax of the previous period of the year, 19 change. The amounts are
//! those of the closing step `closing.profit_tax`.

pub mod print {
    pub mod profit_tax_print;
}

use chrono::NaiveDate;
use engine::acc;
use engine::kinds::Organization;
use engine::notice::{Notice, Notices};
use engine::prelude::*;
use engine::report::{AccountAnalysis, params_object, std_params};
use engine::typed::{DocFields, FieldSet, Kind, Ref, ReportParams, ReportRow, ReportRowValues};
use kernel::{Percent, TaxPeriod, TaxPeriodKind, Year};
use regforms::forms::Dec0;
use regforms::{DocState, ReportPeriod};
use serde::Serialize;

use crate::closing::{ProfitTaxComputation, percent, reserve_remark, reserve_warnings};
use crate::domain::format::money;
use crate::queries::profit_tax_regime::ProfitTaxRegime;
use crate::queries::tax_losses::LossSource;
use crate::regforms::j0100130::{J0100130, ReturnValues, differences_decision, values_for};
use crate::rules::notices::{ClosingDeclarationNotice, ClosingFormNotice, ClosingNotice};

/// A line of the declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingDeclarationLine")]
#[serde(rename_all = "camelCase")]
pub struct DeclarationLine {
    /// Line code of the form (`01`, `03 РІ`, `РІ 1.2.1 АМ`, …).
    pub code: String,
    pub label: String,
    /// Whole hryvnias.
    pub amount: Amount,
    /// 0: the main part; 1: a row of an appendix (РІ or another one).
    pub level: u32,
}

/// Declaration for a reporting period.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingProfitTaxDeclaration")]
#[serde(rename_all = "camelCase")]
pub struct ProfitTaxDeclaration {
    pub org: Id,
    pub year: i32,
    /// Quarter of a cumulative declaration (1: I квартал, 2: півріччя, 3: 9 місяців); `None` for
    /// the year.
    pub quarter: Option<u32>,
    /// «I квартал 2026», «2026 рік».
    pub period_label: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub lines: Vec<DeclarationLine>,
    /// Tax for the reporting period (line 17).
    pub tax: Amount,
    /// Tax of the previous reporting period of the year (line 18).
    pub tax_previous_period: Amount,
    /// Change of the tax for the period (line 19).
    pub tax_change: Amount,
    /// Negative object of taxation carried to the next year (annual declaration).
    pub loss_carried_forward: Option<Amount>,
    /// The notes of the return: notices from the closing steps, from the J0100130 package and from
    /// the return itself (`crate::rules::notices`), with the same codes as there.
    pub notes: Notices,
    /// The field «Наявність рішення» (наказ № 897, примітка 19; ПКУ пп. 134.1.1 абз. 8): the
    /// order with the decision not to apply the differences, in the returns of its first year
    /// only.
    pub differences_decision: Option<String>,
    pub computation: ProfitTaxComputation,
    pub regime: ProfitTaxRegime,
    /// Field values of form J0100130 and its appendices in whole hryvnias (`r001`, `r006`, …,
    /// `special`, `combined`): the numbers of [`Self::lines`] as the XML holds them.
    #[schemars(with = "serde_json::Map<String, serde_json::Value>")]
    pub values: ReturnValues,
    /// The DPS XML of the return (empty when it cannot be built; the reason is in `notes`).
    pub xml: String,
    /// File name of the XML (наказ № 729).
    pub file_name: Option<String>,
}

fn line(code: &str, label: &str, amount: Dec0, level: u32) -> DeclarationLine {
    DeclarationLine {
        code: code.to_string(),
        label: label.to_string(),
        amount: Amount::new(amount.decimal()),
        level,
    }
}

/// Returns the reporting period of the return: the whole `year` (annual, `quarter` = `None` or 4),
/// or from 1 January to the end of `quarter` (1: I квартал, 2: півріччя, 3: 9 місяців; ПКУ
/// п. 137.4).
pub fn declaration_period(year: i32, quarter: Option<u32>) -> Result<TaxPeriod> {
    check_params(year, quarter)?;
    let y = Year::new(year).map_err(|e| Error::field("year", e.to_string()))?;
    Ok(match quarter {
        Some(1) => TaxPeriod::quarter(y, 1).map_err(|e| Error::field("quarter", e.to_string()))?,
        Some(2) => TaxPeriod::half_year(y),
        Some(3) => TaxPeriod::nine_months(y),
        // Q4 of a cumulative declaration is the annual declaration
        _ => TaxPeriod::year(y),
    })
}

/// Returns the cumulative quarter of a return period (1: I квартал, 2: півріччя, 3: 9 місяців;
/// `None` for the year). A single month, or a single quarter after the first one, is not a period
/// of the return (ПКУ п. 137.4: «календарний квартал, півріччя, три квартали, рік»).
pub fn cumulative_quarter(period: TaxPeriod) -> Result<Option<u32>> {
    match period.kind() {
        TaxPeriodKind::Year => Ok(None),
        TaxPeriodKind::NineMonths => Ok(Some(3)),
        TaxPeriodKind::HalfYear => Ok(Some(2)),
        TaxPeriodKind::Quarter if period.quarter_number() == Some(1) => Ok(Some(1)),
        TaxPeriodKind::Quarter | TaxPeriodKind::Month => Err(Error::field(
            "quarter",
            format!(
                "Декларацію з податку на прибуток подають наростаючим підсумком за I квартал, півріччя, 9 місяців або рік (п. 137.4 ПКУ), а не за {}",
                period.label_ua()
            ),
        )),
    }
}

/// Returns the return lines of a Дія Сіті resident on the special conditions: 01 (income from 1
/// January; left out of the combined return, which shows it with lines 02–06), 06.1 КІК (when
/// filled), 06.3 ДІЯ with the rows of the appendix ДІЯ (level 1), 17, 18 and 19. Lines 02–06 of
/// ст. 134 are not filled in (пп. 137.10.1 ПКУ).
fn special_lines(v: &ReturnValues) -> Vec<DeclarationLine> {
    let mut lines = Vec::new();
    if !v.combined {
        lines.push(line(
            "01",
            "Дохід від будь-якої діяльності (за вирахуванням непрямих податків), визначений за правилами бухгалтерського обліку",
            v.r001,
            0,
        ));
    }
    if !v.r0061.is_zero() {
        lines.push(line(
            "06.1 КІК",
            "Податок на прибуток контрольованої іноземної компанії (пп. 141.9¹.4 ПКУ; додаток КІК)",
            v.r0061,
            0,
        ));
    }
    lines.push(line(
        "06.3 ДІЯ",
        "Податок на прибуток резидента Дія Сіті — платника податку на особливих умовах (додаток ДІЯ)",
        v.r0063,
        0,
    ));
    if let Some(dia) = &v.dia {
        for c in &dia.cells {
            lines.push(line(&c.code, &c.label, c.amount, 1));
        }
        lines.push(line(
            "ДІЯ 46",
            "Усього (графа 6), переноситься до рядка 06.3 ДІЯ",
            dia.r046,
            1,
        ));
    }
    lines.push(line(
        "17",
        "Податок на прибуток за звітний (податковий) період",
        v.r017,
        0,
    ));
    if !v.r018.is_zero() {
        lines.push(line(
            "18",
            "Податок на прибуток за попередній звітний (податковий) період поточного року",
            v.r018,
            0,
        ));
    }
    lines.push(line(
        "19",
        "Сума податку на прибуток, що підлягає сплаті або зменшенню (рядок 17 − рядок 18)",
        v.r019,
        0,
    ));
    lines
}

/// Lines of the declaration from the whole-hryvnia values.
fn declaration_lines(v: &ReturnValues, rate: Percent) -> Vec<DeclarationLine> {
    if v.special && !v.combined {
        return special_lines(v);
    }
    let mut lines = vec![
        line(
            "01",
            "Дохід від будь-якої діяльності (за вирахуванням непрямих податків), визначений за правилами бухгалтерського обліку",
            v.r001,
            0,
        ),
        line(
            "02",
            "Фінансовий результат до оподаткування (прибуток або збиток), визначений у фінансовій звітності відповідно до національних положень (стандартів) бухгалтерського обліку або міжнародних стандартів фінансової звітності (+, −)",
            v.r002,
            0,
        ),
    ];
    if v.ri {
        lines.push(line(
            "03 РІ",
            "Різниці, які виникають відповідно до Податкового кодексу України (+, −) (додаток РІ)",
            v.r003,
            0,
        ));
        for (code, label, amount) in [
            (
                "РІ 1.1.1",
                "Сума нарахованої амортизації основних засобів або нематеріальних активів відповідно до національних положень (стандартів) бухгалтерського обліку або міжнародних стандартів фінансової звітності (пункт 138.1 статті 138 розділу III Податкового кодексу України) (+)",
                v.ri_0111,
            ),
            (
                "РІ 1.1.2",
                "Сума залишкової вартості окремого об'єкта основних засобів або нематеріальних активів, визначеної відповідно до національних положень (стандартів) бухгалтерського обліку або міжнародних стандартів фінансової звітності, у разі ліквідації або продажу такого об'єкта (пункт 138.1 статті 138 розділу III Податкового кодексу України) (+)",
                v.ri_0112,
            ),
            (
                "РІ 1.1.1.1",
                "Сума уцінки та втрат від зменшення корисності основних засобів або нематеріальних активів, включених до витрат звітного періоду (п. 138.1 ПКУ) (+)",
                v.ri_01111,
            ),
            (
                "РІ 1.2.1 АМ",
                "Сума розрахованої амортизації необоротних активів відповідно до пункту 138.3 статті 138 Податкового кодексу України (−)",
                v.ri_0121,
            ),
            (
                "РІ 1.2.2",
                "Залишкова вартість окремого об'єкта необоротних активів, визначена з урахуванням положень статті 138 Податкового кодексу України, у разі його ліквідації або продажу (−)",
                v.ri_0122,
            ),
            (
                "РІ 1.2.1.1",
                "Сума дооцінки основних засобів або нематеріальних активів у межах попередньо віднесених до витрат уцінки (п. 138.2 ПКУ) (−)",
                v.ri_01211,
            ),
            (
                "РІ 1.2.1.2",
                "Сума вигід від відновлення корисності основних засобів або нематеріальних активів у межах попередньо віднесених до витрат втрат від зменшення корисності (п. 138.2 ПКУ) (−)",
                v.ri_01212,
            ),
            (
                "РІ 2.1.1",
                "Сума витрат на створення забезпечень (резервів) для відшкодування наступних (майбутніх) витрат (крім забезпечення (резерву) витрат на оплату відпусток працівникам, інших виплат, пов'язаних з оплатою праці, та витрат на сплату єдиного соціального внеску, що нараховується на такі виплати) відповідно до національних положень (стандартів) бухгалтерського обліку або міжнародних стандартів фінансової звітності (підпункт 139.1.1 пункту 139.1 статті 139 розділу III Податкового кодексу України) (+)",
                v.ri_0211,
            ),
            (
                "РІ 2.1.2",
                "Сума витрат на формування резерву сумнівних боргів (пп. 139.2.1 ПКУ) (+)",
                v.ri_0212,
            ),
            (
                "РІ 2.2.1",
                "Сума витрат, які відшкодовуються за рахунок створених резервів (забезпечень), якщо витрати на їх формування збільшували фінансовий результат, і сума коригування (зменшення) забезпечень, на яку збільшився фінансовий результат (пп. 139.1.2 ПКУ) (−)",
                v.ri_0221,
            ),
            (
                "РІ 2.2.2",
                "Сума коригування (зменшення) резерву сумнівних боргів, на яку збільшено фінансовий результат до оподаткування (пп. 139.2.2 ПКУ) (−)",
                v.ri_0222,
            ),
            (
                "РІ 2.1.3",
                "Сума витрат від списання дебіторської заборгованості понад суму резерву сумнівних боргів (пп. 139.2.1 ПКУ) (+)",
                v.ri_0213,
            ),
            (
                "РІ 2.2.3",
                "Сума списаної дебіторської заборгованості (у тому числі за рахунок створеного резерву сумнівних боргів), що відповідає ознакам, визначеним пп. 14.1.11 ПКУ (пп. 139.2.2 ПКУ) (−)",
                v.ri_0223,
            ),
            (
                "РІ 3.1.15",
                "Сума вартості майна, робіт, послуг (крім роялті), придбаних резидентом Дія Сіті на загальних підставах у платників єдиного податку, у розмірі, що перевищує 20 відсотків суми витрат від будь-якої діяльності за Звітом про фінансові результати попереднього року (пп. 140.5.17 ПКУ) (+)",
                v.ri_03115,
            ),
            (
                "РІ 3.2.4",
                "Сума від'ємного значення об'єкта оподаткування минулих податкових (звітних) років (−)",
                v.ri_0324,
            ),
        ] {
            if !amount.is_zero() {
                lines.push(line(code, label, amount, 1));
            }
        }
        // Adds appendix АМ: the period's tax depreciation by row (графа 5) and line 1.2.1, which
        // goes to РІ 1.2.1 АМ. The balance values appear in the print form and the XML.
        if let Some(am) = &v.am {
            for r in &am.rows {
                lines.push(line(
                    &format!("АМ {}", r.code),
                    &format!("{}: розрахована сума амортизації (графа 5)", r.label),
                    r.depreciation,
                    1,
                ));
            }
            lines.push(line(
                "АМ 1.2.1",
                "Усього амортизації за додатком АМ (рядок А17 + рядок Н7), переноситься до рядка 1.2.1 АМ додатка РІ",
                am.r00121,
                1,
            ));
        }
    }
    lines.push(line(
        "04",
        // The formula of line 04 is as amended by наказ Мінфіну від 11.05.2026 № 249 (z0760-26):
        // рядок 02.1 ЄП applies only to a legal entity that pays the single tax in group four, and
        // the program does not fill it in.
        "Об'єкт оподаткування (рядок 02 + рядок 02.1 ЄП + рядок 03 РІ)",
        v.r004,
        0,
    ));
    lines.push(line(
        "06",
        &format!(
            "Податок на прибуток від усіх видів діяльності ((рядок 04 − рядок 05) × {})",
            percent(rate)
        ),
        v.r006,
        0,
    ));
    if v.special {
        // In the combined annual return for the year of the transition, adds 06.1 КІК, 06.3 ДІЯ
        // with the appendix ДІЯ, 17 = 06 + 06.1 КІК + 06.3 ДІЯ, and 19.
        lines.extend(special_lines(v));
        return lines;
    }
    lines.push(line(
        "17",
        "Податок на прибуток за звітний (податковий) період",
        v.r017,
        0,
    ));
    if !v.r018.is_zero() {
        lines.push(line(
            "18",
            "Податок на прибуток за попередній звітний (податковий) період поточного року",
            v.r018,
            0,
        ));
    }
    lines.push(line(
        "19",
        "Сума податку на прибуток, що підлягає сплаті або зменшенню (рядок 17 − рядок 18)",
        v.r019,
        0,
    ));
    lines
}

fn check_params(year: i32, quarter: Option<u32>) -> Result<()> {
    if !(2000..=2100).contains(&year) {
        return Err(Error::field(
            "year",
            format!("Рік {year} поза допустимим діапазоном 2000–2100"),
        ));
    }
    if let Some(q) = quarter
        && !(1..=4).contains(&q)
    {
        return Err(Error::field(
            "quarter",
            format!("Квартал {q} не існує: вкажіть 1, 2, 3 або 4"),
        ));
    }
    Ok(())
}

/// The reporting period of `regforms` (`DECLARHEAD`) of a period of the return.
fn report_period(period: TaxPeriod) -> ReportPeriod {
    ReportPeriod::from(period)
}

/// Adds the return notes for the general conditions (ст. 134 ПКУ).
fn general_notes(notes: &mut Notices, c: &ProfitTaxComputation, period: TaxPeriod) {
    let year = period.year_of().get();
    let annual = period.kind() == TaxPeriodKind::Year;
    if !c.part.whole_year() {
        notes.put(Notice::new(
            ClosingFormNotice::GeneralPart,
            crate::regforms::j0100130::general_part_text(
                &c.part,
                period.last_day(),
                c.regime.yearly(),
            ),
        ));
    }
    if !annual && c.regime.yearly() && c.part.whole_year() {
        notes.put(Notice::new(
            ClosingDeclarationNotice::QuarterReference,
            "Податковий (звітний) період — календарний рік (п. 137.5 ПКУ, облікова політика): квартальну декларацію наведено довідково, до ДПС вона не подається",
        ));
    }
    notes.extend(
        c.regime
            .overrides
            .iter()
            .map(|t| Notice::new(ClosingNotice::ProfitTaxRegimeByLaw, t.clone())),
    );
    if !c.tax_differences {
        notes.put(Notice::new(
            ClosingDeclarationNotice::DifferencesNotApplied,
            "Податкові різниці (крім від'ємного значення минулих років) не застосовуються за рішенням платника з річним доходом до 40 млн грн (пп. 134.1.1 ПКУ)",
        ));
    }
    if c.tax_differences_unavailable {
        notes.put(Notice::new(
            ClosingNotice::TaxDepreciationMissing,
            "Податкові різниці за необоротними активами не враховано: модуль обліку необоротних активів не підключено",
        ));
    }
    for (code, text) in reserve_warnings(c) {
        notes.put(Notice::new(code, reserve_remark(code, &text)));
    }
    // РІ 3.1.15 (пп. 140.5.17): the purchases, the limit and where its expenses come from
    let st = &c.single_tax_purchases;
    if st.applies && !st.purchases.is_zero() {
        match (&st.warning, st.expenses, st.limit) {
            (Some(w), ..) => notes.put(Notice::new(ClosingNotice::SingleTaxLimitUnknown, w.clone())),
            (None, Some(expenses), Some(limit)) => notes.put(Notice::new(
                ClosingDeclarationNotice::SingleTaxPurchasesLimit,
                format!(
                    "РІ 3.1.15 (пп. 140.5.17 ПКУ): придбано в платників єдиного податку {}; межа {} від {} ({}) = {}; перевищення {}",
                    money(st.purchases),
                    st.share.format_ua(),
                    st.expenses_source.text(year),
                    money(expenses),
                    money(limit),
                    money(st.excess)
                ),
            )),
            (None, ..) => {}
        }
        if let Some(d) = st.books_from {
            notes.put(Notice::new(
                ClosingDeclarationNotice::SingleTaxPurchasesBeforeBooks,
                format!(
                    "РІ 3.1.15: облік у програмі ведеться з {}: придбання в платників єдиного податку до цієї дати не враховано — різниця може бути заниженою",
                    kernel::format_date_ua(d)
                ),
            ));
        }
    }
    if c.prior_losses_source != LossSource::None {
        notes.put(Notice::new(ClosingNotice::ProfitTaxPriorLosses, format!(
            "Від'ємне значення об'єкта оподаткування на 01.01.{year} — {} ({}){}",
            money(c.prior_losses),
            c.prior_losses_source.label(year),
            // The share is the norm `closing.large_payer_loss_share` in force at the end of the
            // period: a number of the law that appears in a text is read from its norm.
            match (c.large.large_taxpayer, &c.large.limits) {
                (true, Some(l)) => format!(
                    "; великий платник податку зменшує результат не більше ніж на {} цієї суми (п. 140.4.4 ПКУ)",
                    l.share.as_percent().format_ua()
                ),
                _ => String::new(),
            }
        )));
    }
}

/// Returns the return notes for a Дія Сіті resident on the special conditions.
fn special_notes(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: TaxPeriod,
    v: &ReturnValues,
) -> Result<Notices> {
    use crate::queries::capital_tax::{CapitalTaxPeriod, WithdrawalKind, summary};
    let end = period.end();
    let s = summary(ctx, org, end.last_day())?;
    let mut notes: Notices = Notice::new(
        ClosingNotice::ProfitTaxDiiaCitySpecial,
        if v.combined {
            "Резидент Дія Сіті на особливих умовах (H0105): об'єкт оподаткування — операції, прирівняні до виведення капіталу (додаток ДІЯ); рядок 01 — дохід усього календарного року за правилами бухгалтерського обліку, рядки 02–06 — лише частина року на загальних умовах до переходу (ст. 134 ПКУ)"
        } else {
            "Резидент Дія Сіті на особливих умовах (H0105): об'єкт оподаткування — операції, прирівняні до виведення капіталу (додаток ДІЯ), а не фінансовий результат; рядок 01 — дохід з 1 січня за правилами бухгалтерського обліку, рядки 02–06 (ст. 134 ПКУ) не заповнюються: резидент не визначає об'єкт оподаткування (пп. 137.10.1 ПКУ)"
        },
    )
    .into();
    let part = crate::queries::capital_tax::regime_period_of(ctx, org, end.last_day())?;
    // The return after the loss of the status: the period ends with the quarter of the record
    // (пп. 137.10.8 «б» ПКУ).
    let loss_end = !part.to_year_end() && part.to == end.last_day();
    if loss_end {
        notes.put(Notice::new(
            ClosingFormNotice::LossOfStatusDeadline,
            format!(
                "Річна декларація резидента Дія Сіті на особливих умовах за період {} після втрати статусу (пп. 137.10.8 «б» ПКУ); подання — до {}",
                crate::queries::capital_tax::period_text(part.from, part.to),
                kernel::format_date_ua(s.filing_deadline)
            ),
        ));
    }
    if !part.from_year_start() {
        notes.put(Notice::new(
            ClosingNotice::ProfitTaxDiiaCityRegimeChanged,
            format!(
                "Перший податковий (звітний) період на особливих умовах — з {} (пп. 137.10.3 ПКУ): додаток ДІЯ — операції з цієї дати",
                kernel::format_date_ua(part.from)
            ),
        ));
    }
    if v.combined {
        notes.put(Notice::new(ClosingFormNotice::CombinedYear, format!(
            "Річна декларація поєднує обидві частини року: рядок 01 — дохід усього року, рядки 02–06 — загальні умови {}, рядок 06.3 ДІЯ — особливі умови {}; рядок 17 = 06 + 06.1 КІК + 06.3 ДІЯ (п. 137.5 «в», пп. 137.10.3 ПКУ; тимчасове рішення, правило уточнюється)",
            // saturate: the text of the day before the part of the year
            crate::queries::capital_tax::period_text(end.year_start().first_day(), part.from.pred_opt().unwrap_or(part.from)),
            crate::queries::capital_tax::period_text(part.from, part.to),
        )));
    }
    if period.kind() != TaxPeriodKind::Year && s.period == CapitalTaxPeriod::Year && !loss_end {
        notes.put(Notice::new(
            ClosingDeclarationNotice::QuarterReference,
            "Звітний період податку резидента Дія Сіті на особливих умовах — рік (п. 137.10 ПКУ — перевірити): квартальну декларацію наведено довідково, до ДПС вона не подається",
        ));
    }
    notes.put(Notice::new(
        ClosingNotice::CapitalWithdrawalTaxTotal,
        format!(
            "Податок на виведений капітал з початку року за обліком: {}; сплата — до {} (п. 57.1 ПКУ)",
            money(s.tax),
            kernel::format_date_ua(s.payment_deadline)
        ),
    ));
    if !v.r0061.is_zero() {
        notes.put(Notice::new(
            ClosingFormNotice::CfcLine,
            crate::queries::capital_tax::cfc_appendix_text(Amount::new(v.r0061.decimal())),
        ));
    }
    if let Some(dia) = &v.dia {
        for kind in &dia.unmapped {
            notes.put(Notice::new(
                ClosingFormNotice::DiaKindUnmapped,
                format!(
                    "Операції виду «{}» не мають окремого рядка в додатку ДІЯ: внесіть їх у відповідний рядок у програмі подання звітності (звірте з п. 135.2 ПКУ)",
                    WithdrawalKind::of(kind)?.label()
                ),
            ));
        }
        // If row 2 does not follow the form's formula (п. 60), the return needs a supplement.
        if let Some(text) = crate::regforms::j0100130::proposed_supplement(ctx, org, end, dia)? {
            notes.put(Notice::new(
                ClosingFormNotice::SupplementToConfirm,
                format!(
                    "Рядок 2 додатка ДІЯ не за формулою бланка: декларацію подають з доповненням за п. 46.4 ПКУ (позначка «Наявність доповнення»), текст програми: «{text}»"
                ),
            ));
        }
    }
    // Compares the base the ledger gives with the declared operations for рядок 33
    // (пп. 141.9¹.2.12).
    if let Some(b) = crate::queries::single_tax::payments_base(ctx, org, end.last_day())?
        && !(b.payments.is_zero() && b.declared.is_zero())
    {
        notes.put(Notice::new(
            ClosingNotice::CapitalSingleTaxPaymentsBase,
            b.text(),
        ));
        notes.extend(
            b.warning()
                .map(|w| Notice::new(ClosingNotice::CapitalSingleTaxPaymentsBaseMismatch, w)),
        );
    }
    notes.append(s.notes);
    Ok(notes)
}

/// Builds the declaration for `year` (annual) or for the period from 1 January to the end of
/// `quarter` ([`declaration_period`]).
pub fn profit_tax_declaration(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: i32,
    quarter: Option<u32>,
) -> Result<ProfitTaxDeclaration> {
    declaration_for(ctx, org, declaration_period(year, quarter)?)
}

/// Builds the declaration for a reporting period of the return: the year or a cumulative period
/// from 1 January ([`cumulative_quarter`]).
pub fn declaration_for(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: TaxPeriod,
) -> Result<ProfitTaxDeclaration> {
    let quarter = cumulative_quarter(period)?;
    let year = period.year_of().get();
    let organization = match ctx.catalog_item_opt(org)? {
        Some(i) if i.catalog_type == Organization::CODE => i,
        _ => {
            return Err(Error::not_found(
                "organization",
                org,
                "Організацію не знайдено",
            ));
        }
    };
    if engine::core_catalogs::OrgKind::of(&organization)? == engine::core_catalogs::OrgKind::Fop {
        return Err(Error::business(format!(
            "«{}» — фізична особа — підприємець: декларація з податку на прибуток підприємств не подається (п. 133.1 ПКУ)",
            organization.name
        )));
    }
    let end = period.end();
    // The tax system at the end of the reporting period (the dated tax profile).
    if !ctx
        .tax_profile(org, end.last_day())?
        .tax_system
        .is_general()
    {
        return Err(Error::business(format!(
            "Організація «{}» на спрощеній системі оподаткування: декларація з податку на прибуток не подається",
            organization.name
        )));
    }
    let (c, v) = values_for(ctx, org, end)?;
    let regime = c.regime.clone();
    let mut notes = Notices::default();
    if v.special {
        notes.append(special_notes(ctx, org, period, &v)?);
        if v.combined {
            general_notes(&mut notes, &c, period);
        }
    } else {
        general_notes(&mut notes, &c, period);
        if let Some(text) = crate::queries::capital_tax::regime_year_text(ctx, org, year)? {
            notes.put(Notice::new(
                ClosingNotice::ProfitTaxDiiaCityRegimeChanged,
                text,
            ));
        }
    }
    let decision = differences_decision(ctx, org, end, &c)?;
    notes.extend(
        decision
            .warning
            .map(|w| Notice::new(ClosingFormNotice::DifferencesDecisionMissing, w)),
    );
    let (xml, file_name) = match regforms::service::build(
        ctx,
        &regforms::service::BuildParams {
            org: *org,
            form: J0100130.to_string(),
            period: report_period(period),
            state: DocState::Original,
            doc_id: None,
            params: Default::default(),
        },
    ) {
        Ok(built) => {
            for i in built.assembled.issues.iter().filter(|i| i.is_error()) {
                notes.put(Notice::new(
                    ClosingDeclarationNotice::XmlNotBuilt,
                    format!("XML: {}", i.message),
                ));
            }
            match built.assembled.files.first() {
                Some(f) => (f.xml.clone(), Some(f.file_name.clone())),
                None => (String::new(), None),
            }
        }
        Err(e) => {
            notes.put(Notice::new(
                ClosingDeclarationNotice::XmlNotBuilt,
                format!("XML декларації не сформовано: {e}"),
            ));
            (String::new(), None)
        }
    };
    Ok(ProfitTaxDeclaration {
        org: *org,
        year,
        quarter,
        period_label: period.label_ua(),
        // Cumulative from the start of the part of the year that is under the period's regime.
        from: c.part.from,
        to: end.last_day(),
        lines: declaration_lines(&v, c.rate),
        tax: Amount::new(v.r017.decimal()),
        tax_previous_period: Amount::new(v.r018.decimal()),
        tax_change: Amount::new(v.r019.decimal()),
        loss_carried_forward: quarter.is_none().then_some(c.loss_carried_forward),
        notes,
        differences_decision: decision.text,
        computation: c,
        regime,
        values: v,
        xml,
        file_name,
    })
}

/// Parameters of «Декларація з податку на прибуток»: the organization, the year and the reporting
/// period, which is I квартал, півріччя or 9 місяців (codes 1–3) or the year (4 or blank).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct DeclarationParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Рік", plain)]
    pub year: i64,
    #[field(
        label = "Звітний період",
        meta = period_choice,
        hint = "Порожнє значення — річна декларація"
    )]
    pub quarter: Option<i64>,
}

/// The reporting periods of the return (the cumulative quarters and the year), the codes of
/// [`declaration_period`].
fn period_choice(f: FieldMeta) -> FieldMeta {
    let mut e = FieldMeta::enumeration(
        &f.name,
        &f.label,
        &[
            ("1", "I квартал"),
            ("2", "Півріччя"),
            ("3", "9 місяців"),
            ("4", "Рік"),
        ],
    );
    e.hint = f.hint;
    e
}

/// Reads the parameters of the report `closing.profit_tax_declaration`: organization, year and
/// quarter (`None` for the annual declaration).
pub fn declaration_params(params: &Value) -> Result<(Id, i32, Option<u32>)> {
    let p = DeclarationParams::read(&params_object(params)?)?;
    let org = p.org.id();
    let year = p.year;
    let year = i32::try_from(year).map_err(|_| {
        Error::field(
            DeclarationParams::F.year.name(),
            format!("Рік {year} поза допустимим діапазоном"),
        )
    })?;
    // saturate: if no quarter is requested, it is the annual return (the arm 0 below)
    let quarter = match p.quarter.unwrap_or(0) {
        0 => None,
        q => Some(u32::try_from(q).map_err(|_| {
            Error::field(
                "quarter",
                format!("Квартал {q} не існує: вкажіть 1, 2, 3 або 4"),
            )
        })?),
    };
    Ok((org, year, quarter))
}

/// Report `closing.profit_tax_declaration` {org, year, quarter?}.
pub struct ProfitTaxDeclarationReport;

/// Report columns: form line, label and amount.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct DeclarationRow {
    #[column(label = "Рядок")]
    pub line: String,
    #[column(label = "Показник")]
    pub label: String,
    #[column(label = "Сума")]
    pub amount: Amount,
}

/// The totals of the report (not columns): the object of taxation, the tax and its change.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DeclarationTotals {
    #[field(no_meta)]
    pub taxable_profit: Amount,
    #[field(no_meta)]
    pub tax: Amount,
    #[field(no_meta)]
    pub tax_change: Amount,
}

/// Parameter of the drill-down to «Аналіз рахунку».
#[derive(Serialize)]
struct AccountDrill {
    account: &'static str,
}

impl Report for ProfitTaxDeclarationReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "closing.profit_tax_declaration",
            "Декларація з податку на прибуток (J0100130)",
        )
        .params(DeclarationParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, year, quarter) = declaration_params(params)?;
        let d = profit_tax_declaration(ctx, &org, year, quarter)?;
        let org_name = ctx.catalog_item_of(Organization::CODE, &org)?.name;
        let c = DeclarationRow::F;
        let mut r = ReportResult::new(
            "Податкова декларація з податку на прибуток підприємств (J0100130)",
            format!(
                "{org_name} · {} (наростаючим підсумком з {}) · грн",
                d.period_label,
                kernel::format_date_ua(d.from)
            ),
            DeclarationRow::columns(),
        );
        let is_drill = crate::ports::income_statement::report(ctx, &org, d.from, d.to)?;
        let mut ri_parent: Option<ReportRow> = None;
        for l in &d.lines {
            let mut row = ReportRow::new(l.level)
                .cell(c.line.name(), l.code.as_str())
                .cell(c.label.name(), l.label.as_str())
                .amount(c.amount.name(), l.amount);
            if matches!(l.code.as_str(), "01" | "02") {
                row = row.drill(c.amount.name(), is_drill.clone());
            }
            // The differences of РІ analysed on their accounts: depreciation (13), the reserve for
            // doubtful debts (38), provisions (47).
            let analysed = if l.code.starts_with("РІ 1.") {
                Some(acc::DEPRECIATION.code())
            } else if matches!(l.code.as_str(), "РІ 2.1.2" | "РІ 2.2.2" | "РІ 2.2.3") {
                Some(acc::DOUBTFUL_DEBTS_PROVISION.code())
            } else if matches!(l.code.as_str(), "РІ 2.1.1" | "РІ 2.2.1") {
                Some(acc::PROVISIONS.code())
            } else {
                None
            };
            if let Some(account) = analysed {
                row = row.drill(
                    c.amount.name(),
                    Drill::report(
                        AccountAnalysis::CODE,
                        std_params(
                            &org,
                            d.from,
                            d.to,
                            serde_json::to_value(AccountDrill { account })?,
                        ),
                    ),
                );
            }
            if matches!(
                l.code.as_str(),
                "04" | "06" | "06.1 КІК" | "06.3 ДІЯ" | "17" | "19"
            ) {
                row = row.style(RowStyle::Total);
            }
            if l.level == 1 {
                if let Some(parent) = ri_parent.take() {
                    ri_parent = Some(parent.child(row));
                }
                continue;
            }
            if let Some(parent) = ri_parent.take() {
                r.rows.push(parent);
            }
            if l.code == "03 РІ" || l.code == "06.3 ДІЯ" {
                ri_parent = Some(row);
            } else {
                r.rows.push(row);
            }
        }
        if let Some(parent) = ri_parent.take() {
            r.rows.push(parent);
        }
        if let Some(loss) = d.loss_carried_forward.filter(|l| !l.is_zero()) {
            r.rows.push(
                ReportRow::new(0)
                    .cell(
                        c.label.name(),
                        format!(
                            "Від'ємне значення об'єкта оподаткування, що переноситься на 01.01.{}",
                            d.year + 1
                        ),
                    )
                    .amount(c.amount.name(), loss),
            );
        }
        for n in d.notes.messages() {
            r.rows.push(ReportRow::new(0).cell(c.label.name(), n));
        }
        DeclarationTotals {
            taxable_profit: d.computation.taxable_profit,
            tax: d.tax,
            tax_change: d.tax_change,
        }
        .write(&mut r.totals);
        Ok(r)
    }
}

/// Registers the report and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(ProfitTaxDeclarationReport)
        .print(print::profit_tax_print::ProfitTaxPrint);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_of_periods() {
        let p = |q| declaration_period(2026, q).unwrap();
        assert_eq!(p(Some(1)).label_ua(), "I квартал 2026");
        assert_eq!(p(Some(3)).label_ua(), "9 місяців 2026");
        assert_eq!(p(None).label_ua(), "2026 рік");
        assert_eq!(p(Some(4)), p(None));
        assert_eq!(
            report_period(p(Some(1))),
            ReportPeriod::parse("2026-Q1").unwrap()
        );
        assert_eq!(
            report_period(p(Some(2))),
            ReportPeriod::parse("2026-H1").unwrap()
        );
        assert_eq!(
            report_period(p(None)),
            ReportPeriod::parse("2026-Y").unwrap()
        );
        for q in [None, Some(1), Some(2), Some(3)] {
            assert_eq!(cumulative_quarter(p(q)).unwrap(), q);
        }
        let q2: TaxPeriod = "2026-Q2".parse().unwrap();
        assert!(cumulative_quarter(q2).is_err());
    }

    #[test]
    fn parameters_are_checked() {
        assert!(check_params(2026, Some(4)).is_ok());
        assert!(check_params(2026, Some(5)).is_err());
        assert!(check_params(1999, None).is_err());
    }

    #[test]
    fn lines_follow_the_form() {
        let v = ReturnValues {
            r001: Dec0::from(5_000_000i64),
            r002: Dec0::from(400_000i64),
            r004: Dec0::from(400_000i64),
            r006: Dec0::from(72_000i64),
            r017: Dec0::from(72_000i64),
            r019: Dec0::from(72_000i64),
            ..Default::default()
        };
        let codes: Vec<String> = declaration_lines(&v, Percent::from_int(18))
            .into_iter()
            .map(|l| l.code)
            .collect();
        assert_eq!(codes, ["01", "02", "04", "06", "17", "19"]);
    }
}
