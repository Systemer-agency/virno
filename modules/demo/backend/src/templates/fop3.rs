//! The demo year of «ФОП Тестова Олена Іванівна» (template `demo_fop3`): a sole proprietor on the
//! single tax of the 3rd group at 5 %, not a VAT payer, who develops software (КВЕД 62.01) for two
//! Ukrainian companies and a nonresident client, with one employee.
//!
//! The first half of the year is the worked example of the group 3 single tax, with the service
//! acts behind the receipts; the second half continues it. Every number is computed by hand, not
//! taken from the program.
//!
//! This file holds the company and its master data in the core catalogs; the operations are the
//! modules' parts (`setup/demo/` of fop, payroll, trade and cash). The timeline:
//!
//! | Stage | Order | Module | Part |
//! |---|---:|---|---|
//! | setup | 10 | fop | the tax status for the year |
//! | setup | 13 | cash | tax payee details: the real accounts from the lists of ГУ ДПС у м. Києві for the district of the address |
//! | setup | 20 | demo | the НБУ rate, the accounts, the cash desk, the counterparties, the employee |
//! | setup | 25 | demo | volume: the profile's master data, the client in euros (`volume::fop3`) |
//! | setup | 30 | payroll | the opening rows for the December salary and its taxes |
//! | setup | 40 | demo | the opening balances |
//! | setup | 45 | payroll | volume: the people (if the master data has none), the salaries of the month before the calendar, the previous year's payroll history, the contracts of the gig specialists and contractors |
//! | setup | 990 | demo | the demo people in the seeded roles, password `demo` (`people.rs`) |
//! | day | 5 | demo | volume: the rate of a month that the database reaches after its creation |
//! | day | 280 | trade | volume: the day's purchases: goods by the reorder rule, services, a return to a supplier (`mod-trade/src/setup/demo/volume.rs`) |
//! | day | 300 | trade | volume: the day's customer invoices, sales and returns |
//! | day | 560 | payroll | volume: hires with the notice J3001005, vacations, sick leaves, the March raise; on the last working day of the 1st–15th, the dismissals and the accrual of the first half of the month (the advance), paid on the 20th (to the people leaving, on the day itself); the acts of the gig specialists and contractors, their payments |
//! | month | 10 | payroll | 5th: the previous month's salary, ПДФО, ВЗ and ЄСВ due (volume: on the 5th itself, in the open month too) |
//! | month | 20 | cash | the taxes due are paid to the budget |
//! | month | 30 | trade | the coworking act |
//! | month | 40 | cash | the coworking is paid |
//! | month | 50 | cash | March: receipts that are not income (FOP-1 № 3, 4, 6) |
//! | month | 60 | trade | the month's acts |
//! | month | 62 | payroll | October: the internal check of the military lists and the reconciliation with the ТЦК (if anyone is on military registration) |
//! | month | 70 | cash | the month's customer payments |
//! | month | 80 | cash | cash is deposited, the advance refunded, the loan repaid |
//! | month | 90 | fop | the proprietor's taxes for the previous quarter fall due (those of the fourth quarter in January and February of the next year) |
//! | month | 100 | cash | the taxes due are paid to the budget |
//! | month | 110 | fop | the quarterly return (the annual one in February of the next year) |
//! | month | 120 | cash | the bank fee |
//! | month | 130 | payroll | the month's payroll |
//! | day | 700 | cash | volume: customers pay according to their profiles (cash: `vol.receivables`) |
//! | day | 705 | cash | volume: the client in euros pays on 15, 17 and 18 December of the year after the story (1 850, 2 400 and 960 EUR at the НБУ rate 49.15) |
//! | day | 710 | cash | volume: suppliers are paid once payment is due and the money is there (cash: `vol.payables`) |
//! | day | 720 | cash | volume: the nonresidents' currency is sold |
//! | day | 730 | cash | volume: business trips and advance reports, purchases for cash, the cash handed in |
//! | day | 750 | cash | volume: the open month of a day cutoff: the taxes due by the running day are paid on it |
//! | month | 560 | cash | volume, last day: the fee of the second bank account |
//! | month | 905 | cash | volume, on the 5th of the open month: the taxes on the previous month's wages are paid that day |
//! | month | 915 | cash | volume, on the 15th of the open month: the ЄСВ still due is paid that day |
//! | month | 920 | cash | volume, on the 20th of the open month: the ЄСВ and the ПДФО of Дія Сіті still due are paid that day |
//! | month | 600 | payroll | volume, a full month, after its payroll: the ПДФО and ВЗ that the payroll adds to the share of the advance payouts, due on their days |
//! | month | 990 | cash | volume, a full month: the taxes still due on its days after the story's last «Сплата податків» are paid on their dates |
//!
//! Norms: ПКУ п. 291.4 (3rd group, limit 1 167 МЗП), п. 292.1, 292.6 (income is money received, on
//! the day it is received), п. 292.5 (currency at the НБУ rate of that day), п. 292.11 (loans and
//! own money are not income), п. 293.3 (5 %), п. 294.1, 296.3 (quarters, cumulative), п. 16¹
//! підрозд. 10 розд. XX (military levy 1 %), Закон № 2464-VI ст. 8 (ЄСВ: 22 % of the minimum wage
//! for oneself, 22 % of the salary for the employee).

use chrono::NaiveDate;
use engine::acc;
use engine::cash::{BankAccountData, BankAccountKind, CashDeskData};
use engine::core_catalogs::{
    ContractData, CounterpartyData, CounterpartyKind, Currency, Item, ItemData, ItemKind, OrgKind,
    OrgTaxSystem, OrganizationData, TaxOfficeCatalog, Unit,
};
use engine::core_docs::{AccountLine, CashKind, CashLine, OpeningBalance, OpeningBalanceTables};
use engine::demo::id_of;
use engine::demo::{Demo, DemoPart, Volume};
use engine::kinds::{BankAccount, CashDesk, Contract, Counterparty};
use engine::prelude::*;
use engine::typed::{Body, Code, Kind, Ref};
use engine::vat::VatRate;
use kernel::Address;

use super::DEMO_FOP3;
use super::volume;

/// Name of the sole proprietor (fictional).
pub const ORG_NAME: &str = "ФОП Тестова Олена Іванівна";
/// РНОКПП of the sole proprietor (fictional, the check digit is right).
pub const ORG_RNOKPP: &str = "3227400246";
/// The employee (fictional).
pub const EMPLOYEE_NAME: &str = "Іваненко Петро Сергійович";
const EMPLOYEE_RNOKPP: &str = "3494401355";
/// Monthly salary of the employee.
pub const SALARY: &str = "12000";
/// НБУ rate of the US dollar the year's currency receipts are credited at (41.2500).
pub const USD_RATE: &str = "41.25";

const CURRENT_IBAN: &str = "UA953052990000026004000000201";
const USD_IBAN: &str = "UA093052990000026001000000202";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        DEMO_FOP3,
        20,
        "Курс, рахунки, каса, контрагенти, працівник",
        master,
    ))
    .demo(DemoPart::setup(
        DEMO_FOP3,
        40,
        "Залишки на початок року",
        opening,
    ))
    .demo(DemoPart::day(
        DEMO_FOP3,
        5,
        "Обсяг: курс НБУ місяця, не засіяного зі створенням бази",
        rates,
    ));
}

/// The rate on the 1st of a month after the story year in a volume database: [`USD_RATE`] + 0.10 ×
/// the number of months since December of the story year.
pub fn usd_rate_of(period: Period) -> Result<Rate> {
    let months = Period::new(super::FIRST_YEAR, 12)
        .map(|dec| dec.months_until(period).max(0))
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or(0);
    let base: Rate = USD_RATE
        .parse()
        .map_err(|e| Error::internal(format!("демо: курс USD «{USD_RATE}»: {e}")))?;
    super::rate(
        kernel::Currency::USD,
        base + super::kopecks(10 * i64::from(months)),
    )
}

fn usd_points(period: Period) -> Result<Vec<(NaiveDate, Rate)>> {
    Ok(vec![(period.first_day(), usd_rate_of(period)?)])
}

/// НБУ rate of the euro in December of the story year. In a volume database the euro rate (used for
/// the client in euros of `volume::fop3`) moves on from it as the dollar rate does.
pub const EUR_RATE: &str = "47.95";

/// The rate on the 1st of a month after the story year in a volume database: [`EUR_RATE`] + 0.10 ×
/// the number of months since December of the story year. It is 49.15 in December of the next year,
/// the month of the payments in euros (EUR/USD ≈ 1.16, with [`usd_rate_of`] giving 42.45 that
/// month).
pub fn eur_rate_of(period: Period) -> Result<Rate> {
    let months = Period::new(super::FIRST_YEAR, 12)
        .map(|dec| dec.months_until(period).max(0))
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or(0);
    let base: Rate = EUR_RATE
        .parse()
        .map_err(|e| Error::internal(format!("демо: курс EUR «{EUR_RATE}»: {e}")))?;
    super::rate(
        kernel::Currency::EUR,
        base + super::kopecks(10 * i64::from(months)),
    )
}

/// The euro only after the story year: the story has no payments in euros.
fn eur_points(period: Period) -> Result<Vec<(NaiveDate, Rate)>> {
    if period.year() <= super::FIRST_YEAR {
        return Ok(Vec::new());
    }
    Ok(vec![(period.first_day(), eur_rate_of(period)?)])
}

/// The rates of a month that the database reaches after its creation (`demo.extend`).
fn rates(demo: &mut Demo<'_, '_>) -> Result<()> {
    volume::rates_of_month(demo, "USD", usd_points)?;
    volume::rates_of_month(demo, "EUR", eur_points)?;
    volume::rates_month_done(demo)
}

/// The sole proprietor (in a volume mode with the employees of the profile).
pub(super) fn organization(
    ctx: &mut WriteCtx<'_>,
    mode: Volume,
    start: Option<NaiveDate>,
) -> Result<Id> {
    let office = ctx
        .catalog_by_code(TaxOfficeCatalog::CODE, "2650")?
        .map(|o| o.id);
    // The kinds of activity: classes of the core classifier `kved` (ДК 009:2010).
    let activities = crate::scenario::activities(&ctx.read(), &["62.01"])?;
    let employees = if mode.is_on() {
        volume::fop3::employees(mode, 1)
    } else {
        1
    };
    let f = OrganizationData::F;
    let data = Body::new()
        .set(f.kind, OrgKind::Fop)
        .set(f.full_name, "Тестова Олена Іванівна".into())
        .set(
            f.edrpou,
            super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, ORG_RNOKPP)?,
        )
        .set(f.ipn, String::new())
        .set(f.vat_payer, false)
        .set(f.tax_system, OrgTaxSystem::Single3)
        .opt(f.tax_office, office.map(Ref::new))
        .set(
            f.address,
            Address::from_text("03150, м. Київ, Голосіївський р-н, вул. Прикладна, 7, кв. 15"),
        )
        .set(f.zip, "03150".into())
        .set(f.phone, "+380445550100".into())
        .set(f.email, "fop.testova@example.com".into())
        .set(f.director_name, "Олена ТЕСТОВА".into())
        .set(
            f.director_rnokpp,
            super::requisite(engine::meta::FieldCheck::Rnokpp, ORG_RNOKPP)?,
        )
        .table(crate::scenario::ACTIVITIES, activities)
        // The КАТОТТГ of the Голосіївський district of Kyiv: the district of the address and of the
        // accounts for the taxes paid to the district budget (`mod-cash` demo payees).
        .set(
            f.katottg,
            kernel::Katottg::parse("UA80000000000126643")
                .map_err(|e| Error::internal(e.message()))?,
        )
        .set(f.koatuu, "8036100000".into())
        .set(f.territory, "м. Київ".into())
        .set(f.has_inventory, false)
        .set(f.has_employees, true)
        .set(f.has_fixed_assets, false)
        .set(f.has_foreign_currency, true)
        .set(f.employees, i64::from(employees));
    crate::scenario::organization(ctx, ORG_RNOKPP, ORG_NAME, data, start)
}

/// The НБУ rate, the accounts, the cash desk, the counterparties with their contracts, the
/// items and the employee. Roles: `bank.current`, `bank.usd`, `desk.main`, `cp.<p>` and
/// `contract.<p>` of `alfa`, `beta`, `client`, `lender`, `cowork`; `cp.budget`;
/// `item.development`, `item.rent`; `employee.main`; the value `staff`.
fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let y = demo.year;
    // The НБУ rate of the currency receipts, set on every working day from 01.03. It stays the same
    // for the rest of the year, so no exchange differences arise (they are not income of a single
    // tax payer, п. 292.1 ПКУ).
    let mut points = vec![(demo.date(3, 1)?, USD_RATE.to_string())];
    // The euro of the volume layer's client in euros, from the year after the story.
    let mut eur = Vec::new();
    if demo.volume().is_on() {
        // In a volume database, the rate keeps moving from the year after the story.
        for period in volume::calendar_months(demo) {
            if period.year() > y {
                points.push((period.first_day(), usd_rate_of(period)?.to_string()));
                for (day, rate) in eur_points(period)? {
                    eur.push((day, rate.to_string()));
                }
            }
        }
    }
    super::seed_rates(demo, "USD", &points)?;
    super::seed_rates(demo, "EUR", &eur)?;
    if demo.volume().is_on() {
        volume::rates_seeded(demo)?;
    }
    let usd_currency = demo.by_code(Currency::CODE, "USD")?;
    let service = demo.by_code(Unit::CODE, "service")?;
    let b = BankAccountData::F;
    let account = |iban: &str| {
        Body::new()
            .org(org)
            .set(b.iban, iban.into())
            .set(b.bank_name, "АТ «Демо Банк»".into())
            .set(b.bank_code, "305299".into())
            .set(b.kind, BankAccountKind::Current)
    };
    let bank = demo.catalog(
        BankAccount::CODE,
        "Поточний рахунок",
        account(CURRENT_IBAN).into(),
    )?;
    demo.set_ref("bank.current", bank);
    let usd = demo.catalog(
        BankAccount::CODE,
        "Рахунок у доларах США",
        account(USD_IBAN)
            .set(b.currency, Ref::new(usd_currency))
            .into(),
    )?;
    demo.set_ref("bank.usd", usd);
    // The entrepreneur runs her cash desk herself (there is no cashier on the staff), so the
    // cashier is her person card, found by her РНОКПП.
    let owner = super::person_card(demo, "Тестова Олена Іванівна", ORG_RNOKPP)?;
    let desk = demo.catalog(
        CashDesk::CODE,
        "Каса ФОП",
        Body::new()
            .org(org)
            .set(
                CashDeskData::F.cashier,
                Ref::<engine::people::person::Person>::new(owner),
            )
            .into(),
    )?;
    demo.set_ref("desk.main", desk);
    let (cp_f, c_f) = (CounterpartyData::F, ContractData::F);
    let party = |demo: &mut Demo<'_, '_>,
                 role: &str,
                 name: &str,
                 data: Body,
                 contract: &str,
                 kind: &str,
                 currency: Option<Id>|
     -> Result<()> {
        let cp = demo.catalog(Counterparty::CODE, name, data.into())?;
        let date = NaiveDate::from_ymd_opt(y - 1, 12, 20)
            .ok_or_else(|| Error::internal("некоректний рік"))?;
        let c = Body::new()
            .set(c_f.org, Ref::new(org))
            .set(c_f.counterparty, Ref::new(cp))
            .set(c_f.number, contract.into())
            .set(c_f.date, date)
            .set(c_f.kind, kind.into())
            .opt(c_f.currency, currency.map(Ref::new));
        let contract = demo.catalog(Contract::CODE, &format!("Договір № {contract}"), c.into())?;
        demo.set_ref(&format!("cp.{role}"), cp);
        demo.set_ref(&format!("contract.{role}"), contract);
        Ok(())
    };
    let legal = |edrpou: &str, vat_payer: bool| -> Result<Body> {
        Ok(Body::new()
            .set(cp_f.kind, CounterpartyKind::Legal)
            .set(
                cp_f.edrpou,
                super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, edrpou)?,
            )
            .set(cp_f.vat_payer, vat_payer))
    };
    party(
        demo,
        "alfa",
        "ТОВ «Альфа-Софт»",
        legal("41111115", true)?
            .set(
                cp_f.ipn,
                super::requisite(engine::meta::FieldCheck::Ipn, "411111126591")?,
            )
            .set(
                cp_f.address,
                Address::from_text("02094, м. Київ, вул. Торгова, 10"),
            ),
        "ІТ-01",
        "SALE",
        None,
    )?;
    party(
        demo,
        "beta",
        "ТОВ «Бета-Сервіс»",
        legal("42222224", true)?
            .set(
                cp_f.ipn,
                super::requisite(engine::meta::FieldCheck::Ipn, "422222226593")?,
            )
            .set(
                cp_f.address,
                Address::from_text("03680, м. Київ, вул. Складська, 21"),
            ),
        "ІТ-02",
        "SALE",
        None,
    )?;
    party(
        demo,
        "client",
        "Brightline Software Ltd",
        Body::new()
            .set(cp_f.kind, CounterpartyKind::Nonresident)
            .set(cp_f.country, Code::new("IE"))
            .set(
                cp_f.address,
                Address::from_text("10 Example Street, Dublin, Ireland"),
            ),
        "BS-2026/1",
        "SALE",
        Some(usd_currency),
    )?;
    party(
        demo,
        "lender",
        "Петренко Петро Петрович",
        Body::new().set(cp_f.kind, CounterpartyKind::Person),
        "П-1",
        "OTHER",
        None,
    )?;
    party(
        demo,
        "cowork",
        "ТОВ «Коворкінг Поділ»",
        legal("43333333", false)?.set(
            cp_f.address,
            Address::from_text("04070, м. Київ, вул. Сагайдачного, 25"),
        ),
        "КВ-12",
        "PURCHASE",
        None,
    )?;
    // The tax office as a counterparty, with its real details: ГУ ДПС у м. Києві (ЄДРПОУ 44116011)
    // and its account for ЄСВ за себе (symbol 204, from the list of ГУ ДПС у м. Києві of
    // 30.12.2025, the set `cash.kyiv_payees`). The story's taxes are paid to the payees on their
    // cards, each to its own account; this counterparty is for the payments the accountant makes to
    // the tax office by hand.
    let budget = demo.catalog(
        Counterparty::CODE,
        "ГУ ДПС у м. Києві (бюджетний рахунок)",
        legal("44116011", false)?
            .set(cp_f.iban, "UA708999980000355679204022615".into())
            .set(
                cp_f.address,
                Address::from_text("04116, м. Київ, вул. Шолуденка, 33/19"),
            )
            .into(),
    )?;
    demo.set_ref("cp.budget", budget);
    let i = ItemData::F;
    let service_item = |uktzed: &str| {
        Body::new()
            .set(i.kind, ItemKind::Service)
            .set(i.unit, Ref::new(service))
            .set(i.vat_rate, VatRate::Exempt)
            .set(i.uktzed, uktzed.into())
    };
    let development = demo.catalog(
        Item::CODE,
        "Розроблення програмного забезпечення",
        service_item("62.01").into(),
    )?;
    demo.set_ref("item.development", development);
    let rent = demo.catalog(
        Item::CODE,
        "Оренда робочого місця в коворкінгу",
        service_item("68.20").into(),
    )?;
    demo.set_ref("item.rent", rent);
    // Uses `json!` rather than a structure: the position's «baseSalary» and the employee's terms
    // (salary, rate, expense account) are fields that mod-payroll adds to the core cards, and the
    // demo module does not see the structures of another module.
    let position = demo.call(
        "catalog.save",
        crate::rpc::catalog_save(
            engine::people::POSITION,
            Some("junior_developer"),
            "Молодший розробник програмного забезпечення",
            json!({"baseSalary": SALARY}),
        )?,
    )?;
    // The person card gives the sex for the payroll return.
    let card = super::person_card(demo, EMPLOYEE_NAME, EMPLOYEE_RNOKPP)?;
    let employee = demo.catalog(
        engine::people::EMPLOYEE,
        EMPLOYEE_NAME,
        json!({"org": org, "rnokpp": EMPLOYEE_RNOKPP, "person": card, "position": id_of(&position)?,
               "hireDate": format!("{}-09-02", y - 1), "salary": SALARY, "workRate": "1",
               "expense": {"account": "92"}}),
    )?;
    demo.set_ref("employee.main", employee);
    demo.put(
        "staff",
        [super::cards::StaffEntry {
            employee,
            salary: SALARY,
            hired: true,
        }],
    )
}

/// Opening balances on the day before the first month (31.12 of the previous year, or 30.06 for a
/// database that starts on 1 July: `Demo::opening_day`): money on the account, the employee's
/// December salary with its taxes (payroll rows, paid in January) and the proprietor's capital:
/// 50 000 − 9 240 − 2 160 − 600 − 2 640 = 35 360.00.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = demo.opening_day()?;
    let (a, c) = (AccountLine::F, CashLine::F);
    let mut accounts = super::rows(demo.list("opening.accounts"));
    accounts.push(
        Body::new()
            .set(a.account, acc::SHARE_CAPITAL.account())
            .set(a.cr, Amount::from_int(35_360)),
    );
    let bank = demo.r("bank.current")?;
    let t = OpeningBalanceTables::F;
    let cash = Body::new()
        .set(c.kind, CashKind::Bank)
        .set(c.bank_account, Ref::new(bank))
        .set(c.amount, Amount::from_int(50_000));
    let mut tables = Body::new()
        .table(t.accounts, accounts)
        .table(t.cash, [cash])
        .into_value();
    // Adds the rows of the volume objects (none with volume off).
    volume::append_opening(demo, &mut tables, acc::SHARE_CAPITAL.account())?;
    let doc = demo.post_commented(
        OpeningBalance::CODE,
        on,
        "Залишки на початок року",
        Body::new().into(),
        tables,
    )?;
    volume::publish_opening_dues(demo, &doc)
}
