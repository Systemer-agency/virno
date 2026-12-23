//! The volume layer of HR and payroll. The people of the volume master data (`vol.staff`,
//! [`VolStaff`]) live through the years of the database. They start with opening rows for the
//! salaries of the month before the calendar and with the payroll history of the year before it.
//! They are hired on Mondays with the notice J3001005 filed, take their annual vacation (24
//! calendar days a year in one or two parts, most of them in summer), fall ill (more in winter),
//! get a raise in March and leave with compensation for unused vacation. The gig specialists and
//! the civil-law contractors sign a contract a year and an act a month, paid within five days.
//!
//! The monthly payroll and the wages of the month before remain the story's routine for the whole
//! organization (`super::calculate`, the parts «Зарплата попереднього місяця»). They pay the volume
//! employees too, from the current account, where the master data (`mod-demo`) puts the money for a
//! year of their pay. The parts here pay only what the story does not: the salaries of the month
//! before the calendar, the vacation pay, the compensation on dismissal and the acts. Every payment
//! leaves its ПДФО and ВЗ due on its day ([`super::owe_withheld`]) for the cash module; a payment
//! that the money on the account does not cover waits for a later day.
//!
//! The parts also work on their own: if the master data has no `vol.staff`, the setup creates the
//! people of the template's [`Profile::fallback`] itself (and the money for their pay, with its own
//! opening document) and publishes them as `vol.staff`.
//!
//! | Stage | Order | Part |
//! |---|---:|---|
//! | setup | [`RESERVE_POLICY_ORDER`] | the vacation reserve of an employer that is not a micro-enterprise, before the policy of the master data ([`vacation_reserve_policy`]) |
//! | setup | [`Profile::setup_order`] | the people (if none), the opening salaries, the payroll history, the contracts of the gig specialists and the contractors ([`staff::setup`]) |
//! | day | [`DAY_ORDER`] | the month's plan and the day's events, the advance, the payments due ([`hr::day`]) |
//! | month | [`ADVANCE_TAXES_ORDER`] | for a whole month, after its payroll: the ПДФО and ВЗ the payroll adds to the share of the advance payouts ([`hr::advance_taxes`]) |
//!
//! All random choices come from the named streams `payroll.*` of [`Demo::rng`]; the state between
//! days is the session value [`hr::STATE`].

mod hr;
mod staff;

use engine::demo::{Demo, DemoPart};
use engine::prelude::*;

pub(crate) use hr::{SLACK, pay_kept};
pub(crate) use staff::schedule_units;

/// The order of the Day part in every template.
pub const DAY_ORDER: u32 = 560;

/// The order of the vacation reserve's setup part ([`vacation_reserve_policy`]). It comes before
/// the master data part that sets the policy from the sections the modules left (the IT company 10,
/// the bakery 20, the trading companies 30).
pub const RESERVE_POLICY_ORDER: u32 = 5;

/// The vacation reserve percentage of a volume database, taken of the month's wage fund with the
/// ЄСВ (НП(С)БО 11 п. 13 абз. 2: the year's planned vacation pay over the planned wage fund). The
/// annual vacation of 24 calendar days (ст. 6 Закону «Про відпустки») is about one month in twelve,
/// 1 / 12 ≈ 8.3 %. This is demo data, not a norm.
const RESERVE_PERCENT: &str = "8.3";

/// The templates of the legal entities with employees ([`vacation_reserve_policy`]; the sole
/// proprietor keeps no reserve).
const RESERVE_TEMPLATES: [&str; 4] = [
    "demo_trade",
    "demo_trade_retail",
    "demo_production",
    "demo_it_diia",
];

/// The order of the Month part for the taxes of the advance payouts ([`hr::advance_taxes`]). It
/// runs after the month's payroll in every template (trade 510, the bakery 220, the IT company 290,
/// the sole proprietor 130) and after the story's last «Сплата податків» of the trading year (540);
/// the mod-cash part 990 pays what it leaves due.
pub const ADVANCE_TAXES_ORDER: u32 = 600;

/// The taxes of a salary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taxes {
    /// ПДФО 18 %, ВЗ 5 %, ЄСВ 22 % of the salary.
    General,
    /// A resident of Дія Сіті: ПДФО 5 %, ВЗ 5 %, ЄСВ 22 % of the minimum wage (ПКУ пп. 167.1.1,
    /// Закон № 2464-VI ч. 14¹ ст. 8 — unverified).
    DiiaCity,
}

/// A position of the people created when the master data has none (full scale).
pub struct Spec {
    pub code: &'static str,
    pub name: &'static str,
    /// Класифікатор професій ДК 003:2010 (перевірити за назвою посади).
    pub classifier: &'static str,
    pub count: u32,
    /// The monthly salary (the monthly rate of a gig specialist, a contractor), hryvnias.
    pub pay: (i64, i64),
    pub account: engine::acc::AnyAccount,
    /// Per mille of women.
    pub female: u32,
    pub kind: engine::demo::vol::StaffKind,
    /// The role of the story's division (`division.sales`, …); if empty, the volume people's
    /// division.
    pub division: &'static str,
}

/// The HR profile of a template.
pub struct Profile {
    pub template: &'static str,
    /// The order of the setup part: after the master data, the story's opening and its history,
    /// before the staffing table (setup 200).
    pub setup_order: u32,
    pub taxes: Taxes,
    /// The day of the month on which the previous month's ЄСВ is paid.
    pub esv_day: u32,
    /// The account the opening rows are balanced through (the result of the years before; the
    /// proprietor's capital of a sole proprietor).
    pub equity: engine::acc::AnyAccount,
    /// Hires and dismissals a year, per mille of the headcount.
    pub hires: u32,
    pub dismissals: u32,
    /// A raise is rounded to this many hryvnias.
    pub round: i64,
    pub fallback: &'static [Spec],
}

use engine::demo::vol::StaffKind::{Contractor, Gig, Staff};

#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step; grouping them is a separate refactor"
)]
const fn spec(
    code: &'static str,
    name: &'static str,
    classifier: &'static str,
    count: u32,
    pay: (i64, i64),
    account: engine::acc::AnyAccount,
    female: u32,
    division: &'static str,
) -> Spec {
    Spec {
        code,
        name,
        classifier,
        count,
        pay,
        account,
        female,
        kind: Staff,
        division,
    }
}

const TRADE_PEOPLE: &[Spec] = &[
    spec(
        "vol_sales_agent",
        "Торговельний агент",
        "3422",
        10,
        (15_000, 28_000),
        engine::acc::SELLING_EXPENSES.any(),
        500,
        "division.sales",
    ),
    spec(
        "storekeeper",
        "Комірник",
        "4131",
        4,
        (13_000, 17_000),
        engine::acc::SELLING_EXPENSES.any(),
        300,
        "division.store",
    ),
    spec(
        "vol_loader",
        "Вантажник",
        "9333",
        6,
        (9_000, 12_000),
        engine::acc::SELLING_EXPENSES.any(),
        0,
        "division.store",
    ),
    spec(
        "driver",
        "Водій автотранспортних засобів",
        "8322",
        4,
        (14_000, 18_000),
        engine::acc::SELLING_EXPENSES.any(),
        0,
        "division.store",
    ),
    spec(
        "accountant",
        "Бухгалтер",
        "3433",
        3,
        (18_000, 25_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        900,
        "division.admin",
    ),
    spec(
        "vol_typist",
        "Оператор комп'ютерного набору",
        "4113",
        2,
        (11_000, 14_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        800,
        "division.admin",
    ),
    spec(
        "vol_marketer",
        "Маркетолог",
        "2419.2",
        2,
        (20_000, 30_000),
        engine::acc::SELLING_EXPENSES.any(),
        600,
        "division.sales",
    ),
];

const RETAIL_PEOPLE: &[Spec] = &[
    spec(
        "vol_sales_agent",
        "Торговельний агент",
        "3422",
        6,
        (15_000, 28_000),
        engine::acc::SELLING_EXPENSES.any(),
        500,
        "division.sales",
    ),
    spec(
        "storekeeper",
        "Комірник",
        "4131",
        3,
        (13_000, 17_000),
        engine::acc::SELLING_EXPENSES.any(),
        300,
        "division.store",
    ),
    spec(
        "vol_loader",
        "Вантажник",
        "9333",
        3,
        (9_000, 12_000),
        engine::acc::SELLING_EXPENSES.any(),
        0,
        "division.store",
    ),
    spec(
        "accountant",
        "Бухгалтер",
        "3433",
        2,
        (18_000, 25_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        900,
        "division.admin",
    ),
    spec(
        "vol_shop_seller",
        "Продавець продовольчих товарів",
        "5220",
        8,
        (11_000, 14_000),
        engine::acc::SELLING_EXPENSES.any(),
        800,
        "division.sales",
    ),
    spec(
        "vol_cashier",
        "Касир торговельного залу",
        "4211",
        4,
        (11_000, 13_000),
        engine::acc::SELLING_EXPENSES.any(),
        900,
        "division.sales",
    ),
];

const PRODUCTION_PEOPLE: &[Spec] = &[
    spec(
        "vol_baker",
        "Пекар",
        "7412",
        26,
        (13_000, 19_000),
        engine::acc::OVERHEADS.any(),
        400,
        "division.shop",
    ),
    spec(
        "vol_packer",
        "Пакувальник",
        "9322",
        8,
        (10_000, 12_500),
        engine::acc::OVERHEADS.any(),
        700,
        "division.shop",
    ),
    spec(
        "vol_driver",
        "Водій автотранспортних засобів",
        "8322",
        10,
        (14_000, 18_000),
        engine::acc::SELLING_EXPENSES.any(),
        0,
        "division.admin",
    ),
    spec(
        "vol_technologist",
        "Інженер-технолог",
        "2149.2",
        2,
        (22_000, 30_000),
        engine::acc::OVERHEADS.any(),
        600,
        "division.shop",
    ),
    spec(
        "vol_storekeeper",
        "Комірник",
        "4131",
        4,
        (13_000, 16_000),
        engine::acc::OVERHEADS.any(),
        300,
        "division.shop",
    ),
    spec(
        "vol_cleaner",
        "Прибиральник службових приміщень",
        "9132",
        3,
        (9_000, 10_500),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        900,
        "division.admin",
    ),
    spec(
        "vol_accountant",
        "Бухгалтер",
        "3433",
        2,
        (18_000, 24_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        900,
        "division.admin",
    ),
];

const FOP3_PEOPLE: &[Spec] = &[
    spec(
        "vol_designer",
        "Дизайнер-виконавець",
        "3471",
        3,
        (16_000, 26_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        600,
        "",
    ),
    spec(
        "vol_project_manager",
        "Менеджер (управитель) проєктів",
        "1475.4",
        1,
        (22_000, 30_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        500,
        "",
    ),
    spec(
        "vol_typist",
        "Оператор комп'ютерного набору",
        "4113",
        1,
        (11_000, 14_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        800,
        "",
    ),
];

const IT_PEOPLE: &[Spec] = &[
    spec(
        "vol_developer",
        "Інженер-програміст",
        "2132.2",
        80,
        (60_000, 140_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        250,
        "division.office",
    ),
    spec(
        "vol_tester",
        "Фахівець з тестування програмного забезпечення",
        "2139.2",
        16,
        (45_000, 90_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        450,
        "division.office",
    ),
    spec(
        "vol_analyst",
        "Аналітик комп'ютерних систем",
        "2131.2",
        8,
        (60_000, 110_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        500,
        "division.office",
    ),
    spec(
        "vol_project_manager",
        "Менеджер (управитель) проєктів",
        "1475.4",
        8,
        (70_000, 120_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        500,
        "division.office",
    ),
    spec(
        "vol_hr",
        "Менеджер (управитель) з персоналу",
        "1232",
        4,
        (40_000, 60_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        900,
        "division.office",
    ),
    spec(
        "vol_accountant",
        "Бухгалтер",
        "3433",
        4,
        (35_000, 50_000),
        engine::acc::ADMINISTRATIVE_EXPENSES.any(),
        900,
        "division.office",
    ),
    Spec {
        kind: Gig,
        ..spec(
            "vol_gig",
            "Гіг-спеціаліст (розроблення програмного забезпечення)",
            "",
            60,
            (50_000, 120_000),
            engine::acc::ADMINISTRATIVE_EXPENSES.any(),
            250,
            "division.office",
        )
    },
    Spec {
        kind: Contractor,
        ..spec(
            "vol_contractor",
            "Виконавець робіт за договором ЦПХ",
            "",
            7,
            (30_000, 70_000),
            engine::acc::ADMINISTRATIVE_EXPENSES.any(),
            500,
            "division.office",
        )
    },
];

/// The profiles of the templates with people on the payroll.
pub const PROFILES: [Profile; 5] = [
    Profile {
        template: "demo_trade",
        setup_order: 105,
        taxes: Taxes::General,
        esv_day: 15,
        equity: engine::acc::RETAINED_PROFIT.any(),
        hires: 260,
        dismissals: 150,
        round: 100,
        fallback: TRADE_PEOPLE,
    },
    Profile {
        template: "demo_trade_retail",
        setup_order: 105,
        taxes: Taxes::General,
        esv_day: 15,
        equity: engine::acc::RETAINED_PROFIT.any(),
        hires: 300,
        dismissals: 180,
        round: 100,
        fallback: RETAIL_PEOPLE,
    },
    Profile {
        template: "demo_production",
        setup_order: 105,
        taxes: Taxes::General,
        esv_day: 15,
        equity: engine::acc::RETAINED_PROFIT.any(),
        hires: 320,
        dismissals: 240,
        round: 100,
        fallback: PRODUCTION_PEOPLE,
    },
    Profile {
        template: "demo_fop3",
        setup_order: 45,
        taxes: Taxes::General,
        esv_day: 15,
        equity: engine::acc::SHARE_CAPITAL.any(),
        hires: 200,
        dismissals: 100,
        round: 100,
        fallback: FOP3_PEOPLE,
    },
    Profile {
        template: "demo_it_diia",
        setup_order: 85,
        taxes: Taxes::DiiaCity,
        esv_day: 20,
        equity: engine::acc::RETAINED_PROFIT.any(),
        hires: 440,
        dismissals: 220,
        round: 1000,
        fallback: IT_PEOPLE,
    },
];

/// The profile of the running template.
pub fn profile(demo: &Demo<'_, '_>) -> Result<&'static Profile> {
    PROFILES
        .iter()
        .find(|p| p.template == demo.template)
        .ok_or_else(|| {
            Error::internal(format!(
                "демо-шаблон {}: немає профілю кадрів",
                demo.template
            ))
        })
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    for template in RESERVE_TEMPLATES {
        m.demo(
            DemoPart::setup(
                template,
                RESERVE_POLICY_ORDER,
                "Обсяг: забезпечення виплат відпусток в обліковій політиці",
                vacation_reserve_policy,
            )
            .volume(),
        );
    }
    for p in &PROFILES {
        m.demo(
            DemoPart::setup(
                p.template,
                p.setup_order,
                "Обсяг: працівники, зарплата місяця перед початком, історія нарахувань, договори гіг-спеціалістів і підрядників",
                staff::setup,
            )
            .volume(),
        )
        .demo(DemoPart::day(
            p.template,
            DAY_ORDER,
            "Обсяг: прийняття, відпустки, лікарняні, підвищення, звільнення, аванс, акти й виплати дня",
            hr::day,
        ))
        .demo(
            DemoPart::month(
                p.template,
                ADVANCE_TAXES_ORDER,
                "Обсяг: ПДФО і ВЗ виплат авансу, донараховані відомістю місяця",
                hr::advance_taxes,
            )
            .volume(),
        );
    }
}

/// Sets the policy section of a volume database whose organization is an employer outside the micro
/// category (the volume makes it a small or medium enterprise): the vacation reserve on 471 with
/// its percentage ([`RESERVE_PERCENT`]). Only a micro-enterprise or a non-entrepreneurial society
/// may do without the reserve (НП(С)БО 25 розд. I п. 7; `policy.set` rejects turning it off for an
/// employer that must keep it). For a micro-enterprise this does nothing, and the story's policy
/// stays.
fn vacation_reserve_policy(demo: &mut Demo<'_, '_>) -> Result<()> {
    let from = demo.policy_from()?;
    // The templates are legal entities with employees ([`RESERVE_TEMPLATES`]): the category of the
    // year decides.
    let micro =
        engine::year_frame::category::of_year(&demo.ctx.read(), &demo.org, kernel::Year::of(from))?
            .micro();
    if micro {
        return Ok(());
    }
    let f = crate::model::policy::PayrollPolicy::F;
    let value = engine::typed::Body::new()
        .set(f.vacation_reserve, true)
        .set(
            f.vacation_reserve_percent,
            RESERVE_PERCENT
                .parse::<kernel::Percent>()
                .map_err(|e| Error::internal(format!("відсоток забезпечення відпусток: {e}")))?,
        );
    demo.push(
        "policy.sections",
        ReserveSection {
            section: crate::model::policy::POLICY_KEY,
            value: value.into(),
        },
    )
}

/// A section of the policy left for the policy part of the master data (`policy.sections`,
/// `[{section, value}]`).
#[derive(serde::Serialize)]
struct ReserveSection {
    section: &'static str,
    value: Value,
}

/// `amount × per_mille / 1000`, to kopecks.
pub fn per_mille(amount: Amount, per_mille: u32) -> Amount {
    amount.mul_dec(Decimal::from(per_mille) / Decimal::from(1000))
}

/// `amount` rounded to whole `step` hryvnias.
pub fn round_to(amount: Amount, step: i64) -> Amount {
    let step = Decimal::from(step.max(1));
    Amount::new((amount.decimal() / step).round_dp_with_strategy(0, kernel::ROUNDING) * step)
}
