//! Explanations of the payroll taxes and contribution: the bases of PDFO, the military levy and ESV
//! by the kinds of accruals, the social tax benefit, PDFO (also 5 % of a specialist of a Дія Сіті
//! resident), the military levy, ESV by the months of action with the minimum and the maximum base
//! (also the minimum contribution of a Дія Сіті specialist), the net of the month, the withholdings
//! of the separate accrual documents, the civil-law fee by months and the per diem above the norm.
//!
//! The numbers come from the tables `taxes` and `esv` and the totals of `payroll.accrual`
//! ([`crate::payroll::calc::taxes`], [`crate::payroll::calc::esv`]), the withholding fields of the
//! separate accrual documents ([`crate::payroll::documents::interim`]) and the act
//! `payroll.gph_act`. The arithmetic is in [`crate::payroll::domain::rules::taxes`], the splits in
//! [`crate::payroll::domain::rules::split`], the rates in [`crate::payroll::model::rates`].
//!
//! [`register`] declares the rules: the norms (checked against the primary sources; the redaction
//! of ПКУ is that of 01.11.2026, that of Закон № 2464-VI is the date that the rules of the rule
//! book for the same norms use), the operands and the reasons that the traces carry, the
//! parameters, the basis and the cases that prove them.

use crate::payroll::model::norms as payroll_norms;
use engine::Basis;
use engine::explain::{CalcRule, CalcRules, Tone};
use engine::norms::keys;
use engine::prelude::*;
use kernel::trace::Unit;

use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::calc::esv::EsvLine;
use crate::payroll::domain::rules::taxes::reasons as r;

/// The bases of PDFO, the military levy and ESV by the kinds of accruals.
pub const INCOME_BASES: &str = "payroll.income_bases";
/// The social tax benefit (ПСП).
pub const PSP: &str = "payroll.psp";
/// PDFO of the wages.
pub const PDFO: &str = "payroll.pdfo";
/// PDFO 5 % of a specialist of a Дія Сіті resident and the split of the benefit.
pub const PDFO_DIIA_CITY: &str = "payroll.pdfo_diia_city";
/// The military levy.
pub const MILITARY_LEVY: &str = "payroll.military_levy";
/// ESV of a month of action: the minimum and the maximum base, the rate.
pub const ESV: &str = "payroll.esv";
/// The minimum contribution of a Дія Сіті specialist.
pub const ESV_DIIA_CITY: &str = "payroll.esv_diia_city";
/// The net of the month (`toPay` of the table `taxes`).
pub const NET_PAY: &str = "payroll.net_pay";
/// PDFO and the military levy of the vacation pay, the compensation and the first half of the month.
pub const INTERIM_WITHHOLDING: &str = "payroll.interim_withholding";
/// The fee of a civil-law or gig contract: the split by months and ESV.
pub const GPH_FEE: &str = "payroll.gph_fee";
/// The per diem above the norm (funds overspent on a business trip, ПКУ пп. 164.2.11).
pub const PER_DIEM_EXCESS: &str = "payroll.per_diem_excess";

/// Codes of the rules of this area.
pub const CODES: &[&str] = &[
    INCOME_BASES,
    PSP,
    PDFO,
    PDFO_DIIA_CITY,
    MILITARY_LEVY,
    ESV,
    ESV_DIIA_CITY,
    NET_PAY,
    INTERIM_WITHHOLDING,
    GPH_FEE,
    PER_DIEM_EXCESS,
];

/// The short note of an ESV line (the column «Примітка» of the table `esv`): the label of the
/// branch that the line's trace names (`ESV_DIIA_MIN_CONTRIBUTION`, `ESV_MIN_BASE_APPLIED`,
/// `ESV_MAX_BASE_APPLIED`); the full text with the numbers is the reason in the explanation.
pub fn esv_note(l: &EsvLine) -> &'static str {
    match (l.min_applied, l.max_applied) {
        _ if l.diia => crate::payroll::queries::diia::ESV_NOTE,
        (true, _) => "Застосовано мінімальну базу (мінімальна зарплата)",
        (_, true) => "Застосовано максимальну базу ЄСВ",
        _ => "",
    }
}

const SINCE: &str = "0.11.0";
const HELP: &str = "payroll";
const VACATION: &str = "hr.vacation";
const DISMISSAL: &str = "hr.dismissal";
const VACATION_COMPENSATION: &str = "hr.vacation_compensation";
const ADVANCE: &str = crate::payroll::documents::interim::ADVANCE_DOC;
const GPH_ACT: &str = crate::payroll::documents::gph_act::GPH_ACT;

/// ПКУ, redaction 01.11.2026 (№ 4903-IX, 4536-IX).
fn pku(article: &str) -> Basis {
    Basis::verified("ПКУ", article, 2026, 11, 1)
}

/// Закон № 2464-VI: the redaction date that the rules of the rule book for the same norms use
/// (`payroll.esv_rate`, `payroll.esv_base_max`, `payroll.esv_minimum`); the latest redaction read
/// is that of 26.01.2026 (№ 4697-IX).
fn esv_law(article: &str) -> Basis {
    Basis::verified("Закон № 2464-VI", article, 2026, 11, 1)
}

/// КЗпП as amended on 04.11.2026.
fn kzpp(article: &str) -> Basis {
    Basis::verified("КЗпП", article, 2026, 11, 4)
}

/// The military levy: п. 16¹ підрозд. 10 розд. XX ПКУ.
fn levy(point: &str) -> Basis {
    pku(&format!("{point} п. 16¹ підрозд. 10 розд. XX"))
}

/// The reasons why a record does not get the benefit or gets only part of it, the same in the rules
/// of the benefit and of PDFO: one benefit from one employer at one place of the payer's choice
/// (п. 169.1, пп. 169.2.1, 169.2.2 ПКУ).
fn with_psp_refusals(rule: CalcRule) -> CalcRule {
    rule.reason_norm(
        r::PSP_INCOME_OVER_LIMIT,
        Tone::Info,
        "пільгу не застосовано: дохід {income} перевищує граничний {limit}",
        pku("пп. 169.4.1"),
    )
    .reason(
        r::PSP_NO_INCOME,
        Tone::Info,
        "пільгу не застосовано: заробітної плати за місяць немає ({income})",
    )
    .reason_norm(
        r::PSP_NO_APPLICATION,
        Tone::Info,
        "пільгу не застосовано: заяви працівника про застосування пільги за цим місцем немає",
        pku("пп. 169.2.2"),
    )
    .reason_norm(
        r::PSP_OTHER_RECORD,
        Tone::Info,
        "пільгу від цього роботодавця застосовано за іншим записом працівника (основне місце роботи): одна пільга від одного роботодавця",
        pku("п. 169.1, пп. 169.2.1"),
    )
    .reason_norm(
        r::PSP_NOT_WAGE,
        Tone::Info,
        "пільгу не застосовано: дохід — не заробітна плата",
        pku("абз. 2 пп. 169.2.3"),
    )
}

/// The operands and the reasons of the bases ([`crate::payroll::calc::taxes::base_t`]).
fn with_base_terms(rule: CalcRule) -> CalcRule {
    rule.operand("accrued", "Нарахована сума рядка", Unit::Money)
        .operand(
            "exempt",
            "Неоподатковувана частина в межах річного ліміту",
            Unit::Money,
        )
        .operand("one", "Одиниця", Unit::Coef)
        .operand(
            "pdfoRate",
            "Ставка ПДФО (натуральний коефіцієнт)",
            Unit::Rate,
        )
        .operand("zero", "Нуль", Unit::Money)
        .reason(
            r::NATURAL_COEFFICIENT,
            Tone::Info,
            "дохід збільшено на натуральний коефіцієнт К = 100 : (100 − {pdfoRate})",
        )
        .reason(
            r::ANNUAL_EXEMPT,
            Tone::Limit,
            "частина {exempt} у межах річного ліміту нецільової допомоги не оподатковується",
        )
}

/// The operands and the reasons of an ESV line ([`crate::payroll::calc::esv`]).
fn with_esv_terms(rule: CalcRule) -> CalcRule {
    rule.operand("base", "Нараховано цим документом за місяць дії", Unit::Money)
        .operand(
            "interimBase",
            "Нараховано окремими документами місяця (оплата відпустки, перша половина місяця)",
            Unit::Money,
        )
        .operand(
            "prevBase",
            "Нараховано раніше іншими документами за місяць дії",
            Unit::Money,
        )
        .operand("minWage", "Мінімальна заробітна плата", Unit::Money)
        .operand("maxBaseMult", "Максимальна база, мінімальних зарплат", Unit::Coef)
        .operand(
            "otherRecordsBase",
            "База ЄСВ інших записів особи за місяць дії",
            Unit::Money,
        )
        .operand(
            "otherRecordsAccrued",
            "Нараховано за іншими записами особи за місяць дії",
            Unit::Money,
        )
        .operand("rate", "Ставка ЄСВ", Unit::Rate)
        .operand(
            "prevEsv",
            "ЄСВ, нарахований раніше за місяць дії",
            Unit::Money,
        )
        .operand("zero", "Нуль", Unit::Money)
        .reason_norm(
            r::ESV_MIN_BASE_APPLIED,
            Tone::Limit,
            "застосовано мінімальну базу: нараховано {accrued}, менше мінімальної зарплати {minWage} (доплата до мінімуму {minAdd}); основне місце роботи, повний місяць у трудових відносинах",
            esv_law("ст. 8 ч. 5 абз. 2"),
        )
        .reason_norm(
            r::ESV_MAX_BASE_APPLIED,
            Tone::Limit,
            "застосовано максимальну базу {maxBase}: нараховано {accrued}; внесок — у межах максимальної величини",
            esv_law("ст. 7 ч. 3"),
        )
        .reason(
            r::ESV_NO_BASE,
            Tone::Info,
            "нарахувань, що входять до бази ЄСВ, немає ({accrued})",
        )
        .reason_norm(
            r::ESV_MIN_NOT_MAIN_PLACE,
            Tone::Info,
            "мінімальна база не застосовується: не основне місце роботи (нараховано {accrued}, мінімальна зарплата {minWage})",
            esv_law("ст. 8 ч. 5 абз. 3"),
        )
        .reason_norm(
            r::ESV_MIN_INCOMPLETE_MONTH,
            Tone::Info,
            "мінімальна база не застосовується: працівник не весь місяць у трудових відносинах (нараховано {accrued}, мінімальна зарплата {minWage})",
            Basis::verified("Інструкція № 449", "розд. III п. 2 пп. 6", 2026, 1, 30),
        )
        .reason_norm(
            r::ESV_MIN_DISABLED,
            Tone::Info,
            "мінімальна база не застосовується: працююча особа з інвалідністю (нараховано {accrued}, мінімальна зарплата {minWage})",
            Basis::verified("Інструкція № 449", "розд. III п. 2 пп. 6", 2026, 1, 30),
        )
        .reason_norm(
            r::ESV_MIN_NONFIXED_HOURS,
            Tone::Info,
            "мінімальна база не застосовується: договір з нефіксованим робочим часом (нараховано {accrued}, мінімальна зарплата {minWage})",
            esv_law("ст. 8 ч. 5 абз. 4"),
        )
        .reason(
            r::ESV_MIN_EXEMPT,
            Tone::Info,
            "мінімальна база не застосовується: так позначено в картці працівника (нараховано {accrued}, мінімальна зарплата {minWage})",
        )
        .reason(
            r::ESV_MIN_LATER_MONTH,
            Tone::Info,
            "мінімальна база не застосовується в цьому документі: місяць дії пізніший за місяць нарахування (нараховано {accrued}, мінімальна зарплата {minWage})",
        )
        .reason_norm(
            r::ESV_DISABLED_RATE,
            Tone::Info,
            "ставка для працюючої особи з інвалідністю",
            esv_law("ст. 8 ч. 13"),
        )
        .reason(
            r::ESV_IN_PERSON_MINIMUM,
            Tone::Info,
            "мінімальну базу місяця особи рахують із зарплатою і винагородою разом; доплату до мінімуму несе трудовий договір",
        )
}

/// The calculation rules of the payroll taxes.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let accrual = |rule: CalcRule, fields: &[&str]| {
        fields.iter().fold(rule, |rule, f| {
            rule.subject(ACCRUAL_DOC, &format!("field:taxes/*/{f}"))
        })
    };
    let interim = |rule: CalcRule, fields: &[&str]| {
        let mut rule = rule;
        for doc in [ADVANCE, VACATION, DISMISSAL, VACATION_COMPENSATION] {
            for f in fields {
                rule = rule.subject(doc, &format!("field:taxes/*/{f}"));
            }
        }
        rule
    };

    // The bases of PDFO and the military levy.
    let bases = with_base_terms(CalcRule::new(
        INCOME_BASES,
        "Бази ПДФО і військового збору за видами нарахувань",
    ))
    .norm(pku("пп. 164.2.1, 164.2.2, 164.2.11, 164.2.17"))
    .norm(pku("п. 164.5"))
    .norm(pku("п. 164.6"))
    .norm(pku("пп. 165.1.1"))
    .norm_of(pku("пп. 170.7.3"), r::ANNUAL_EXEMPT)
    .norm(levy("пп. 1.2, 1.7"))
    .reason(
        r::MILITARY_LEVY_NO_COEFFICIENT,
        Tone::Info,
        "база військового збору — без натурального коефіцієнта",
    )
    .reads_norm(keys::PDFO_RATE.code())
    .reads_norm(payroll_norms::PSP_INCOME_LIMIT.code())
    .help(HELP, "doc-payroll.accrual")
    .since(SINCE);
    let bases = interim(
        accrual(bases, &["pdfoBase"]),
        &["pdfoBase", "militaryLevyBase"],
    );
    m.contribute::<CalcRules>(bases);

    // the social tax benefit
    m.contribute::<CalcRules>(accrual(
        with_psp_refusals(CalcRule::new(PSP, "Податкова соціальна пільга"))
            .norm(pku("п. 169.1"))
            .norm(pku("пп. 169.1.1–169.1.4"))
            .norm(pku("пп. 169.2.1, 169.2.2"))
            .norm(pku("абз. 2 пп. 169.2.3"))
            .norm(pku("пп. 169.3.1, 169.3.3"))
            .norm(pku("пп. 169.4.1 абз. 1–3"))
            .operand(
                "income",
                "Заробітна плата місяця (цей документ)",
                Unit::Money,
            )
            .operand(
                "otherIncome",
                "Заробітна плата місяця за іншими документами",
                Unit::Money,
            )
            .operand(
                "benefit",
                "Розмір пільги (50 % прожиткового мінімуму)",
                Unit::Money,
            )
            .operand("limit", "Граничний дохід для пільги", Unit::Money)
            .operand("children", "Кількість дітей", Unit::Count)
            .operand("sizeCoef", "Коефіцієнт розміру пільги", Unit::Coef)
            .operand("pdfoBase", "Дохід для ПДФО за місяць", Unit::Money)
            .operand(
                "pspOtherRecords",
                "Пільга, застосована за іншими записами працівника в цьому документі",
                Unit::Money,
            )
            .operand("zero", "Нуль", Unit::Money)
            .reason_norm(
                r::PSP_APPLIED,
                Tone::Info,
                "пільгу застосовано: дохід {income} не перевищує граничний {limit}",
                pku("пп. 169.4.1"),
            )
            .reason_norm(
                r::PSP_EMPLOYER_REMAINDER,
                Tone::Info,
                "залишок пільги від того самого роботодавця після запису основного місця роботи",
                pku("п. 169.1"),
            )
            .reason(
                r::PSP_LIMITED_BY_INCOME,
                Tone::Limit,
                "пільга не більша за дохід для ПДФО {pdfoBase}",
            )
            .reason_norm(
                r::PSP_SIZE,
                Tone::Info,
                "розмір пільги — за підставою з підвищеним розміром (дітей, що дають право: {children})",
                pku("пп. 169.1.2–169.1.4"),
            )
            .reads_norm(payroll_norms::PSP_AMOUNT.code())
            .reads_norm(payroll_norms::PSP_INCOME_LIMIT.code())
            .reads_norm(payroll_norms::PSP_SHARE_RAISED.code())
            .reads_norm(payroll_norms::PSP_SHARE_MAX.code())
            .invariant("payroll.psp_conditions")
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        &["psp"],
    ));

    // PDFO (the reasons of the benefit not applied come with its PDFO)
    let refusals = with_psp_refusals;
    m.contribute::<CalcRules>(accrual(
        refusals(CalcRule::new(
            PDFO,
            "Податок на доходи фізичних осіб із зарплати",
        ))
        .norm(pku("п. 167.1"))
        .norm(pku("п. 164.6"))
        .norm(pku("пп. 168.1.1"))
        .operand(
            "income",
            "Оподатковуваний дохід місяця до пільги (поле «Дохід для ПДФО»)",
            Unit::Money,
        )
        .operand("rate", "Ставка ПДФО", Unit::Rate)
        .operand(
            "otherPdfo",
            "ПДФО, утриманий окремими документами місяця",
            Unit::Money,
        )
        .operand("zero", "Нуль", Unit::Money)
        .reads_norm(keys::PDFO_RATE.code())
        .invariant("payroll.pdfo_rate")
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
        &["pdfo"],
    ));
    m.contribute::<CalcRules>(accrual(
        refusals(CalcRule::new(
            PDFO_DIIA_CITY,
            "ПДФО 5 % спеціаліста резидента Дія Сіті, розподіл пільги",
        ))
        .norm(pku("п. 167.2"))
        .norm(pku("пп. 170.14¹.2"))
        .norm(pku("пп. 170.14¹.3"))
        .norm(pku("п. 167.1"))
        .operand(
            "income",
            "Оподатковуваний дохід місяця до пільги (поле «Дохід для ПДФО»)",
            Unit::Money,
        )
        .operand(
            "preferential",
            "Дохід за ставкою 5 % (зарплата, винагорода за гіг-контрактом)",
            Unit::Money,
        )
        .operand("rate", "Ставка ПДФО", Unit::Rate)
        .operand("diiaRate", "Ставка ПДФО резидента Дія Сіті", Unit::Rate)
        .operand(
            "otherPdfo",
            "ПДФО, утриманий окремими документами місяця",
            Unit::Money,
        )
        .operand("zero", "Нуль", Unit::Money)
        .reads_norm(keys::PDFO_RATE.code())
        .reads_norm(payroll_norms::DIIA_PDFO_RATE.code())
        .invariant("payroll.pdfo_rate")
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
        &["pdfo"],
    ));

    // the military levy
    m.contribute::<CalcRules>(accrual(
        CalcRule::new(MILITARY_LEVY, "Військовий збір із зарплати")
            .norm(levy("пп. 1.2"))
            .norm(levy("пп. 1 пп. 1.3"))
            .norm(levy("пп. 1.4"))
            .norm(levy("пп. 1.7"))
            .norm(Basis::verified(
                "Закон № 4015-IX",
                "розд. II п. 2",
                2024,
                12,
                1,
            ))
            .operand("rate", "Ставка військового збору", Unit::Rate)
            .operand(
                "otherMilitaryLevy",
                "Військовий збір, утриманий окремими документами місяця",
                Unit::Money,
            )
            .reads_norm(keys::MILITARY_LEVY_RATE.code())
            .invariant("payroll.military_levy_rate")
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        &["militaryLevy"],
    ));

    // ESV of a month of action
    m.contribute::<CalcRules>(
        with_esv_terms(CalcRule::new(ESV, "Єдиний соціальний внесок за місяць дії"))
            .norm(esv_law("ст. 8 ч. 5 абз. 1–4"))
            .norm(esv_law("ст. 8 ч. 13"))
            .norm(esv_law("ст. 7 ч. 1 п. 1, ч. 3, ч. 5"))
            // The maximum base: the version of `esv_max_base_mult` that the calculation read names
            // its basis (the operand `maxBaseMult`: 15 МЗП under п. 4 ч. 1 ст. 1; in 2025 and 2026,
            // 20 МЗП under the laws on the State Budget), so the dates of the redactions are data.
            .norm(Basis::verified(
                "Інструкція № 449",
                "розд. III п. 2 пп. 6",
                2026,
                1,
                30,
            ))
            .reads_norm(keys::MIN_WAGE.code())
            .reads_norm(keys::ESV_MAX_BASE_MULT.code())
            // Monetary allowance of servicemen, police officers and persons of the rank-and-file
            // and commanding staff has its own maximum base.
            .reads_norm(payroll_norms::ESV_MAX_BASE_MULT_MILITARY.code())
            .reads_norm(keys::ESV_RATE.code())
            .reads_norm(payroll_norms::ESV_RATE_DISABLED.code())
            .invariant("payroll.esv_rate")
            .invariant("payroll.esv_base_max")
            .invariant("payroll.esv_minimum")
            .subject(ACCRUAL_DOC, "field:esv/*/esv")
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
    );

    // The minimum contribution of a Дія Сіті specialist.
    let diia_esv = |doc: &str, rule: CalcRule| rule.subject(doc, "field:esv/*/esv");
    // The act of one month of action: its header «ЄСВ» is the minimum of that month.
    let gig_header = |rule: CalcRule| rule.subject(GPH_ACT, "field:esv");
    m.contribute::<CalcRules>(gig_header(diia_esv(
        GPH_ACT,
        diia_esv(
            ACCRUAL_DOC,
            CalcRule::new(ESV_DIIA_CITY, "Мінімальний страховий внесок спеціаліста Дія Сіті")
                .norm(esv_law("ст. 8 ч. 14¹ п. 1, 2"))
                .norm(esv_law("ст. 1 ч. 1 п. 5"))
                .operand("minWage", "Мінімальна заробітна плата", Unit::Money)
                .operand("minRate", "Ставка мінімального страхового внеску", Unit::Rate)
                .operand("base", "Нараховано цим документом за місяць дії", Unit::Money)
                .operand(
                    "interimBase",
                    "Нараховано окремими документами місяця",
                    Unit::Money,
                )
                .operand(
                    "prevBase",
                    "Нараховано раніше іншими документами за місяць дії",
                    Unit::Money,
                )
                .operand(
                    "preferential",
                    "Дохід спеціаліста за ставкою 5 % серед нарахованого",
                    Unit::Money,
                )
                .operand(
                    "otherRecordsAccrued",
                    "Інший дохід за іншими записами особи",
                    Unit::Money,
                )
                .operand("maxBaseMult", "Максимальна база, мінімальних зарплат", Unit::Coef)
                .operand(
                    "otherPoolBase",
                    "База ЄСВ іншого договору особи (гіг-контракт чи зарплата)",
                    Unit::Money,
                )
                .operand("rate", "Ставка ЄСВ на інший дохід", Unit::Rate)
                .operand(
                    "otherRecordsEsv",
                    "ЄСВ, нарахований за іншими записами особи",
                    Unit::Money,
                )
                .operand("prevEsv", "ЄСВ, нарахований раніше за місяць дії", Unit::Money)
                .operand("zero", "Нуль", Unit::Money)
                .reason_norm(
                    r::ESV_DIIA_MIN_CONTRIBUTION,
                    Tone::Limit,
                    "резидент Дія Сіті: мінімальний страховий внесок з мінімальної зарплати {minWage} незалежно від доходу за ставкою 5 % ({preferential})",
                    esv_law("ст. 8 ч. 14¹ п. 1, 2"),
                )
                .reads_norm(keys::MIN_WAGE.code())
                .reads_norm(keys::ESV_MAX_BASE_MULT.code())
                .reads_norm(keys::ESV_RATE.code())
                .reads_norm(payroll_norms::ESV_RATE_DISABLED.code())
                .help(HELP, "doc-payroll.accrual")
                .since(SINCE),
        ),
    )));

    // The net of the month.
    m.contribute::<CalcRules>(accrual(
        CalcRule::new(NET_PAY, "До виплати")
            .norm(pku("пп. 168.1.1"))
            .norm(levy("пп. 1.4"))
            .norm(kzpp("ч. 1 ст. 127"))
            .norm(kzpp("ст. 128"))
            .norm(kzpp("ч. 1, 3 ст. 115"))
            .norm(Basis::verified(
                "Закон № 1404-VIII",
                "ч. 1 ст. 70",
                2026,
                10,
                23,
            ))
            .operand("accrued", "Нараховано цим документом", Unit::Money)
            .operand("pdfo", "ПДФО", Unit::Money)
            .operand("militaryLevy", "Військовий збір", Unit::Money)
            .operand(
                "deductions",
                "Утримання (аліменти, виконавчі документи, профвнески)",
                Unit::Money,
            )
            // The debt from a reversal of vacation pay above 20 % (ч. 1 ст. 128 КЗпП).
            .operand(
                "stornoUnwithheld",
                "Борг за відпускні за дні, надані авансом, понад 20 % — не утримано",
                Unit::Money,
            )
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        &["toPay"],
    ));

    // PDFO and the military levy of the separate accrual documents
    m.contribute::<CalcRules>(interim(
        CalcRule::new(
            INTERIM_WITHHOLDING,
            "ПДФО і військовий збір з відпускних, компенсації й зарплати за першу половину місяця",
        )
        .norm(pku("пп. 168.1.1, 168.1.2, 168.1.4, 168.1.5"))
        .norm(levy("пп. 1.4"))
        .norm_of(pku("пп. 169.2.1"), r::INTERIM_NO_PSP)
        .norm_of(pku("абз. 1, 3 пп. 169.4.1"), r::INTERIM_NO_PSP)
        .norm(kzpp("ст. 115 ч. 1, 3"))
        .norm(esv_law("ст. 9 ч. 8 абз. 2"))
        .operand("income", "Дохід для ПДФО", Unit::Money)
        .operand("base", "База військового збору", Unit::Money)
        .operand("preferential", "Дохід за ставкою 5 % (Дія Сіті)", Unit::Money)
        .operand("rate", "Ставка", Unit::Rate)
        .operand("diiaRate", "Ставка ПДФО резидента Дія Сіті", Unit::Rate)
        .operand("zero", "Нуль", Unit::Money)
        .reason(
            r::INTERIM_NO_PSP,
            Tone::Info,
            "пільгу тут не застосовано: її застосовує нарахування зарплати за місяць до доходу всього місяця",
        )
        .reads_norm(keys::PDFO_RATE.code())
        .reads_norm(keys::MILITARY_LEVY_RATE.code())
        .reads_norm(payroll_norms::DIIA_PDFO_RATE.code())
        .help(HELP, "doc-payroll.salary_advance")
        .since(SINCE),
        &["pdfo", "militaryLevy"],
    ));

    // The fee of a civil-law or gig contract: the parts by months and ESV.
    m.contribute::<CalcRules>(
        with_esv_terms(CalcRule::new(
            GPH_FEE,
            "Винагорода за ЦПХ і гіг-контрактом: розподіл за місяцями, ЄСВ",
        ))
        .norm(esv_law("ст. 7 ч. 1 п. 1, ч. 2 абз. 1, ч. 3"))
        .norm(esv_law("ст. 8 ч. 5 абз. 3"))
        .norm(esv_law("ст. 1 ч. 1 п. 12"))
        .operand("fee", "Сума винагороди за актом", Unit::Money)
        .operand("esvMonth", "ЄСВ за місяць дії", Unit::Money)
        .operand("months", "Кількість місяців періоду робіт", Unit::Count)
        .operand("monthShare", "Частка місяця", Unit::Count)
        .operand("breakAmount", "Оплата перерви за рядком акта", Unit::Money)
        .reads_norm(keys::MIN_WAGE.code())
        .reads_norm(keys::ESV_MAX_BASE_MULT.code())
        .reads_norm(keys::ESV_RATE.code())
        .reads_norm(payroll_norms::ESV_RATE_DISABLED.code())
        .subject(GPH_ACT, "field:accruals/*/amount")
        .subject(GPH_ACT, "field:esv/*/esv")
        // The header «ЄСВ»: the sum of the months.
        .subject(GPH_ACT, "field:esv")
        // The header «Оплата перерви»: the sum of the rows of the breaks.
        .subject(GPH_ACT, "field:breakPay")
        .help(HELP, "doc-payroll.gph_act")
        .since(SINCE),
    );

    // The per diem above the norm: the natural coefficient of the PDFO base.
    m.contribute::<CalcRules>(
        CalcRule::new(
            PER_DIEM_EXCESS,
            "Добові понад норму (надміру витрачені кошти на відрядження)",
        )
        .norm(pku("пп. 164.2.11"))
        .norm(pku("пп. 170.9.1 «а»"))
        .norm(pku("п. 164.5 останній абзац"))
        .norm(Basis::verified("Порядок № 841", "п. 3 абз. 3", 2023, 7, 13))
        .norm(levy("пп. 1.2"))
        .norm(Basis::verified(
            "Перелік № 1170",
            "розд. I п. 6",
            2023,
            2,
            24,
        ))
        .norm(Basis::verified(
            "Порядок № 4",
            "додаток 2 (ознака доходу 118)",
            2026,
            7,
            17,
        ))
        .operand("accrued", "Сума перевищення", Unit::Money)
        .operand("exempt", "Неоподатковувана частина", Unit::Money)
        .operand("one", "Одиниця", Unit::Coef)
        .operand(
            "pdfoRate",
            "Ставка ПДФО (натуральний коефіцієнт)",
            Unit::Rate,
        )
        .reason(
            r::NATURAL_COEFFICIENT,
            Tone::Info,
            "дохід збільшено на натуральний коефіцієнт К = 100 : (100 − {pdfoRate})",
        )
        .reason(
            r::ANNUAL_EXEMPT,
            Tone::Limit,
            "частина {exempt} у межах річного ліміту не оподатковується",
        )
        .reads_norm(keys::PDFO_RATE.code())
        // The row of the payroll: the excess of the advance report (the fill, origin `FILL`).
        .subject(ACCRUAL_DOC, "field:accruals/*/amount")
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
    );
}
