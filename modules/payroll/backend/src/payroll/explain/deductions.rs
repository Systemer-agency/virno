//! Explanations of the deductions from wages: the base of the deductions and of the alimony, the
//! alimony as a share or a fixed sum with the guaranteed minimum, the order and limits of the
//! deductions, and the trade union dues.
//!
//! The numbers come from the table `deductions` of `payroll.accrual`
//! ([`crate::payroll::calc::deductions`], the orders `payroll.deduction_order`): `base` is
//! explained by `payroll.deduction_base`, `due` by `payroll.alimony` or `payroll.union_dues`,
//! `withheld` by `payroll.deduction_limits` (with the net as the nested trace `net`). The
//! arithmetic is in [`crate::payroll::domain::rules::deductions`], the limits in force in
//! [`crate::payroll::model::rates::deduction_limits`].
//!
//! [`register`] declares the rules: the norms checked against the primary sources (the redactions:
//! КЗпП of 04.11.2026, Закон № 1404-VIII of 23.10.2026, СК of 05.08.2026, Перелік № 146 of
//! 10.04.2025, Закон № 1045-XIV of 24.12.2023, Закон про Держбюджет-2026 of 24.06.2026), the
//! operands and the reasons of the traces, the parameters, the option of the policy, the basis and
//! the cases.

use engine::Basis;

use crate::payroll::model::norms as keys;
use engine::explain::{CalcRule, CalcRules, Tone};
use engine::prelude::*;
use kernel::trace::Unit;

use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::domain::rules::deductions::deduction_reasons as r;
use crate::payroll::domain::rules::deductions::{WRITS_LIMIT, WritsLimit};

/// The base of the deductions and of the alimony.
pub const DEDUCTION_BASE: &str = "payroll.deduction_base";
/// The alimony: a share, a fixed sum, the guaranteed minimum.
pub const ALIMONY: &str = "payroll.alimony";
/// The order and the limits of the deductions.
pub const DEDUCTION_LIMITS: &str = "payroll.deduction_limits";
/// The trade union dues.
pub const UNION_DUES: &str = "payroll.union_dues";

/// Codes of the rules of this area.
pub const CODES: &[&str] = &[DEDUCTION_BASE, ALIMONY, DEDUCTION_LIMITS, UNION_DUES];

const SINCE: &str = "0.11.0";
// The separate payments that withhold under the writs (the personnel documents, by code, as the tax
// rules name them).
const VACATION: &str = "hr.vacation";
const DISMISSAL: &str = "hr.dismissal";
const VACATION_COMPENSATION: &str = "hr.vacation_compensation";
// The salary for the first half of the month withholds under the writs too.
const ADVANCE: &str = crate::payroll::documents::interim::ADVANCE_DOC;
const HELP: &str = "payroll";

/// КЗпП as amended on 04.11.2026.
fn kzpp(article: &str) -> Basis {
    Basis::verified("КЗпП", article, 2026, 11, 4)
}

/// Закон № 1404-VIII «Про виконавче провадження», redaction 23.10.2026.
fn writs_law(article: &str) -> Basis {
    Basis::verified("Закон № 1404-VIII", article, 2026, 10, 23)
}

/// Сімейний кодекс, redaction 05.08.2026.
fn family_code(article: &str) -> Basis {
    Basis::verified("СК", article, 2026, 8, 5)
}

/// The note of the trade union dues of a line (the column «Примітка» of `deductions`).
pub fn union_dues_note(percent: Decimal, accrued: Amount) -> String {
    format!(
        "{} % від нарахованої заробітної плати {}",
        percent.normalize(),
        kernel::format_amount_ua(accrued)
    )
}

/// The note for alimony set as a share of the base.
pub fn alimony_share_note(share: &str, base: Amount) -> String {
    format!(
        "{share} × {} (заробіток після податків за Переліком № 146)",
        kernel::format_amount_ua(base)
    )
}

/// The note of alimony raised to the guaranteed minimum (reason `ALIMONY_MIN_GUARANTEED`).
pub fn alimony_minimum_note(note: &str, minimum: Amount) -> String {
    format!(
        "{note}; не менше мінімального гарантованого розміру {} (ст. 182 СК)",
        kernel::format_amount_ua(minimum)
    )
}

/// The note for a claim cut by a limit: the reason text of the limit that cut it, then what is
/// carried over. The reason (`DEDUCTION_LIMIT_*`,
/// [`crate::payroll::domain::rules::DeductionResult`] `limited_by`) and the template are the same
/// as on the explanation card (so the note does not name the 70 % ceiling when the writ's 20 % cut
/// the claim). Without a reason (a non-positive net), the note names the employee's ceiling.
pub fn cut_note(
    app: &App,
    reason: Option<&kernel::trace::Reason>,
    ceiling_rate: Decimal,
    net: Amount,
    carried: Amount,
) -> String {
    let carried = kernel::format_amount_ua(carried);
    match reason {
        Some(r) => format!(
            "{}; {carried} переходить на наступний місяць",
            engine::explain::text::reason_text(r, app.calc_rule(DEDUCTION_LIMITS))
        ),
        None => format!(
            "обмежено межею утримань ({} % від суми після податків {}, ст. 128 КЗпП, ст. 70 Закону № 1404-VIII); {carried} переходить на наступний місяць",
            (ceiling_rate * Decimal::from(100)).normalize(),
            kernel::format_amount_ua(net),
        ),
    }
}

/// The note for a monthly payroll line when the separate payments of the month already withheld
/// under its order (reason `DEDUCTION_INTERIM_WITHHELD`).
pub fn interim_withheld_note(interim: Amount, rest: Amount) -> String {
    format!(
        "з суми за місяць {} утримано при окремих виплатах місяця (зарплата за першу половину місяця, оплата відпустки тощо), відомість утримує решту {} (ст. 69 ч. 1 Закону № 1404-VIII)",
        kernel::format_amount_ua(interim),
        kernel::format_amount_ua(rest)
    )
}

/// The note of a line of alimony whose order has withheld above the amount due (this month or
/// before): the program sets it off neither against the current alimony nor against the arrears,
/// the executor may (ЦК ст. 602 ч. 1 п. 2, ст. 1215; Закон № 1404-VIII ст. 71 ч. 4).
pub fn alimony_overpaid_note(over: Amount) -> String {
    format!(
        "за документом утримано аліментів понад належне {}: вони не повертаються (ст. 1215 ЦК), і програма сама не зараховує їх ні в поточні аліменти, ні в заборгованість (ст. 602 ЦК); врахувати їх може виконавець — подайте звіт про відрахування й попросіть розрахунок заборгованості (ст. 71 ч. 4 Закону № 1404-VIII), а суму розрахунку внесіть у документ «Утримання з працівника»",
        kernel::format_amount_ua(over)
    )
}

/// The note of a line of a separate payment that withholds a sum as the rest of the
/// month after the payments of the month before it.
pub fn interim_rest_note(before: Amount, rest: Amount) -> String {
    format!(
        "з суми за місяць {} утримано раніше в цьому місяці, ця виплата утримує решту {} (ст. 69 ч. 1 Закону № 1404-VIII)",
        kernel::format_amount_ua(before),
        kernel::format_amount_ua(rest)
    )
}

/// The note of a line of a separate payment cut by the limits of that payment: the
/// monthly payroll computes the month's amount and withholds the rest.
pub fn interim_cut_note(rest: Amount) -> String {
    format!(
        "межа утримань цієї виплати (ст. 70 ч. 3 Закону № 1404-VIII, ст. 128 КЗпП) — {} не утримано, їх врахує розрахунок зарплати за місяць",
        kernel::format_amount_ua(rest)
    )
}

/// The note for a writ whose queue shared a limit ([`WRITS_LIMIT`], reason
/// `DEDUCTION_SHARED_LIMIT`): the limit, the number of documents and the amount carried over.
pub fn shared_note(pool: Amount, documents: usize, carried: Amount) -> String {
    let (pool, carried) = (
        kernel::format_amount_ua(pool),
        kernel::format_amount_ua(carried),
    );
    match WRITS_LIMIT {
        WritsLimit::EachWrit => format!(
            "загальна межа утримань {pool} ділиться між {documents} виконавчими документами пропорційно сумам за ними, кожна — не більше 20 % (ст. 128 КЗпП, ст. 70 Закону № 1404-VIII; тимчасове рішення, правило уточнюється); {carried} переходить на наступний місяць"
        ),
        WritsLimit::SharedInProportion => format!(
            "спільна межа утримань {pool} на {documents} виконавчі документи черги — частка пропорційно вимозі (ст. 128 КЗпП, ст. 70 Закону № 1404-VIII; тимчасове рішення, правило уточнюється); {carried} переходить на наступний місяць"
        ),
        WritsLimit::SharedInOrder => format!(
            "спільна межа утримань {pool} на {documents} виконавчі документи черги — у порядку надходження документів (ст. 128 КЗпП, ст. 70 Закону № 1404-VIII; тимчасове рішення, правило уточнюється); {carried} переходить на наступний місяць"
        ),
    }
}

/// The texts of the rule `payroll.deduction_limits` that depend on [`WRITS_LIMIT`]:
/// the operands `generalLimit`, `damageLimit`, the reasons `DEDUCTION_LIMIT_WRIT`,
/// `DEDUCTION_LIMIT_DAMAGE`, `DEDUCTION_SHARED_LIMIT` and the norm of the last one.
struct WritTexts {
    general_limit: &'static str,
    damage_limit: &'static str,
    limit_writ: &'static str,
    limit_damage: &'static str,
    shared: &'static str,
    shared_norm: &'static str,
}

fn writ_texts() -> WritTexts {
    match WRITS_LIMIT {
        WritsLimit::EachWrit => WritTexts {
            general_limit: "Межа за іншим виконавчим документом і за наказами роботодавця",
            damage_limit: "Межа за документом про відшкодування шкоди здоров'ю",
            limit_writ: "обмежено межею {limit} за іншим виконавчим документом: {cap} від суми після податків {net}",
            limit_damage: "обмежено межею {limit} за документом про відшкодування шкоди здоров'ю: {cap} від суми після податків {net}",
            shared: "загальна межа {pool} ділиться між {documents} виконавчими документами однієї черги (за ними разом {claims}, кожен — у межах своїх 20 %): частка документа пропорційна сумі за ним {claim}, копійка округлення — найбільшій сумі; тимчасове рішення, правило уточнюється",
            shared_norm: "ч. 3 ст. 70",
        },
        WritsLimit::SharedInProportion => WritTexts {
            general_limit: "Межа за іншими виконавчими документами разом і за наказами роботодавця",
            damage_limit: "Межа за документами про відшкодування шкоди здоров'ю разом",
            limit_writ: "обмежено межею {limit} за іншими виконавчими документами разом: {cap} від суми після податків {net}",
            limit_damage: "обмежено межею {limit} за документами про відшкодування шкоди здоров'ю разом: {cap} від суми після податків {net}",
            shared: "межа {pool} спільна на {documents} виконавчі документи однієї черги (належить разом {claims}): частка документа пропорційна його вимозі {claim}, копійка округлення — найбільшій вимозі; тимчасове рішення, правило уточнюється",
            shared_norm: "абз. 3 ч. 2 ст. 70",
        },
        WritsLimit::SharedInOrder => WritTexts {
            general_limit: "Межа за іншими виконавчими документами разом і за наказами роботодавця",
            damage_limit: "Межа за документами про відшкодування шкоди здоров'ю разом",
            limit_writ: "обмежено межею {limit} за іншими виконавчими документами разом: {cap} від суми після податків {net}",
            limit_damage: "обмежено межею {limit} за документами про відшкодування шкоди здоров'ю разом: {cap} від суми після податків {net}",
            shared: "межа {pool} спільна на {documents} виконавчі документи однієї черги (належить разом {claims}): документи задовольняються в порядку надходження, за цим документом належить {claim}; тимчасове рішення, правило уточнюється",
            shared_norm: "абз. 3 ч. 2 ст. 70",
        },
    }
}

/// The operands of the net ([`crate::payroll::domain::rules::net_t`]).
fn with_net_terms(rule: CalcRule) -> CalcRule {
    rule.operand("accrued", "Нараховано цим документом", Unit::Money)
        .operand(
            "otherAccrued",
            "Нараховано окремими документами місяця",
            Unit::Money,
        )
        .operand("pdfo", "ПДФО", Unit::Money)
        .operand(
            "otherPdfo",
            "ПДФО, утриманий окремими документами місяця",
            Unit::Money,
        )
        .operand("militaryLevy", "Військовий збір", Unit::Money)
        .operand(
            "otherMilitaryLevy",
            "Військовий збір, утриманий окремими документами місяця",
            Unit::Money,
        )
        .operand("zero", "Нуль", Unit::Money)
        // The separate payments of the month are left out of the payroll's limit base.
        .operand(
            "separateAccrued",
            "Нараховано окремою виплатою місяця (зарплата за першу половину місяця, оплата відпустки, звільнення, компенсація відпустки)",
            Unit::Money,
        )
        .operand(
            "separatePdfo",
            "ПДФО, утриманий з окремої виплати місяця",
            Unit::Money,
        )
        .operand(
            "separateMilitaryLevy",
            "Військовий збір, утриманий з окремої виплати місяця",
            Unit::Money,
        )
        // The wages of the month paid before the payroll without an accrual (an advance).
        .operand(
            "paidAhead",
            "Виплачено за місяць до цього розрахунку (рядок виплати зарплати)",
            Unit::Money,
        )
        .operand(
            "separateToPay",
            "До виплати за окремою виплатою місяця",
            Unit::Money,
        )
}

/// The calculation rules of the deductions.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The monthly payroll and the separate payments that withhold under the writs.
    let field = |rule: CalcRule, f: &str| {
        [
            ACCRUAL_DOC,
            ADVANCE,
            VACATION,
            DISMISSAL,
            VACATION_COMPENSATION,
        ]
        .into_iter()
        .fold(rule, |rule, doc| {
            rule.subject(doc, &format!("field:deductions/*/{f}"))
        })
    };

    // The base of the deductions and of the alimony.
    m.contribute::<CalcRules>(field(
        with_net_terms(CalcRule::new(
            DEDUCTION_BASE,
            "База утримань і база аліментів: заробіток після податків",
        ))
        .norm(writs_law("ч. 1 ст. 70"))
        // The earnings for the time from the date «Утримувати з»: alimony from the day of the
        // claim.
        .norm(family_code("ст. 191 ч. 1"))
        .norm(Basis::verified(
            "Перелік № 146",
            "п. 1, п. 12 пп. 1, 2, 4",
            2025,
            4,
            10,
        ))
        .operand(
            "alimonyBase",
            "Доходи місяця, з яких утримуються аліменти (Перелік № 146)",
            Unit::Money,
        )
        .operand("pdfoBase", "Оподатковуваний дохід місяця", Unit::Money)
        // The earnings for the time from the date «Утримувати з» of the document.
        .operand(
            "alimonyBaseFrom",
            "Доходи, з яких утримуються аліменти, за час з дати «Утримувати з» (Перелік № 146)",
            Unit::Money,
        )
        .operand(
            "accruedFrom",
            "Нараховано за час з дати «Утримувати з»",
            Unit::Money,
        )
        // The reason has no separate norm (the book lists those by their codes): СК ст. 191 ч. 1 is
        // a norm of the rule.
        .reason(
            r::DEDUCTION_BASE_FROM_START,
            Tone::Info,
            "утримання часткою чи відсотком — із заробітку за час з {from} (дата «Утримувати з» документа): оклад — за днями, відпрацьованими з цієї дати, нарахування за період — за його днями з цієї дати, разові нарахування — за датою нарахування; податки — у частці цього заробітку",
        )
        .reason_norm(
            r::ALIMONY_BASE_SHARE_OF_TAXES,
            Tone::Info,
            "податки віднято в частці доходів бази аліментів в оподатковуваному доході",
            Basis::verified("Перелік № 146", "п. 1", 2025, 4, 10),
        )
        // The norms of the reasons are ч. 3 ст. 70 of the rule `payroll.deduction_limits`, not
        // separate ones: the book lists the reasons with separate norms by their codes.
        .reason(
            r::DEDUCTION_PAID_AHEAD,
            Tone::Info,
            "зарплату за місяць частково виплачено раніше без окремого нарахування (аванс): цей розрахунок її вже не виплачує",
        )
        .reason(
            r::DEDUCTION_BASE_OF_PAYMENT,
            Tone::Info,
            "межа утримань — від заробітної плати, що належить до виплати цим розрахунком (ст. 70 ч. 3 Закону № 1404-VIII): заробіток місяця після податків мінус зарплата за першу половину місяця й окремі виплати місяця після податків (з них утримано окремо)",
        )
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
        "base",
    ));

    // the alimony
    m.contribute::<CalcRules>(field(
        CalcRule::new(
            ALIMONY,
            "Аліменти: частка заробітку, тверда сума, мінімальний гарантований розмір",
        )
        // The share set by the court (ч. 1) and one share for several children (ч. 2); a court
        // order sets the shares 1/4, 1/3, 1/2 (ч. 5).
        .norm(family_code("ст. 183 ч. 1–2"))
        .norm(family_code("ст. 183 ч. 5"))
        .norm(family_code("ст. 184"))
        .norm(Basis::verified(
            "Закон про Держбюджет-2026 № 4695-IX",
            "ст. 7",
            2026,
            6,
            24,
        ))
        // The share is a common fraction: the base × the numerator ÷ the denominator.
        .operand(
            "shareNumerator",
            "Частка заробітку за рішенням суду, чисельник дробу",
            Unit::Coef,
        )
        .operand(
            "shareDenominator",
            "Частка заробітку за рішенням суду, знаменник дробу",
            Unit::Coef,
        )
        .operand(
            "percent",
            "Розмір аліментів за документом, відсоток заробітку",
            Unit::Percent,
        )
        .operand("hundred", "Сто", Unit::Coef)
        .operand(
            "childSubsistenceMin",
            "Прожитковий мінімум для дитини відповідного віку",
            Unit::Money,
        )
        .operand(
            "minShare",
            "Мінімальний гарантований розмір, частка прожиткового мінімуму",
            Unit::Rate,
        )
        .operand("amount", "Тверда сума на місяць за документом", Unit::Money)
        // A month the order is in force only part of.
        .operand(
            "daysInForce",
            "Календарні дні місяця, у які діє документ утримання",
            Unit::Days,
        )
        .operand("monthDays", "Календарні дні місяця", Unit::Days)
        .operand("zero", "Нуль", Unit::Money)
        .reason_norm(
            r::ALIMONY_MIN_GUARANTEED,
            Tone::Limit,
            "частка {share} менша за мінімальний гарантований розмір {minimum}: утримується мінімум",
            family_code("ст. 182 ч. 2 абз. 2"),
        )
        .reason_norm(
            r::ALIMONY_ABOVE_MINIMUM,
            Tone::Info,
            "частка {share} не менша за мінімальний гарантований розмір {minimum}",
            family_code("ст. 182 ч. 2 абз. 2"),
        )
        // No norm says how to count a part of a month, so the reason has no separate norm (СК
        // ст. 191 ч. 1 is a norm of the rule).
        .reason(
            r::ALIMONY_PART_MONTH,
            Tone::Info,
            "документ утримання діє {daysInForce} з {monthDays} календарних днів місяця: тверда сума й мінімальний гарантований розмір — пропорційно цим дням (аліменти присуджуються від дня пред'явлення позову, СК ст. 191 ч. 1); тимчасове рішення, правило уточнюється",
        )
        .reason_norm(
            r::ALIMONY_FIXED_SUM,
            Tone::Info,
            "аліменти у твердій грошовій сумі за рішенням суду",
            family_code("ст. 184"),
        )
        // The trace table of the guaranteed minimum (`calc::deductions::alimony_minimum_t`).
        .table(
            "children",
            "Діти: гарантований мінімум аліментів",
            &[
                ("birthDate", "Дата народження"),
                ("age", "Вік, повних років"),
                ("subsistenceMin", "Прожитковий мінімум для дитини відповідного віку"),
                ("minimum", "Мінімум на дитину"),
            ],
        )
        .reads_norm(keys::SUBSISTENCE_MIN_CHILD_0_6.code())
        .reads_norm(keys::SUBSISTENCE_MIN_CHILD_6_18.code())
        .reads_norm(keys::ALIMONY_MIN_SHARE_OF_PM.code())
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
        "due",
    ));

    // The order and the limits.
    let wt = writ_texts();
    m.contribute::<CalcRules>(field(
        CalcRule::new(DEDUCTION_LIMITS, "Черговість і межі утримань із заробітної плати")
            .norm(kzpp("ч. 1–2 ст. 127"))
            .norm(kzpp("ч. 1–3 ст. 128"))
            .norm(writs_law("ч. 1–3 ст. 70"))
            // The deductions at each payment, transferred in its term.
            .norm(writs_law("ч. 1 ст. 69"))
            // The alimony not withheld is arrears; the executor calculates them.
            .norm(writs_law("ч. 3, 4, 6 ст. 71"))
            .operand("due", "Належить за місяць", Unit::Money)
            .operand(
                "carried",
                "Не утримано в попередні місяці (переходить на цей)",
                Unit::Money,
            )
            .operand("debtTotal", "Загальна сума боргу за документом", Unit::Money)
            .operand(
                "withheldBefore",
                "Утримано за документом у попередні місяці",
                Unit::Money,
            )
            .operand(
                "dueBefore",
                "Належало за документом у попередні місяці",
                Unit::Money,
            )
            .operand(
                "executorDebt",
                "Заборгованість зі сплати аліментів за розрахунком виконавця",
                Unit::Money,
            )
            .operand("amount", "Сума на місяць за документом", Unit::Money)
            .operand("percent", "Відсоток за документом", Unit::Percent)
            .operand("hundred", "Сто (приріст і відсоток — у відсотках)", Unit::Coef)
            .operand(
                "otherClaim",
                "Належить за іншим виконавчим документом тієї самої черги",
                Unit::Money,
            )
            .operand("generalLimit", wt.general_limit, Unit::Rate)
            .operand("writsLimit", "Межа всіх стягнень разом", Unit::Rate)
            .operand("damageLimit", wt.damage_limit, Unit::Rate)
            .operand(
                "alimonyLimit",
                "Межа всіх утримань разом з аліментами на дітей",
                Unit::Rate,
            )
            .operand(
                "usedBefore",
                "Утримано раніше за чергою в цьому місяці",
                Unit::Money,
            )
            .operand(
                "withheld",
                "Утримано за документом утримання з цієї виплати",
                Unit::Money,
            )
            .operand(
                "interimWithheld",
                "Утримано за документом раніше в цьому місяці: зарплатою за першу половину місяця, оплатою відпустки тощо",
                Unit::Money,
            )
            .operand(
                "usedByWrits",
                "Утримано раніше за виконавчими документами й наказами в цьому місяці",
                Unit::Money,
            )

            .operand("zero", "Нуль", Unit::Money)
            .reason_norm(
                r::DEDUCTION_LIMIT_WRIT,
                Tone::Limit,
                wt.limit_writ,
                writs_law("абз. 3 ч. 2 ст. 70"),
            )
            .reason_norm(
                r::DEDUCTION_LIMIT_DAMAGE,
                Tone::Limit,
                wt.limit_damage,
                writs_law("абз. 2 ч. 2 ст. 70"),
            )
            .reason_norm(
                r::DEDUCTION_LIMIT_ORDERS,
                Tone::Limit,
                "обмежено залишком межі {limit} усіх відрахувань: {cap} від суми після податків {net}, з них раніше утримано за виконавчими документами й наказами {used}",
                kzpp("ч. 1 ст. 128"),
            )
            .reason_norm(
                r::DEDUCTION_LIMIT_WRITS_TOTAL,
                Tone::Limit,
                "обмежено межею {limit} всіх стягнень разом: {cap} від суми після податків {net}, з них раніше утримано {used}",
                writs_law("ч. 3 ст. 70"),
            )
            .reason_norm(
                r::DEDUCTION_LIMIT_ALIMONY,
                Tone::Limit,
                "обмежено межею {limit} всіх утримань з аліментами на дітей: {cap} від суми після податків {net}, з них раніше утримано {used}",
                kzpp("ч. 3 ст. 128"),
            )
            .reason_norm(
                r::DEDUCTION_SHARED_LIMIT,
                Tone::Limit,
                wt.shared,
                writs_law(wt.shared_norm),
            )
            .reason_norm(
                r::DEDUCTION_VOLUNTARY,
                Tone::Info,
                "добровільне утримання за заявою працівника: межі не застосовуються",
                // The trade union dues by the written application of the member.
                Basis::verified("Закон № 1045-XIV", "ч. 3 ст. 42", 2023, 12, 24),
            )
            .reason(
                r::DEDUCTION_CARRIED,
                Tone::Limit,
                "належало {claim}, {carried} переходить на наступний місяць",
            )
            // The norm of the reason is the norm of the rule (ч. 1 ст. 69), not a separate one: the
            // book lists the reasons with separate norms by their codes.
            .reason(
                r::DEDUCTION_INTERIM_WITHHELD,
                Tone::Info,
                "з суми за місяць {interimWithheld} утримано раніше в цьому місяці (ст. 69 ч. 1 Закону № 1404-VIII): ця виплата утримує решту",
            )
            .reason(
                r::DEDUCTION_DEBT_REMAINDER,
                Tone::Info,
                "утримується залишок боргу: {debtTotal} − {withheldBefore} утримано раніше",
            )
            .reason_norm(
                r::DEDUCTION_DAMAGE_NOTICE,
                Tone::Limit,
                "розпорядження про покриття шкоди звертається до виконання не раніше семи днів з дня повідомлення працівника: цього місяця не утримується",
                Basis::verified("КЗпП", "ч. 2 ст. 136", 2026, 11, 22),
            )
            .reads_norm(keys::DAMAGE_NOTICE_DAYS.code())
            .reads_norm(keys::DEDUCTION_LIMIT_GENERAL.code())
            .reads_norm(keys::DEDUCTION_LIMIT_WRITS_TOTAL.code())
            .reads_norm(keys::DEDUCTION_LIMIT_ALIMONY.code())
            .reads_norm(crate::payroll::calc::deductions::DAMAGE_LIMIT)
            .invariant(crate::payroll::registers::payroll_deductions::DEDUCTION_LIMITS)
            // The amount due on a debt set as a share or a per cent of the income: that share or
            // per cent of the base, but not more than what is left of the debt.
            .subject(ACCRUAL_DOC, "field:deductions/*/due")
            .subject(ADVANCE, "field:deductions/*/due")
            .subject(VACATION, "field:deductions/*/due")
            .subject(DISMISSAL, "field:deductions/*/due")
            .subject(VACATION_COMPENSATION, "field:deductions/*/due")
            // What the separate payments withheld, both in the payroll and in their own
            // withholdings.
            .subject(ACCRUAL_DOC, "field:deductions/*/interimWithheld")
            // The shortfall of earlier months carried over to this month.
            .subject(ACCRUAL_DOC, "field:deductions/*/carried")
            .subject(ADVANCE, "field:taxes/*/deductions")
            .subject(VACATION, "field:taxes/*/deductions")
            .subject(DISMISSAL, "field:taxes/*/deductions")
            .subject(VACATION_COMPENSATION, "field:taxes/*/deductions")
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        "withheld",
    ));

    // the trade union dues
    m.contribute::<CalcRules>(field(
        CalcRule::new(UNION_DUES, "Профспілкові внески")
            .norm(Basis::verified("Закон № 1045-XIV", "ч. 3 ст. 42", 2023, 12, 24))
            .norm(kzpp("ч. 1 ст. 127"))
            .operand("percent", "Відсоток внесків", Unit::Percent)
            .operand("hundred", "Сто (приріст і відсоток — у відсотках)", Unit::Coef)
            .reason(
                r::UNION_DUES_BY_POLICY,
                Tone::Info,
                "відсоток — з облікової політики (у заяві не вказано); розмір установлює колективний договір чи окрема угода",
            )
            .policy("payroll", "unionDuesPercent")
            // The size of the dues is not set by the law: 1 % by default is the program's choice.
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        "due",
    ));
}
