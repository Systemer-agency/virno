//! The demo year of «ТОВ «Приклад Виробництво»» (template `demo_production`): a bakery that bakes
//! bread and long loaves from flour, a VAT payer on the general system with the weighted average
//! cost (П(С)БО 9 п. 18) and the profit tax by quarters.
//!
//! The method: the specifications fill the requisitions of flour, the output is valued at the
//! planned cost by costing articles and adjusted to the actual cost when the month is closed
//! (НП(С)БО 9 п. 21; a negative difference is a red storno), the bakers' wages without a product
//! are distributed by the direct materials (step A), the overhead of 91 by the direct wages with
//! the normal capacity (НП(С)БО 16 п. 11, 16: the fixed overhead above 80 % of the capacity goes to
//! 901, step B). All of a month's bread is sold within the month, so every month repeats the same
//! numbers; they and the year are computed by hand, not taken from the program.
//!
//! This file holds the company, its master data of the core catalogs and the opening balances; the
//! operations are the parts of the modules (`setup/demo/`). The timeline:
//!
//! | Stage | Order | Module | Part |
//! |---|---:|---|---|
//! | setup | 5 | payroll | volume: the policy section «payroll» — the vacation reserve 8,3 % of an employer out of the micro category (НП(С)БО 25 розд. I п. 7) |
//! | setup | 12 | closing | the policy section «closing» — the quarterly period of the profit tax |
//! | setup | 13 | cash | the payee details of the taxes: the real accounts of the lists of ГУ ДПС у м. Києві for the district of the address |
//! | setup | 15 | closing | volume: the policy section «closing» — the decision without tax differences |
//! | setup | 20 | demo | the policy, the division, the warehouses, the items, the counterparties, the accounts |
//! | setup | 30 | production | the division settings, the specifications, the planned cost |
//! | setup | 40 | vat | the VAT payer's data table |
//! | setup | 50 | demo | the positions and the employees |
//! | setup | 55 | demo | volume: the master data of the profile (`volume::production`) |
//! | setup | 60 | payroll | the opening rows of the December salaries and their taxes |
//! | setup | 61 | payroll | volume: the used vacations of the people of the story on the day of the opening balances |
//! | setup | 70 | vat | the opening row of the VAT of December |
//! | setup | 80 | closing | the opening row of the profit tax of the fourth quarter |
//! | setup | 90 | demo | the opening balances, the bakery building and the oven |
//! | setup | 100 | assets | the opening of the fixed assets |
//! | setup | 105 | payroll | volume: the people (when the master data has none), the salaries of the month before the calendar, the payroll history of the year before, the contracts of the gig specialists and contractors |
//! | setup | 200 | payroll | the staffing table in force from the first month (the order of the day of the opening balances) |
//! | setup | 205 | vat | volume: the codes of the volume goods and services in the VAT payer's data table |
//! | setup | 990 | demo | the demo people in the roles of the seed, password `demo` (`people.rs`) |
//! | setup | 991 | production | the demo person of the role «Бухгалтер з виробництва», password `demo` (`mod-production/src/setup/demo.rs`) |
//! | day | 905 | vat | volume: the suppliers' tax invoices of the volume receipts registered that day |
//! | day | 280 | trade | the volume: the purchases of the day — goods by the reorder rule, services, a return to a supplier (`mod-trade/src/setup/demo/volume.rs`) |
//! | day | 300 | trade | the volume: the invoices, the sales and the returns of the customers of the day |
//! | day | 560 | payroll | volume: the hires with the notice J3001005, vacations, sick leaves, the March raise; on the last working day of the 1st–15th the dismissals and the accrual of the first half of the month (the advance), paid on the 20th (to the people leaving — on the day); the acts of the gig specialists and contractors, their payments |
//! | month | 10 | trade | 3rd — flour from «Млин-Агро» |
//! | month | 20 | production | 4th — the requisitions of flour by the specifications |
//! | month | 30 | payroll | 5th — the salaries of the previous month, ПДФО and ВЗ due (volume: on the 5th itself, the open month too) |
//! | month | 40 | cash | the taxes due paid |
//! | month | 50 | cash | 10th — «Смак-Маркет» pays the previous month |
//! | month | 60 | closing | February: the profit tax of the fourth quarter due (from the second year — its accrual by the closing) |
//! | month | 62 | payroll | October: the internal check of the military lists and the reconciliation with the ТЦК (when anyone is on the registration) |
//! | month | 70 | payroll | 15th — ЄСВ due (volume: on the 15th itself) |
//! | month | 80 | closing | the profit tax of the previous quarter due |
//! | month | 90 | cash | the taxes due paid |
//! | month | 100 | production | 14th — the output of the first half |
//! | month | 110 | trade | 15th — the sale to «Хлібний дім» |
//! | month | 120 | vat | 20th — the VAT of the previous month due from СЕА |
//! | month | 130 | cash | the VAT paid, the flour paid |
//! | month | 140 | trade | 25th — the electricity and gas |
//! | month | 150 | cash | 25th — «Хлібний дім» pays |
//! | month | 160 | production | 27th — the output of the second half |
//! | month | 170 | cash | 27th — the energy paid, the bank fee |
//! | month | 180 | trade | 28th — the sale to «Смак-Маркет» |
//! | month | 190 | vat | 28th — the tax invoices and the suppliers' tax invoices |
//! | month | 200 | cash | the top-up of СЕА |
//! | month | 210 | vat | the registration in ЄРПН |
//! | month | 215 | vat | volume: every tax invoice and adjustment of the month registered |
//! | month | 220 | payroll | the last day — the payroll of the month |
//! | day | 250 | production | volume: the requisitions and the outputs of the two shifts, the planned cost revised every quarter, the defect act of the month |
//! | day | 700 | cash | volume: the customers pay by their profiles (cash: `vol.receivables`) |
//! | day | 710 | cash | volume: the suppliers paid when due and the money is there (cash: `vol.payables`) |
//! | day | 730 | cash | volume: business trips and advance reports, purchases for cash, the cash handed in |
//! | day | 750 | cash | volume: the open month of a day cutoff — the taxes due by the running day paid on it |
//! | month | 235 | closing | volume, from the second year: the reserve for doubtful debts (January — the policy, the last day of every quarter — the act of the debts overdue by 90 days) |
//! | month | 560 | cash | volume, the last day: the fee of the second bank account |
//! | month | 905 | cash | volume, on the 5th of the open month: the taxes of the wages of the previous month paid that day |
//! | month | 915 | cash | volume, on the 15th of the open month: the ЄСВ left due paid that day |
//! | month | 920 | cash | volume, on the 20th of the open month: the ЄСВ and the ПДФО of Дія Сіті left due paid that day |
//! | month | 600 | payroll | volume, a whole month after its payroll: the ПДФО and ВЗ the payroll adds to the share of the advance payouts, due on their days |
//! | month | 990 | cash | volume, a whole month: the taxes left due on its days after the story's last «Сплата податків» paid with their dates |
//! | month | 995 | regforms | in the last seeded month: the reports of the seeded periods whose last day is before the day the base is made marked «подано» on that day — the demo accountant files in time (dg-fix1) |
//! | setup | 58 | production | volume: the settings of the division № 2, the specifications and the planned cost of the volume products |
//!
//! The volume parts of the assets and the stock (`volume` modes only, the stage `day` runs on every
//! day of the calendar):
//!
//! | Stage | Order | Module | Part |
//! |---|---:|---|---|
//! | day | 615 | assets | volume: on the first day the fixed assets in use at the start (dated the day before); the receipts, commissioning and liquidations of the assets |
//! | day | 645 | inventory | volume: the transfers between the warehouses |
//! | day | 646 | inventory | volume: the stock counts of May and November |

use chrono::NaiveDate;
use engine::demo::{Demo, DemoPart, Volume, id_of};
use engine::prelude::*;
use engine::vat::VatRate;

use super::DEMO_PRODUCTION;
use super::cards::{self, *};
use super::volume;

/// Name of the company (fictional).
pub const ORG_NAME: &str = "ТОВ «Приклад Виробництво»";
/// ЄДРПОУ of the company (fictional, the check digit is right).
pub const ORG_EDRPOU: &str = "38412345";

const CURRENT_IBAN: &str = "UA763005280000026003000000301";
const SEA_IBAN: &str = "UA563005280000026005000000302";

/// A half-month's sale with VAT: (4 000 × 31.20 + 2 500 × 26.40) = 190 800.00, the debt of
/// «Смак-Маркет» on the opening date.
const SALE_TOTAL: &str = "190800";

/// The staff: name, position code, position name, salary, expense account, whether they work in the
/// bakery, РНОКПП (fictional, with correct check digits: the seeding rejects any other,
/// `super::requisite`).
pub const STAFF: [(&str, &str, &str, &str, &str, bool, &str); 7] = [
    (
        "Литвиненко Сергій Миколайович",
        "director",
        "Директор",
        "30000",
        "92",
        false,
        "2731500130",
    ),
    (
        "Гончаренко Тетяна Олегівна",
        "chief_accountant",
        "Головний бухгалтер",
        "22000",
        "92",
        false,
        "2955700242",
    ),
    (
        "Савченко Іван Петрович",
        "shop_master",
        "Майстер цеху",
        "20000",
        "91",
        true,
        "2810200354",
    ),
    (
        "Бойко Андрій Васильович",
        "baker",
        "Пекар",
        "16000",
        "23",
        true,
        "3120400414",
    ),
    (
        "Ковальчук Наталія Іванівна",
        "baker",
        "Пекар",
        "16000",
        "23",
        true,
        "3205100527",
    ),
    (
        "Мороз Олександр Юрійович",
        "baker",
        "Пекар",
        "16000",
        "23",
        true,
        "3350300618",
    ),
    (
        "Ткачук Ірина Сергіївна",
        "baker",
        "Пекар",
        "16000",
        "23",
        true,
        "3402900720",
    ),
];

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        DEMO_PRODUCTION,
        20,
        "Політика, цех, склади, номенклатура, контрагенти, рахунки",
        master,
    ))
    .demo(DemoPart::setup(
        DEMO_PRODUCTION,
        50,
        "Посади і працівники",
        staff,
    ))
    .demo(DemoPart::setup(
        DEMO_PRODUCTION,
        90,
        "Залишки на початок року, будівля і піч",
        opening,
    ));
}

/// The bakery: in a volume mode a small enterprise ([`volume::production::size`]).
pub(super) fn organization(
    ctx: &mut WriteCtx<'_>,
    mode: Volume,
    start: Option<NaiveDate>,
) -> Result<Id> {
    let office = ctx
        .catalog_by_code(TaxOfficeCatalog::CODE, "2651")?
        .map(|o| o.id);
    // The kinds of activity: classes of the core classifier `kved` (ДК 009:2010).
    let activities = crate::scenario::activities(&ctx.read(), &["10.71"])?;
    let f = OrganizationData::F;
    let data = Body::new()
        .set(
            f.full_name,
            "Товариство з обмеженою відповідальністю «Приклад Виробництво»".into(),
        )
        .set(
            f.edrpou,
            super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, ORG_EDRPOU)?,
        )
        .set(
            f.ipn,
            super::requisite(engine::meta::FieldCheck::Ipn, "384123426557")?,
        )
        .set(f.vat_payer, true)
        .set(f.tax_system, OrgTaxSystem::General)
        .opt(f.tax_office, office.map(Ref::new))
        .set(
            f.address,
            Address::from_text("02090, м. Київ, Печерський р-н, вул. Хлібна, 3"),
        )
        .set(f.zip, "02090".into())
        .set(f.phone, "+380445550111".into())
        .set(f.email, "office@pryklad-vyrobnytstvo.example.com".into())
        .set(f.director, STAFF[0].0.into())
        .set(
            f.director_rnokpp,
            super::requisite(engine::meta::FieldCheck::Rnokpp, STAFF[0].6)?,
        )
        .set(f.accountant, STAFF[1].0.into())
        .set(
            f.accountant_rnokpp,
            super::requisite(engine::meta::FieldCheck::Rnokpp, STAFF[1].6)?,
        )
        // The КАТОТТГ of the Печерський district of Kyiv: the district of the address and of the
        // accounts for the taxes paid to the district budget (`mod-cash` demo payees).
        .set(
            f.katottg,
            kernel::Katottg::parse("UA80000000000624772")
                .map_err(|e| Error::internal(e.message()))?,
        )
        .set(f.koatuu, "8036600000".into())
        .set(f.territory, "м. Київ".into())
        .set(f.kopfg, "240".into())
        .set(
            f.legal_form,
            "Товариство з обмеженою відповідальністю".into(),
        )
        .table(crate::scenario::ACTIVITIES, activities)
        .set(f.has_production, true)
        .set(f.has_inventory, true)
        .set(f.has_employees, true)
        .set(f.has_fixed_assets, true)
        .set(f.has_foreign_currency, false)
        // By ст. 2 ч. 2 Закону № 996-XIV and the demo figures this is a micro-enterprise: assets on
        // 31.12 of the previous year ≈ 2,6 млн грн (≤ 16 472 225 грн = 350 000 € × 47,0635), 7
        // employees (≤ 10), revenue of the year ≈ 3,8 млн грн (≤ 32 944 450 грн). It keeps the
        // statements of a small enterprise (ст. 11).
        .set(f.enterprise_category, EnterpriseCategory::Micro)
        .set(f.reporting_framework, ReportingFramework::Small)
        .set(
            f.employees,
            i64::try_from(STAFF.len()).map_err(Error::internal)?,
        );
    let data = if mode.is_on() {
        volume::sized(
            data,
            &volume::production::size(mode, u32::try_from(STAFF.len()).map_err(Error::internal)?),
        )
    } else {
        data
    };
    crate::scenario::organization(ctx, ORG_EDRPOU, ORG_NAME, data, start)
}

/// The policy (the weighted average, П(С)БО 9 п. 18; quarterly profit tax; the sections of the
/// modules), the division, the warehouses, the items, the counterparties with their contracts and
/// the accounts. Roles: `division.shop`, `wh.raw`, `wh.fg`, `item.flour`, `item.bread`,
/// `item.loaf`, `item.energy`, `cp.<p>` and `contract.<p>` of `mill`, `power`, `hlib`, `smak`;
/// `bank.current`, `bank.sea`.
fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let y = demo.year;
    let policy = {
        let mut p = AccountingPolicy::default();
        p.inventory_method = InventoryMethod::Average;
        p
    };
    let policy = super::with_sections(demo, policy);
    demo.call(
        "policy.set",
        crate::rpc::policy_set(org, demo.policy_from()?, &policy)?,
    )?;
    let kg = demo.by_code(Unit::CODE, "kg")?;
    let pcs = demo.by_code(Unit::CODE, "pcs")?;
    let service = demo.by_code(Unit::CODE, "service")?;

    let d = DivisionData::F;
    let shop = demo.catalog(
        engine::core_catalogs::Division::CODE,
        "Цех хлібобулочних виробів",
        Body::new()
            .set(d.org, Ref::new(org))
            .set(d.kind, DivisionKind::Main)
            .into(),
    )?;
    demo.set_ref("division.shop", shop);
    let w = WarehouseData::F;
    let warehouse = || {
        Body::new()
            .set(w.kind, WarehouseKind::Wholesale)
            .set(w.address, Address::from_text("м. Київ, вул. Хлібна, 3"))
            .into()
    };
    let raw = demo.catalog(Warehouse::CODE, "Склад сировини", warehouse())?;
    demo.set_ref("wh.raw", raw);
    let fg = demo.catalog(Warehouse::CODE, "Склад готової продукції", warehouse())?;
    demo.set_ref("wh.fg", fg);
    let i = ItemData::F;
    let flour = demo.catalog(
        Item::CODE,
        "Борошно пшеничне вищого ґатунку",
        Body::new()
            .set(i.kind, ItemKind::Material)
            .set(i.unit, Ref::new(kg))
            .set(i.uktzed, "1101001500".into())
            .set(i.vat_rate, VatRate::Twenty)
            .set(i.sku, "FLR-01".into())
            .into(),
    )?;
    demo.set_ref("item.flour", flour);
    let product = |sku: &str| {
        Body::new()
            .set(i.kind, ItemKind::Product)
            .set(i.unit, Ref::new(pcs))
            .set(i.uktzed, "1905903000".into())
            .set(i.vat_rate, VatRate::Twenty)
            .set(i.sku, sku.into())
            .into()
    };
    let bread = demo.catalog(Item::CODE, "Хліб «Український» 0,8 кг", product("BRD-08"))?;
    demo.set_ref("item.bread", bread);
    let loaf = demo.catalog(Item::CODE, "Батон «Нарізний» 0,5 кг", product("LNG-05"))?;
    demo.set_ref("item.loaf", loaf);
    let energy = demo.catalog(
        Item::CODE,
        "Електроенергія і газ для печей",
        Body::new()
            .set(i.kind, ItemKind::Service)
            .set(i.unit, Ref::new(service))
            .set(i.vat_rate, VatRate::Twenty)
            .set(i.dkpp, "35.14".into())
            .set(i.uktzed, "35.14".into())
            .into(),
    )?;
    demo.set_ref("item.energy", energy);
    for (role, name, edrpou, ipn, iban, kind, number) in [
        (
            "mill",
            "ТОВ «Млин-Агро»",
            "41555013",
            "415550126501",
            "UA143052990000026201000000102",
            "PURCHASE",
            "З-15",
        ),
        (
            "power",
            "ТОВ «Енергозбут-Тест»",
            "42555021",
            "425550226502",
            "UA413052990000026201000000101",
            "PURCHASE",
            "Е-2",
        ),
        (
            "hlib",
            "ТОВ «Хлібний дім»",
            "43555036",
            "435550326503",
            "UA843052990000026201000000103",
            "SALE",
            "П-21",
        ),
        (
            "smak",
            "ТОВ «Смак-Маркет»",
            "44555042",
            "445550426504",
            "UA573052990000026201000000104",
            "SALE",
            "П-22",
        ),
    ] {
        let f = CounterpartyData::F;
        let cp = demo.catalog(
            Counterparty::CODE,
            name,
            Body::new()
                .set(f.kind, CounterpartyKind::Legal)
                .set(
                    f.edrpou,
                    super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, edrpou)?,
                )
                .set(f.ipn, super::requisite(engine::meta::FieldCheck::Ipn, ipn)?)
                .set(f.vat_payer, true)
                .set(f.iban, iban.into())
                .set(f.address, Address::from_text("м. Київ"))
                .into(),
        )?;
        let c = ContractData::F;
        let signed = chrono::NaiveDate::from_ymd_opt(y - 1, 12, 10)
            .ok_or_else(|| Error::internal("некоректний рік"))?;
        let contract = demo.catalog(
            Contract::CODE,
            &format!("Договір № {number}"),
            cards::contract(org, Ref::new(cp))
                .set(c.kind, kind.into())
                .set(c.number, number.into())
                .set(c.date, signed)
                .set(c.payment_days, 20)
                .into(),
        )?;
        demo.set_ref(&format!("cp.{role}"), cp);
        demo.set_ref(&format!("contract.{role}"), contract);
    }
    let bank = demo.catalog(
        BankAccount::CODE,
        "Поточний рахунок",
        cards::bank_account(
            org,
            CURRENT_IBAN,
            "АТ «Демо Банк»",
            Some("300528"),
            BankAccountKind::Current,
        )
        .into(),
    )?;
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
    Ok(())
}

/// The code of the Класифікатор професій ДК 003:2010 for a position that payroll does not seed (Д5
/// графа 14, П-1): «Майстер цеху» is 1222.2, «Пекар» is 7412 (the original text of ДК 003:2010,
/// наказ Держспоживстандарту від 28.07.2010 № 327, додаток Б; unverified against amendments
/// № 1–17).
fn classifier_code(position: &str) -> &'static str {
    match position {
        "shop_master" => "1222.2",
        "baker" => "7412",
        _ => "",
    }
}

/// The positions (those that payroll does not seed) and the employees, hired three years earlier;
/// the bakers and the shop foreman work in the bakery. Roles: `employee.<n>`, `employee.master`
/// (the shop foreman, named on the production reports and the requisitions), `employee.director`
/// (who allows the issue of the requisitions); the value `staff`.
fn staff(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let y = demo.year;
    let shop = demo.r("division.shop")?;
    // The director and the accountant: the division of the staffing table (`hr.staffing.get`
    // matches a unit by division and position).
    let d = DivisionData::F;
    let admin = demo.catalog(
        engine::core_catalogs::Division::CODE,
        "Адміністрація",
        Body::new()
            .set(d.org, Ref::new(org))
            .set(d.kind, DivisionKind::Admin)
            .into(),
    )?;
    demo.set_ref("division.admin", admin);
    let mut staff = Vec::new();
    for (n, (name, code, position_name, salary, account, in_shop, rnokpp)) in
        STAFF.into_iter().enumerate()
    {
        // Uses `json!` for the position and the employee, not structures: the salary, the rate and
        // the terms are fields that mod-payroll adds to the core cards, which the demo module does
        // not see.
        let position = match demo.ctx.catalog_by_code(engine::people::POSITION, code)? {
            Some(p) => p.id,
            None => id_of(&demo.call(
                "catalog.save",
                crate::rpc::catalog_save(
                    engine::people::POSITION,
                    Some(code),
                    position_name,
                    json!({"baseSalary": salary, "classifierCode": classifier_code(code)}),
                )?,
            )?)?,
        };
        // The person card gives the sex for the payroll return.
        let card = super::person_card(demo, name, rnokpp)?;
        let mut data = json!({"org": org, "rnokpp": rnokpp, "position": position, "person": card,
                              "hireDate": format!("{}-03-01", y - 3), "salary": salary,
                              "workRate": "1", "expense": {"account": account}});
        data["division"] = json!(if in_shop { shop } else { admin });
        let employee = demo.catalog(engine::people::EMPLOYEE, name, data)?;
        demo.set_ref(&format!("employee.{n}"), employee);
        match code {
            "shop_master" => demo.set_ref("employee.master", employee),
            "director" => demo.set_ref("employee.director", employee),
            _ => {}
        }
        staff.push(StaffEntry {
            employee,
            salary,
            hired: true,
        });
    }
    demo.put("staff", staff)
}

/// Opening balances on the day before the first month (31.12 of the previous year, or 30.06 for a
/// database that starts on 1 July: `Demo::opening_day`): the salary and tax rows left by payroll,
/// VAT and closing, the equity, the money, the flour and the debt of «Смак-Маркет» (paid on 10
/// January: `receivable.smak`). Then come the cards of the bakery building and the oven
/// (`asset.building`, `asset.oven`) for the opening of the assets.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = demo.opening_day()?;
    let (a, c, st, se) = (AccountLine::F, CashLine::F, StockLine::F, SettlementLine::F);
    let mut accounts = cards::opening_rows(demo.list("opening.accounts"));
    accounts.extend([
        Body::new()
            .set(a.account, acc::SHARE_CAPITAL.account())
            .set(a.cr, Amount::from_int(500_000)),
        Body::new()
            .set(a.account, acc::RETAINED_PROFIT.account())
            .set(a.cr, Amount::from_int(1_894_880)),
    ]);
    let (bank, sea) = (demo.r("bank.current")?, demo.r("bank.sea")?);
    let (raw, flour) = (demo.r("wh.raw")?, demo.r("item.flour")?);
    let (smak, smak_contract) = (demo.r("cp.smak")?, demo.r("contract.smak")?);
    let account = |account: Id, amount: i64| {
        Body::new()
            .set(c.kind, CashKind::Bank)
            .set(c.bank_account, Ref::new(account))
            .set(c.amount, Amount::from_int(amount))
    };
    let t = OpeningBalanceTables::F;
    let mut tables = Body::new()
        .table(t.accounts, accounts)
        .table(t.cash, [account(bank, 800_000), account(sea, 39_600)])
        .table(
            t.stock,
            [Body::new()
                .set(st.warehouse, Ref::new(raw))
                .set(st.item, Ref::new(flour))
                .set(st.qty, Qty::from_int(1000))
                .set(st.amount, Amount::from_int(16_000))
                .set(st.account, acc::RAW_MATERIALS.account())],
        )
        .table(
            t.settlements,
            [Body::new()
                .set(se.counterparty, Ref::new(smak))
                .set(se.contract, Ref::new(smak_contract))
                .set(se.side, OpeningSide::Customer)
                .set(se.amount, cards::amount(SALE_TOTAL)?)
                .set(se.vat_amount, Amount::from_int(31_800))],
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
    volume::publish_opening_dues(demo, &doc)?;
    demo.put("receivable.smak", cards::Receivable { amount: SALE_TOTAL })?;
    // Uses `json!` for the fixed asset cards: mod-assets adds the depreciation part of the card,
    // which the demo module does not see. The bakery has had the building (103) since December y−5
    // and the oven (104) since June y−2, both on 91 of the bakery: 1 440 000 / 240 = 6 000.00 and
    // 576 000 / 72 = 8 000.00 a month.
    let shop = demo.r("division.shop")?;
    let building = demo.catalog(
        engine::accounting::assets::card::FixedAsset::CODE,
        "Будівля пекарні",
        json!({"org": demo.org, "inventoryNumber": "0101", "account": "103",
               "expense": {"account": "91", "analytics": {"division": shop}},
               "usefulLife": 240, "taxGroup": "3.1", "taxUsefulLife": 240}),
    )?;
    demo.set_ref("asset.building", building);
    let oven = demo.catalog(
        engine::accounting::assets::card::FixedAsset::CODE,
        "Піч хлібопекарська тунельна",
        json!({"org": demo.org, "inventoryNumber": "0102", "account": "104",
               "expense": {"account": "91", "analytics": {"division": shop}},
               "usefulLife": 72, "taxGroup": "4", "taxUsefulLife": 72}),
    )?;
    demo.set_ref("asset.oven", oven);
    Ok(())
}
