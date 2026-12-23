//! The profile of `demo_fop3`, a sole proprietor's small studio: 45 clients (20 VAT payers, 10
//! non-payers, 10 sole proprietors, 5 nonresidents in USD), 12 suppliers of services, the services
//! it sells and buys, 6 more employees (7 with the story's one; the 3rd group has no cap on
//! employees, ПКУ пп. 291.4.3), the second bank account and the client in euros. That client brings
//! the account «Рахунок у євро», the nonresident Haievolan GmbH (Germany; one of the 5 nonresidents
//! of the full profile, its card made if the profile has none) and its contract EX-<year after the
//! story>/12 in EUR, whose three payments in December of that year the cash module receives
//! (`mod-cash/src/setup/demo/fop3.rs`, Day part 705). The income of about 7–8 млн грн a year (76–79
//! % of the 3rd group's limit) comes from the flows of the trade and cash modules; the catalogs
//! carry no VAT (not a VAT payer: `EXEMPT` as in the story).

use chrono::NaiveDate;
use engine::core_catalogs::DivisionKind;
use engine::demo::vol::{CustomerKind, StaffKind, SupplierKind, VolCustomer};
use engine::demo::{Demo, DemoPart, Volume};
use engine::prelude::*;

use super::{DivisionSpec, Org, PositionSpec, Profile, ServiceSpec};
use crate::templates::DEMO_FOP3;
use crate::templates::cards::{
    BankAccount, BankAccountKind, Body, Code, Contract, ContractData, ContractVatMode,
    Counterparty, CounterpartyData, CounterpartyKind, Currency, Kind, Ref, bank_account,
};
use kernel::Address;

/// The account in euros (fictional, the check digits are right; the bank of the story's
/// accounts).
const EUR_IBAN: &str = "UA793052990000026001000000203";
/// The client in euros (fictional).
pub const EUR_CLIENT: &str = "Haievolan GmbH";

/// The services of the studio. A client's monthly act (one or two lines) is about 10 000.00, so the
/// 38 acts of a month at full scale bring about 4.7 млн грн a year. With the story's income that is
/// about 70 % of the limit of group 3, below the 80 % at which `fop.income_limit` warns (the aim is
/// 76–79 %). At 85 000.00 a line, the limit would stop the sales of a full database in March.
const SERVICES: &[ServiceSpec] = &[
    ServiceSpec {
        name: "Розроблення вебзастосунку",
        code: "62.01",
        price: 11_900,
        cost: 0,
    },
    ServiceSpec {
        name: "Розроблення мобільного застосунку",
        code: "62.01",
        price: 16_800,
        cost: 0,
    },
    ServiceSpec {
        name: "Тестування програмного забезпечення",
        code: "62.01",
        price: 5_600,
        cost: 0,
    },
    ServiceSpec {
        name: "Консультування з питань інформатизації",
        code: "62.02",
        price: 3_500,
        cost: 0,
    },
    ServiceSpec {
        name: "Супровід програмного забезпечення",
        code: "62.09",
        price: 4_200,
        cost: 0,
    },
    ServiceSpec {
        name: "Дизайн інтерфейсів користувача",
        code: "74.10",
        price: 6_300,
        cost: 0,
    },
    ServiceSpec {
        name: "Аналіз і опис вимог до програмного забезпечення",
        code: "62.02",
        price: 4_550,
        cost: 0,
    },
    ServiceSpec {
        name: "Технічне документування",
        code: "62.09",
        price: 2_520,
        cost: 0,
    },
    ServiceSpec {
        name: "Хостинг серверів",
        code: "63.11",
        price: 0,
        cost: 6_500,
    },
    ServiceSpec {
        name: "Ліцензії на програмне забезпечення",
        code: "58.29",
        price: 0,
        cost: 9_000,
    },
    ServiceSpec {
        name: "Послуги зв'язку та інтернету",
        code: "61.10",
        price: 0,
        cost: 1_200,
    },
    ServiceSpec {
        name: "Бухгалтерські послуги",
        code: "69.20",
        price: 0,
        cost: 7_000,
    },
    ServiceSpec {
        name: "Навчальні курси для працівників",
        code: "85.59",
        price: 0,
        cost: 12_000,
    },
    ServiceSpec {
        name: "Оренда офісного приміщення",
        code: "68.20",
        price: 0,
        cost: 28_000,
    },
];

const fn pos(
    code: &'static str,
    name: &'static str,
    classifier: &'static str,
    count: u32,
    pay: (i64, i64),
    female: u32,
) -> PositionSpec {
    PositionSpec {
        code,
        name,
        classifier,
        count,
        pay,
        account: "92",
        female,
        kind: StaffKind::Staff,
    }
}

const DIVISIONS: &[DivisionSpec] = &[DivisionSpec {
    name: "Студія розроблення",
    kind: DivisionKind::Other,
    positions: &[
        pos(
            "software_developer",
            "Розробник програмного забезпечення",
            "2132.2",
            3,
            (28_000, 42_000),
            300,
        ),
        pos(
            "software_tester",
            "Фахівець з тестування програмного забезпечення",
            "3121",
            1,
            (22_000, 28_000),
            600,
        ),
        pos("designer", "Дизайнер", "2452.2", 1, (24_000, 32_000), 700),
        pos(
            "office_manager",
            "Офіс-адміністратор",
            "4115",
            1,
            (14_000, 17_000),
            800,
        ),
    ],
}];

/// The profile of the sole proprietor's studio.
pub const PROFILE: Profile = Profile {
    template: DEMO_FOP3,
    customers: &[
        (CustomerKind::VatPayer, 20),
        (CustomerKind::NonPayer, 10),
        (CustomerKind::Fop, 10),
        (CustomerKind::Nonresident, 5),
    ],
    suppliers: &[(SupplierKind::Services, 12)],
    items: 0,
    groups: &[],
    services: SERVICES,
    warehouses: &[],
    divisions: DIVISIONS,
    currencies: &["USD"],
    customer_terms: &[5, 7, 10, 15],
    supplier_terms: &[5, 10, 15],
    money: 400_000,
    debtors: 300,
    creditors: 200,
    debt: (5_000, 60_000),
    stock_packs: (0, 0),
    vat_rate: engine::vat::VatRate::Exempt,
};

/// The employees of the sole proprietor in a volume mode (the card has no category: the
/// categories of ст. 2 Закону № 996-XIV are of legal entities).
pub fn employees(volume: Volume, story_employees: u32) -> u32 {
    story_employees + PROFILE.employees(volume)
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(
        DemoPart::setup(
            DEMO_FOP3,
            25,
            "Обсяг: клієнти, постачальники, послуги, працівники, другий рахунок, клієнт у євро",
            master,
        )
        .volume(),
    );
}

fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::seed(demo, &PROFILE, &Org { vat_payer: false })?;
    eur_client(demo)
}

/// The nonresident customer of the profile named `name` (`None` if the profile has none).
fn profile_customer(demo: &Demo<'_, '_>, name: &str) -> Result<Option<Id>> {
    let read = demo.ctx.read();
    for c in demo.vol::<VolCustomer>()? {
        if c.kind == CustomerKind::Nonresident
            && read.catalog_item_of(Counterparty::CODE, &c.cp)?.name == name
        {
            return Ok(Some(c.cp));
        }
    }
    Ok(None)
}

/// The contract number of the client in euros: the contract is signed in December of the year after
/// the story (`EX-2026/12` for the story of 2025).
pub fn eur_contract_number(story_year: i32) -> String {
    format!("EX-{}/12", story_year + 1)
}

/// The client in euros: the account «Рахунок у євро» (role `bank.eur`, the account in the currency
/// EUR that the cash parts look for), the nonresident Haievolan GmbH from Germany (`cp.eur_client`)
/// and its contract of services in EUR without VAT, signed on 1 December of the year after the
/// story (`contract.eur_client`). The full profile already has the company among its nonresident
/// customers (a generator name, Berlin, a contract in dollars), so it gets a second contract, in
/// euros: one card, as on the landing. A smaller profile without the company gets the card. All
/// this is created after the profile's master data, so the codes of the profile's cards stay as
/// they were.
fn eur_client(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let year = demo.story_year() + 1;
    let eur = demo.by_code(Currency::CODE, kernel::Currency::EUR.as_str())?;
    let account = bank_account(
        org,
        EUR_IBAN,
        "АТ «Демо Банк»",
        Some("305299"),
        BankAccountKind::Current,
    )
    .set(engine::cash::BankAccountData::F.currency, Ref::new(eur));
    let account = demo.catalog(BankAccount::CODE, "Рахунок у євро", account.into())?;
    demo.set_ref("bank.eur", account);
    let cp = match profile_customer(demo, EUR_CLIENT)? {
        Some(cp) => cp,
        None => {
            let f = CounterpartyData::F;
            demo.catalog(
                Counterparty::CODE,
                EUR_CLIENT,
                Body::new()
                    .set(f.kind, CounterpartyKind::Nonresident)
                    .set(f.vat_payer, false)
                    .set(f.country, Code::new("DE"))
                    .set(f.full_name, EUR_CLIENT.to_string())
                    .set(
                        f.address,
                        Address::from_text("Beispielstraße 12, 10115 Berlin, Germany"),
                    )
                    .into(),
            )?
        }
    };
    demo.set_ref("cp.eur_client", cp);
    let signed =
        NaiveDate::from_ymd_opt(year, 12, 1).ok_or_else(|| Error::internal("некоректний рік"))?;
    let number = eur_contract_number(demo.story_year());
    let c = ContractData::F;
    let data = crate::templates::cards::contract(org, Ref::new(cp))
        .set(c.kind, "SALE".into())
        .set(c.number, number.clone())
        .set(c.date, signed)
        .set(c.currency, Ref::new(eur))
        .set(c.vat_mode, ContractVatMode::None)
        .set(c.supply_place_abroad, true);
    let contract = demo.catalog(Contract::CODE, &format!("Договір № {number}"), data.into())?;
    demo.set_ref("contract.eur_client", contract);
    Ok(())
}
