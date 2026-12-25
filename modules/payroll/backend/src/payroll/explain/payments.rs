//! Explanations of the payments: what is due for the month in the payment sheet, and the PDFO and
//! the military levy of a civil-law fee withheld by its act (on the date of the act, ПКУ
//! пп. 168.1.1, 168.1.5).
//!
//! The numbers come from the rows of `payroll.salary_payment` that «Заповнити» and «на підставі»
//! fill ([`crate::payroll::documents::salary_payment`], its module `due`; explained on saving by
//! `DocumentType::explain_filled`, origin `FILL`) and from the withholding fields of the act
//! `payroll.gph_act` ([`crate::payroll::documents::gph_act`], origin `RECALC`). The arithmetic of
//! the taxes is in [`crate::payroll::domain::rules::taxes`]; the net of an accrual document that a
//! payment pays is the nested trace of [`crate::payroll::explain::taxes::NET_PAY`].
//!
//! [`register`] declares the rules: the norms (checked against the primary sources; redactions: ПКУ
//! of 01.11.2026, КЗпП of 04.11.2026), the operands and the reasons that the traces carry, the
//! parameters and the cases that prove them.

use engine::Basis;

use crate::payroll::model::norms as payroll_norms;
use engine::explain::{CalcRule, CalcRules, Tone};
use engine::norms::keys;
use engine::prelude::*;
use kernel::trace::Unit;

/// What is due to pay for the month in the payment sheet.
pub const PAYMENT_DUE: &str = "payroll.payment_due";
/// PDFO and the military levy of a civil-law fee withheld by its act.
pub const GPH_WITHHOLDING: &str = "payroll.gph_withholding";

/// The total of a payment sheet: the sum of the column «Сума» of its rows (`total:total`), the
/// sample of an explained total of a document.
pub const PAYMENT_TOTAL: &str = "payroll.payment_total";

/// Codes of the rules of this area.
pub const CODES: &[&str] = &[PAYMENT_DUE, GPH_WITHHOLDING, PAYMENT_TOTAL];

/// Reason codes of the traces of the area.
pub mod reasons {
    /// Other posted payments (for the month, of the act) already paid a part.
    pub const PAYMENT_PAID_BEFORE: &str = "PAYMENT_PAID_BEFORE";
    /// On the settlement account, the organization owes the employee less than what is left for the
    /// month: a part was paid by a document without a month, or the employee owes for other months.
    /// This is a warning; the amount is not cut (a debt is withheld only by an order, ст. 127, 128
    /// КЗпП).
    pub const PAYMENT_BALANCE_SHORT: &str = "PAYMENT_BALANCE_SHORT";
    /// Nothing is left to pay: «Заповнити» leaves the row out.
    pub const PAYMENT_NOTHING_DUE: &str = "PAYMENT_NOTHING_DUE";
    /// The act offsets the advance paid to the performer before it.
    pub const PAYMENT_ADVANCE_OFFSET: &str = "PAYMENT_ADVANCE_OFFSET";
    /// A month before the start of accounting: the wages to pay are the opening balance.
    pub const PAYMENT_OPENING_BALANCE: &str = "PAYMENT_OPENING_BALANCE";
    /// No social tax benefit for a fee: it is not wages (абз. 2 пп. 169.2.3 ПКУ).
    pub const GPH_NO_PSP: &str = "GPH_NO_PSP";
    /// The gig fee of a specialist of a Дія Сіті resident: 5 % (п. 167.2, пп. 170.14¹.2 ПКУ).
    pub const GPH_DIIA_RATE: &str = "GPH_DIIA_RATE";
    /// An advance paid before the act already withheld a part of the tax (пп. 168.1.2
    /// ПКУ): the act withholds only the rest.
    pub const GPH_ADVANCE: &str = "GPH_ADVANCE";
    /// The pay for the annual break of a gig specialist is not a fee for the works: the general
    /// rate.
    pub const GIG_BREAK_RATE: &str = "GIG_BREAK_RATE";
}

use reasons as r;

const SINCE: &str = "0.11.0";
const HELP: &str = "payroll";
const PAYMENT_DOC: &str = crate::payroll::documents::salary_payment::PAYMENT_DOC;
const GPH_ACT: &str = crate::payroll::documents::gph_act::GPH_ACT;

/// ПКУ, redaction 01.11.2026 (№ 4903-IX, 4536-IX).
fn pku(article: &str) -> Basis {
    Basis::verified("ПКУ", article, 2026, 11, 1)
}

/// КЗпП as amended on 04.11.2026.
fn kzpp(article: &str) -> Basis {
    Basis::verified("КЗпП", article, 2026, 11, 4)
}

/// The military levy: п. 16¹ підрозд. 10 розд. XX ПКУ.
fn levy(point: &str) -> Basis {
    pku(&format!("{point} п. 16¹ підрозд. 10 розд. XX"))
}

/// The calculation rules of the payments.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The total of the payment sheet: the sum of its rows (a total of the document, `total:total`;
    // the recalculation of `payroll.salary_payment`).
    m.contribute::<CalcRules>(
        CalcRule::new(PAYMENT_TOTAL, "Разом до виплати у виплаті зарплати")
            // Under ст. 115 ч. 1, the rows pay the wages for the period.
            .norm(kzpp("ст. 115 ч. 1"))
            .operand("total", "Разом до виплати", Unit::Money)
            .table(
                "payments",
                "Рядки виплати",
                &[("row", "Рядок"), ("amount", "Сума")],
            )
            .subject(PAYMENT_DOC, "total:total")
            .help(HELP, "doc-payroll.salary_payment")
            .since(SINCE),
    );

    // What is due to pay: the net of the month (or of an act) less what was paid.
    m.contribute::<CalcRules>(
        CalcRule::new(PAYMENT_DUE, "До виплати за місяць у виплаті зарплати")
            // Under ст. 115 ч. 1, these are the wages for the period; ч. 2 (the eve of a day off)
            // and ст. 116 (the dismissal) are not about what is due. The balance of 661 that the
            // warning compares with is the account of Інструкція № 291.
            .norm(kzpp("ст. 115 ч. 1"))
            .norm(pku("пп. 168.1.2"))
            .norm_of(
                Basis::verified("Інструкція № 291", "рах. 66", 2025, 12, 23),
                r::PAYMENT_BALANCE_SHORT,
            )
            .operand("actToPay", "До виплати за актом", Unit::Money)
            .operand(
                "paidBefore",
                "Виплачено раніше іншими проведеними виплатами",
                Unit::Money,
            )
            .operand(
                "advancePaid",
                "Виплачено авансом до акта (зараховано в акт)",
                Unit::Money,
            )
            .operand(
                "openingBalance",
                "Невиплачена зарплата у вступному сальдо 661 на початок обліку",
                Unit::Money,
            )
            .operand("zero", "Нуль", Unit::Money)
            .reason(
                r::PAYMENT_PAID_BEFORE,
                Tone::Info,
                "частину вже виплачено іншими проведеними виплатами: {paid} з {due}",
            )
            .reason_norm(
                r::PAYMENT_BALANCE_SHORT,
                Tone::Warning,
                "на рахунку розрахунків організація винна працівникові лише {balance} з {rest}: суму не зменшено — різниця {short} виплачена документом без зазначення місяця або є боргом працівника за інші місяці, який утримують лише за наказом роботодавця",
                kzpp("ст. 127 ч. 1, ч. 2 п. 1"),
            )
            .reason(
                r::PAYMENT_NOTHING_DUE,
                Tone::Warning,
                "до виплати нічого не лишилося ({rest}): «Заповнити» цього рядка не дає",
            )
            .reason_norm(
                r::PAYMENT_ADVANCE_OFFSET,
                Tone::Info,
                "аванс {advance}, виплачений виконавцю до акта, зараховано в акт",
                pku("пп. 168.1.2"),
            )
            .reason(
                r::PAYMENT_OPENING_BALANCE,
                Tone::Info,
                "місяць до початку обліку {start}: до виплати — невиплачена зарплата у вступному сальдо",
            )
            .subject(PAYMENT_DOC, "field:payments/*/amount")
            .help(HELP, "doc-payroll.salary_payment")
            .since(SINCE),
    );

    // PDFO and the military levy of a fee: accrued and withheld by the act on its date
    let mut withholding = CalcRule::new(
        GPH_WITHHOLDING,
        "ПДФО і військовий збір з винагороди за договором ЦПХ і гіг-контрактом",
    )
    .norm(pku("пп. 164.2.2"))
    .norm(pku("п. 167.1"))
    .norm(pku("пп. 168.1.1"))
    .norm(pku("пп. 168.1.2"))
    .norm(pku("пп. 168.1.5"))
    .norm_of(pku("абз. 2 пп. 169.2.3"), r::GPH_NO_PSP)
    .norm_of(pku("п. 167.2"), r::GPH_DIIA_RATE)
    .norm_of(pku("пп. 170.14¹.2"), r::GPH_DIIA_RATE)
    .norm(levy("пп. 1 пп. 1.3"))
    .norm(levy("пп. 1.4"))
    .operand("fee", "Сума винагороди за актом", Unit::Money)
    .operand(
        "breakPay",
        "Оплата щорічної перерви гіг-спеціаліста за актом",
        Unit::Money,
    )
    .operand("breakRate", "Ставка ПДФО з оплати перерви", Unit::Rate)
    .operand("rate", "Ставка", Unit::Rate)
    .operand("diiaRate", "Ставка ПДФО резидента Дія Сіті", Unit::Rate)
    .operand("pdfo", "ПДФО за актом", Unit::Money)
    .operand("militaryLevy", "Військовий збір за актом", Unit::Money)
    .operand(
        "advanceWithheld",
        "Аванс до акта: виплачено чи утримано рядком виплати",
        Unit::Money,
    )
    .operand("zero", "Нуль", Unit::Money)
    .reason_norm(
        r::GPH_NO_PSP,
        Tone::Info,
        "податкова соціальна пільга не застосовується: винагорода за договором — не заробітна плата",
        pku("абз. 2 пп. 169.2.3"),
    )
    .reason_norm(
        r::GPH_DIIA_RATE,
        Tone::Info,
        "винагорода гіг-спеціаліста резидента Дія Сіті — ставка ПДФО 5 %",
        pku("пп. 170.14¹.2"),
    )
    .reason_norm(
        r::GIG_BREAK_RATE,
        Tone::Info,
        "оплата щорічної перерви, яку гіг-контракт визначає окремо від винагороди, — не винагорода за роботи: загальна ставка ПДФО (роз'яснення ДПС — ЗІР, категорія 103.03, № 44206)",
        pku("п. 167.1"),
    )
    .reason_norm(
        r::GPH_ADVANCE,
        Tone::Info,
        "аванс, виплачений виконавцю до акта (податки з нього утримано під час виплати), зараховано в акт",
        pku("пп. 168.1.2"),
    )
    .reads_norm(keys::PDFO_RATE.code())
    .reads_norm(keys::MILITARY_LEVY_RATE.code())
    .reads_norm(payroll_norms::DIIA_PDFO_RATE.code());
    for f in ["pdfo", "militaryLevy", "toPay"] {
        withholding = withholding
            .subject(GPH_ACT, &format!("field:{f}"))
            .subject(GPH_ACT, &format!("field:taxes/*/{f}"));
    }
    // The part of the tax that an advance before the act withheld.
    for f in ["netAdvance", "pdfoAdvance", "militaryLevyAdvance"] {
        withholding = withholding.subject(GPH_ACT, &format!("field:{f}"));
    }
    m.contribute::<CalcRules>(withholding.help(HELP, "doc-payroll.gph_act").since(SINCE));
}
