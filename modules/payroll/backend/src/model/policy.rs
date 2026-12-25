//! Accounting-policy options of the payroll module. They live in the organization's dated
//! accounting policy under the module code:
//!
//! ```json
//! {"payroll": {"nightPercent": 20, "vacationReserve": false, …}}
//! ```
//!
//! One typed structure [`PayrollPolicy`]: the metadata of the policy form and what the module
//! reads. Every key is optional; a missing key takes the default of its metadata
//! (`AccountingPolicy::section`).

use chrono::NaiveDate;
use engine::meta::Condition;

use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::policy_checks::PolicyChecks;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum};
use kernel::Percent;

/// Key of the module's section of the policy.
pub const POLICY_KEY: &str = PayrollPolicy::KEY;

/// Registers the options of the `payroll` section on the policy form (`meta.policyOptions`) and
/// their check when the policy is saved. The reader rejects what the metadata and rules of the
/// section reject (ЦПХ on 663 or 685, a reserve without its percent), all errors together. The
/// module adds the minimum of ст. 108 КЗпП on the date of the policy and rejects a reserve switched
/// off by an organization that has no right to do so ([`NO_RESERVE_WARNING`]).
pub fn register(m: &mut ModuleBuilder<'_>) {
    // Section 9 of the accounting policy order holds the elements of the policy (the vacation
    // reserve, the account of civil contracts), and section 13 is a reference appendix with the
    // conditions of pay the enterprise adopted. Without employees both are «не застосовується».
    m.policy(Policy::section(
        PolicyOrderSection::new(POLICY_KEY, 9, SECTION_LABEL)
            .applies(Visibility::flag(engine::ProfileFlag::HasEmployees)),
    ));
    m.policy(Policy::section(
        PolicyOrderSection::new(PAY_TERMS_SECTION, 13, PAY_TERMS_LABEL)
            .applies(Visibility::flag(engine::ProfileFlag::HasEmployees))
            .appendix()
            .note(PAY_TERMS_NOTE)
            .printed(PAY_TERMS_IN_ORDER),
    ));
    m.policy(Policy::typed::<PayrollPolicy>(clauses));
    m.contribute_arc::<PolicyChecks>(std::sync::Arc::new(|ctx, req, issues| {
        // The errors of the section are refused by its reader; no check of options not saved.
        let Ok(p) = PayrollPolicy::from_policy(req.policy) else {
            return Ok(());
        };
        // Checks the night-work percentage against the minimum of ст. 108 КЗпП in force from the
        // month of the policy.
        if let Some(e) = p.night_percent_error(ctx, req.valid_from)? {
            issues.errors.push(e);
            return Ok(());
        }
        // «не створювати» is legal only for a micro-enterprise and a non-entrepreneurial society
        // (НП(С)БО 25 розд. I п. 7). For an employer that must keep the reserve it is not a valid
        // choice and is rejected (1001); a value that an already saved edition holds only gets a
        // warning to fix it.
        if !p.vacation_reserve && reserve_required(ctx, &req.org, req.valid_from)? {
            let field = format!(
                "policy.{POLICY_KEY}.{}",
                PayrollPolicy::F.vacation_reserve.name()
            );
            // An edition that cannot be read is not passed over: its error is the answer.
            let mut kept = false;
            for w in req.written(ctx)? {
                kept |= !PayrollPolicy::from_policy(&w)?.vacation_reserve;
            }
            use crate::payroll::rules::notices::PayrollCardNotice as C;
            use engine::notice::Notice;
            if kept {
                issues.notice(
                    Notice::new(
                        C::VacationReserveOffKept,
                        format!("{NO_RESERVE_WARNING}. Значення з уже записаної редакції: запис його приймає, виправте"),
                    )
                    .at(field),
                );
            } else {
                issues.notice(Notice::new(C::VacationReserveOffRefused, NO_RESERVE_WARNING).at(field));
            }
        }
        Ok(())
    }));
}

/// The text of the `policy.set` rejection (only a warning for a value that an already saved edition
/// holds) and of the `payroll.vacation_reserve` closing step warning, for a reserve switched off by
/// an organization that has no right to do without it ([`reserve_required`]).
pub const NO_RESERVE_WARNING: &str = "Забезпечення виплат відпусток не створюється, а в картці організації не вказано, що це мікропідприємство: не створювати забезпечення виплат відпусток можуть лише мікропідприємства й непідприємницькі товариства (НП(С)БО 25 розд. I п. 7, пп. 2 п. 2), іншим підприємствам виплати за невідпрацьований час, що підлягають накопиченню, визнаються через забезпечення (НП(С)БО 26 п. 7; НП(С)БО 11 п. 13). Увімкніть «Забезпечення виплат відпусток (471)» в обліковій політиці або вкажіть у картці організації категорію «Мікропідприємство» чи склад звітності «Мікро»";

/// Whether the organization must keep the vacation reserve on `date`: a legal entity with employees
/// (the profile flag and at least one employee under a labour contract, not a civil-law contractor)
/// that is not a micro-enterprise **in the year of `date`**. НП(С)БО 25 розд. I п. 7 (ред.
/// 30.10.2026) lets only «підприємства, зазначені у підпункті 2 пункту 2» (micro-enterprises and
/// non-entrepreneurial societies, the ones that compile «Фінансова звітність мікропідприємства»)
/// «не створювати забезпечення наступних витрат і платежів (на виплату наступних відпусток
/// працівникам…)»; a small enterprise (підпункт 1) has no such right. The category of the year
/// comes from the single provider (`engine::year_frame::category`: recorded, computed from the
/// previous year or taken from the card), not from the undated card: an enterprise that became
/// micro on 1 January stops creating the reserve from that year. An unknown category is not treated
/// as «мікро».
pub fn reserve_required(ctx: &dyn PostingReads, org: &Id, date: NaiveDate) -> Result<bool> {
    let Some(profile) = ctx.org_profile(org)? else {
        return Ok(false);
    };
    if profile.is_fop() || !profile.flag("hasEmployees") {
        return Ok(false);
    }
    if engine::year_frame::category::of_year(ctx, org, kernel::Year::of(date))?.micro() {
        return Ok(false);
    }
    Ok(
        crate::hr::model::catalogs::employee::Employee::list(ctx, org)?
            .iter()
            .any(|e| !e.employment.is_contractor()),
    )
}

/// Title of the section on the policy form and in the printed order on the accounting policy.
pub const SECTION_LABEL: &str = "Зарплата";

/// Section 13 of the accounting policy order, its reference appendix. It holds the options of the
/// payroll section that are conditions of pay or calculation procedures, not elements of the
/// accounting policy (Закон № 996-XIV ст. 1: the policy is the principles, methods and procedures
/// of accounting and reporting). Their values stay in `policy.payroll.*`.
pub const PAY_TERMS_SECTION: &str = "pay_terms";
/// Title of the appendix.
pub const PAY_TERMS_LABEL: &str = "Умови оплати праці, прийняті підприємством";
/// The note of the appendix: what its clauses are (КЗпП ст. 97 ч. 2: the conditions of pay are
/// set by the collective agreement).
pub const PAY_TERMS_NOTE: &str = "Додаток довідковий. Наведені умови оплати праці встановлено колективним договором або іншим актом підприємства (КЗпП, ст. 97 ч. 2) і застосовуються в розрахунку заробітної плати; елементами облікової політики вони не є.";
/// Whether the order on the accounting policy prints the appendix with the conditions of pay: one
/// switch. The working variant: the order itself has four clauses of the payroll section — the
/// vacation reserve, its percent, the account of civil contracts; the night-work percent, the pay
/// for idle time and the union dues go to the appendix; the indexation of an incomplete month, the
/// method a bonus enters the average with and the depth of the recalculation are not printed.
/// `false` leaves the appendix out of the order. Every option keeps its number either way: the
/// number is a property of the option, not of the printed form.
pub const PAY_TERMS_IN_ORDER: bool = true;

/// What clause 9.1 says when the vacation reserve is off: the provision for vacations is an
/// obligation (НП(С)БО 11 п. 12), and only micro-enterprises and non-entrepreneurial societies may
/// do without it (НП(С)БО 25 розд. I п. 7 абз. 3, version of 30.10.2026: «Підприємства, зазначені у
/// підпункті 2 пункту 2 цього розділу, можуть: … не створювати забезпечення наступних витрат і
/// платежів (на виплату наступних відпусток працівникам…)»). The default stays off.
const NO_RESERVE_NOTE: &str = "забезпечення на оплату відпусток не створюється; за розд. I п. 7 НП(С)БО 25 таке право мають лише мікропідприємства й непідприємницькі товариства";

/// How the indexed income of an incomplete month is taken (Порядок № 1078, п. 2, 4).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexationPartialMonth {
    /// The actual income of the month, not more than the subsistence minimum (the letter of п. 4
    /// абз. 1, 5; a choice of the enterprise).
    #[value(code = "ACTUAL", label = "Фактичний дохід у межах ПМ")]
    Actual,
    /// The subsistence minimum in proportion to the worked time, the default: in a month not fully
    /// worked because of a sick leave, a vacation, a hire or a dismissal, the indexation is paid in
    /// proportion to the worked time, as п. 4 абз. 6 and п. 5 абз. 7 Порядку № 1078 pay it for part
    /// time and for a raise not from the first day of the month.
    #[value(code = "PROPORTIONAL", label = "ПМ пропорційно часу")]
    Proportional,
}

/// What the indexation of the year after a suspension by a law on the State Budget does with the
/// sum of indexation formed before the suspension (2024 after 2023).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexationAfterSuspension {
    /// The default: only the CPI from the base month of the law counts (January 2024, ст. 39 Закону
    /// № 3460-IX); the sum formed before the suspension is not continued.
    #[value(code = "RESTART", label = "Не продовжувати")]
    Restart,
    /// The enterprise continues the sum formed before the suspension (the increments in force in
    /// the last month before it); new increments counted under the law are added by multiplying the
    /// indices (Порядок № 1078, п. 5, додаток 1).
    #[value(code = "CONTINUE", label = "Продовжувати суму до 01.01.2023")]
    Continue,
}

/// How a bonus for a period is spread over the months of an Order 100 average (п. 3 абз. 3
/// Порядку № 100 у ред. № 917): over as many months as the bonus period has, starting with the
/// month of accrual.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnualBonusMethod {
    /// The text of п. 3: bonus / working days worked in its period × working days worked in the
    /// month of the base period.
    #[value(code = "WORKED_DAYS", label = "За робочими днями")]
    WorkedDays,
    /// An equal part (1 / months of the bonus period) for each such month (a policy option,
    /// unverified).
    #[value(code = "MONTHS", label = "Рівними частками")]
    Months,
}

/// The retired values of the section, which are not legal choices: `MONTHS` of
/// `annualBonusAvgMethod` contradicts Порядок № 100 п. 3 абз. 3.
const RETIRED: &[engine::policy::RetiredValue] = &[engine::policy::RetiredValue {
    path: "annualBonusAvgMethod",
    from: "MONTHS",
    to: "WORKED_DAYS",
    why: "премія за період у середньому — лише за відпрацьованими робочими днями (Порядок № 100 п. 3 абз. 3)",
}];

/// The `annualBonusAvgMethod` metadata without the retired value `MONTHS` (for the form, the
/// `policy.set` check and the catalogue of the options). The enum keeps the variant for the
/// calculation of the average for now.
fn without_months(mut f: FieldMeta) -> FieldMeta {
    if let Some(values) = f.enum_values.as_mut() {
        values.retain(|v| v.value != AnnualBonusMethod::Months.code());
    }
    f
}

/// The settlement account of civil-law (ЦПХ) fees set by the policy: 663 «Розрахунки за іншими
/// виплатами» or 685 «Розрахунки з іншими кредиторами»; no other account can be chosen. The code of
/// the value is the account number (`code()`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum GphSettlementAccount {
    #[value(code = "663", label = "663")]
    OtherPayments,
    #[value(code = "685", label = "685")]
    OtherCreditors,
}

/// The account of class 8 of the fees under civil-law contracts with persons who are not
/// entrepreneurs (the scheme «Класи 8 і 9»): НП(С)БО 16 and Інструкція № 291 do not name the
/// element of such a contract, the enterprise judges its nature. 811 — the works that enter the
/// basic wage fund (Інструкція № 5 п. 2.1.8); 816 — the other payments of the element; 84 — the
/// contract is a purchase of services, not a pay for work.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum GphCostAccount {
    #[value(code = "811", label = "811 — оплата праці")]
    Salaries,
    #[value(code = "816", label = "816 — інші витрати на оплату праці")]
    OtherLabor,
    #[value(code = "84", label = "84 — придбані послуги")]
    OtherOperating,
}

impl GphCostAccount {
    /// The account as the element of the entry ([`engine::costs::Class8Element`]).
    pub fn element(self) -> engine::costs::Class8Element {
        use engine::costs::Class8Element as E;
        match self {
            GphCostAccount::Salaries => E::Salaries,
            GphCostAccount::OtherLabor => E::OtherLabor,
            GphCostAccount::OtherOperating => E::OtherOperating,
        }
    }
}

/// The section `payroll` of the accounting policy: every field is an option of the
/// policy form of its class, read by one reader ([`PayrollPolicy::from_policy`]). The elements
/// of the accounting policy are clauses 9.1–9.4 of the order; the conditions of pay and the
/// procedures of the calculation are clauses of its appendix ([`PAY_TERMS_SECTION`], [`clauses`]).
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "payroll", check = PayrollPolicy::problems, retired = RETIRED)]
pub struct PayrollPolicy {
    /// The vacation reserve (provision) on 471 (НП(С)БО 11 «Зобов'язання», п. 13). The wizard of a
    /// new organization asks about it: a legal entity with employees that is not a micro-enterprise
    /// must keep it (НП(С)БО 25 розд. I п. 7, [`reserve_required`]).
    #[field(
        label = "Забезпечення виплат відпусток (471)",
        default_value(json!(false)),
        hint = "НП(С)БО 11 п. 12, 13; не створювати можуть лише мікропідприємства і непідприємницькі товариства (НП(С)БО 25 розд. I п. 7)"
    )]
    #[option(element, setup)]
    pub vacation_reserve: bool,
    /// Percentage of the month's payroll fund charged to the vacation reserve
    /// ([`PayrollPolicy::reserve_percent`]; the rules of the section require it when the reserve is
    /// on). Under НП(С)БО 11 п. 13 абз. 2 it is the year's planned vacation pay divided by the
    /// planned wage fund «з урахуванням відповідної суми відрахувань на загальнообов'язкове
    /// державне соціальне страхування»: the ESV is included in the percentage, and the ESV on
    /// vacation pay is charged to 471 (`payroll.accrual::post`). The label says so, because a hint
    /// does not fit the budget of `policy.set` in `rpc.discover`.
    #[field(
        label = "Забезпечення виплат відпусток, % ФОП з ЄСВ",
        ctor = decimal,
        range(0, 100),
        visible_when(Condition::field_in(Self::F.vacation_reserve, &["true"]))
    )]
    #[option(element, setup)]
    pub vacation_reserve_percent: Option<Percent>,
    /// Extra pay for night work, % of the hourly rate. Under ст. 108 КЗпП it is at least the norm
    /// `payroll.night_pay_min_percent`, which the module checks on the date of the policy with its
    /// own message (a number in the metadata would go stale). Blank means the minimum of the law on
    /// the date ([`PayrollPolicy::night_percent_on`]). A condition of pay, printed in the appendix.
    #[field(
        label = "Доплата за нічні, %",
        ctor = decimal,
        default_value(json!("20")),
        range(0, 100),
        hint = "Не менше 20 % (ст. 108 КЗпП)"
    )]
    #[option(org_setting)]
    pub night_percent: Option<Percent>,
    /// Extra pay for evening hours, % of the hourly rate: the law sets none (ст. 108 КЗпП is about
    /// the night), a collective or another agreement may (ст. 97 КЗпП, ст. 9 Закону № 3356-XII);
    /// left blank — no extra pay. A condition of pay, printed in the appendix.
    #[field(
        label = "Доплата за вечірні години, %",
        ctor = decimal,
        range(0, 100),
        hint = "Порожньо — доплати немає: закон її не встановлює. Ставку беруть з колективного договору або угоди, у сфері дії якої підприємство (Генеральна угода на 2019–2021 роки — 20 % за багатозмінного режиму; її чинність перевірте)"
    )]
    #[option(org_setting)]
    pub evening_percent: Option<Percent>,
    /// Settlement account of the fees under civil-law contracts (ЦПД): 663 or
    /// 685.
    #[field(
        label = "Рахунок ЦПД",
        default_value(json!(GphSettlementAccount::OtherPayments.code()))
    )]
    #[option(element)]
    pub gph_settlement_account: GphSettlementAccount,
    /// The account of class 8 of the fees under civil-law contracts ([`GphCostAccount`]); a gig
    /// contract does not read it.
    #[field(
        label = "Клас 8 для винагород за ЦПД",
        default_value(json!(GphCostAccount::Salaries.code())),
        hint = "За схеми «Класи 8 і 9». 84 — лише якщо договір є придбанням послуг, а не оплатою праці: рядок 2520 ф. № 2 замість 2505"
    )]
    #[option(element)]
    pub gph_cost_account: GphCostAccount,
    /// PROPORTIONAL by default. The norm admits both readings (it is a policy option), so ACTUAL
    /// remains a choice. An internal calculation procedure.
    #[field(
        label = "Індексація неповного місяця",
        default_value(json!(IndexationPartialMonth::Proportional.code()))
    )]
    #[option(org_setting, amounts)]
    pub indexation_partial_month: IndexationPartialMonth,
    /// Порядок № 100 п. 3 абз. 3 gives one method, by the worked working days; the law leaves no
    /// choice (МР № 635 п. 1.3), so the option is not an element. The value `MONTHS` contradicts
    /// the Порядок, so it is retired ([`RETIRED`]): it is left out of the metadata
    /// ([`without_months`]), and a stored `MONTHS` reads as `WORKED_DAYS`. The enum variant stays
    /// for the calculation of the average until its branch is removed.
    #[field(
        label = "Премія за період у середньому",
        default_value(json!(AnnualBonusMethod::WorkedDays.code())),
        meta = without_months
    )]
    #[option(org_setting, amounts)]
    pub annual_bonus_avg_method: AnnualBonusMethod,
    /// What happens, in the year after a suspension, to the indexation sum formed before it. By
    /// default only the CPI from 2024 counts and the old sum is not continued; continuing it is an
    /// option of the accounting policy (лист Мінсоцполітики від 04.01.2024 № 2/0/214-24, у
    /// переказі: «з урахуванням фінансових можливостей»; допоміжне джерело). The indexation sum is
    /// kept until the income is raised (п. 5 Порядку № 1078), and the 2024 law counts the CPI from
    /// January 2024 (ст. 39 Закону № 3460-IX). A calculation procedure.
    #[field(
        label = "Індексація після зупинення (2024 рік)",
        default_value(json!(IndexationAfterSuspension::Restart.code()))
    )]
    #[option(org_setting, amounts)]
    pub indexation_after_suspension: IndexationAfterSuspension,
    /// How many months back the retro recalculation goes: an internal calculation procedure.
    #[field(
        label = "Глибина перерахунку, міс.",
        default_value(json!(12)),
        range(1, 36)
    )]
    #[option(org_setting)]
    pub retro_depth: i64,
    /// Default trade union dues, % of the accrued wages. The statute of the union sets the size of
    /// the dues and the law sets no bound (ст. 42 ч. 3 Закону № 1045-XIV: the employer withholds
    /// the dues «за наявності письмових заяв»). So the greatest value is the plausibility bound of
    /// the program setting, its only source, which the policy record checks. A condition of pay,
    /// printed in the appendix.
    #[field(
        label = "Профспілкові внески, %",
        ctor = decimal,
        default_value(json!("1")),
        min(0),
        max_setting(&crate::model::settings::UNION_DUES_MAX_PERCENT.def())
    )]
    #[option(org_setting)]
    pub union_dues_percent: Percent,
    /// Pay for idle time not caused by the employee, % of the salary of the idle days (ст. 113
    /// КЗпП: not less than 2/3). Blank, 0 or a value below 2/3 means exactly 2/3. A condition of
    /// pay, printed in the appendix.
    #[field(
        label = "Оплата простою, % окладу",
        ctor = decimal,
        range(0, 100),
        hint = "Не менше 2/3 (ст. 113 КЗпП)"
    )]
    #[option(org_setting)]
    pub idle_pay_percent: Option<Percent>,
}

/// The clauses of the section: the elements of the accounting policy are clauses 9.1–9.4 of the
/// order; the conditions of pay — clauses 13.1–13.3 of its appendix ([`PAY_TERMS_SECTION`]); the
/// procedures of the calculation keep their numbers 13.4–13.7 there. The numbers are permanent
/// (the lock of the clause numbers), a new option takes the next one of its section.
///
/// Norms: КЗпП ст. 108 and ст. 113 ч. 1 and Закон № 1045-XIV ст. 42 ч. 3 are checked against the
/// primary sources.
pub fn clauses(_group: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = PayrollPolicy::F;
    let name = o.name.clone();
    if name == f.vacation_reserve.name() {
        o.clause(1)
            .norm_verified("НП(С)БО 11 «Зобов'язання»", "п. 12", 2020, 11, 3)
            // This is a warning, not a reference note: only a micro-enterprise or a non-profit may
            // go without the reserve (`tone: WARNING`).
            .value_warning("false", NO_RESERVE_NOTE)
            // On by default for a new employer that is not a micro-enterprise: the wizard asks for
            // the percentage and does not finish without it (by design). A micro-enterprise and an
            // organization without employees get the default of the metadata.
            .default_by(engine::ProfileDefault(|p| {
                (!p.holds(engine::ProfileFlag::Fop)
                    && p.holds(engine::ProfileFlag::HasEmployees)
                    && p.micro() == Some(false))
                .then(|| json!(true))
            }))
            .into()
    } else if name == f.vacation_reserve_percent.name() {
        o.clause(2)
            .norm_verified("НП(С)БО 11 «Зобов'язання»", "п. 13 абз. 2", 2020, 11, 3)
            .into()
    } else if name == f.night_percent.name() {
        o.clause(1)
            .of_section(PAY_TERMS_SECTION)
            .printed_in_appendix()
            .norm_verified("КЗпП", "ст. 108", 2026, 11, 4)
            .into()
    } else if name == f.evening_percent.name() {
        // ч. 1–2 — the conditions of pay, the extra pays are of the collective agreement
        o.clause(8)
            .of_section(PAY_TERMS_SECTION)
            .printed_in_appendix()
            .norm_verified("КЗпП", "ст. 97 ч. 1–2", 2026, 11, 4)
            .into()
    } else if name == f.gph_settlement_account.name() {
        // Account 66 covers «працівникам, які належать як до облікового, так і до необлікового
        // складу», 663 covers payments outside the wage fund, and 685 covers operations not
        // provided for on the other subaccounts of account 68 (redaction of 23.12.2025).
        o.clause(3)
            .norm_verified("Інструкція № 291", "субрахунки 663, 685", 2025, 12, 23)
            .into()
    } else if name == f.gph_cost_account.name() {
        // 811 — «основної заробітної плати персоналу», 816 — інші витрати на оплату праці,
        // 84 — «вартість робіт, послуг сторонніх підприємств» (redaction of 23.12.2025)
        o.clause(4)
            .norm_verified("Інструкція № 291", "рахунки 81, 84", 2025, 12, 23)
            .into()
    } else if name == f.indexation_partial_month.name() {
        // п. 2 gives the income indexed, п. 4 абз. 2 indexes it within the subsistence minimum, and
        // абз. 6 says that for part time it «виплачується пропорційно відпрацьованому/службовому
        // часу» (redaction of 09.11.2021). By default an incomplete month is indexed in proportion
        // to the worked time.
        o.clause(4)
            .of_section(PAY_TERMS_SECTION)
            .norm_verified("Порядок № 1078", "п. 2, 4", 2021, 11, 9)
            .into()
    } else if name == f.annual_bonus_avg_method.name() {
        o.clause(5)
            .of_section(PAY_TERMS_SECTION)
            .norm_verified("Порядок № 100", "п. 3 абз. 3", 2025, 12, 18)
            .into()
    } else if name == f.indexation_after_suspension.name() {
        o.clause(7)
            .of_section(PAY_TERMS_SECTION)
            .norm_verified("Порядок № 1078", "п. 5", 2021, 11, 9)
            .into()
    } else if name == f.retro_depth.name() {
        o.clause(6).of_section(PAY_TERMS_SECTION).into()
    } else if name == f.union_dues_percent.name() {
        o.clause(3)
            .of_section(PAY_TERMS_SECTION)
            .printed_in_appendix()
            .norm_verified("Закон № 1045-XIV", "ст. 42 ч. 3", 2023, 12, 24)
            .into()
    } else {
        // `idlePayPercent`
        o.clause(2)
            .of_section(PAY_TERMS_SECTION)
            .printed_in_appendix()
            .norm_verified("КЗпП", "ст. 113 ч. 1", 2026, 11, 4)
            .into()
    }
}

impl PayrollPolicy {
    /// [`PayrollPolicy::retro_depth`] as the months a period steps back: the check of the policy
    /// keeps it within 1–36, its text is the error of a value out of `i32`.
    pub fn retro_months(&self) -> Result<i32> {
        i32::try_from(self.retro_depth).map_err(|_| {
            Error::field(
                format!("policy.{POLICY_KEY}.retroDepth"),
                "Глибина перерахунку — від 1 до 36 місяців",
            )
        })
    }

    /// The options of an accounting policy, read by the shared reader `AccountingPolicy::section`:
    /// the defaults of the metadata for what is not set, then [`PayrollPolicy::problems`].
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<PayrollPolicy>()
    }

    /// Options of an organization on a date.
    pub fn for_org(ctx: &dyn engine::BoundedReads, org: &Id, date: NaiveDate) -> Result<Self> {
        Self::from_policy(&ctx.policy(org, date)?)
    }

    /// The percentage of the month's payroll fund charged to the vacation reserve; `None` if the
    /// reserve is off. The rules of the section reject a reserve without its percentage, so a
    /// reserve that is on has one.
    pub fn reserve_percent(&self) -> Option<Percent> {
        self.vacation_reserve
            .then_some(self.vacation_reserve_percent)
            .flatten()
    }

    /// The extra pay for night work on `date` and its source for a trace: the option of the policy
    /// or, if it is blank, the minimum of ст. 108 КЗпП in force on the date (the norm
    /// `payroll.night_pay_min_percent`).
    pub fn night_percent_on(
        &self,
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        date: NaiveDate,
    ) -> Result<(Percent, kernel::trace::Source)> {
        match self.night_percent {
            Some(p) => Ok((
                p,
                crate::payroll::calc::salary::policy_source(
                    ctx,
                    org,
                    date,
                    PayrollPolicy::F.night_percent.name(),
                ),
            )),
            None => crate::payroll::model::norms::sourced_on(
                ctx,
                crate::payroll::model::norms::NIGHT_PAY_MIN_PERCENT,
                date,
            ),
        }
    }

    /// Checks the extra pay for night work against the minimum of the law in force on `date`
    /// (ст. 108 КЗпП; the norm `payroll.night_pay_min_percent`) and returns the field error.
    pub fn night_percent_error(
        &self,
        ctx: &dyn PostingReads,
        date: NaiveDate,
    ) -> Result<Option<FieldError>> {
        let Some(p) = self.night_percent else {
            return Ok(None);
        };
        let min = crate::payroll::model::norms::NIGHT_PAY_MIN_PERCENT.on(ctx, date)?;
        Ok((p < min).then(|| {
            FieldError::new(
                format!(
                    "policy.{POLICY_KEY}.{}",
                    PayrollPolicy::F.night_percent.name()
                ),
                format!(
                    "Доплата за роботу в нічний час — не менше {} % годинної ставки (ст. 108 КЗпП)",
                    min.value().normalize()
                ),
            )
        }))
    }

    /// The rules of the section that need no date (paths are inside the section). The numeric
    /// limits (0–100 %, 1–36 months) are those of the option metadata, checked by `policy.set`. The
    /// module ([`register`]) checks the extra pay for night work against the minimum of the law on
    /// a date with [`PayrollPolicy::night_percent_error`].
    fn problems(&self) -> Vec<FieldError> {
        let mut errors = Vec::new();
        if self.vacation_reserve && self.vacation_reserve_percent.is_none_or(|p| p.is_zero()) {
            errors.push(FieldError::new(
                PayrollPolicy::F.vacation_reserve_percent.name(),
                "Для забезпечення виплат відпусток задайте відсоток від фонду оплати праці",
            ));
        }
        errors
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::{FieldSet, TypedRow};
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;

    fn policy(v: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(POLICY_KEY, v);
        p
    }

    /// The fields that are read with error paths.
    fn fields(e: Error) -> Vec<String> {
        match e {
            Error::Validation { messages } => messages.into_iter().map(|e| e.field).collect(),
            e => panic!("{e}"),
        }
    }

    #[test]
    fn defaults_and_overrides() {
        let p = PayrollPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert!(!p.vacation_reserve);
        assert_eq!(p.reserve_percent(), None);
        // The default of the form (ст. 108 КЗпП: not less than 20 %).
        assert_eq!(p.night_percent, Some(Percent::from_int(20)));
        assert_eq!(
            p.gph_settlement_account,
            GphSettlementAccount::OtherPayments
        );
        assert_eq!(
            p.indexation_partial_month,
            IndexationPartialMonth::Proportional
        );
        assert_eq!(p.annual_bonus_avg_method, AnnualBonusMethod::WorkedDays);
        assert_eq!(
            p.indexation_after_suspension,
            IndexationAfterSuspension::Restart
        );
        assert_eq!(p.retro_depth, 12);
        assert_eq!(p.union_dues_percent, Percent::from_int(1));
        assert_eq!(p.idle_pay_percent, None);
        let f = PayrollPolicy::F;
        let mut section = Row::new();
        section.write_opt(f.night_percent, Some(Percent::from_int(35)));
        section.write(f.vacation_reserve, true);
        section.write_opt(f.vacation_reserve_percent, Some(Percent::new(dec!(8.5))));
        let p = PayrollPolicy::from_policy(&policy(Value::Object(section))).unwrap();
        assert_eq!(p.night_percent, Some(Percent::from_int(35)));
        assert!(p.vacation_reserve);
        assert_eq!(p.reserve_percent(), Some(Percent::new(dec!(8.5))));
        assert_eq!(
            p.gph_settlement_account,
            GphSettlementAccount::OtherPayments
        );
        // Form values come as strings; a blank one is not set.
        let p = PayrollPolicy::from_policy(&policy(
            json!({"vacationReserve": true, "vacationReservePercent": "20", "idlePayPercent": "", "nightPercent": null}),
        ))
        .unwrap();
        assert_eq!(p.reserve_percent(), Some(Percent::from_int(20)));
        assert_eq!(p.idle_pay_percent, None);
        assert_eq!(p.night_percent, Some(Percent::from_int(20)));
    }

    #[test]
    fn invalid_options_are_reported() {
        // `policy.set` checks ст. 108 КЗпП against the norm of the date (scenario
        // `engine-core/policy-options-and-checks`).
        let e = PayrollPolicy::from_policy(&policy(json!({"gphSettlementAccount": "661"})))
            .unwrap_err();
        assert_eq!(fields(e), ["policy.payroll.gphSettlementAccount"]);
        let mut reserve = Row::new();
        reserve.write(PayrollPolicy::F.vacation_reserve, true);
        let e = PayrollPolicy::from_policy(&policy(Value::Object(reserve))).unwrap_err();
        assert!(e.to_string().contains("відсоток"), "{e}");
        assert_eq!(fields(e), ["policy.payroll.vacationReservePercent"]);
        let e = PayrollPolicy::from_policy(&policy(
            json!({"vacationReserve": true, "vacationReservePercent": "0"}),
        ))
        .unwrap_err();
        assert_eq!(fields(e), ["policy.payroll.vacationReservePercent"]);
    }

    /// Every option the payroll reads is on the form; the wizard of a new organization asks only
    /// about the two options of the vacation reserve.
    #[test]
    fn every_option_is_on_the_form_and_the_wizard_asks_the_reserve() {
        let uses = PayrollPolicy::options();
        assert_eq!(uses.len(), PayrollPolicy::field_metas().len());
        let setup: Vec<&str> = uses
            .iter()
            .filter(|(_, u)| matches!(u, engine::policy::OptionUse::Form { setup: true, .. }))
            .map(|(f, _)| f.name.as_str())
            .collect();
        assert_eq!(setup, ["vacationReserve", "vacationReservePercent"]);
        assert!(
            uses.iter()
                .all(|(_, u)| matches!(u, engine::policy::OptionUse::Form { .. }))
        );
    }
}
