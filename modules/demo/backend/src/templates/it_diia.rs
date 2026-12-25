//! The demo quarter of «ТОВ «Приклад Софт»» (template `demo_it_diia`): an LLC that develops
//! software to order, a resident of Дія Сіті since March of the previous year, on the special
//! conditions of the profit tax from 1 January of the demo year (the capital withdrawal tax, ПКУ
//! п. 141.10, 136.8 — (unverified)), a VAT payer.
//!
//! The template seeds the **last three months** of a year (`templates`, `span`): October–December
//! of a finished year (closed, the year closed too) or the three months up to the last finished
//! month of the current year. The opening balances are dated the day before the first month. Every
//! month is the same, but the second one, where the gig specialists did little work and the average
//! pay of the specialists falls below 1 200 € (Закон № 1667-IX ст. 5 ч. 1 п. 2): the closing step
//! «Перевірка вимог Дія Сіті» adds the ПДФО 18 % − 5 % (Дт 949 Кт 641, ПКУ пп. 170.14¹.5) and the
//! ЄСВ up to 22 % (Закон № 2464-VI ч. 5, 14¹ ст. 8). The year of the status and the next one are
//! the transition period (пп. 170.14¹.6): five specialists, fewer than nine, is only a warning.
//!
//! A month (`i` — the index 0, 1, 2 of the seeded month):
//! * 1st — the office rent 40 000.00 + VAT 8 000.00 and the landlord's tax invoice; the office and
//!   the SaaS serve the taxable and the export contracts — «частково в оподатковуваних операціях»,
//!   the compensating liabilities VAT × 88 % (ст. 199 ПКУ);
//! * 3rd — the SaaS subscription of a nonresident, 600 USD at the НБУ rate: the place of supply is
//!   Ukraine (п. 186.3 ПКУ), the company charges the VAT itself — a tax invoice of type 14
//!   registered the same day (ПКУ п. 208.2, 198.1 «в»);
//! * 5th — the salaries of the previous month with ПДФО 5 % and ВЗ 5 %, the subscription is paid in
//!   USD, the rent is paid;
//! * 10th — the Ukrainian customer pays the act of the previous month; 15th — the nonresident pays
//!   the act of the previous month in USD; 20th — ЄСВ of the previous month (the minimum
//!   contribution 22 % × МЗП of every specialist and its additions), the ПДФО added by the closing,
//!   the VAT of the previous month from СЕА;
//! * 25th — the act to the Ukrainian customer 100 000.00 + VAT 20 000.00 and its tax invoice;
//!   26th–27th — the act of the subcontractor (a sole proprietor who gave the extract of ЄДР, no
//!   withholdings, п. 177.8 ПКУ; 4ДФ ознака 157 — the act and the payment) and its payment, the
//!   bank fee; 28th — the top-up of СЕА and the registration in ЄРПН;
//! * the last day — the act to the nonresident in USD (the place of supply abroad: not an object of
//!   VAT, declaration line 5), the gig acts paid the same day with ПДФО 5 % and ВЗ 5 %, the payroll
//!   of the month (ПДФО 5 %, ВЗ 5 %, ЄСВ — the minimum contribution);
//! * the second month: a sale of 15 000 USD, a civil contract (ЦПХ: ПДФО 18 %, ЄСВ 22 % — the
//!   executor is not a specialist, пп. 14.1.283 ПКУ);
//! * the third month: the document «Нарахування дивідендів» — 600 000.00: the holding (a resident
//!   company, 70 %) 420 000.00, the founder (an individual, 30 %) 180 000.00 with ПДФО 5 % and the
//!   military levy 5 % withheld at the accrual (9 000.00 + 9 000.00; ПКУ пп. 167.5.2, 170.5.4);
//!   paid on the 23rd — 420 000.00 and 162 000.00; the capital withdrawal tax 9 % on the date of
//!   each payment from the dividends before the taxes — 37 800.00 + 16 200.00 = 54 000.00 (Дт 981
//!   Кт 641, ПКУ пп. 135.2.1.1, 137.10.4.1, п. 136.8);
//! * the closing: depreciation, the revaluation of the currency, «Перевірка вимог Дія Сіті»; the
//!   profit tax of ст. 134 is not charged on the special conditions.
//!
//! The numbers are computed by hand, not taken from the program.
//!
//! This file holds the company, its status and policy, the rates, the master data of the core
//! catalogs and the opening balances; the operations are the parts of the modules (`setup/demo/`).
//! The timeline (`i` — the index of the seeded month):
//!
//! | Stage | Order | Module | Part |
//! |---|---:|---|---|
//! | setup | 5 | payroll | volume: the policy section «payroll» — the vacation reserve 8,3 % of an employer out of the micro category (НП(С)БО 25 розд. I п. 7) |
//! | setup | 10 | demo | the status of Дія Сіті, the policy, the rates, the accounts, the counterparties, the items |
//! | setup | 13 | cash | the payee details of the taxes: the real accounts of the lists of ГУ ДПС у м. Києві for the district of the address |
//! | setup | 15 | payroll | the kind of activity of Дія Сіті of the services (ч. 4 ст. 5 Закону № 1667-IX) |
//! | setup | 20 | vat | the VAT payer's data table |
//! | setup | 25 | vat | the share of the taxable supplies of the previous year (12 %, п. 199.2) in the policy |
//! | setup | 30 | demo | the positions and the people |
//! | setup | 35 | payroll | the profession «Інженер-програміст» of the developer's position |
//! | setup | 40 | payroll | the gig contracts of the year |
//! | setup | 45 | demo | volume: the master data of the profile (`volume::it_diia`) |
//! | setup | 50 | payroll | the opening rows of the salaries and their taxes |
//! | setup | 55 | payroll | the income of the Дія Сіті specialists before the start of accounting (the limit of 240 000 €) |
//! | setup | 56 | payroll | volume: the kind of activity of the volume services (ч. 4 ст. 5 of Law № 1667-IX) |
//! | setup | 60 | vat | the opening row of the VAT of the previous month |
//! | setup | 70 | demo | the opening balances, the server and the laptops |
//! | setup | 80 | assets | the opening of the fixed assets |
//! | setup | 85 | payroll | volume: the people (when the master data has none), the salaries of the month before the calendar, the payroll history of the year before, the contracts of the gig specialists and contractors |
//! | setup | 200 | payroll | the staffing table in force from the first month (the order of the day of the opening balances) |
//! | setup | 205 | vat | volume: the codes of the volume goods and services in the VAT payer's data table |
//! | setup | 990 | demo | the demo people in the roles of the seed, password `demo` (`people.rs`) |
//! | day | 905 | vat | volume: the suppliers' tax invoices of the volume receipts registered that day |
//! | day | 5 | demo | volume: the rates of a month the base reaches after its creation |
//! | day | 280 | trade | the volume: the purchases of the day — goods by the reorder rule, services, a return to a supplier (`mod-trade/src/setup/demo/volume.rs`) |
//! | day | 300 | trade | the volume: the invoices, the sales and the returns of the customers of the day |
//! | day | 560 | payroll | volume: the hires with the notice J3001005, vacations, sick leaves, the March raise; on the last working day of the 1st–15th the dismissals and the accrual of the first half of the month (the advance), paid on the 20th (to the people leaving — on the day); the acts of the gig specialists and contractors, their payments |
//! | month | 5 | trade | the first month — the analytics by projects (a part of the labels of R): the type «Проєкт» (may be a cost object), two projects, «Проєкт» allowed on 92 and 703 |
//! | month | 10 | trade | 1st — the rent |
//! | month | 15 | vat | volume, 1 January of a later year: the share of the year before (its recalculation) in the policy |
//! | month | 20 | vat | the landlord's tax invoice |
//! | month | 30 | trade | 3rd — the SaaS subscription |
//! | month | 40 | vat | the tax invoice of type 14, registered |
//! | month | 50 | payroll | 5th — the salaries of the previous month, ПДФО and ВЗ due (volume: on the 5th itself, the open month too) |
//! | month | 60 | cash | the taxes paid, the subscription and the rent paid |
//! | month | 62 | payroll | October: the internal check of the military lists and the reconciliation with the ТЦК (when anyone is on the registration) |
//! | month | 70 | cash | 10th, 15th — the customers pay the acts of the previous month |
//! | month | 80 | payroll | 20th — ЄСВ of the previous month due (volume: on the 20th itself) |
//! | month | 85 | cash | the taxes paid |
//! | month | 86 | payroll | 20th — the ПДФО added by the closing of the previous month due (volume: on the 20th itself) |
//! | month | 90 | vat | the VAT of the previous month due from СЕА |
//! | month | 100 | cash | the taxes paid |
//! | month | 110 | cash | `i = 1`: the sale of currency |
//! | month | 120 | payroll | `i = 1`: the civil contract, its act and payment |
//! | month | 130 | cash | the taxes paid |
//! | month | 140 | finance | `i = 2`: the dividends accrued («Нарахування дивідендів»); a later year — in the same month |
//! | month | 150 | cash | `i = 2`: the dividends paid |
//! | month | 160 | closing | `i = 2` (a later year — the same month): the capital withdrawal tax «на підставі» each payment |
//! | month | 170 | trade | 25th — the act to the Ukrainian customer |
//! | month | 180 | vat | its tax invoice |
//! | month | 205 | vat | the consolidated tax invoice of ст. 199 (type 08, code 2) of the rent and the SaaS |
//! | month | 190 | trade | 26th — the act of the subcontractor |
//! | month | 200 | cash | 27th — the subcontractor paid, the bank fee |
//! | month | 210 | vat | 28th — the VAT payable for the top-up |
//! | month | 220 | cash | the top-up of СЕА |
//! | month | 230 | vat | the tax invoice of the 25th registered |
//! | month | 240 | trade | the last day — the act to the nonresident |
//! | month | 245 | payroll | January of a year after the story: the gig contracts of the year |
//! | month | 250 | payroll | the act of the first gig specialist, paid |
//! | month | 260 | cash | the taxes paid |
//! | month | 270 | payroll | the act of the second gig specialist, paid |
//! | month | 280 | cash | the taxes paid |
//! | month | 290 | payroll | the payroll of the month |
//! | month | 295 | vat | the consolidated tax invoice registered |
//! | month | 300 | vat | December: the annual recalculation of the share (п. 199.4), its adjustments registered |
//! | month | 305 | vat | volume: every tax invoice and adjustment of the month registered |
//! | day | 700 | cash | volume: the customers pay by their profiles (cash: `vol.receivables`) |
//! | day | 710 | cash | volume: the suppliers paid when due and the money is there (cash: `vol.payables`) |
//! | day | 720 | cash | volume: the currency of the nonresidents sold |
//! | day | 730 | cash | volume: business trips and advance reports, purchases for cash, the cash handed in |
//! | day | 750 | cash | volume: the open month of a day cutoff — the taxes due by the running day paid on it |
//! | month | 560 | cash | volume, the last day: the fee of the second bank account |
//! | month | 905 | cash | volume, on the 5th of the open month: the taxes of the wages of the previous month paid that day |
//! | month | 915 | cash | volume, on the 15th of the open month: the ЄСВ left due paid that day |
//! | month | 920 | cash | volume, on the 20th of the open month: the ЄСВ and the ПДФО of Дія Сіті left due paid that day |
//! | month | 600 | payroll | volume, a whole month after its payroll: the ПДФО and ВЗ the payroll adds to the share of the advance payouts, due on their days |
//! | month | 990 | cash | volume, a whole month: the taxes left due on its days after the story's last «Сплата податків» paid with their dates |
//! | month | 995 | regforms | in the last seeded month: the reports of the seeded periods whose last day is before the day the base is made marked «подано» on that day — the demo accountant files in time (dg-fix1) |
//!
//! The volume parts of the assets and the stock (`volume` modes only, the stage `day` runs on every
//! day of the calendar):
//!
//! | Stage | Order | Module | Part |
//! |---|---:|---|---|
//! | day | 615 | assets | volume: on the first day the fixed assets in use at the start with a laptop per person (dated the day before); the receipts (a laptop for every hire), commissioning and liquidations of the assets |

use chrono::NaiveDate;
use engine::demo::vol::StaffKind;
use engine::demo::{Demo, DemoPart, Volume, id_of};
use engine::prelude::*;
use engine::vat::VatRate;

use super::DEMO_IT_DIIA;
use super::cards::{self, *};
use super::volume;

/// Name of the company (fictional).
pub const ORG_NAME: &str = "ТОВ «Приклад Софт»";
/// ЄДРПОУ of the company (fictional, the check digit is right).
pub const ORG_EDRPOU: &str = "44770017";
const ORG_IPN: &str = "447700126596";
/// The first demo year: J0500111 (07.2026) and the Дія Сіті rules of 2026.
pub const FIRST_YEAR: i32 = 2026;
/// Seeded months: the last three months of the year.
pub const MONTHS: u32 = 3;

const CURRENT_IBAN: &str = "UA323052990000026000000000501";
const SEA_IBAN: &str = "UA443052990000026005000000503";
const USD_IBAN: &str = "UA733052990000026001000000505";

/// A specialist or a contractor of the company (fictional names, РНОКПП with right check digits).
pub struct Person {
    pub name: &'static str,
    pub rnokpp: &'static str,
    /// A labour contract, a gig contract or a civil contract.
    pub employment: StaffKind,
    pub position: Option<(&'static str, &'static str)>,
    /// Monthly salary (employees) or the gig acts of the three months.
    pub pay: [&'static str; 3],
}

/// The staff: three employees, two gig specialists (the five specialists of Дія Сіті) and the
/// executor of a civil contract.
pub const STAFF: [Person; 6] = [
    Person {
        name: "Кравець Андрій Олегович",
        rnokpp: "3101501236",
        employment: StaffKind::Staff,
        position: Some(("director", "Директор")),
        pay: ["90000", "90000", "90000"],
    },
    Person {
        name: "Мельник Оксана Ігорівна",
        rnokpp: "3254304560",
        employment: StaffKind::Staff,
        position: Some((
            "senior_developer",
            "Провідний розробник програмного забезпечення",
        )),
        pay: ["110000", "110000", "110000"],
    },
    Person {
        name: "Литвин Денис Сергійович",
        rnokpp: "3345617892",
        employment: StaffKind::Staff,
        position: Some((
            "qa_engineer",
            "Інженер з тестування програмного забезпечення",
        )),
        pay: ["60000", "60000", "60000"],
    },
    Person {
        name: "Зайченко Марта Павлівна",
        rnokpp: "3428712342",
        employment: StaffKind::Gig,
        position: None,
        // The second month: a small task only.
        pay: ["80000", "12000", "85000"],
    },
    Person {
        name: "Олійник Тарас Богданович",
        rnokpp: "3501205673",
        employment: StaffKind::Gig,
        position: None,
        pay: ["70000", "10000", "70000"],
    },
    Person {
        name: "Ковтун Ірина Миколаївна",
        rnokpp: "3388909880",
        employment: StaffKind::Contractor,
        position: None,
        // The civil contract of the second month.
        pay: ["0", "20000", "0"],
    },
];
/// Index of the director in [`STAFF`].
const DIRECTOR: usize = 0;
/// The employees (labour contracts) in [`STAFF`].
const EMPLOYEES: std::ops::Range<usize> = 0..3;

/// The НБУ rate of the US dollar in the seeded month with index `i`: 41.50 + 0.20 × i on the 1st
/// (`step` 0), 0.10 more from the 15th (`step` 1) and 0.20 more on the last day (`step` 2).
pub fn usd_rate(i: u32, step: u32) -> Result<Rate> {
    super::rate(
        kernel::Currency::USD,
        super::kopecks(4150 + 20 * i64::from(i) + 10 * i64::from(step)),
    )
}

/// НБУ rate of the euro on the 1st of the seeded month with index `i`: 48.50 + 0.20 × i.
pub fn eur_rate(i: u32) -> Result<Rate> {
    super::rate(
        kernel::Currency::EUR,
        super::kopecks(4850 + 20 * i64::from(i)),
    )
}

/// The number of months from October of the first year (the first story month of a whole year) to
/// `period`, negative before it: the index of [`usd_rate`] and [`eur_rate`] extended over the
/// calendar of a volume database.
fn story_index(period: Period) -> i64 {
    Period::new(FIRST_YEAR, 12 + 1 - MONTHS)
        .map(|first| i64::from(first.months_until(period)))
        // saturate: demo database: the generator's own value, not an accounting fact
        .unwrap_or(0)
}

/// The USD rate on the 1st of each month before the story in a volume database (January–September
/// of the first year), as offsets in kopecks from [`usd_rate`] `(0, 0)`: a gentle wave that departs
/// from the rate of the opening day and returns to it, so the story's opening and its months keep
/// their numbers.
const USD_BEFORE: [i64; 9] = [10, 25, 35, 30, 15, 0, -10, -15, -5];

/// The USD rate points of a month of a volume database. Before the story: the 1st of the month
/// ([`USD_BEFORE`]). After it: the growth of [`usd_rate`] continued (41.50 + 0.20 × the index, +
/// 0.10 from the 15th, + 0.20 on the last day).
fn usd_points(period: Period) -> Result<Vec<(NaiveDate, Rate)>> {
    let index = story_index(period);
    let base = 4150;
    if index < 0 {
        let wave = USD_BEFORE
            .get(usize::from(period.month_of().index0()))
            .copied()
            // saturate: demo database: the generator's own value, not an accounting fact
            .unwrap_or(0);
        let rate = super::rate(kernel::Currency::USD, super::kopecks(base + wave))?;
        return Ok(vec![(period.first_day(), rate)]);
    }
    let rate = |step: i64| {
        super::rate(
            kernel::Currency::USD,
            super::kopecks(base + 20 * index + 10 * step),
        )
    };
    let mid = period.first_day() + chrono::Duration::days(14);
    Ok(vec![
        (period.first_day(), rate(0)?),
        (mid, rate(1)?),
        (period.last_day(), rate(2)?),
    ])
}

/// The EUR rate point of a month of a volume database: 1 January keeps [`EUR_JANUARY`] (the rate of
/// the limit), the months before the story move from it towards the story's 48.50 (+ 0.48 a month),
/// and the months after the story continue [`eur_rate`].
fn eur_points(period: Period) -> Result<Vec<(NaiveDate, Rate)>> {
    let jan: Rate = EUR_JANUARY
        .parse()
        .map_err(|e| Error::internal(format!("демо: курс EUR «{EUR_JANUARY}»: {e}")))?;
    let index = story_index(period);
    let rate = if period.month() == 1 {
        jan
    } else if index < 0 {
        jan + super::kopecks(48 * i64::from(period.month() - 1))
    } else {
        super::kopecks(4850 + 20 * index)
    };
    Ok(vec![(
        period.first_day(),
        super::rate(kernel::Currency::EUR, rate)?,
    )])
}

/// The rates of a month that the database reaches after its creation (`demo.extend`).
fn rates(demo: &mut Demo<'_, '_>) -> Result<()> {
    volume::rates_of_month(demo, "USD", usd_points)?;
    volume::rates_of_month(demo, "EUR", eur_points)?;
    volume::rates_month_done(demo)
}

/// НБУ rate of the euro on 1 January of the demo year (for the limit of 240 000 €, пп. 170.14¹.3
/// ПКУ).
pub const EUR_JANUARY: &str = "44.20";

/// The VAT payable of the month before the first one (20 000 − 8 000, from the previous program):
/// the money on СЕА on the opening date.
const VAT_PAYABLE: &str = "12000";
/// The act of the month before the first one, unpaid on the opening date, USD.
const EXPORT_OPENING_USD: &str = "18000";
/// The act of the Ukrainian customer of the month before the first one with VAT, unpaid.
const DOMESTIC_OPENING: &str = "120000";

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(
        DEMO_IT_DIIA,
        10,
        "Статус Дія Сіті, політика, курси, рахунки, контрагенти, номенклатура",
        master,
    ))
    .demo(DemoPart::setup(DEMO_IT_DIIA, 30, "Посади і люди", people))
    .demo(DemoPart::setup(
        DEMO_IT_DIIA,
        70,
        "Залишки на початок обліку, сервер і ноутбуки",
        opening,
    ))
    .demo(DemoPart::day(
        DEMO_IT_DIIA,
        5,
        "Обсяг: курси НБУ місяця, не засіяного зі створенням бази",
        rates,
    ));
}

/// The company: in a volume mode a medium enterprise with the full statements
/// ([`volume::it_diia::size`]).
pub(super) fn organization(
    ctx: &mut WriteCtx<'_>,
    mode: Volume,
    start: Option<NaiveDate>,
) -> Result<Id> {
    let office = ctx
        .catalog_by_code(TaxOfficeCatalog::CODE, "2650")?
        .map(|o| o.id);
    let director = &STAFF[DIRECTOR];
    let signature = "Андрій КРАВЕЦЬ";
    // The kinds of activity: classes of the core classifier `kved` (ДК 009:2010).
    let activities = crate::scenario::activities(&ctx.read(), &["62.01"])?;
    let f = OrganizationData::F;
    let data = Body::new()
        .set(f.kind, OrgKind::Legal)
        .set(
            f.full_name,
            "Товариство з обмеженою відповідальністю «Приклад Софт»".into(),
        )
        .set(
            f.edrpou,
            super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, ORG_EDRPOU)?,
        )
        .set(
            f.ipn,
            super::requisite(engine::meta::FieldCheck::Ipn, ORG_IPN)?,
        )
        .set(f.vat_payer, true)
        .set(f.tax_system, OrgTaxSystem::General)
        .opt(f.tax_office, office.map(Ref::new))
        .set(
            f.address,
            Address::from_text("01001, м. Київ, Печерський р-н, вул. Прикладна, 21, оф. 5"),
        )
        .set(f.zip, "01001".into())
        .set(f.phone, "+380445550177".into())
        .set(f.email, "office@pryklad-soft.example.com".into())
        .set(f.director, director.name.into())
        .set(f.director_name, signature.into())
        .set(
            f.director_rnokpp,
            super::requisite(engine::meta::FieldCheck::Rnokpp, director.rnokpp)?,
        )
        .set(f.accountant, director.name.into())
        .set(f.accountant_name, signature.into())
        .set(
            f.accountant_rnokpp,
            super::requisite(engine::meta::FieldCheck::Rnokpp, director.rnokpp)?,
        )
        // The КАТОТТГ of the Печерський district of Kyiv: the district of the address and of the
        // accounts for the taxes paid to the district budget (`mod-cash` demo payees).
        .set(
            f.katottg,
            kernel::Katottg::parse("UA80000000000624772")
                .map_err(|e| Error::internal(e.message()))?,
        )
        .set(f.koatuu, "8036100000".into())
        .set(f.territory, "м. Київ".into())
        .set(f.kopfg, "240".into())
        .set(
            f.legal_form,
            "Товариство з обмеженою відповідальністю".into(),
        )
        // These are the details for the invoices and acts to the nonresident customer.
        .set(f.name_en, "Pryklad Soft Limited Liability Company".into())
        .set(
            f.address_en,
            "21 Prykladna St., office 5, Kyiv, 01001, Ukraine".into(),
        )
        .set(f.director_name_en, "Andrii KRAVETS".into())
        .set(f.accountant_name_en, "Andrii KRAVETS".into())
        // By ст. 2 ч. 2 Закону № 996-XIV and the demo figures this is a micro-enterprise: assets ≈
        // 4,7 млн грн (≤ 16 472 225 грн = 350 000 € × 47,0635), 5 workers (≤ 10), revenue of the
        // months ≈ 2,9 млн грн (≤ 32 944 450 грн). It compiles the statements of a small enterprise
        // (ст. 11).
        .set(f.enterprise_category, EnterpriseCategory::Micro)
        .set(f.reporting_framework, ReportingFramework::Small)
        .table(crate::scenario::ACTIVITIES, activities)
        .set(f.has_inventory, false)
        .set(f.has_employees, true)
        .set(f.has_fixed_assets, true)
        .set(f.has_foreign_currency, true)
        // The header's «Середня кількість працівників» is the same number that the personnel
        // records give (Інструкція № 286 п. 3.1): the three employees and the two gig specialists
        // all year; the one-month civil contract counts as 1 / 12 → 0.
        .set(
            f.employees,
            i64::try_from(
                STAFF
                    .iter()
                    .filter(|p| p.employment != StaffKind::Contractor)
                    .count(),
            )
            .map_err(Error::internal)?,
        );
    let data = if mode.is_on() {
        volume::sized(
            data,
            &volume::it_diia::size(
                mode,
                u32::try_from(EMPLOYEES.len()).map_err(Error::internal)?,
            ),
        )
    } else {
        data
    };
    crate::scenario::organization(ctx, ORG_EDRPOU, ORG_NAME, data, start)
}

/// The day before the first seeded month, which is the date of the opening balances. A volume
/// database opens on the day before its calendar, 31 December of the previous year (the calendar
/// starts in January, `templates::volume_start`).
fn opening_day(demo: &Demo<'_, '_>) -> Result<NaiveDate> {
    demo.opening_day()
}

/// The status, the policy, the rates, the accounts, the counterparties with their contracts, the
/// items and the expense items. Roles: `bank.current`, `bank.sea`, `bank.usd`; `cp.<p>` and
/// `contract.<p>` of `export`, `domestic`, `saas`, `landlord`, `subcontractor`; `cp.holding`;
/// `item.development`, `item.subscription`, `item.rent`, `item.subcontract`;
/// `expense.software`, `expense.subcontract`.
fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let y = demo.year;
    let first = demo.first;
    let opening_day = opening_day(demo)?;

    // The status: the company entered the register of Дія Сіті on 14 March of the previous year and
    // was on the general conditions that year; the special conditions (the capital withdrawal tax)
    // apply from 1 January of the demo year (ПКУ п. 141.10: from the start of the year after the
    // choice). The status was acquired under ч. 3 ст. 5 Закону № 1667-IX (a newly registered
    // company), so the year of the status and the next one are the transition period for the 9
    // specialists (ПКУ пп. 170.14¹.6).
    let day = |y: i32, m: u32, d: u32| {
        NaiveDate::from_ymd_opt(y, m, d).ok_or_else(|| Error::internal("некоректний рік"))
    };
    let status_date = day(y - 1, 3, 14)?;
    for (valid_from, profit_regime) in [(status_date, "GENERAL"), (demo.policy_from()?, "SPECIAL")]
    {
        let status = crate::rpc::DiiaCityStatusSet {
            org,
            valid_from,
            resident: true,
            status_date,
            profit_regime,
            qualified_income_ok: true,
            startup: true,
        };
        demo.call("org.diiaCityStatus.set", status.params()?)?;
    }
    let policy = super::with_sections(demo, AccountingPolicy::default());
    demo.call(
        "policy.set",
        crate::rpc::policy_set(org, demo.policy_from()?, &policy)?,
    )?;

    // The НБУ rates: USD on the opening day and on the 1st, the 15th and the last day of every
    // month; EUR on 1 January (for the limit) and on the 1st of every month (for the average pay of
    // the specialists «станом на перше число», Закон № 1667-IX ст. 5 ч. 1 п. 2). Every working day
    // between these dates gets the latest of these rates.
    let mut usd = vec![(opening_day, usd_rate(0, 0)?.to_string())];
    let mut eur = vec![(demo.date(1, 1)?, EUR_JANUARY.to_string())];
    for i in 0..MONTHS {
        let m = first + i;
        let last = demo.last_day(m)?;
        for (date, step) in [(demo.date(m, 1)?, 0), (demo.date(m, 15)?, 1), (last, 2)] {
            usd.push((date, usd_rate(i, step)?.to_string()));
        }
        eur.push((demo.date(m, 1)?, eur_rate(i)?.to_string()));
    }
    if demo.volume().is_on() {
        // For a volume database, adds the rates of its calendar outside the story's months.
        let story = demo.story();
        for period in volume::calendar_months(demo) {
            let in_story = period.year() == story.year && period.month() >= first;
            if in_story {
                continue;
            }
            usd.extend(
                usd_points(period)?
                    .into_iter()
                    .map(|(d, r)| (d, r.to_string())),
            );
            eur.extend(
                eur_points(period)?
                    .into_iter()
                    // saturate: demo database: the generator's own value, not an accounting fact
                    .filter(|(d, _)| *d != demo.date(1, 1).unwrap_or(*d))
                    .map(|(d, r)| (d, r.to_string())),
            );
        }
    }
    super::seed_rates(demo, "USD", &usd)?;
    super::seed_rates(demo, "EUR", &eur)?;
    if demo.volume().is_on() {
        volume::rates_seeded(demo)?;
    }

    let usd_currency = demo.by_code(Currency::CODE, "USD")?;
    let service = demo.by_code(Unit::CODE, "service")?;
    let b = BankAccountData::F;
    let bic = |code: &str| {
        kernel::Bic::parse(code).map_err(|e| Error::internal(format!("SWIFT шаблону: {e}")))
    };
    let demo_bank = |iban: &str| {
        cards::bank_account(
            org,
            iban,
            "АТ «Демо Банк»",
            Some("305299"),
            BankAccountKind::Current,
        )
    };
    for (role, name, data) in [
        ("bank.current", "Поточний рахунок", demo_bank(CURRENT_IBAN)),
        (
            "bank.sea",
            "Рахунок СЕА ПДВ",
            cards::bank_account(
                org,
                SEA_IBAN,
                "Державна казначейська служба України",
                None,
                BankAccountKind::Vat,
            ),
        ),
        (
            "bank.usd",
            "Валютний рахунок USD",
            // These are the details for a payment from abroad: fictional SWIFT codes and the bank's
            // correspondent account with its intermediary bank.
            demo_bank(USD_IBAN)
                .set(b.currency, Ref::new(usd_currency))
                .set(b.bank_name_en, "JSC Demo Bank".into())
                .set(b.swift, bic("DEMOUAUKXXX")?)
                .set(
                    b.intermediary_bank,
                    "Example Correspondent Bank N.A., New York, USA".into(),
                )
                .set(b.intermediary_swift, bic("EXCBUS33")?)
                .set(b.intermediary_account, "0011223344".into()),
        ),
    ] {
        let id = demo.catalog(BankAccount::CODE, name, data.into())?;
        demo.set_ref(role, id);
    }

    let (cp_f, c_f) = (CounterpartyData::F, ContractData::F);
    let contract_date = day(y - 1, 12, 20)?;
    let nonresident = |country: &str, address: &str| {
        Body::new()
            .set(cp_f.kind, CounterpartyKind::Nonresident)
            .set(cp_f.vat_payer, false)
            .set(cp_f.country, Code::new(country))
            .set(cp_f.address, Address::from_text(address))
    };
    let payer = |edrpou: &str, ipn: &str, iban: &str, address: &str| -> Result<Body> {
        Ok(Body::new()
            .set(cp_f.kind, CounterpartyKind::Legal)
            .set(
                cp_f.edrpou,
                super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, edrpou)?,
            )
            .set(
                cp_f.ipn,
                super::requisite(engine::meta::FieldCheck::Ipn, ipn)?,
            )
            .set(cp_f.vat_payer, true)
            .set(cp_f.iban, iban.into())
            .set(cp_f.address, Address::from_text(address)))
    };
    // The terms of a contract after its number and date: the kind, the currency, the VAT, the place
    // of supply and the days to pay.
    let terms = |kind: &str, currency: bool, vat: ContractVatMode, abroad: bool, days: bool| {
        Body::new()
            .set(c_f.kind, kind.into())
            .opt(c_f.currency, currency.then(|| Ref::new(usd_currency)))
            .set(c_f.vat_mode, vat)
            .opt(c_f.supply_place_abroad, abroad.then_some(true))
            .opt(c_f.payment_days, days.then_some(15))
    };
    for (role, name, data, number, extra) in [
        (
            "export",
            "Fabrikam Digital Ltd",
            // The country of registration (ПК КС): the form 9-ЗЕЗ гр. В/Г.
            nonresident("GB", "1 Example Road, London, United Kingdom"),
            "FD-2026/01",
            terms("SALE", true, ContractVatMode::None, true, true),
        ),
        (
            "domestic",
            "ТОВ «Приклад Маркет»",
            payer(
                "44770022",
                "447700226594",
                "UA053052990000026000000000502",
                "02094, м. Київ, вул. Торгова, 12",
            )?,
            "РПЗ-7",
            terms("SALE", false, ContractVatMode::Excluded, false, true),
        ),
        (
            "saas",
            "Contoso Cloud Inc.",
            nonresident("US", "100 Example Avenue, Wilmington, DE, USA"),
            "CC-SUB-118",
            terms("PURCHASE", true, ContractVatMode::None, false, false),
        ),
        (
            "landlord",
            "ТОВ «Приклад Нерухомість»",
            payer(
                "44770038",
                LANDLORD_IPN,
                "UA243052990000026007000000504",
                "01001, м. Київ, вул. Прикладна, 21",
            )?,
            "ОР-5",
            terms("PURCHASE", false, ContractVatMode::Excluded, false, false),
        ),
        (
            "subcontractor",
            "ФОП Бондаренко Віталій Андрійович",
            // The card holds the copy of the ЄДР extract (п. 177.8 ПКУ): nothing is withheld, and
            // 4ДФ shows ознака 157.
            Body::new()
                .set(cp_f.kind, CounterpartyKind::Fop)
                .set(
                    cp_f.edrpou,
                    super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, "3299903458")?,
                )
                .set(cp_f.vat_payer, false)
                .set(cp_f.fop_registry, "Витяг з ЄДР № 1003299034".into())
                .set(cp_f.fop_registry_date, day(y - 1, 1, 10)?)
                .set(
                    cp_f.address,
                    Address::from_text("08130, Київська обл., с. Прикладне, вул. Садова, 4"),
                ),
            "ПД-3",
            terms("PURCHASE", false, ContractVatMode::None, false, false),
        ),
    ] {
        let cp = demo.catalog(Counterparty::CODE, name, data.into())?;
        let mut c = cards::contract(org, Ref::new(cp))
            .set(c_f.number, number.into())
            .set(c_f.date, contract_date)
            .into_row();
        c.extend(extra.into_row());
        let contract = demo.catalog(Contract::CODE, &format!("Договір № {number}"), c.into())?;
        demo.set_ref(&format!("cp.{role}"), cp);
        demo.set_ref(&format!("contract.{role}"), contract);
    }
    let holding = demo.catalog(
        Counterparty::CODE,
        "ТОВ «Приклад Холдинг»",
        Body::new()
            .set(cp_f.kind, CounterpartyKind::Legal)
            .set(
                cp_f.edrpou,
                super::requisite(engine::meta::FieldCheck::EdrpouOrRnokpp, "44770043")?,
            )
            .set(cp_f.vat_payer, false)
            .set(
                cp_f.address,
                Address::from_text("01001, м. Київ, вул. Прикладна, 1"),
            )
            .into(),
    )?;
    demo.set_ref("cp.holding", holding);
    // The КЗЕП codes of foreign trade services (form 9-ЗЕЗ гр. А/Б): 09.02.01 for development to
    // order and 09.02.04 for a SaaS subscription for own use (the description of 08.02 of
    // КЗЕП-2022). The English name is for the bilingual print form to a non-resident.
    for (role, name, vat_rate, code, kzep, name_en) in [
        (
            "item.development",
            "Розроблення програмного забезпечення на замовлення",
            VatRate::Twenty,
            "62.01",
            "09.02.01",
            "Custom software development services",
        ),
        (
            "item.subscription",
            "Підписка на хмарний сервіс розробки (SaaS)",
            VatRate::Twenty,
            "63.11",
            "09.02.04",
            "Cloud development service subscription (SaaS)",
        ),
        (
            "item.rent",
            "Оренда офісу",
            VatRate::Twenty,
            "68.20",
            "",
            "Office rent",
        ),
        (
            "item.subcontract",
            "Тестування програмного забезпечення (субпідряд)",
            VatRate::Exempt,
            "62.01",
            "",
            "Software testing (subcontract)",
        ),
    ] {
        let i = ItemData::F;
        let data = Body::new()
            .set(i.kind, ItemKind::Service)
            .set(i.unit, Ref::new(service))
            .set(i.vat_rate, vat_rate)
            .set(i.dkpp, code.into())
            .set(i.uktzed, code.into())
            .set(i.name_en, name_en.into())
            .opt(i.kzep, (!kzep.is_empty()).then(|| Code::new(kzep)));
        let id = demo.catalog(Item::CODE, name, data.into())?;
        demo.set_ref(role, id);
    }
    for (role, name) in [
        (
            "expense.software",
            "Програмне забезпечення і хмарні сервіси",
        ),
        ("expense.subcontract", "Субпідрядні роботи з тестування"),
    ] {
        let e = ExpenseItemData::F;
        let id = demo.catalog(
            ExpenseItem::CODE,
            name,
            Body::new()
                .set(e.account, acc::ADMINISTRATIVE_EXPENSES.account())
                .set(e.kind, ExpenseKind::Admin)
                .into(),
        )?;
        demo.set_ref(role, id);
    }
    Ok(())
}

const LANDLORD_IPN: &str = "447700326592";

/// The staff. Salaries were raised in the month before the first one, which is the base month of
/// the indexation (п. 5 Порядку № 1078). Roles: `person.<n>` in the order of [`STAFF`]; the value
/// `staff`: `[{employee, salary, hired, employment, pay}]`.
fn people(demo: &mut Demo<'_, '_>) -> Result<()> {
    let org = demo.org;
    let y = demo.year;
    // A volume database uses the month before its calendar.
    let base_month = if demo.volume().is_on() {
        demo.plan().start.prev()
    } else {
        demo.period(demo.first)?.prev()
    };
    // The division of the staffing table (`hr.staffing.get` matches a unit by division and
    // position). One office serves everybody: the three employees on the staff, the gig specialists
    // and the contractor (the latter are not on the staff, so the staffing table skips them). There
    // is one division for all because the ESV surcharge of Дія Сіті groups its entries by (expense
    // account, division) even on 92, which has no division subconto. A second division (or none for
    // some) would split its entries (the sums stay the same).
    let d = DivisionData::F;
    let office = demo.catalog(
        engine::core_catalogs::Division::CODE,
        "Офіс",
        Body::new()
            .set(d.org, Ref::new(org))
            .set(d.kind, DivisionKind::Other)
            .into(),
    )?;
    demo.set_ref("division.office", office);
    let mut staff = Vec::new();
    for (n, p) in STAFF.iter().enumerate() {
        // The person card gives the sex for the payroll return.
        let card = super::person_card(demo, p.name, p.rnokpp)?;
        // Uses `json!` for the employee and the position, not structures: the employment, the
        // salary and the terms are fields that mod-payroll adds to the core cards, which the demo
        // module does not see. mod-payroll writes the kind of employment from the kind it takes
        // (`Demo::leave`, its card filler).
        let mut data = json!({"org": org, "rnokpp": p.rnokpp,
                              "person": card, "expense": {"account": "92"}, "division": office,
                              "hireDate": format!("{}-04-01", y - 1)});
        if let Some((code, name)) = p.position {
            let position = match demo.ctx.catalog_by_code(engine::people::POSITION, code)? {
                Some(pos) => pos.id,
                None => id_of(&demo.call(
                    "catalog.save",
                    crate::rpc::catalog_save(
                        engine::people::POSITION,
                        Some(code),
                        name,
                        json!({"baseSalary": p.pay[0]}),
                    )?,
                )?)?,
            };
            data["position"] = json!(position);
            data["salary"] = json!(p.pay[0]);
            data["workRate"] = json!("1");
            data["indexationBaseMonth"] = json!(base_month);
        }
        demo.leave(&p.employment)?;
        let person = demo.catalog(engine::people::EMPLOYEE, p.name, data)?;
        demo.set_ref(&format!("person.{n}"), person);
        staff.push(StaffPaid {
            employee: person,
            salary: p.pay[0],
            hired: true,
            employment: p.employment,
            pay: p.pay,
        });
    }
    demo.put("staff", staff)
}

/// An employee of the story the payroll parts pay (the session value `staff`) with the kind of
/// the employment and the pay of the three months.
#[derive(serde::Serialize)]
struct StaffPaid {
    employee: Id,
    salary: &'static str,
    hired: bool,
    employment: StaffKind,
    pay: [&'static str; 3],
}

/// The money that a story longer than [`MONTHS`] needs on the current account beyond the story's
/// 1 800 000.00 (a database from 1 July: six months, the currency sold once): 500 000.00 more for
/// each extra month, with the same sum added to retained profit, so the opening stays balanced.
/// Nothing for the story itself and for a volume database.
fn extra_money(demo: &Demo<'_, '_>) -> Result<Amount> {
    if demo.volume().is_on() {
        return Ok(Amount::ZERO);
    }
    let months = (demo.through + 1).saturating_sub(demo.first);
    let extra = i64::from(months.saturating_sub(MONTHS));
    Ok(Amount::from_int(500_000 * extra))
}

/// Opening balances on the day before the first month: the salary and tax rows left by payroll and
/// VAT, the equity, the money (25 000 USD × 41.50 = 1 037 500.00) and the debts of the customers
/// (18 000 USD × 41.50 = 747 000.00; paid in the first month: `receivable.<p>`). Then come the
/// cards of the development server and the laptops (`asset.server`, `asset.laptops`) for the
/// opening of the assets.
fn opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = opening_day(demo)?;
    let usd_currency = demo.by_code(Currency::CODE, "USD")?;
    let (a, c, se) = (AccountLine::F, CashLine::F, SettlementLine::F);
    let mut accounts = cards::opening_rows(demo.list("opening.accounts"));
    accounts.extend([
        Body::new()
            .set(a.account, acc::SHARE_CAPITAL.account())
            .set(a.cr, Amount::from_int(100_000)),
        Body::new()
            .set(a.account, acc::RETAINED_PROFIT.account())
            .set(a.cr, cards::amount("3642988.30")? + extra_money(demo)?),
    ]);
    let rate = usd_rate(0, 0)?.decimal();
    let export_usd: Amount = EXPORT_OPENING_USD.parse()?;
    let usd_cash: Amount = "25000".parse()?;
    let (bank, sea, usd) = (
        demo.r("bank.current")?,
        demo.r("bank.sea")?,
        demo.r("bank.usd")?,
    );
    let (export, export_contract) = (demo.r("cp.export")?, demo.r("contract.export")?);
    let (domestic, domestic_contract) = (demo.r("cp.domestic")?, demo.r("contract.domestic")?);
    let account = |account: Id, amount: Amount| {
        Body::new()
            .set(c.kind, CashKind::Bank)
            .set(c.bank_account, Ref::new(account))
            .set(c.amount, amount)
    };
    let t = OpeningBalanceTables::F;
    let mut tables = Body::new()
        .table(t.accounts, accounts)
        .table(
            t.cash,
            [
                account(bank, Amount::from_int(1_800_000) + extra_money(demo)?),
                account(sea, cards::amount(VAT_PAYABLE)?),
                Body::new()
                    .set(c.kind, CashKind::Bank)
                    .set(c.bank_account, Ref::new(usd))
                    .set(c.currency, Ref::new(usd_currency))
                    .cur(
                        c.cur_amount,
                        kernel::CurAmount::new(usd_cash, kernel::Currency::USD),
                    )
                    .set(c.amount, usd_cash.mul_dec(rate)),
            ],
        )
        .table(
            t.settlements,
            [
                Body::new()
                    .set(se.counterparty, Ref::new(export))
                    .set(se.contract, Ref::new(export_contract))
                    .set(se.side, OpeningSide::Customer)
                    .set(se.currency, Ref::new(usd_currency))
                    .cur(
                        se.cur_amount,
                        kernel::CurAmount::new(export_usd, kernel::Currency::USD),
                    )
                    .set(se.amount, export_usd.mul_dec(rate)),
                Body::new()
                    .set(se.counterparty, Ref::new(domestic))
                    .set(se.contract, Ref::new(domestic_contract))
                    .set(se.side, OpeningSide::Customer)
                    .set(se.amount, Amount::from_int(120_000))
                    .set(se.vat_amount, Amount::from_int(20_000)),
            ],
        )
        .into_value();
    // Adds the rows of the volume objects (none with volume off).
    volume::append_opening(demo, &mut tables, acc::RETAINED_PROFIT.account())?;
    let doc = demo.post_commented(
        OpeningBalance::CODE,
        on,
        "Залишки на початок обліку за даними попередньої облікової системи",
        Body::new().into(),
        tables,
    )?;
    volume::publish_opening_dues(demo, &doc)?;
    demo.put(
        "receivable.export",
        cards::Receivable {
            amount: EXPORT_OPENING_USD,
        },
    )?;
    demo.put(
        "receivable.domestic",
        cards::Receivable {
            amount: DOMESTIC_OPENING,
        },
    )?;
    // The development server (104), 360 000 / 60 = 6 000.00 a month, 30 months depreciated; the
    // laptops of the developers (104), 288 000 / 36 = 8 000.00, 20 months.
    for (role, name, number, life) in [
        ("asset.server", "Сервер розробки і тестування", "0001", 60),
        (
            "asset.laptops",
            "Ноутбуки розробників (комплект 6 шт.)",
            "0002",
            36,
        ),
    ] {
        // Uses `json!` for the fixed asset card: mod-assets adds the depreciation part of the card,
        // which the demo module does not see. The method is the straight line that mod-assets fills
        // in every demo card (`DemoCard`).
        let id = demo.catalog(
            engine::accounting::assets::card::FixedAsset::CODE,
            name,
            json!({"org": demo.org, "inventoryNumber": number, "account": "104",
                   "expense": {"account": "92"}, "usefulLife": life,
                   "taxGroup": "4.1", "taxUsefulLife": life}),
        )?;
        demo.set_ref(role, id);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_grow_through_the_quarter() {
        assert_eq!(usd_rate(0, 0).unwrap().to_string(), "41.5000");
        assert_eq!(usd_rate(1, 1).unwrap().to_string(), "41.8000");
        assert_eq!(usd_rate(2, 2).unwrap().to_string(), "42.1000");
        assert_eq!(eur_rate(0).unwrap().to_string(), "48.5000");
        assert_eq!(eur_rate(2).unwrap().to_string(), "48.9000");
    }

    #[test]
    fn the_staff_has_five_specialists() {
        let specialists = STAFF
            .iter()
            .filter(|p| p.employment != StaffKind::Contractor)
            .count();
        assert_eq!(specialists, 5);
        assert_eq!(EMPLOYEES.len(), 3);
    }
}
