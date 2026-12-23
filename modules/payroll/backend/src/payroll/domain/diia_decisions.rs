//! Decisions on the rules of Дія Сіті that the norm does not settle unambiguously. Each constant is
//! marked with its basis:
//! * **accepted**: the method the program follows;
//! * **provisional**: a provisional decision, the recommended option (а), used while the question
//!   is open.
//!
//! To change an option, change a constant here (and the accounting scenarios of the option).

/// Option (а): for a month that does not comply with the requirement of 1 200 €, the PDFO
/// difference (18 % − 5 %) is accrued at the expense of the resident and is not withheld from the
/// specialists (пп. 170.14¹.5 ПКУ: «самостійно нарахувати … та сплатити»): Дт
/// [`SURCHARGE_EXPENSE_ACCOUNT`] Кт 641. Option (б), withholding from the next payment (Дт 661 Кт
/// 641), is not implemented.
pub const SURCHARGE_EXPENSE_ACCOUNT: &str = engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.code();
/// Expense item of the surcharge on [`SURCHARGE_EXPENSE_ACCOUNT`] (seeded by the module).
pub const SURCHARGE_EXPENSE_ITEM: &str = "diia_pdfo_surcharge";
/// Option (а): above the annual limit of 240 000 € the tax agent still withholds 5 %; the program
/// only warns and shows the excess, which the individual declares (пп. 170.14¹.3 ПКУ). `true` would
/// mean option (б) (the agent withholds 18 % on the excess), which is not implemented: the constant
/// documents the choice, and the warnings read it.
pub const LIMIT_AGENT_WITHHOLDS_EXCESS: bool = false;
/// Wages and the gig fee have separate minimum contributions (**accepted**, option (а): two
/// contributions a month), because п. 1 and п. 2 ч. 14¹ ст. 8 Закону № 2464-VI set the minimum
/// contribution «на суму нарахованої … заробітної плати» and «на суму винагороди … за
/// гіг-контрактами» separately, and Д1 shows them in different rows and codes (1 / 2 and 83 / 82,
/// Порядок № 4 дод. 1 у ред. № 243). An individual who is both an employee and a gig specialist of
/// the resident in one month gets two minimum contributions (2 × 1 902,34 in 2026). `false` is
/// option Б: one minimum per individual and month for both incomes.
pub const SEPARATE_GIG_MINIMUM: bool = true;
/// How 4ДФ shows the PDFO surcharge of a month that does not comply (пп. 170.14¹.5 ПКУ). It goes in
/// графа 4а only, in the individual's row with the income code of the income it is charged on (101
/// for wages, 102 for the gig fee): the Довідник ознак доходів, дод. 2 до Порядку № 4 у ред. № 243,
/// has no separate code for it, and the Порядок allows one row per individual and code. Графа 4 is
/// «фактична сума перерахованого податку», and the program does not track the payment of the
/// surcharge, so графа 4 shows the PDFO withheld and transferred without it (option А,
/// **provisional**). `true` adds the surcharge to графа 4 as paid before the report (пп. 170.14¹.5:
/// «до подання податкового розрахунку»).
pub const SURCHARGE_IN_PAID_COLUMN: bool = false;
/// How the program assesses the requirement of 1 200 € (п. 2 ч. 1 ст. 5 Закону № 1667-IX) from the
/// two averages of a month that it computes ([`super::compliance::MonthCompliance`]):
/// * **by the payments**: the preferential pay **paid** in the month (before the taxes are
///   withheld) / the number of the specialists paid. This is the definition of п. 12 ч. 1 ст. 1 of
///   the same law: «сума всіх виплат … (до утримання податків…), здійснених … у відповідному
///   календарному місяці, на загальну кількість працівників та гіг-спеціалістів, яким здійснювалися
///   такі виплати» (zakon.rada.gov.ua/laws/show/1667-20). A payment is a posted «Виплата зарплати»
///   dated in the month; its gross is the share `paid / toPay` of the source document's
///   preferential accruals (as in 4ДФ графа 3);
/// * **by the accruals**: the preferential accruals of the documents of the month / the number of
///   the specialists with accruals. This follows the letter of Мінцифри of 20.02.2023
///   № 1/11-5-У-385-23-258-2023 («факт нарахування … може вважатись належним підтвердженням
///   дотримання … вимоги»; quoted by an auditor's presentation, a secondary source). Мінцифри is
///   the body that receives the report of ст. 13.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvgPayRule {
    /// The payments of the month decide (option (а)). A month without payments is not met if its
    /// accruals are below the threshold too (neither number reaches it), and is left unchecked if
    /// the accruals are at or above it ([`NO_PAYMENTS_NOT_CHECKED`]).
    Payments,
    /// The accruals of the month decide (**accepted**, from 13.11.2026); the payments
    /// are shown for reference.
    Accruals,
    /// Met when either average reaches the threshold: by the payments (the law), otherwise by the
    /// accruals with a note about the letter of Мінцифри; not met only when both are below it. A
    /// month without payments (the average of the payments is 0 / 0) is met by its accruals, or
    /// stays unchecked when they are below ([`NO_PAYMENTS_NOT_CHECKED`]).
    Either,
}
/// **Accepted**, option (б): the criterion of 1 200 € takes the accruals of the month, and the
/// denominator is the individuals with accruals (the administrative practice of Мінцифри and ДПС).
/// The accruals of the month decide; the average by the payments is shown next to it for reference.
/// A month without payments is assessed by its accruals too: below the threshold it is not met,
/// otherwise it is met. The text of п. 12 ч. 1 ст. 1 Закону № 1667-IX names the payments
/// «здійснених … у відповідному календарному місяці», which is kept as a note.
pub const AVG_PAY_RULE: AvgPayRule = AvgPayRule::Accruals;
/// Applies to [`AvgPayRule::Payments`] only: a month with preferential accruals but no preferential
/// payment (the average of п. 12 ч. 1 ст. 1 is 0 / 0) is not checked if its accruals reach the
/// threshold; it gets a warning and no surcharge. Under [`AvgPayRule::Accruals`] the accruals
/// decide such a month.
pub const NO_PAYMENTS_NOT_CHECKED: bool = true;
/// **Accepted**, option (а): «не менше 9 спеціалістів» (п. 3 ч. 1 ст. 5) means the average number
/// (середньооблікова) of the employees and the gig specialists, by days. The staff are counted as
/// for J0500111 рядок 091 (Інструкція № 286, [`crate::hr::queries::headcount`]), and the gig
/// specialists by the calendar days of their gig contracts in the month (7 + 3 × 11 / 31). This is
/// the average of the month with the days of the gig contracts in proportion, by п. 3.1 Інструкції
/// № 286 (the letter of Мінцифри of 20.02.2023). `false` is option (б): the individuals with
/// preferential accruals in the month.
pub const HEADCOUNT_DAILY_AVERAGE: bool = true;
/// **Accepted**, option (а): by Інструкція № 286, 8,61 → 9, so the requirement is met. The average
/// number is compared with 9 in whole units, computed as the Instruction computes it: the staff
/// (п. 3.2) and the gig specialists (п. 3.3) are each rounded by the rule of the even digit
/// (п. 1.9, додаток п. 3) and then added (п. 3.1, додаток п. 4), see
/// [`super::compliance::DiiaHeadcount::whole_total`]: 8 + 19 / 31 → 8 + 1 = 9; 8,5 → 8; 7,4 + 0,4 →
/// 7 + 0 = 7 (unverified: the Instruction rounds «поступово справа наліво», while the program
/// rounds the exact quotient once, as J0500111 рядок 091 does). `false` leaves the number
/// unrounded.
pub const HEADCOUNT_WHOLE_UNITS: bool = true;
/// **Accepted**, option (а): the PDFO surcharge of a month that does not comply (пп. 170.14¹.5: «за
/// вирахуванням податку, що був сплачений») is 18 % of the preferential income after the social tax
/// benefit, minus the 5 % withheld from it. The benefit reduces the base of the tax on wages
/// (п. 164.6, п. 169.1 ПКУ), so the surcharge is charged on the same base: 4 000,00 with ПСП
/// 1 664,00 → 18 % × 2 336 − 116,80 = 303,68. `false` is option (б): 18 % of the whole income minus
/// the tax withheld (720,00 − 116,80 = 603,20).
pub const SURCHARGE_AFTER_PSP: bool = true;
/// How the social tax benefit of a month is split between the preferential (5 %) and the general
/// (18 %, sick pay) income of a specialist ([`crate::payroll::domain::rules::psp_on_general`]). ПКУ
/// п. 169.1 reduces «загальний місячний оподатковуваний дохід … у вигляді заробітної плати» by one
/// amount and sets no order of the two parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PspSplit {
    /// (а) the general part first, which is the most favourable to the individual: wages 3 000 +
    /// sick 1 000, ПСП 1 664 → 5 % × 2 336 = 116,80.
    GeneralFirst,
    /// (б) the preferential part only: 5 % × 1 336 + 18 % × 1 000 = 66,80 + 180,00 = 246,80.
    PreferentialOnly,
    /// (в) proportionally to the parts: ПСП × 1 000 / 4 000 = 416,00 on the sick pay, the rest
    /// 1 248,00 on the wages → 5 % × 1 752 + 18 % × 584 = 87,60 + 105,12 = 192,72.
    Proportional,
}
/// **Accepted**, option (в): the social tax benefit is split between the parts in proportion
/// ([`PspSplit::Proportional`]). Rounding: the general part is
/// `round(ПСП × general / (general + preferential))` to the kopeck, half up, and the preferential
/// part takes the rest, so the two parts add up to exactly the ПСП granted (п. 169.1 grants one
/// amount). The law does not say how to round (unverified).
pub const PSP_SPLIT: PspSplit = PspSplit::Proportional;
/// Option (а) (**provisional**): for the specialists of a resident in a month that complies, the
/// vacation reserve needed on 31.12 has no ESV, because the monthly minimum contribution covers
/// their vacation pay (ч. 14¹ ст. 8 Закону № 2464-VI; НП(С)БО 11, п. 13, 17: the provision is the
/// amount needed to settle the obligation), see [`super::surcharge::esv_covered_by_minimum`].
/// `false` is option (б): 22 % for everybody.
pub const RESERVE_WITHOUT_ESV: bool = true;
// **Accepted**, option (а); not a constant, see [`super::min_contribution_rate`]. For an employee
// with a disability under a labour contract the minimum contribution is МЗП ×
// `payroll.esv_rate_disabled` (8,41 %, п. 5 ч. 1 ст. 1 Закону № 2464-VI: МЗП × the rate of the
// payer, ч. 13 ст. 8; Д1 код 2: 8 647,00 × 8,41 % = 727,21). For a gig specialist with a disability
// it is МЗП × `esv_rate` (22 %, Порядок № 4 дод. 1 у ред. № 243, код 82; closed by the norm). Both
// rates are dated norms.
//
// **Accepted**, option (а); data, not a constant: the flag `diiaPreferential` of the accrual kinds
// (`crate::payroll::model::catalogs::accrual_kind::standard::STANDARD_KINDS`). Wages of the wage
// fund (salary, bonuses, vacation pay, compensations) get 5 % and the minimum contribution. Sick
// pay (the employer's first 5 days and the part at the expense of the Pension Fund), material aid,
// severance pay, maternity benefit and additional benefits get 18 % and the ordinary ESV
// (пп. 170.14¹.2 «а» ПКУ names «заробітна плата»; the sick pay is not in the wage fund of
// Інструкція зі статистики заробітної плати № 5).
//
// Accepted options that need no constant:
// * option (а): the minimum contribution is due for every insured person, a combined job and a
//   month of hiring included (п. 1 ч. 14¹ ст. 8 Закону № 2464-VI has no exceptions):
//   [`crate::payroll::calc::esv::diia_esv_person_month`]. Ч. 2 (wages and a gig contract of one
//   individual) is covered by [`SEPARATE_GIG_MINIMUM`].
// * option (а): no preferential rates in the month the status is lost, since the regime of a month
//   is the status on its last day ([`super::month_regime`]).
// * option (а): no minimum contribution for a month with sick pay only (п. 1 ч. 14¹ ст. 8 ties it
//   to «нарахованої … заробітної плати»).
// * option (а): the limit of п. 2 абз. 4 Порядку № 1266 does not apply to the employer's first 5
//   days. The benefit from the 6th day, which the employer accrues at the expense of the Pension
//   Fund, is limited by the law itself (ст. 17 ч. 3 Закону № 1105-XIV: «не має перевищувати розмір
//   заробітної плати … з якого фактично сплачено страхові внески»). Option (а): the daily average
//   of the sick pay and of the maternity benefit is computed from the salary the ESV was paid from
//   (the minimum wage in the months of the minimum contribution), and the days of the Pension Fund
//   are limited by that salary of the last month of the base period / 30,44 (Порядок № 1266, п. 2
//   абз. 4): [`crate::payroll::calc::average::AverageInputs`] (`diia_esv_paid`,
//   `diia_benefit_cap`).
