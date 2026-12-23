//! The demo year of «ТОВ «Приклад Трейд»» (templates `demo_trade` and `demo_trade_retail`): a
//! wholesaler of sugar, coffee and tea, a VAT payer that uses FIFO.
//!
//! The operations and the numbers are computed by hand, not taken from the program.
//!
//! Outline of the year:
//! * opening balances on 31.12 of the previous year: money, goods, a customer debt and a supplier
//!   debt with VAT, December payroll and taxes payable, last year's profit tax, a car in use since
//!   2023, equity;
//! * every month: a purchase of goods and the office rent; sales of goods with delivery to
//!   «Альфа-Маркет» (invoice → sale → tax invoice, payments «на підставі» the invoice; the
//!   suppliers are paid «на підставі» the receipts) and to a sole proprietor (from June also to
//!   «Бета-Опт», with partial payments); payments, the bank fee, first-event tax invoices
//!   registered in ЄРПН, incoming tax invoices, the СЕА top-up, payroll with the wages and taxes
//!   paid in the next month, and the month closing;
//! * once a year: fixed assets and low-value assets, a currency purchase and an import contract in
//!   USD with a prepayment and customs VAT, a customer prepayment, a transfer between warehouses, a
//!   customer return, a stock count with a shortage and a surplus, a backdated correction of a
//!   closed period, a business trip with per diem above the norm, a vacation, a sick leave, a hire,
//!   a dismissal, a retroactive salary raise, the sale of a car whose tax invoice is suspended in
//!   ЄРПН and then explained, February's bank statement imported from a 1CClientBankExchange file,
//!   a sale to the landlord offset against the rent, a return of goods to the supplier, who adjusts
//!   its tax invoice, a tax invoice registered late with a penalty (its month is closed
//!   afterwards), warehouse upkeep (93);
//! * the year is closed at the end.
//!
//! The current year is seeded from January to the last finished month (`templates`). Those months
//! are closed (except November, whose tax invoice is registered only in December), but the year is
//! not. The wages and taxes of the last month are payable, as in a real company on the day of
//! seeding.
//!
//! This file holds the company, its policy and rates, the master data in the core catalogs and the
//! opening balances; the operations are the modules' parts (`setup/demo/`). The timeline (the parts
//! marked «retail» run only in `demo_trade_retail`):
//!
//! | Stage | Order | Module | Part |
//! |---|---:|---|---|
//! | setup | 5 | payroll | volume: in the policy section «payroll», the vacation reserve of 8,3 % of an employer outside the micro category (НП(С)БО 25 розд. I п. 7) |
//! | setup | 10 | demo | the previous year's minimum wage, for the averages |
//! | setup | 13 | cash | tax payee details: the real accounts from the lists of ГУ ДПС у м. Києві for the district of the address |
//! | setup | 15 | cash | the bank statement month |
//! | setup | 20 | trade | the policy section «item_accounts» (the goods accounts) |
//! | setup | 25 | closing | volume: in the policy section «closing», the decision without tax differences |
//! | setup | 30 | demo | the policy, the rates, the master data |
//! | setup | 35 | demo | volume: the profile's master data (`volume::trade`, `volume::retail`) |
//! | setup | 40 | vat | the VAT payer's data table |
//! | setup | 50 | payroll | the opening rows for the December payroll and its taxes |
//! | setup | 60 | vat | the opening row for December's VAT |
//! | setup | 62 | payroll | the opening vacation balances: the working years before the start of accounting are used up |
//! | setup | 70 | closing | the opening row for the previous year's profit tax |
//! | setup | 80 | demo | the opening balances |
//! | setup | 90 | assets | the car's opening |
//! | setup | 100 | payroll | the previous year's payroll, for the averages |
//! | setup | 105 | payroll | volume: the people (if the master data has none), the salaries of the month before the calendar, the previous year's payroll history, the contracts of the gig specialists and contractors |
//! | setup | 110 | retail | retail: the shop |
//! | setup | 200 | payroll | the staffing table in force from the first month (by the order dated the day of the opening balances) |
//! | setup | 205 | vat | volume: the codes of the volume goods and services in the VAT payer's data table |
//! | setup | 990 | demo | the demo people in the seeded roles, password `demo` (`people.rs`) |
//! | setup | 991 | retail | retail: the demo person in the role «Бухгалтер роздробу», password `demo` (`mod-retail/src/setup/demo.rs`) |
//! | day | 905 | vat | volume: the suppliers' tax invoices for the volume receipts, registered that day |
//! | day | 5 | demo | volume: the rates of a month that the database reaches after its creation |
//! | day | 280 | trade | volume: the day's purchases: goods by the reorder rule, services, a return to a supplier (`mod-trade/src/setup/demo/volume.rs`) |
//! | day | 300 | trade | volume: the day's customer invoices, sales and returns |
//! | day | 560 | payroll | volume: hires with the notice J3001005, vacations, sick leaves, the March raise; on the last working day of the 1st–15th, the dismissals and the accrual of the first half of the month (the advance), paid on the 20th (to the people leaving, on the day itself); the acts of the gig specialists and contractors, their payments |
//! | month | 10 | trade | 2nd: the invoice to «Альфа-Маркет» |
//! | month | 20 | payroll | July: the vacation and its pay |
//! | month | 30 | cash | the taxes are paid |
//! | month | 40 | cash | September: the advance for the business trip |
//! | month | 50 | payroll | October: the retroactive raise |
//! | month | 60 | cash | March: the currency purchase |
//! | month | 62 | payroll | October: the internal check of the military lists and the reconciliation with the ТЦК (if anyone is on military registration) |
//! | month | 70 | inventory | April: the transfer between warehouses |
//! | month | 80 | cash | March: the import prepayment, the prepayment from «Альфа-Маркет» |
//! | month | 90 | trade | September: the return to the supplier |
//! | month | 100 | cash | 4th: «Альфа-Маркет» pays the rest for the previous month |
//! | month | 110 | payroll | 5th: the previous month's wages, ПДФО and ВЗ due (volume: on the 5th itself, in the open month too) |
//! | month | 120 | cash | the taxes are paid |
//! | month | 130 | trade | 5th, 6th: the goods and the rent |
//! | month | 140 | trade | retail: the shop's goods |
//! | month | 150 | retail | retail: the transfers to the shop, the Z-report |
//! | month | 160 | cash | retail: acquiring, cash collection |
//! | month | 170 | cash | September: the trip's advance report |
//! | month | 180 | cash | 8th, 9th: «Бета-Опт» pays the rest; January: the opening debts |
//! | month | 190 | payroll | February: the driver is hired |
//! | month | 200 | assets | January: the fixed assets are received and commissioned |
//! | month | 210 | closing | March: the previous year's profit tax due; from the second year, the closing's accrual, and the quarters if the payer is quarterly |
//! | month | 220 | cash | the taxes are paid |
//! | month | 230 | trade | July: the March receipt is corrected |
//! | month | 240 | trade | 12th: the sale to «Альфа-Маркет» |
//! | month | 250 | cash | April: the customs payment |
//! | month | 260 | trade | April: the import receipt and its customs declaration (the import VAT) |
//! | month | 280 | trade | August: the sale to «Офіс-Центр» |
//! | month | 290 | payroll | 15th: ЄСВ due (volume: on the 15th itself) |
//! | month | 300 | cash | the taxes are paid |
//! | month | 310 | trade | May: the customer return |
//! | month | 320 | assets | February: the low-value assets |
//! | month | 330 | cash | March: the cash withdrawal |
//! | month | 340 | trade | 18th: the sale to «Бета-Опт» |
//! | month | 350 | payroll | November: the sick leave |
//! | month | 355 | cash | November: the Pension Fund finances the sick pay from the 6th day (Дт 311 Кт 378) |
//! | month | 360 | vat | 20th: the previous month's VAT due |
//! | month | 370 | cash | the VAT is paid; January: «Техноцентр» is paid |
//! | month | 380 | trade | 20th: the sale to the sole proprietor |
//! | month | 390 | vat | December: the late registration, November is closed |
//! | month | 400 | cash | stationery, the final import payment, warehouse upkeep |
//! | month | 410 | assets | October: the car is sold |
//! | month | 420 | cash | October: the car is paid for |
//! | month | 430 | cash | 25th, 26th: the customers pay, the goods are paid for; February: the bank statement |
//! | month | 440 | trade | August: the debts are offset |
//! | month | 450 | cash | 26th, 27th: the rent is paid, the bank fee |
//! | month | 460 | cash | retail: the shop's goods are paid for |
//! | month | 465 | inventory | June: the stock count (the shortage beyond the norms comes before the month's tax invoices) |
//! | month | 470 | vat | 28th: the tax invoices, the suppliers' tax invoices |
//! | month | 480 | cash | the СЕА top-up |
//! | month | 490 | vat | registration in ЄРПН |
//! | month | 495 | vat | volume: all tax invoices and adjustments of the month are registered |
//! | month | 510 | payroll | last day: the dismissal, the month's payroll, the final settlement |
//! | month | 520 | cash | the taxes are paid |
//! | month | 530 | payroll | November: the dismissal compensation is paid |
//! | month | 540 | cash | the taxes are paid |
//! | day | 260 | retail | retail: volume: the transfers into the shops and the shops' Z-reports |
//! | day | 700 | cash | volume: customers pay according to their profiles (cash: `vol.receivables`) |
//! | day | 710 | cash | volume: suppliers are paid once payment is due and the money is there (cash: `vol.payables`) |
//! | day | 730 | cash | volume: business trips and advance reports, purchases for cash, the cash handed in |
//! | day | 740 | cash | retail: volume: the shops' cash collected, the card sales reimbursed |
//! | day | 750 | cash | volume: the open month of a day cutoff: the taxes due by the running day are paid on it |
//! | month | 545 | closing | volume, from the second year: the reserve for doubtful debts (January: the policy; the last day of every quarter: the act of the debts overdue by 90 days) |
//! | month | 560 | cash | volume, last day: the fee of the second bank account |
//! | month | 905 | cash | volume, on the 5th of the open month: the taxes on the previous month's wages are paid that day |
//! | month | 915 | cash | volume, on the 15th of the open month: the ЄСВ still due is paid that day |
//! | month | 920 | cash | volume, on the 20th of the open month: the ЄСВ and the ПДФО of Дія Сіті still due are paid that day |
//! | month | 600 | payroll | volume, a full month, after its payroll: the ПДФО and ВЗ that the payroll adds to the share of the advance payouts, due on their days |
//! | month | 990 | cash | volume, a full month: the taxes still due on its days after the story's last «Сплата податків» are paid on their dates |
//! | month | 995 | regforms | in the last seeded month: the reports of the seeded periods whose filing deadline is before the day the database is created are marked «подано» on that deadline, because the demo accountant files on time |
//! | setup | 115 | retail | retail: volume: the three shops, their cash desks, ПРРО and assortment |
//!
//! The volume parts for assets and stock (`volume` modes only; the stage `day` runs on every day of
//! the calendar):
//!
//! | Stage | Order | Module | Part |
//! |---|---:|---|---|
//! | day | 615 | assets | volume: on the first day, the fixed assets already in use at the start (dated the day before); receipts, commissioning and liquidations of assets |
//! | day | 645 | inventory | volume: transfers between warehouses |
//! | day | 646 | inventory | volume: the May and November stock counts |

use chrono::{Datelike, NaiveDate};
use engine::demo::{Demo, DemoPart, Volume, id_of};
use engine::kinds::Employee;
use engine::prelude::*;
use engine::vat::VatRate;

use super::cards::{self, *};
use super::volume;
use super::{DEMO_TRADE, DEMO_TRADE_RETAIL};

/// The two templates of the trading year.
const TEMPLATES: [&str; 2] = [DEMO_TRADE, DEMO_TRADE_RETAIL];

/// ЄДРПОУ of the demo company (a fictitious code).
pub const ORG_EDRPOU: &str = "34554325";
/// Name of the demo company.
pub const ORG_NAME: &str = "ТОВ «Приклад Трейд»";

/// IBANs of the demo accounts (fictitious).
pub const CURRENT_IBAN: &str = "UA933000010000026001000000001";
pub const SEA_IBAN: &str = "UA733000010000026003000000002";
pub const USD_IBAN: &str = "UA983000010000026004000000003";

/// An employee of the demo company.
#[derive(Debug, Clone, Copy)]
pub struct Staff {
    /// The role of the card (`employee.<role>`, `name.<role>`).
    pub role: &'static str,
    pub name: &'static str,
    /// Code of the position (seeded by payroll; `driver` is created by the demo).
    pub position: &'static str,
    /// Monthly salary at the start of the year.
    pub salary: &'static str,
    pub expense_account: &'static str,
    /// Fictional, with a correct check digit. The person card takes the birth date from the first
    /// five digits and the sex from the ninth (odd: male), so every employee has their own code:
    /// the birth dates are distinct, and the sex matches the name.
    pub rnokpp: &'static str,
    /// Hire date before the demo year; `None` if the employee is hired during the year by an order.
    pub hired: Option<&'static str>,
}

/// The staff of the demo company.
pub const EMPLOYEES: [Staff; 5] = [
    Staff {
        role: "director",
        name: "Бондаренко Олег Іванович",
        position: "director",
        salary: "30000",
        expense_account: "92",
        rnokpp: "2637121410",
        hired: Some("2019-03-01"),
    },
    Staff {
        role: "accountant",
        name: "Шевченко Марія Петрівна",
        position: "chief_accountant",
        salary: "22000",
        expense_account: "92",
        rnokpp: "2945435740",
        hired: Some("2020-09-01"),
    },
    Staff {
        role: "manager",
        name: "Ткаченко Андрій Васильович",
        position: "manager",
        salary: "20000",
        expense_account: "93",
        rnokpp: "3208546130",
        hired: Some("2022-04-11"),
    },
    Staff {
        role: "storekeeper",
        name: "Мельник Ольга Сергіївна",
        position: "storekeeper",
        salary: "16000",
        expense_account: "93",
        rnokpp: "3438112862",
        hired: Some("2023-06-01"),
    },
    Staff {
        role: "driver",
        name: "Кравчук Денис Олегович",
        position: "driver",
        salary: "12000",
        expense_account: "93",
        rnokpp: "3597359350",
        hired: None,
    },
];

/// The date on which the story hires the employee without a hire date (the driver: 9 February, the
/// order of `mod-payroll/src/setup/demo/trade.rs` `hire_driver`). A database whose first month is
/// later has him hired before the start of accounting.
pub const HIRE_MONTH: u32 = 2;
pub const HIRE_DAY: u32 = 9;

/// The employee is hired by an order of the story (no date of hire in [`EMPLOYEES`]).
fn hired_by_order(role: &str) -> bool {
    EMPLOYEES
        .iter()
        .any(|s| s.role == role && s.hired.is_none())
}

/// Index of an employee in [`EMPLOYEES`].
pub mod staff {
    pub const DIRECTOR: usize = 0;
    pub const ACCOUNTANT: usize = 1;
    pub const MANAGER: usize = 2;
    pub const STOREKEEPER: usize = 3;
    pub const DRIVER: usize = 4;
}

/// Minimum wage of 2024 (Закон України «Про Державний бюджет України на 2024 рік», ст. 8): the
/// averages of a demo year 2025 look back to months of 2024, which the built-in regulatory
/// parameters (from 2025) do not cover. Added only if no value is set.
pub const HISTORY_MIN_WAGE: [(&str, &str); 2] =
    [("2024-01-01", "7100.00"), ("2024-04-01", "8000.00")];

/// Legal basis of [`HISTORY_MIN_WAGE`].
const HISTORY_MIN_WAGE_LAW: &str = "Закон про Держбюджет-2024, ст. 8";

/// Official exchange rate UAH per USD set on the 1st of month `m`: 41.00 + 0.10 × (m − 1).
pub fn usd_rate(month: u32) -> Result<Rate> {
    super::rate(
        kernel::Currency::USD,
        super::kopecks(4100 + 10 * i64::from(month.saturating_sub(1))),
    )
}

/// The rate on the 1st of a month of a volume database: the growth of [`usd_rate`] continued over
/// the years, 41.00 + 0.10 × the number of months since January of the first year (the story year).
pub fn usd_rate_of(period: Period) -> Result<Rate> {
    let months = Period::new(super::FIRST_YEAR, 1)
        .map(|jan| jan.months_until(period).max(0))
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or(0);
    // saturate: demo database: the generator's own value, not an accounting fact
    usd_rate(u32::try_from(months).unwrap_or(0) + 1)
}

/// The rate points of a month of a volume database (the Day part of the later months).
fn usd_points(period: Period) -> Result<Vec<(NaiveDate, Rate)>> {
    Ok(vec![(period.first_day(), usd_rate_of(period)?)])
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    // Every part for both templates, one part after another (in the order of the registry).
    let parts = [
        DemoPart::setup(
            "",
            10,
            "Мінімальна зарплата попереднього року",
            history_params,
        ),
        DemoPart::setup(
            "",
            30,
            "Політика, курси, контрагенти, номенклатура, рахунки, працівники, основні засоби",
            master,
        ),
        DemoPart::setup("", 80, "Залишки на початок року", opening),
        DemoPart::day(
            "",
            5,
            "Обсяг: курс НБУ місяця, не засіяного зі створенням бази",
            rates,
        ),
    ];
    for part in parts {
        for template in TEMPLATES {
            m.demo(DemoPart { template, ..part });
        }
    }
}

/// The rates of a month that the database reaches after its creation (`demo.extend`).
fn rates(demo: &mut Demo<'_, '_>) -> Result<()> {
    volume::rates_of_month(demo, "USD", usd_points)?;
    volume::rates_month_done(demo)
}

/// The trading company (`demo_trade`): in a volume mode a small enterprise
/// ([`volume::trade::size`]).
pub(super) fn organization(
    ctx: &mut WriteCtx<'_>,
    mode: Volume,
    start: Option<NaiveDate>,
) -> Result<Id> {
    let story = u32::try_from(EMPLOYEES.len()).map_err(Error::internal)?;
    card(
        ctx,
        mode.is_on().then(|| volume::trade::size(mode, story)),
        start,
    )
}

/// The trading company with the shops (`demo_trade_retail`, [`volume::retail::size`]).
pub(super) fn organization_retail(
    ctx: &mut WriteCtx<'_>,
    mode: Volume,
    start: Option<NaiveDate>,
) -> Result<Id> {
    let story = u32::try_from(EMPLOYEES.len()).map_err(Error::internal)?;
    card(
        ctx,
        mode.is_on().then(|| volume::retail::size(mode, story)),
        start,
    )
}

fn card(
    ctx: &mut WriteCtx<'_>,
    size: Option<volume::Size>,
    start: Option<NaiveDate>,
) -> Result<Id> {
    // The tax office of the registration (Голосіївський р-н м. Києва) for the reports to ДПС.
    let office = ctx
        .catalog_by_code(TaxOfficeCatalog::CODE, "2650")?
        .map(|o| o.id);
    // The kinds of activity: classes of the core classifier `kved` (ДК 009:2010).
    let activities = crate::scenario::activities(&ctx.read(), &["46.37"])?;
    let f = OrganizationData::F;
    let data = Body::new()
        .set(
            f.full_name,
            "Товариство з обмеженою відповідальністю «Приклад Трейд»".into(),
        )
        .set(
            f.edrpou,
            super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, ORG_EDRPOU)?,
        )
        .set(
            f.ipn,
            super::requisite(engine::meta::FieldCheck::Ipn, "345543226548")?,
        )
        .set(f.vat_payer, true)
        .set(f.tax_system, OrgTaxSystem::General)
        .set(
            f.address,
            Address::from_text("03150, м. Київ, Голосіївський р-н, вул. Прикладна, 1, оф. 12"),
        )
        .set(f.zip, "03150".into())
        .opt(f.tax_office, office.map(Ref::new))
        .set(f.koatuu, "8036100000".into())
        .set(f.phone, "+380445550123".into())
        .set(f.email, "office@pryklad-treid.example.com".into())
        .set(f.director, EMPLOYEES[staff::DIRECTOR].name.into())
        .set(
            f.director_rnokpp,
            super::requisite(
                engine::meta::FieldCheck::Rnokpp,
                EMPLOYEES[staff::DIRECTOR].rnokpp,
            )?,
        )
        .set(f.accountant, EMPLOYEES[staff::ACCOUNTANT].name.into())
        .set(
            f.accountant_rnokpp,
            EMPLOYEES[staff::ACCOUNTANT].rnokpp.into(),
        )
        // Codes for the header of the financial statements (forms № 1-м, № 2-м). The КАТОТТГ is
        // that of the Голосіївський district of Kyiv, matching the address 03150 and the КОАТУУ:
        // for Kyiv the card holds the code of a city district, not of the whole city.
        .set(
            f.katottg,
            kernel::Katottg::parse("UA80000000000126643")
                .map_err(|e| Error::internal(e.message()))?,
        )
        .set(f.territory, "м. Київ".into())
        .set(f.kopfg, "240".into())
        .set(
            f.legal_form,
            "Товариство з обмеженою відповідальністю".into(),
        )
        .table(crate::scenario::ACTIVITIES, activities)
        // The category of ст. 2 ч. 2 Закону № 996-XIV by the demo figures: assets on 31.12 of the
        // previous year ≈ 1,8 млн грн (≤ 350 000 € × 47,0635 = 16 472 225 грн) and 4–5 employees (≤
        // 10), so it is a micro-enterprise by two criteria of three (the revenue of the demo year,
        // ≈ 4,5 млн грн, is also ≤ 700 000 € × 47,0635 = 32 944 450 грн). It may do without the
        // vacation reserve (НП(С)БО 25 розд. I п. 7) and keeps the statements of a small
        // enterprise, which it chose (forms № 1-м, № 2-м: ст. 11 lets a micro-enterprise compile a
        // fuller set).
        .set(f.enterprise_category, EnterpriseCategory::Micro)
        .set(f.reporting_framework, ReportingFramework::Small)
        .set(
            f.employees,
            i64::try_from(EMPLOYEES.len()).map_err(Error::internal)?,
        );
    let data = match size {
        Some(size) => volume::sized(data, &size),
        None => data,
    };
    crate::scenario::organization(ctx, ORG_EDRPOU, ORG_NAME, data, start)
}

/// Regulatory values the averages of the demo year need for the previous year and the built-in
/// parameters lack (see [`HISTORY_MIN_WAGE`]).
fn history_params(demo: &mut Demo<'_, '_>) -> Result<()> {
    let mut missing = Vec::new();
    for (from, value) in HISTORY_MIN_WAGE {
        let date: NaiveDate = from
            .parse()
            .map_err(|_| Error::internal(format!("некоректна дата {from}")))?;
        // Checked before anything is added: an added value would cover the later dates.
        if date.year() >= demo.year - 1
            && engine::norms::keys::MIN_WAGE
                .version(&*demo.ctx, date)?
                .is_none()
        {
            missing.push((date, value));
        }
    }
    for (date, value) in missing {
        demo.call(
            "norms.versions.set",
            crate::rpc::norms_enacted(
                engine::norms::keys::MIN_WAGE.code(),
                date,
                value,
                HISTORY_MIN_WAGE_LAW,
            )?,
        )?;
    }
    Ok(())
}

fn legal(edrpou: &str, ipn: &str, iban: &str, address: &str) -> Result<Body> {
    let f = CounterpartyData::F;
    Ok(Body::new()
        .set(f.kind, CounterpartyKind::Legal)
        .set(
            f.edrpou,
            super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, edrpou)?,
        )
        .set(f.ipn, super::requisite(engine::meta::FieldCheck::Ipn, ipn)?)
        .set(f.vat_payer, true)
        .set(f.iban, iban.into())
        .set(f.address, Address::from_text(address)))
}

/// FIFO with the sections of the modules, the rates of the year and the master data. Roles:
/// `cp.<p>` and `contract.<p>` of `alfa`, `fop`, `beta`, `sweets`, `office`, `techno`, `vietnam`,
/// `customs`, `autoline` (`contract.office_buyer` is «Офіс-Центр» as a buyer); `item.sugar`,
/// `item.coffee`, `item.tea`, `item.delivery`, `item.rent`; `wh.main`, `wh.podil`; `bank.current`,
/// `bank.sea`, `bank.usd`, `desk.main`; `employee.<role>` and `name.<role>` of [`EMPLOYEES`];
/// `asset.server`, `asset.truck`, `asset.furniture`, `asset.printer`, `asset.cabinet`, `asset.car`;
/// `expense.storage`, `expense.business_trip`; the value `staff`.
fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let year = demo.year;
    // FIFO. As a trading company, it books the revenue from goods to 702 «Дохід від реалізації
    // товарів» (701 is for the finished products of a manufacturer, Наказ 291) in the trade
    // section.
    let policy = super::with_sections(demo, {
        let mut p = AccountingPolicy::default();
        p.inventory_method = InventoryMethod::Fifo;
        p
    });
    demo.call(
        "policy.set",
        crate::rpc::policy_set(org, demo.policy_from()?, &policy)?,
    )?;
    // The USD rate of the 1st of every month applies on every working day of the month; a volume
    // database continues the growth over the months of its calendar.
    let mut points = (1..=12)
        .map(|month| Ok((demo.date(month, 1)?, usd_rate(month)?.to_string())))
        .collect::<Result<Vec<_>>>()?;
    if demo.volume().is_on() {
        for period in volume::calendar_months(demo) {
            if period.year() > year {
                points.push((period.first_day(), usd_rate_of(period)?.to_string()));
            }
        }
    }
    super::seed_rates(demo, "USD", &points)?;
    if demo.volume().is_on() {
        volume::rates_seeded(demo)?;
    }
    catalogs(demo)
}

fn catalogs(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let y = demo.year;
    let kg = demo.by_code(Unit::CODE, "kg")?;
    let service = demo.by_code(Unit::CODE, "service")?;
    let usd = demo.by_code(Currency::CODE, "USD")?;
    let (cp_f, c_f) = (CounterpartyData::F, ContractData::F);
    let date = |y: i32, m: u32, d: u32| {
        NaiveDate::from_ymd_opt(y, m, d).ok_or_else(|| Error::internal("некоректний рік"))
    };
    let signed = date(y - 1, 12, 15)?;

    // The card of a contract: the kind, the number, the date and 15 days to pay, `terms` over them
    // (a term the card has keeps its place).
    let contract = |demo: &mut Demo<'_, '_>,
                    role: &str,
                    cp: Id,
                    kind: &str,
                    number: &str,
                    name: &str,
                    terms: &dyn Fn(Body) -> Body|
     -> Result<()> {
        let data = cards::contract(org, Ref::new(cp))
            .set(c_f.kind, kind.into())
            .set(c_f.number, number.into())
            .set(c_f.date, signed)
            .set(c_f.payment_days, 15);
        let id = demo.catalog(Contract::CODE, name, terms(data).into())?;
        demo.set_ref(&format!("contract.{role}"), id);
        Ok(())
    };
    let party = |demo: &mut Demo<'_, '_>, role: &str, name: &str, data: Body| -> Result<Id> {
        let id = demo.catalog(Counterparty::CODE, name, data.into())?;
        demo.set_ref(&format!("cp.{role}"), id);
        Ok(id)
    };
    let same = |data: Body| data;

    let alfa = party(
        demo,
        "alfa",
        "ТОВ «Альфа-Маркет»",
        legal(
            "41111115",
            "411111126591",
            "UA913052990000026006000000011",
            "02094, м. Київ, вул. Торгова, 10",
        )?,
    )?;
    contract(
        demo,
        "alfa",
        alfa,
        "SALE",
        "П-1",
        "Договір поставки № П-1",
        &same,
    )?;
    let fop = party(
        demo,
        "fop",
        "ФОП Коваленко Ірина Василівна",
        Body::new()
            .set(cp_f.kind, CounterpartyKind::Fop)
            .set(
                cp_f.edrpou,
                super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, "3111111116")?,
            )
            .set(cp_f.vat_payer, false)
            .set(cp_f.iban, "UA023220010000026007000000012".into())
            .set(
                cp_f.address,
                Address::from_text("07400, м. Бровари, вул. Ринкова, 5"),
            ),
    )?;
    contract(
        demo,
        "fop",
        fop,
        "SALE",
        "П-2",
        "Договір поставки № П-2",
        &same,
    )?;
    let beta = party(
        demo,
        "beta",
        "ТОВ «Бета-Опт»",
        legal(
            "45555551",
            "455555526592",
            "UA533510050000026008000000013",
            "03680, м. Київ, вул. Складська, 21",
        )?,
    )?;
    contract(
        demo,
        "beta",
        beta,
        "SALE",
        "П-3",
        "Договір поставки № П-3",
        &|d: Body| d.set(c_f.payment_days, 30),
    )?;
    let sweets = party(
        demo,
        "sweets",
        "ТОВ «Солодкий світ»",
        legal(
            "42222224",
            "422222226593",
            "UA743052990000026009000000021",
            "21000, м. Вінниця, вул. Цукрова, 3",
        )?,
    )?;
    contract(
        demo,
        "sweets",
        sweets,
        "PURCHASE",
        "З-1",
        "Договір закупівлі № З-1",
        &same,
    )?;
    let office = party(
        demo,
        "office",
        "ТОВ «Офіс-Центр»",
        legal(
            "43333333",
            "433333326594",
            "UA813005280000026000000000022",
            "01001, м. Київ, просп. Діловий, 7",
        )?,
    )?;
    contract(
        demo,
        "office",
        office,
        "PURCHASE",
        "О-1",
        "Договір оренди офісу № О-1",
        &same,
    )?;
    // «Офіс-Центр» as a buyer of goods (contract П-4): the landlord is also a customer, so the
    // debts are offset
    contract(
        demo,
        "office_buyer",
        office,
        "SALE",
        "П-4",
        "Договір поставки № П-4",
        // saturate: demo database: the generator's own value, not an accounting fact
        &|d: Body| d.set(c_f.date, NaiveDate::from_ymd_opt(y, 8, 3).unwrap_or(signed)),
    )?;
    let techno = party(
        demo,
        "techno",
        "ТОВ «Техноцентр»",
        legal(
            "44444442",
            "444444426595",
            "UA073348510000026001000000023",
            "61000, м. Харків, вул. Технічна, 12",
        )?,
    )?;
    contract(
        demo,
        "techno",
        techno,
        "PURCHASE",
        "Т-1",
        "Договір купівлі обладнання № Т-1",
        &same,
    )?;
    let vietnam = party(
        demo,
        "vietnam",
        "Saigon Coffee Export Co., Ltd",
        Body::new()
            .set(cp_f.kind, CounterpartyKind::Nonresident)
            .set(cp_f.vat_payer, false)
            .set(cp_f.country, Code::new("VN"))
            .set(
                cp_f.full_name,
                "Saigon Coffee Export Co., Ltd (В'єтнам)".into(),
            )
            .set(
                cp_f.address,
                Address::from_text("Ho Chi Minh City, District 1, Viet Nam"),
            ),
    )?;
    contract(
        demo,
        "vietnam",
        vietnam,
        "PURCHASE",
        &format!("IMP-{y}/01"),
        &format!("Контракт імпорту кави № IMP-{y}/01"),
        &|d: Body| {
            d.set(c_f.currency, Ref::new(usd))
                .set(c_f.vat_mode, ContractVatMode::None)
                .set(c_f.payment_days, 60)
        },
    )?;
    let customs = party(
        demo,
        "customs",
        "Київська митниця",
        Body::new()
            .set(cp_f.kind, CounterpartyKind::Legal)
            .set(
                cp_f.edrpou,
                super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, "43997005")?,
            )
            .set(cp_f.vat_payer, false)
            .set(
                cp_f.address,
                Address::from_text("м. Київ, вул. Дегтярівська, 11-г"),
            ),
    )?;
    contract(
        demo,
        "customs",
        customs,
        "OTHER",
        "МП",
        "Митні платежі",
        &|d: Body| d.set(c_f.payment_days, 0),
    )?;
    let autoline = party(
        demo,
        "autoline",
        "ТОВ «Авто-Лайн»",
        legal(
            "46666660",
            "466666626596",
            "UA763052990000026005000000024",
            "04073, м. Київ, просп. Степана Бандери, 30",
        )?,
    )?;
    contract(
        demo,
        "autoline",
        autoline,
        "SALE",
        "КП-7",
        "Договір купівлі-продажу автомобіля № КП-7",
        // The sale of a non-current asset: its money is investing activity (НП(С)БО 1, ф. № 3 рядок
        // 3205 «Надходження від реалізації необоротних активів»).
        &|d: Body| {
            d.set(
                c_f.date,
                // saturate: demo database: the generator's own value, not an accounting fact
                NaiveDate::from_ymd_opt(y, 10, 15).unwrap_or(signed),
            )
            .set(c_f.payment_days, 5)
            .set(c_f.activity, CashFlowActivity::Investing)
        },
    )?;

    // The card of an item; the prices of the cards are kept as they were typed (`"60"`).
    let i = ItemData::F;
    let goods = |uktzed: &str, price: i64, sku: &str| {
        Body::new()
            .set(i.kind, ItemKind::Goods)
            .set(i.unit, Ref::new(kg))
            .set(i.uktzed, uktzed.into())
            .set(i.vat_rate, VatRate::Twenty)
            .text(i.default_price, Price::from_int(price))
            .set(i.sku, sku.into())
    };
    let services = |uktzed: &str| {
        Body::new()
            .set(i.kind, ItemKind::Service)
            .set(i.unit, Ref::new(service))
            .set(i.uktzed, uktzed.into())
            .set(i.vat_rate, VatRate::Twenty)
    };
    let sugar = demo.catalog(
        Item::CODE,
        "Цукор білий",
        goods("1701991000", 60, "SUG-01").into(),
    )?;
    demo.set_ref("item.sugar", sugar);
    let coffee = demo.catalog(
        Item::CODE,
        "Кава в зернах смажена",
        // Imported under the import contract (customs declaration): графа 3.2 of the tax invoice.
        goods("0901210000", 480, "COF-01")
            .set(i.imported, true)
            .into(),
    )?;
    demo.set_ref("item.coffee", coffee);
    let tea = demo.catalog(
        Item::CODE,
        "Чай чорний листовий",
        goods("0902300000", 300, "TEA-01").into(),
    )?;
    demo.set_ref("item.tea", tea);
    let delivery = demo.catalog(
        Item::CODE,
        "Послуги з доставки товарів",
        services("49.41")
            .text(i.default_price, Price::from_int(3600))
            .into(),
    )?;
    demo.set_ref("item.delivery", delivery);
    let rent = demo.catalog(Item::CODE, "Оренда офісу", services("68.20").into())?;
    demo.set_ref("item.rent", rent);
    let w = WarehouseData::F;
    let main_wh = demo.catalog(
        Warehouse::CODE,
        "Основний склад",
        Body::new()
            .set(w.kind, WarehouseKind::Wholesale)
            .set(w.address, Address::from_text("м. Київ, вул. Складська, 5"))
            .into(),
    )?;
    demo.set_ref("wh.main", main_wh);
    let podil = demo.catalog(
        Warehouse::CODE,
        "Склад «Поділ»",
        Body::new()
            .set(w.kind, WarehouseKind::Wholesale)
            .set(
                w.address,
                Address::from_text("м. Київ, вул. Нижній Вал, 17"),
            )
            .into(),
    )?;
    demo.set_ref("wh.podil", podil);
    let current = || {
        cards::bank_account(
            org,
            CURRENT_IBAN,
            "АТ «Демо Банк»",
            Some("300001"),
            BankAccountKind::Current,
        )
    };
    let bank = demo.catalog(BankAccount::CODE, "Поточний рахунок", current().into())?;
    demo.set_ref("bank.current", bank);
    let sea = demo.catalog(
        BankAccount::CODE,
        "Рахунок СЕА ПДВ",
        cards::bank_account(
            org,
            SEA_IBAN,
            "Державна казначейська служба України",
            None,
            BankAccountKind::Vat,
        )
        .into(),
    )?;
    demo.set_ref("bank.sea", sea);
    let usd_account = demo.catalog(
        BankAccount::CODE,
        "Валютний рахунок USD",
        cards::bank_account(
            org,
            USD_IBAN,
            "АТ «Демо Банк»",
            Some("300001"),
            BankAccountKind::Current,
        )
        .set(BankAccountData::F.currency, Ref::new(usd))
        .into(),
    )?;
    demo.set_ref("bank.usd", usd_account);
    let d = CashDeskData::F;
    let desk = demo.catalog(
        CashDesk::CODE,
        "Основна каса",
        Body::new()
            .org(org)
            .text(d.limit, Amount::from_int(30_000))
            .into(),
    )?;
    demo.set_ref("desk.main", desk);

    // The divisions of the staffing table (`hr.staffing.get` matches a unit by division and
    // position): the administration, the sales and the warehouse.
    let mut divisions = std::collections::BTreeMap::new();
    for (key, name, kind) in [
        ("admin", "Адміністрація", DivisionKind::Admin),
        ("sales", "Відділ збуту", DivisionKind::Sales),
        ("store", "Склад", DivisionKind::Sales),
    ] {
        let f = DivisionData::F;
        let data = Body::new().set(f.org, Ref::new(org)).set(f.kind, kind);
        let division = demo.catalog(engine::core_catalogs::Division::CODE, name, data.into())?;
        demo.set_ref(&format!("division.{key}"), division);
        divisions.insert(key, division);
    }
    let mut staff = Vec::new();
    for Staff {
        role,
        name,
        position,
        salary,
        expense_account: account,
        rnokpp,
        hired,
    } in EMPLOYEES
    {
        // This is the one position that the payroll module does not seed. Its professional name and
        // code come from the Класифікатор професій ДК 003:2010 (код 8322 «Водій автотранспортних
        // засобів»; «водій-експедитор» is not a professional name of the classifier, and forwarding
        // is a duty in the job description), for Д5 графа 14 and П-1.
        // The position and the employee are `json!`, not structures: the salary, the rate and the
        // terms are fields that mod-payroll adds to the core cards, which the demo module does not
        // see.
        let position = match demo
            .ctx
            .catalog_by_code(engine::people::POSITION, position)?
        {
            Some(p) => p.id,
            None => id_of(&demo.call(
                "catalog.save",
                crate::rpc::catalog_save(
                    engine::people::POSITION,
                    Some(position),
                    "Водій автотранспортних засобів",
                    json!({"baseSalary": salary, "classifierCode": "8322"}),
                )?,
            )?)?,
        };
        // The person card gives the sex for the payroll return.
        let person = super::person_card(demo, name, rnokpp)?;
        let division = divisions[match role {
            "director" | "accountant" => "admin",
            "manager" => "sales",
            _ => "store",
        }];
        let mut data = json!({"org": org, "rnokpp": rnokpp, "position": position, "person": person,
                              "division": division,
                              "expense": {"account": account}, "sickPayPercent": "100"});
        // An employee whom the story hires before the first seeded month (the driver of a database
        // from 1 July) was hired before the start of accounting, so the card holds the date of the
        // hire.
        let hired = match hired {
            Some(date) => Some(date.to_string()),
            None if demo.first > HIRE_MONTH => Some(demo.date(HIRE_MONTH, HIRE_DAY)?.to_string()),
            None => None,
        };
        if let Some(date) = &hired {
            data["hireDate"] = json!(date);
            data["salary"] = json!(salary);
            data["workRate"] = json!("1");
            if hired_by_order(role) {
                data["indexationBaseMonth"] = json!(demo.period(HIRE_MONTH)?);
            }
        } else {
            // Hired in February into a position whose salary is set that month: the indexation base
            // month of a new employee is that of the position (п. 10-2 Порядку № 1078).
            data["indexationBaseMonth"] = json!(demo.period(2)?);
        }
        let employee = demo.catalog(engine::people::EMPLOYEE, name, data)?;
        demo.set_ref(&format!("employee.{role}"), employee);
        demo.put(&format!("name.{role}"), name)?;
        staff.push(StaffEntry {
            employee,
            salary,
            hired: hired.is_some(),
        });
    }
    demo.put("staff", staff)?;
    // The materially responsible person of the main warehouse is the employee record of the
    // storekeeper, set once the records exist.
    let storekeeper = demo.r(&format!("employee.{}", EMPLOYEES[staff::STOREKEEPER].role))?;
    demo.call(
        "catalog.save",
        crate::rpc::catalog_update(
            Warehouse::CODE,
            main_wh,
            "Основний склад",
            Body::new()
                .set(w.kind, WarehouseKind::Wholesale)
                .set(w.address, Address::from_text("м. Київ, вул. Складська, 5"))
                .set(w.responsible, Ref::<Employee>::new(storekeeper)),
        )?,
    )?;
    // The cashier of the main cash desk is the person from the accountant's employee record, set
    // once the records exist.
    let accountant = demo.r(&format!("employee.{}", EMPLOYEES[staff::ACCOUNTANT].role))?;
    let cashier = engine::people::person_of_record(&demo.ctx.read(), Ref::new(accountant))?
        .ok_or_else(|| Error::business("демо: картка бухгалтера без фізичної особи"))?;
    let desk = demo.r("desk.main")?;
    demo.call(
        "catalog.save",
        crate::rpc::catalog_update(
            CashDesk::CODE,
            desk,
            "Основна каса",
            Body::new()
                .org(org)
                .text(CashDeskData::F.limit, Amount::from_int(30_000))
                .set(CashDeskData::F.cashier, cashier),
        )?,
    )?;

    // (role, inventory number, name, account, expense account, useful life, tax group, tax life)
    // The fixed asset card is `json!`: mod-assets adds the depreciation part of the card (useful
    // lives, tax group), which the demo module does not see. The method is the straight line that
    // mod-assets fills in every demo card (`DemoCard`).
    for (role, number, name, account, expense, life, group, tax_life) in [
        (
            "server",
            "0002",
            "Сервер бухгалтерії",
            "104",
            "92",
            48,
            "4.1",
            48,
        ),
        (
            "truck",
            "0003",
            "Автомобіль вантажний (фургон)",
            "105",
            "93",
            60,
            "5",
            60,
        ),
        (
            "furniture",
            "0004",
            "Меблі офісні (комплект)",
            "106",
            "92",
            48,
            "6",
            48,
        ),
        (
            "printer",
            "0005",
            "Принтер лазерний",
            "112",
            "92",
            0,
            "11",
            0,
        ),
        (
            "cabinet",
            "0006",
            "Шафа металева архівна",
            "112",
            "92",
            0,
            "11",
            0,
        ),
        (
            "car",
            "0001",
            "Автомобіль легковий",
            "105",
            "92",
            60,
            "5",
            60,
        ),
    ] {
        let mut data = json!({"org": org, "inventoryNumber": number, "account": account,
                              "expense": {"account": expense},
                              "taxGroup": group});
        if life > 0 {
            data["usefulLife"] = json!(life);
            data["taxUsefulLife"] = json!(tax_life);
        }
        let asset = demo.catalog(
            engine::accounting::assets::card::FixedAsset::CODE,
            name,
            data,
        )?;
        demo.set_ref(&format!("asset.{role}"), asset);
    }
    let e = ExpenseItemData::F;
    let storage_upkeep = demo.catalog(
        ExpenseItem::CODE,
        "Утримання складу",
        Body::new()
            .set(e.account, acc::SELLING_EXPENSES.account())
            .set(e.kind, ExpenseKind::Selling)
            .into(),
    )?;
    demo.set_ref("expense.storage", storage_upkeep);
    let trip = demo.by_code(ExpenseItem::CODE, "business_trip")?;
    demo.set_ref("expense.business_trip", trip);
    Ok(())
}

/// The retained profit of the opening balances: 557 640.00, less the wages and taxes for the month
/// before the start that the payroll rows add for an employee whom the story hires by an order
/// before the first month (the driver of a database from 1 July: 12 000 × (77 % net + 18 % ПДФО + 5
/// % ВЗ + 22 % ЄСВ) = 12 000 × 122 % = 14 640.00 → 543 000.00), so the document stays balanced.
fn retained_profit(demo: &Demo<'_, '_>) -> Result<Amount> {
    let mut profit = Amount::from_int(557_640);
    if demo.first > HIRE_MONTH {
        for s in EMPLOYEES.iter().filter(|s| s.hired.is_none()) {
            let salary: Amount = s.salary.parse()?;
            profit -= salary.percent(kernel::Percent::from_int(122), kernel::Rounding::Kopeck);
        }
    }
    Ok(profit)
}

/// Opening balances on the day before the first month (31.12 of the previous year, or 30.06 for a
/// database that starts on 1 July: `Demo::opening_day`; see the scenario document): the payroll and
/// tax rows left by payroll, VAT and closing, the equity, the money, the goods, the debt of
/// «Альфа-Маркет» and the debt to «Солодкий світ».
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = demo.opening_day()?;
    let (a, c, st, se) = (AccountLine::F, CashLine::F, StockLine::F, SettlementLine::F);
    let mut accounts = cards::opening_rows(demo.list("opening.accounts"));
    accounts.extend([
        Body::new()
            .set(a.account, acc::SHARE_CAPITAL.account())
            .set(a.cr, Amount::from_int(1_000_000)),
        Body::new()
            .set(a.account, acc::RETAINED_PROFIT.account())
            .set(a.cr, retained_profit(demo)?),
    ]);
    let (bank, sea, desk) = (
        demo.r("bank.current")?,
        demo.r("bank.sea")?,
        demo.r("desk.main")?,
    );
    let main_wh = demo.r("wh.main")?;
    let (sugar, coffee, tea) = (
        demo.r("item.sugar")?,
        demo.r("item.coffee")?,
        demo.r("item.tea")?,
    );
    let (alfa, alfa_contract) = (demo.r("cp.alfa")?, demo.r("contract.alfa")?);
    let (sweets, sweets_contract) = (demo.r("cp.sweets")?, demo.r("contract.sweets")?);
    let account = |account: Id, amount: i64| {
        Body::new()
            .set(c.kind, CashKind::Bank)
            .set(c.bank_account, Ref::new(account))
            .set(c.amount, Amount::from_int(amount))
    };
    let goods = |item: Id, qty: i64, amount: i64| {
        Body::new()
            .set(st.warehouse, Ref::new(main_wh))
            .set(st.item, Ref::new(item))
            .set(st.qty, Qty::from_int(qty))
            .set(st.amount, Amount::from_int(amount))
    };
    let debt = |cp: Id, contract: Id, side: OpeningSide, amount: i64, vat: i64| {
        Body::new()
            .set(se.counterparty, Ref::new(cp))
            .set(se.contract, Ref::new(contract))
            .set(se.side, side)
            .set(se.amount, Amount::from_int(amount))
            .set(se.vat_amount, Amount::from_int(vat))
    };
    let t = OpeningBalanceTables::F;
    let mut tables = Body::new()
        .table(t.accounts, accounts)
        .table(
            t.cash,
            [
                account(bank, 1_200_000),
                account(sea, 24_400),
                Body::new()
                    .set(c.kind, CashKind::Cash)
                    .set(c.cash_desk, Ref::new(desk))
                    .set(c.amount, Amount::from_int(20_000)),
            ],
        )
        .table(
            t.stock,
            [
                goods(sugar, 2000, 60_000),
                goods(coffee, 500, 100_000),
                goods(tea, 300, 45_000),
            ],
        )
        .table(
            t.settlements,
            [
                debt(alfa, alfa_contract, OpeningSide::Customer, 120_000, 20_000),
                debt(
                    sweets,
                    sweets_contract,
                    OpeningSide::Supplier,
                    60_000,
                    10_000,
                ),
            ],
        )
        .into_value();
    // Adds the rows of the volume objects (none with volume off).
    volume::append_opening(demo, &mut tables, acc::RETAINED_PROFIT.account())?;
    let doc = demo.post_commented(
        OpeningBalance::CODE,
        on,
        "Залишки на початок року за даними попередньої облікової системи",
        Body::new().into(),
        tables,
    )?;
    volume::publish_opening_dues(demo, &doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usd_rate_grows_by_ten_kopecks_a_month() {
        assert_eq!(usd_rate(1).unwrap().to_string(), "41.0000");
        assert_eq!(usd_rate(3).unwrap().to_string(), "41.2000");
        assert_eq!(usd_rate(7).unwrap().to_string(), "41.6000");
        assert_eq!(usd_rate(12).unwrap().to_string(), "42.1000");
    }

    proptest::proptest! {
        #[test]
        fn the_rate_grows_by_ten_kopecks_every_month(m in 1u32..12) {
            // 41.00 + 0.10 × (m − 1): the next month is exactly 0.10 higher
            let diff = usd_rate(m + 1).unwrap() - usd_rate(m).unwrap();
            proptest::prop_assert_eq!(diff, super::super::kopecks(10));
            proptest::prop_assert!(usd_rate(m).unwrap() >= Rate::from_int(41));
        }
    }
}
