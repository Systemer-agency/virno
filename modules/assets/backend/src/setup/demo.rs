//! The parts of the demo templates written by the module (`engine::demo`): the opening of the fixed
//! assets in use, the receipt, commissioning and sale of the assets of `demo_trade`. The cards are
//! items of the core catalog `fixed_asset` created by the template (`asset.<role>`).
//!
//! The story parts are multi-year: their events are one-off events of the story year
//! (`Demo::once`), so a later year does not repeat them. The volume layer of the assets (`volume`,
//! below) lives in this file too.

use engine::demo::{Demo, DemoPart};
use engine::kinds::{Division, Employee};
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, TableSet, Tables};
use engine::vat::VatRate;

use crate::documents::asset_commissioning::{
    CommissioningHeader, CommissioningLine, CommissioningTables,
};
use crate::documents::asset_disposal::{DisposalHeader, DisposalLine, DisposalOp, DisposalTables};
use crate::documents::asset_opening::{OpeningLine, OpeningTables};
use crate::documents::asset_receipt::{ReceiptHeader, ReceiptLine, ReceiptTables};
use crate::documents::{COMMISSIONING, DISPOSAL, OPENING, RECEIPT};

/// Sets the depreciation method of every fixed asset card that a demo creates
/// ([`engine::demo::DemoCard`]): straight-line if the template names none, because the templates of
/// `mod-demo` do not see the fields of this module (xtask `coupling-enum-code`).
fn asset_card(_: &mut Demo<'_, '_>, row: &mut Row) -> Result<()> {
    use crate::domain::method::Method;
    use crate::model::catalogs::fixed_asset::DepreciationFields;
    row.entry(DepreciationFields::F.method.name())
        .or_insert_with(|| Value::from(Method::StraightLine.code()));
    Ok(())
}

/// The JSON of a header written from its structure.
fn header_json<H: FieldSet>(h: &H) -> Value {
    let mut row = Row::new();
    h.write(&mut row);
    Value::Object(row)
}

/// The JSON of the table parts written from their structure.
fn tables_json<T: TableSet>(t: &T) -> Value {
    let mut tables = Tables::new();
    t.write(&mut tables);
    // saturate: a structure of ids, dates and texts always serializes
    serde_json::to_value(tables).unwrap_or_default()
}

/// A row of «Введення залишків необоротних активів»: the asset in use since `on` with its cost
/// and the accumulated depreciation (the same in the tax records).
fn opening_line(
    asset: Id,
    on: chrono::NaiveDate,
    cost: Amount,
    accumulated: Amount,
) -> OpeningLine {
    OpeningLine {
        asset: Ref::new(asset),
        commissioned_on: on,
        cost,
        accumulated,
        tax_cost: None,
        tax_accumulated: Some(accumulated),
        prior_writedowns: Amount::ZERO,
        prior_impairment: Amount::ZERO,
        output: Qty::ZERO,
    }
}

/// Posts «Введення залишків необоротних активів» of `lines` on `on`.
fn post_opening(
    demo: &mut Demo<'_, '_>,
    on: chrono::NaiveDate,
    lines: Vec<OpeningLine>,
) -> Result<()> {
    demo.post(
        OPENING,
        on,
        Value::Object(Row::new()),
        tables_json(&OpeningTables { assets: lines }),
    )?;
    Ok(())
}

/// A date of the story (`y-m-d`).
fn ymd(y: i32, m: u32, d: u32) -> Result<chrono::NaiveDate> {
    chrono::NaiveDate::from_ymd_opt(y, m, d).ok_or_else(|| Error::internal("некоректна дата"))
}

const PRODUCTION: &str = "demo_production";
const IT_DIIA: &str = "demo_it_diia";
const TRADE: [&str; 2] = ["demo_trade", "demo_trade_retail"];

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo_card(engine::demo::DemoCard {
        catalog_type: crate::model::catalogs::fixed_asset::CATALOG,
        fill: asset_card,
    });
    m.demo(DemoPart::setup(
        PRODUCTION,
        100,
        "Основні засоби на початок року",
        production_opening,
    ))
    .demo(DemoPart::setup(
        IT_DIIA,
        80,
        "Основні засоби на початок обліку",
        it_diia_opening,
    ));
    // The parts of both trade templates, part by part (as `demo_part_of` registered them).
    for part in [
        DemoPart::setup("", 90, "Легковий автомобіль на початок року", trade_opening),
        DemoPart::month(
            "",
            200,
            "Січень: надходження і введення ОЗ",
            trade_fixed_assets,
        )
        .multi_year(),
        DemoPart::month(
            "",
            320,
            "Лютий: малоцінні необоротні активи",
            trade_low_value,
        )
        .multi_year(),
        DemoPart::month("", 410, "Жовтень: продаж автомобіля", trade_car_sale).multi_year(),
    ] {
        for template in TRADE {
            m.demo(DemoPart { template, ..part });
        }
    }
    volume::register(m);
}

/// The date of the opening balances: the day before the calendar (`Demo::today_of_run` of a Setup
/// part). With the volume off, it is the day before the first seeded month; with the volume on, the
/// day before its first month: 31.12.2025 for the IT company, whose story is told in October.
fn opening_day(demo: &Demo<'_, '_>) -> Result<chrono::NaiveDate> {
    Ok(demo.today_of_run())
}

/// `demo_production`: the bakery building (103) since December y−5 and the oven (104) since
/// June y−2: accumulated 48 × 6 000 = 288 000.00 and 18 × 8 000 = 144 000.00.
fn production_opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let y = demo.year;
    let on = opening_day(demo)?;
    let (building, oven) = (demo.r("asset.building")?, demo.r("asset.oven")?);
    let lines = vec![
        opening_line(
            building,
            ymd(y - 5, 12, 15)?,
            Amount::from_int(1_440_000),
            Amount::from_int(288_000),
        ),
        opening_line(
            oven,
            ymd(y - 2, 6, 10)?,
            Amount::from_int(576_000),
            Amount::from_int(144_000),
        ),
    ];
    post_opening(demo, on, lines)
}

/// The first day of the month `months` months before the 1st of month `first` of `year`.
fn months_before(year: i32, first: u32, months: u32, day: u32) -> Result<chrono::NaiveDate> {
    chrono::NaiveDate::from_ymd_opt(year, first, 1)
        .and_then(|d| d.checked_sub_months(chrono::Months::new(months)))
        .and_then(|d| chrono::Datelike::with_day(&d, day))
        .ok_or_else(|| Error::internal("некоректна дата"))
}

/// `demo_it_diia`: the development server (104), in use since the 15th of the 31st month before the
/// first month of the calendar, 360 000 / 60 = 6 000.00 a month, 30 months depreciated; the laptops
/// of the developers (104), in use since the 20th of the 21st month before, 288 000 / 36 =
/// 8 000.00, 20 months. With the volume off, the first month is the first of the story; with it on,
/// January. So the accumulated depreciation matches the opening day either way.
fn it_diia_opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = opening_day(demo)?;
    let start = on
        .succ_opt()
        .ok_or_else(|| Error::internal("некоректна дата"))?;
    let (y, first) = (
        chrono::Datelike::year(&start),
        chrono::Datelike::month(&start),
    );
    let (server, laptops) = (demo.r("asset.server")?, demo.r("asset.laptops")?);
    let lines = vec![
        opening_line(
            server,
            months_before(y, first, 31, 15)?,
            Amount::from_int(360_000),
            Amount::from_int(180_000),
        ),
        opening_line(
            laptops,
            months_before(y, first, 21, 20)?,
            Amount::from_int(288_000),
            Amount::from_int(160_000),
        ),
    ];
    post_opening(demo, on, lines)
}

/// `demo_trade`: the car: cost 480 000.00, 60 months from April 2023; 33 months × 8 000.00 =
/// 264 000.00.
fn trade_opening(demo: &mut Demo<'_, '_>) -> Result<()> {
    let on = opening_day(demo)?;
    let car = demo.r("asset.car")?;
    let line = opening_line(
        car,
        ymd(2023, 3, 10)?,
        Amount::from_int(480_000),
        Amount::from_int(264_000),
    );
    post_opening(demo, on, vec![line])
}

/// the employee record of a role of the template (`name.storekeeper` → the record of
/// that name) working on `on`, else another record of the organization working then; `None`
/// without one.
fn employee_of(
    demo: &mut Demo<'_, '_>,
    roles: &[&str],
    on: chrono::NaiveDate,
) -> Result<Option<Ref<Employee>>> {
    let read = demo.ctx.read();
    let employees = engine::people::employees(&read, Some(&demo.org))?;
    let preferred: Vec<Id> = roles
        .iter()
        .filter_map(|r| demo.get(&format!("name.{r}")).and_then(Value::as_str))
        .filter_map(|n| employees.iter().find(|e| e.name == n).map(|e| e.id))
        .collect();
    engine::people::working_mvo(&read, &demo.org, &preferred, on)
}

/// The division of a role of the template (`division.admin`), if the template has it.
fn division_of(demo: &Demo<'_, '_>, role: &str) -> Option<Ref<Division>> {
    demo.find_ref(role).map(Ref::new)
}

/// A receipt of assets from «Техноцентр» and their commissioning.
fn receive_and_commission(
    demo: &mut Demo<'_, '_>,
    assets: &[(&str, i64)],
    (received, number): (chrono::NaiveDate, &str),
    (commissioned, location, responsible): (chrono::NaiveDate, &str, &str),
) -> Result<()> {
    let mut rows = Vec::new();
    let mut ids = Vec::new();
    for (role, amount) in assets {
        let asset = Ref::new(demo.r(&format!("asset.{role}"))?);
        rows.push(receipt_line(asset, Amount::from_int(*amount)));
        ids.push(CommissioningLine { asset, cost: None });
    }
    let header = ReceiptHeader {
        counterparty: Ref::new(demo.r("cp.techno")?),
        contract: Ref::new(demo.r("contract.techno")?),
        incoming_number: Some(number.to_string()),
        incoming_date: Some(received),
        person_sale: Default::default(),
        currency: Default::default(),
    };
    demo.post(
        RECEIPT,
        received,
        header_json(&header),
        tables_json(&ReceiptTables { assets: rows }),
    )?;
    let header = CommissioningHeader {
        location: division_of(demo, location),
        responsible: employee_of(demo, &[responsible], commissioned)?,
    };
    demo.post(
        COMMISSIONING,
        commissioned,
        header_json(&header),
        tables_json(&CommissioningTables { assets: ids }),
    )?;
    Ok(())
}

/// A row of a receipt at 20 % VAT (the VAT and the total are the recalculation's).
fn receipt_line(asset: Ref<engine::assets::FixedAsset>, amount: Amount) -> ReceiptLine {
    ReceiptLine {
        asset,
        amount,
        vat_rate: VatRate::Twenty,
        vat: None,
        total: None,
    }
}

/// `demo_trade`, January of the story year: server, truck and office furniture from «Техноцентр»: received on the
/// 10th, commissioned on the 15th (paid on the 20th by the cash part).
fn trade_fixed_assets(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(1) {
        return Ok(());
    }
    let (d10, d15) = (demo.day(10)?, demo.day(15)?);
    receive_and_commission(
        demo,
        &[
            ("server", 48_000),
            ("truck", 360_000),
            ("furniture", 24_000),
        ],
        (d10, "ВН-0110"),
        (d15, "division.admin", "director"),
    )
}

/// `demo_trade`, February of the story year: a printer and an archive cabinet (low-value assets,
/// 112), received on the 16th, commissioned on the 17th, 100 % expensed (policy), paid on the 18th
/// (bank statement).
fn trade_low_value(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(2) {
        return Ok(());
    }
    let (d16, d17) = (demo.day(16)?, demo.day(17)?);
    receive_and_commission(
        demo,
        &[("printer", 12_000), ("cabinet", 8_400)],
        (d16, "ВН-0216"),
        (d17, "division.admin", "accountant"),
    )
}

/// `demo_trade`, October of the story year: the car in use since 2023 is sold to «Авто-Лайн» for 200 000.00 + VAT
/// 40 000.00 (paid on the 22nd).
fn trade_car_sale(demo: &mut Demo<'_, '_>) -> Result<()> {
    if !demo.once(10) {
        return Ok(());
    }
    let date = demo.day(20)?;
    let header = DisposalHeader {
        kind: DisposalOp::Sale {
            contract: Some(Ref::new(demo.r("contract.autoline")?)),
        },
        counterparty: Some(Ref::new(demo.r("cp.autoline")?)),
        reason: Some("Договір купівлі-продажу № КП-7, акт приймання-передачі".to_string()),
        ..disposal_header(DisposalOp::Liquidation)
    };
    let line = DisposalLine {
        amount: Some(Amount::from_int(200_000)),
        vat_rate: Some(VatRate::Twenty),
        ..disposal_line(Ref::new(demo.r("asset.car")?))
    };
    // The keys in the order of the form: the kind, the buyer, the contract.
    let h = DisposalHeader::F;
    let header = ordered(
        header_json(&header),
        &[
            h.kind.name(),
            h.counterparty.name(),
            DisposalOp::F.contract.name(),
        ],
    );
    demo.post(
        DISPOSAL,
        date,
        header,
        tables_json(&DisposalTables { assets: vec![line] }),
    )?;
    Ok(())
}

/// A JSON object with the keys `first` in that order, then the rest as they were.
fn ordered(v: Value, first: &[&str]) -> Value {
    let Value::Object(mut row) = v else {
        return v;
    };
    let mut out = Row::new();
    for k in first {
        if let Some(x) = row.shift_remove(*k) {
            out.insert((*k).to_string(), x);
        }
    }
    out.extend(row);
    Value::Object(out)
}

/// The header of a disposal of `kind` with nothing else entered.
fn disposal_header(kind: DisposalOp) -> DisposalHeader {
    DisposalHeader {
        kind,
        counterparty: None,
        receiving_account: None,
        debt_account: None,
        expense: None,
        income_item: None,
        accrue_depreciation: None,
        reason: None,
        vat_exemption: None,
        exemption_doc_date: None,
        exemption_doc_number: None,
        exemption_proof: None,
        currency: Default::default(),
    }
}

/// A row of a disposal of `asset` with nothing else entered.
fn disposal_line(asset: Ref<engine::assets::FixedAsset>) -> DisposalLine {
    DisposalLine {
        asset,
        cost: None,
        accumulated: None,
        residual: None,
        amount: None,
        liquidation_price: None,
        vat_rate: None,
        vat: None,
        total: None,
        input_vat: None,
        credit_share: None,
        acquisition_invoice: None,
    }
}

/// The volume layer of the assets: fixed assets in use at the start, receipts in batches with their
/// commissioning, a batch of low-value assets a month, liquidations of worn assets, a laptop for
/// every hire of the IT company; the closing computes the depreciation. The cards, the inventory
/// numbers and what is in use belong to the module (session keys `assets.vol.*`); the suppliers are
/// the volume ones (`vol.suppliers`), and the receipts are left to pay (`vol.payables`). Without
/// volume master data nothing is done.
mod volume {
    use chrono::{Datelike, Duration, NaiveDate};
    use engine::acc;
    use engine::analytics::CostAddress;
    use engine::assets::FixedAssetData;
    use engine::core_docs::{AccountLine, OpeningBalance, OpeningBalanceTables};
    use engine::demo::vol::{Payable, StaffKind, VolCustomer, VolItem, VolStaff, VolSupplier};
    use engine::demo::{Demo, DemoPart, DemoRng, GEN_VERSION, amount_of, id_of};
    use engine::prelude::*;
    use engine::typed::{Body, Kind as _, Ref};
    use serde::{Deserialize, Serialize};

    use crate::documents::asset_commissioning::{
        CommissioningHeader, CommissioningLine, CommissioningTables,
    };
    use crate::documents::asset_disposal::{
        DisposalHeader, DisposalOp, DisposalTables, VatExemption,
    };
    use crate::documents::asset_opening::OpeningTables;
    use crate::documents::asset_receipt::{ReceiptHeader, ReceiptTables};
    use crate::documents::{COMMISSIONING, DISPOSAL, OPENING, RECEIPT};
    use crate::domain::method::Method;
    use crate::model::CATALOG;
    use crate::model::catalogs::fixed_asset::DepreciationFields;

    /// A kind of asset: the name of its cards, the accounts, the tax group, the useful life in
    /// months (0 for a low-value asset, 112) and the cost range in hryvnias.
    pub(super) struct Kind {
        pub name: &'static str,
        pub account: acc::AnyAccount,
        pub expense: acc::AnyAccount,
        pub group: &'static str,
        pub life: u32,
        pub cost: (i64, i64),
    }

    const fn k(
        name: &'static str,
        account: acc::AnyAccount,
        expense: acc::AnyAccount,
        group: &'static str,
        life: u32,
        cost: (i64, i64),
    ) -> Kind {
        Kind {
            name,
            account,
            expense,
            group,
            life,
            cost,
        }
    }

    /// What a template holds and buys, at the full scale.
    pub(super) struct Profile {
        /// Fixed assets in use at the start (the IT company adds a laptop per person).
        pub opening: u32,
        /// Receipts of fixed assets a year (1–3 assets each).
        pub batches: u32,
        /// Low-value assets a month (one receipt).
        pub low_value: u32,
        /// Liquidations a year (1–2 assets each).
        pub disposals: u32,
        /// A laptop for every person on the payroll (`vol.staff`, staff and gig specialists).
        pub laptops: bool,
        /// The role of the division of the cards whose expense account needs one (91).
        pub division: Option<&'static str>,
        /// The role of the division where the assets are used (the commissioning).
        pub location: &'static str,
        pub fixed: &'static [Kind],
        pub small: &'static [Kind],
    }

    #[rustfmt::skip]
    const TRADE_FIXED: &[Kind] = &[
        k("Стелаж складський палетний", acc::MACHINERY.any(), acc::SELLING_EXPENSES.any(), "4", 60, (36_000, 90_000)),
        k("Навантажувач електричний", acc::MACHINERY.any(), acc::SELLING_EXPENSES.any(), "4", 84, (420_000, 840_000)),
        k("Холодильна камера складська", acc::MACHINERY.any(), acc::SELLING_EXPENSES.any(), "4", 84, (168_000, 336_000)),
        k("Ваги платформні електронні", acc::MACHINERY.any(), acc::SELLING_EXPENSES.any(), "4", 60, (24_000, 42_000)),
        k("Автомобіль вантажний малотоннажний", acc::VEHICLES.any(), acc::SELLING_EXPENSES.any(), "5", 72, (648_000, 936_000)),
        k("Комп'ютер у зборі з монітором", acc::MACHINERY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "4.1", 36, (25_200, 46_800)),
        k("Сервер офісний", acc::MACHINERY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "4.1", 48, (96_000, 192_000)),
        k("Меблі офісні (комплект)", acc::TOOLS_AND_INVENTORY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "6", 48, (24_000, 72_000)),
    ];
    #[rustfmt::skip]
    const TRADE_SMALL: &[Kind] = &[
        k("Принтер лазерний", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (6_000, 14_000)),
        k("Монітор 24 дюйми", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (5_000, 9_000)),
        k("Крісло офісне", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (3_000, 8_000)),
        k("Стіл письмовий", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (4_000, 9_000)),
        k("Візок складський гідравлічний", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::SELLING_EXPENSES.any(), "11", 0, (9_000, 18_000)),
        k("Сканер штрихкодів", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::SELLING_EXPENSES.any(), "11", 0, (3_500, 9_500)),
        k("Термінал збору даних", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::SELLING_EXPENSES.any(), "11", 0, (12_000, 19_000)),
    ];
    #[rustfmt::skip]
    const BAKERY_FIXED: &[Kind] = &[
        k("Тістоміс спіральний", acc::MACHINERY.any(), acc::OVERHEADS.any(), "4", 84, (210_000, 420_000)),
        k("Шафа розстійна", acc::MACHINERY.any(), acc::OVERHEADS.any(), "4", 84, (126_000, 252_000)),
        k("Тістоподільник", acc::MACHINERY.any(), acc::OVERHEADS.any(), "4", 84, (168_000, 336_000)),
        k("Піч ротаційна", acc::MACHINERY.any(), acc::OVERHEADS.any(), "4", 96, (672_000, 1_152_000)),
        k("Машина для нарізання хліба", acc::MACHINERY.any(), acc::OVERHEADS.any(), "4", 72, (64_800, 144_000)),
        k("Холодильна камера", acc::MACHINERY.any(), acc::OVERHEADS.any(), "4", 84, (168_000, 294_000)),
        k("Автомобіль-фургон для хліба", acc::VEHICLES.any(), acc::SELLING_EXPENSES.any(), "5", 72, (720_000, 1_080_000)),
        k("Комп'ютер у зборі з монітором", acc::MACHINERY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "4.1", 36, (25_200, 46_800)),
    ];
    #[rustfmt::skip]
    const BAKERY_SMALL: &[Kind] = &[
        k("Деко хлібопекарське (комплект)", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::OVERHEADS.any(), "11", 0, (4_000, 12_000)),
        k("Візок для лотків", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::OVERHEADS.any(), "11", 0, (6_000, 15_000)),
        k("Ваги настільні", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::OVERHEADS.any(), "11", 0, (2_500, 7_000)),
        k("Форми для випікання (комплект)", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::OVERHEADS.any(), "11", 0, (5_000, 14_000)),
        k("Стіл виробничий з нержавкої сталі", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::OVERHEADS.any(), "11", 0, (8_000, 18_000)),
        k("Принтер лазерний", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (6_000, 14_000)),
    ];
    #[rustfmt::skip]
    const IT_FIXED: &[Kind] = &[
        k("Сервер розробки", acc::MACHINERY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "4.1", 60, (180_000, 420_000)),
        k("Мережевий комутатор", acc::MACHINERY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "4.1", 48, (28_800, 72_000)),
        k("Система зберігання даних", acc::MACHINERY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "4.1", 60, (150_000, 300_000)),
        k("Проєктор для переговорної", acc::MACHINERY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "4.1", 36, (25_200, 54_000)),
        k("Меблі офісні (комплект)", acc::TOOLS_AND_INVENTORY.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "6", 48, (48_000, 96_000)),
    ];
    #[rustfmt::skip]
    const IT_SMALL: &[Kind] = &[
        k("Монітор 27 дюймів", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (8_000, 16_000)),
        k("Док-станція", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (4_000, 9_000)),
        k("Гарнітура з шумозаглушенням", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (3_000, 8_000)),
        k("Крісло ергономічне", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (7_000, 18_000)),
        k("Стіл з регулюванням висоти", acc::LOW_VALUE_TANGIBLE_ASSETS.any(), acc::ADMINISTRATIVE_EXPENSES.any(), "11", 0, (9_000, 19_000)),
    ];
    /// The laptop of a person of the IT company.
    const LAPTOP: Kind = k(
        "Ноутбук розробника",
        acc::MACHINERY.any(),
        acc::ADMINISTRATIVE_EXPENSES.any(),
        "4.1",
        36,
        (43_200, 75_600),
    );

    const TRADE: Profile = Profile {
        opening: 20,
        batches: 6,
        low_value: 4,
        disposals: 4,
        laptops: false,
        division: None,
        location: "division.store",
        fixed: TRADE_FIXED,
        small: TRADE_SMALL,
    };
    /// The wholesale of `demo_trade_retail` is half of the trade one.
    const TRADE_RETAIL: Profile = Profile {
        opening: 10,
        batches: 3,
        low_value: 2,
        disposals: 2,
        ..TRADE
    };
    const PRODUCTION: Profile = Profile {
        opening: 18,
        batches: 4,
        low_value: 3,
        disposals: 3,
        laptops: false,
        division: Some("division.shop"),
        location: "division.shop",
        fixed: BAKERY_FIXED,
        small: BAKERY_SMALL,
    };
    const IT_DIIA: Profile = Profile {
        opening: 6,
        batches: 2,
        low_value: 8,
        disposals: 3,
        laptops: true,
        division: None,
        location: "division.office",
        fixed: IT_FIXED,
        small: IT_SMALL,
    };

    /// The profile of a template (`None` if the template has no assets).
    pub(super) fn profile(template: &str) -> Option<&'static Profile> {
        match template {
            "demo_trade" => Some(&TRADE),
            "demo_trade_retail" => Some(&TRADE_RETAIL),
            "demo_production" => Some(&PRODUCTION),
            "demo_it_diia" => Some(&IT_DIIA),
            _ => None,
        }
    }

    /// The first inventory number of the volume cards (the story's are 0001–0102).
    const FIRST_NUMBER: u32 = 10_001;
    const NEXT: &str = "assets.vol.next";
    /// The volume assets in use, in the order they came ([`Held`]).
    const IN_USE: &str = "assets.vol.inUse";
    /// Received, not yet commissioned ([`Pending`]).
    const PENDING: &str = "assets.vol.pending";
    /// The people of `vol.staff` who got a laptop.
    const EQUIPPED: &str = "assets.vol.equipped";

    /// A volume asset in use.
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Held {
        asset: Id,
        account: String,
        since: NaiveDate,
    }

    /// A receipt waiting for its commissioning.
    #[derive(Debug, Clone, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pending {
        assets: Vec<Held>,
        on: NaiveDate,
    }

    const TEMPLATES: [&str; 4] = [
        "demo_trade",
        "demo_trade_retail",
        "demo_production",
        "demo_it_diia",
    ];

    pub(super) fn register(m: &mut ModuleBuilder<'_>) {
        let part = DemoPart::day(
            "",
            615,
            "Обсяг: надходження, введення і ліквідація необоротних активів",
            day,
        );
        for template in TEMPLATES {
            m.demo(DemoPart { template, ..part });
        }
    }

    /// The volume layer exists: the master data of P1 are in the session.
    fn has_volume_data(demo: &Demo<'_, '_>) -> Result<bool> {
        Ok(!demo.vol::<VolSupplier>()?.is_empty()
            || !demo.vol::<VolStaff>()?.is_empty()
            || !demo.vol::<VolItem>()?.is_empty()
            || !demo.vol::<VolCustomer>()?.is_empty())
    }

    /// Whole hryvnias of a cost that is a whole number of hryvnias a month over `life`.
    fn draw_cost(rng: &mut DemoRng, kind: &Kind) -> Amount {
        let (lo, hi) = kind.cost;
        if kind.life == 0 {
            // low-value: in steps of 50 hryvnias
            return Amount::from_int(rng.range(lo / 50, hi / 50) * 50);
        }
        let life = i64::from(kind.life);
        Amount::from_int(rng.range(lo / life, hi / life) * life)
    }

    fn months_between(from: NaiveDate, to: NaiveDate) -> i32 {
        Period::of(from).months_until(Period::of(to))
    }

    /// A new card of `kind` with the next inventory number (the card and the number).
    fn card(demo: &mut Demo<'_, '_>, profile: &Profile, kind: &Kind) -> Result<(Id, String)> {
        // saturate: demo database: the generator's own value, not an accounting fact
        let n = demo.get(NEXT).and_then(Value::as_u64).unwrap_or(0);
        demo.put(NEXT, n + 1)?;
        let number = format!("{}", u64::from(FIRST_NUMBER) + n);
        // The depreciation of a production asset goes to its division (23, 91); without a division,
        // to the administrative expenses.
        let production =
            [acc::PRODUCTION.code(), acc::OVERHEADS.code()].contains(&kind.expense.code());
        let division = if production {
            profile.division.and_then(|r| demo.find_ref(r))
        } else {
            None
        };
        let expense = if production && division.is_none() {
            acc::ADMINISTRATIVE_EXPENSES.any()
        } else {
            kind.expense
        };
        let (f, d) = (FixedAssetData::F, DepreciationFields::F);
        let mut data = Body::new()
            .org(demo.org)
            .set(f.inventory_number, number.clone())
            .set(f.account, kind.account.account())
            .set(
                f.expense,
                CostAddress::by_kind(
                    expense.account(),
                    [(engine::kinds::Division::CODE, division)],
                )?,
            )
            .set(d.method, Method::StraightLine)
            .set(d.tax_group, kind.group.to_string());
        if kind.life > 0 {
            data = data
                .set(d.useful_life, i64::from(kind.life))
                .set(d.tax_useful_life, i64::from(kind.life));
        }
        let id = demo.catalog(
            CATALOG,
            &format!("{}, інв. № {number}", kind.name),
            data.into(),
        )?;
        Ok((id, number))
    }

    fn held(demo: &Demo<'_, '_>) -> Result<Vec<Held>> {
        demo.list_of(IN_USE)
    }

    /// On the first day of the calendar, posts the assets in use on the day before it (the opening
    /// date of the story): the profile's fixed assets, commissioned 1 to `life − 1` months before
    /// and depreciated straight-line up to the opening day, and, in the IT company, a laptop per
    /// person hired before the calendar. The net book value goes to equity (Дт 00 Кт 441 of a
    /// second «Введення залишків», so 00 stays at zero). The first Day part posts it, not a Setup
    /// part, so that it sees the volume master data whatever the order of the setup parts that
    /// publish them.
    fn opening(demo: &mut Demo<'_, '_>, profile: &Profile, on: NaiveDate) -> Result<()> {
        if !has_volume_data(demo)? {
            return Ok(());
        }
        let mut rng = demo.rng("assets.opening");
        // Each entry holds a kind of asset and, for a laptop, the day its person was hired.
        let mut kinds: Vec<(&Kind, Option<NaiveDate>)> = (0..demo.scaled(profile.opening))
            .map(|_| (&profile.fixed[rng.index(profile.fixed.len())], None))
            .collect();
        if profile.laptops {
            let staff = demo.vol::<VolStaff>()?;
            let mut equipped = Vec::new();
            for s in staff
                .iter()
                .filter(|s| needs_laptop(s, on) && s.hired <= on)
            {
                kinds.push((&LAPTOP, Some(s.hired)));
                equipped.push(s.employee);
            }
            demo.put(EQUIPPED, &equipped)?;
        }
        if kinds.is_empty() {
            return Ok(());
        }
        let mut rows = Vec::new();
        let mut in_use = Vec::new();
        let mut net = Amount::ZERO;
        for (kind, hired) in kinds {
            let cost = draw_cost(&mut rng, kind);
            // The asset is in use for 1 to `life − 1` months; a laptop, not from before its person
            // was hired.
            // saturate: the demo base: the generator's own value, not an accounting fact
            let most = hired.map_or(kind.life, |h| {
                // saturate: demo database: the generator's own value, not an accounting fact
                u32::try_from(months_between(h, on)).unwrap_or(0)
            });
            let used = rng.range_u32(
                1.min(most),
                most.min(kind.life.saturating_sub(1)).max(1.min(most)),
            );
            let since = on
                .with_day(1)
                .and_then(|d| d.checked_sub_months(chrono::Months::new(used)))
                .and_then(|d| d.with_day(rng.range_u32(1, 28)))
                // saturate: demo database: the generator's own value, not an accounting fact
                .map(|d| hired.map_or(d, |h| d.max(h)))
                .ok_or_else(|| Error::internal("некоректна дата"))?;
            // The cost is a whole number of hryvnias a month: the division is exact.
            let monthly = Amount::from_scaled(cost.to_scaled() / i64::from(kind.life.max(1)));
            let accumulated =
                Amount::from_scaled(monthly.to_scaled() * i64::from(months_between(since, on)));
            let (asset, _) = card(demo, profile, kind)?;
            rows.push(super::opening_line(asset, since, cost, accumulated));
            in_use.push(Held {
                asset,
                account: kind.account.to_string(),
                since,
            });
            net += cost - accumulated;
        }
        demo.post_commented(
            OPENING,
            on,
            "Необоротні активи в експлуатації на початок обліку",
            Value::Object(Row::new()),
            super::tables_json(&OpeningTables { assets: rows }),
        )?;
        let equity = Body::new()
            .set(AccountLine::F.account, acc::RETAINED_PROFIT.account())
            .set(AccountLine::F.cr, net);
        demo.post_commented(
            OpeningBalance::CODE,
            on,
            "Власний капітал у залишковій вартості необоротних активів на початок обліку",
            Body::new().into(),
            Body::new()
                .table(OpeningBalanceTables::F.accounts, [equity])
                .into(),
        )?;
        demo.put(IN_USE, &in_use)
    }

    /// Whether the person works in the office on a company computer.
    fn needs_laptop(s: &VolStaff, on: NaiveDate) -> bool {
        matches!(s.kind, StaffKind::Staff | StaffKind::Gig) && s.dismissed.is_none_or(|d| d > on)
    }

    /// The stream of a month (the plan of the month must not depend on the running day).
    fn month_rng(demo: &Demo<'_, '_>, what: &str) -> Result<DemoRng> {
        let period = demo.running_period()?;
        Ok(DemoRng::from_key(&[
            demo.template,
            &GEN_VERSION.to_string(),
            what,
            &period.to_string(),
        ]))
    }

    /// How many of `per_year` events fall on month `month`: spread evenly over the year, the
    /// first of them `shift` months into it.
    fn of_year(per_year: u32, month: u32, shift: u32) -> u32 {
        let m = (month + 11 - shift % 12) % 12 + 1;
        (m * per_year) / 12 - ((m - 1) * per_year) / 12
    }

    /// The working days of the running month from the 3rd to the 26th.
    fn working_days(demo: &Demo<'_, '_>) -> Result<Vec<NaiveDate>> {
        let period = demo.running_period()?;
        Ok(period
            .first_day()
            .iter_days()
            .take_while(|d| *d <= period.last_day())
            .filter(|d| (3..=26).contains(&d.day()) && kernel::dates::is_weekday(*d))
            .collect())
    }

    /// The days of the events of the month: `n` working days drawn from `rng`.
    fn event_days(rng: &mut DemoRng, days: &[NaiveDate], n: u32) -> Vec<NaiveDate> {
        (0..n)
            .filter_map(|_| days.get(rng.index(days.len())).copied())
            .collect()
    }

    /// A day of the volume: the commissioning of what came, the receipts of the day (fixed assets,
    /// the low-value batch, the laptops of the new people), the liquidations.
    fn day(demo: &mut Demo<'_, '_>) -> Result<()> {
        let Some(profile) = profile(demo.template) else {
            return Ok(());
        };
        let today = demo.today_of_run();
        let start = demo.plan().start.first_day();
        if today == start {
            let on = start
                .pred_opt()
                .ok_or_else(|| Error::internal("некоректна дата"))?;
            opening(demo, profile, on)?;
        }
        commission_due(demo, profile, today)?;
        let suppliers: Vec<VolSupplier> = demo
            .vol::<VolSupplier>()?
            .into_iter()
            .filter(|s| s.currency.is_none())
            .collect();
        let days = working_days(demo)?;
        let month = demo.month;
        let mut plan = month_rng(demo, "assets.plan")?;
        let batches = event_days(
            &mut plan,
            &days,
            of_year(demo.scaled(profile.batches), month, 1),
        );
        let small = event_days(&mut plan, &days, 1);
        let disposals = event_days(
            &mut plan,
            &days,
            of_year(demo.scaled(profile.disposals), month, 2),
        );
        let mut rng = demo.rng("assets.day");
        if !suppliers.is_empty() {
            // One receipt a day: the fixed assets of the batches, the low-value batch, the laptops
            // of the new people (one supplier's document of the day).
            let mut kinds: Vec<&Kind> = Vec::new();
            for _ in batches.iter().filter(|d| **d == today) {
                for _ in 0..rng.range_u32(1, 3) {
                    kinds.push(&profile.fixed[rng.index(profile.fixed.len())]);
                }
            }
            if small.contains(&today) {
                for _ in 0..demo.scaled(profile.low_value) {
                    kinds.push(&profile.small[rng.index(profile.small.len())]);
                }
            }
            let people = if profile.laptops {
                new_people(demo, today)?
            } else {
                Vec::new()
            };
            kinds.extend(people.iter().map(|_| &LAPTOP));
            // A laptop is needed on the first day; the rest is installed in one to five days.
            let on = if people.is_empty() {
                today + Duration::days(rng.range(1, 5))
            } else {
                today
            };
            receive(demo, profile, &suppliers, &mut rng, &kinds, on)?;
            if !people.is_empty() {
                commission_due(demo, profile, today)?;
                let mut equipped: Vec<Id> = demo.list_of(EQUIPPED)?;
                equipped.extend(people);
                demo.put(EQUIPPED, &equipped)?;
            }
        }
        for _ in disposals.iter().filter(|d| **d == today) {
            let n = rng.range_u32(1, 2);
            // saturate: demo database: the generator's own value, not an accounting fact
            liquidate(demo, today, usize::try_from(n).unwrap_or(1))?;
        }
        Ok(())
    }

    /// Posts a receipt of new cards of `kinds` from a volume supplier, left to pay, to be
    /// commissioned on `commission_on`. It is not offered for the supplier's tax invoice
    /// (`vat.incoming`), because the story's VAT parts take that list with their own dates and
    /// numbers (the IT company's on the 1st, before the receipt). So the input VAT waits on 644
    /// until the volume VAT part registers the asset receipts itself.
    fn receive(
        demo: &mut Demo<'_, '_>,
        profile: &Profile,
        suppliers: &[VolSupplier],
        rng: &mut DemoRng,
        kinds: &[&Kind],
        commission_on: NaiveDate,
    ) -> Result<()> {
        if kinds.is_empty() {
            return Ok(());
        }
        let today = demo.today_of_run();
        let supplier = &suppliers[rng.index(suppliers.len())];
        let mut rows = Vec::new();
        let mut assets = Vec::new();
        let mut first = String::new();
        for kind in kinds {
            let cost = draw_cost(rng, kind);
            let (asset, number) = card(demo, profile, kind)?;
            if first.is_empty() {
                first = number;
            }
            rows.push(super::receipt_line(Ref::new(asset), cost));
            assets.push(Held {
                asset,
                account: kind.account.to_string(),
                since: commission_on,
            });
        }
        let number = format!("ВН-{first}");
        let header = ReceiptHeader {
            counterparty: Ref::new(supplier.cp),
            contract: Ref::new(supplier.contract),
            incoming_number: Some(number),
            incoming_date: Some(today),
            person_sale: Default::default(),
            currency: Default::default(),
        };
        let receipt = demo.post(
            RECEIPT,
            today,
            super::header_json(&header),
            super::tables_json(&ReceiptTables { assets: rows }),
        )?;
        let doc = id_of(&receipt)?;
        let totals = &receipt["totals"];
        demo.vol_push(&Payable {
            doc,
            cp: supplier.cp,
            contract: supplier.contract,
            amount: amount_of(totals, "total")?,
            due: today + Duration::days(i64::from(supplier.pay_days)),
        })?;
        let mut pending: Vec<Pending> = demo.list_of(PENDING)?;
        pending.push(Pending {
            assets,
            on: commission_on,
        });
        demo.put(PENDING, &pending)
    }

    /// Commissions the received assets that are due today or earlier.
    fn commission_due(demo: &mut Demo<'_, '_>, profile: &Profile, today: NaiveDate) -> Result<()> {
        let pending: Vec<Pending> = demo.list_of(PENDING)?;
        if pending.is_empty() {
            return Ok(());
        }
        let (due, rest): (Vec<Pending>, Vec<Pending>) =
            pending.into_iter().partition(|p| p.on <= today);
        if due.is_empty() {
            return Ok(());
        }
        let mut in_use = held(demo)?;
        let mut rows = Vec::new();
        for p in due {
            for mut a in p.assets {
                rows.push(CommissioningLine {
                    asset: Ref::new(a.asset),
                    cost: None,
                });
                a.since = today;
                in_use.push(a);
            }
        }
        let header = CommissioningHeader {
            location: super::division_of(demo, profile.location),
            responsible: super::employee_of(demo, &["storekeeper", "director"], today)?,
        };
        demo.post(
            COMMISSIONING,
            today,
            super::header_json(&header),
            super::tables_json(&CommissioningTables { assets: rows }),
        )?;
        demo.put(PENDING, &rest)?;
        demo.put(IN_USE, &in_use)
    }

    /// The people on the payroll who need a laptop and have none yet: the hires of the day and
    /// before (the payroll appends them to `vol.staff`).
    fn new_people(demo: &Demo<'_, '_>, today: NaiveDate) -> Result<Vec<Id>> {
        let equipped: Vec<Id> = demo.list_of(EQUIPPED)?;
        Ok(demo
            .vol::<VolStaff>()?
            .iter()
            .filter(|s| {
                needs_laptop(s, today) && s.hired <= today && !equipped.contains(&s.employee)
            })
            .map(|s| s.employee)
            .collect())
    }

    /// Liquidates up to `n` of the oldest volume assets in use for a year or longer (an act of
    /// unfitness): the residual value goes to 976.
    fn liquidate(demo: &mut Demo<'_, '_>, today: NaiveDate, n: usize) -> Result<()> {
        let mut in_use = held(demo)?;
        let mut rows = Vec::new();
        let mut i = 0;
        while i < in_use.len() && rows.len() < n {
            if months_between(in_use[i].since, today) >= 12 {
                let a = in_use.remove(i);
                rows.push(super::disposal_line(Ref::new(a.asset)));
            } else {
                i += 1;
            }
        }
        if rows.is_empty() {
            return Ok(());
        }
        let count = demo
            .get("assets.vol.acts")
            .and_then(Value::as_u64)
            // saturate: demo database: the generator's own value, not an accounting fact
            .unwrap_or(0)
            + 1;
        demo.put("assets.vol.acts", count)?;
        // The objects are dismantled and the act is filed to the tax authority: no VAT liabilities
        // of п. 189.9 ПКУ (абз. 2; the demo makes no tax invoice of type 05).
        let header = DisposalHeader {
            reason: Some(format!(
                "Акт про непридатність до подальшого використання № {count}"
            )),
            vat_exemption: Some(VatExemption::DismantlingDoc),
            exemption_doc_date: Some(today),
            exemption_doc_number: Some(count.to_string()),
            ..super::disposal_header(DisposalOp::Liquidation)
        };
        demo.post(
            DISPOSAL,
            today,
            super::header_json(&header),
            super::tables_json(&DisposalTables { assets: rows }),
        )?;
        demo.put(IN_USE, &in_use)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_events_of_a_year_spread_over_its_months() {
            for per_year in 0..30 {
                for shift in 0..12 {
                    let total: u32 = (1..=12).map(|m| of_year(per_year, m, shift)).sum();
                    assert_eq!(total, per_year, "{per_year} {shift}");
                }
            }
            assert_eq!(
                (1..=12).map(|m| of_year(4, m, 0)).collect::<Vec<_>>(),
                [0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1]
            );
        }

        #[test]
        fn every_cost_is_whole_hryvnias_a_month_and_kinds_respect_the_tax_rules() {
            let mut rng = DemoRng::new(7);
            for p in [&TRADE, &PRODUCTION, &IT_DIIA] {
                for kind in p.fixed.iter().chain([&LAPTOP]) {
                    assert!(
                        kind.life > 0
                            && kind.account.code() != acc::LOW_VALUE_TANGIBLE_ASSETS.code(),
                        "{}",
                        kind.name
                    );
                    // Above the tax threshold of a fixed asset (20 000.00, пп. 14.1.138 ПКУ).
                    assert!(kind.cost.0 > 20_000, "{}", kind.name);
                    for _ in 0..20 {
                        let c = draw_cost(&mut rng, kind);
                        assert_eq!(c.to_scaled() % (i64::from(kind.life) * 100), 0);
                        assert!(c > Amount::from_int(20_000));
                    }
                }
                for kind in p.small {
                    assert_eq!(
                        (kind.account.code(), kind.group, kind.life),
                        (acc::LOW_VALUE_TANGIBLE_ASSETS.code(), "11", 0)
                    );
                    assert!(kind.cost.1 < 20_000, "{}", kind.name);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_assets_of_the_it_company_were_commissioned_before_the_first_month() {
        let d = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        // October 2026: the server since 15.03.2024 (30 months to September 2026), the laptops
        // since 20.01.2025 (20 months)
        assert_eq!(months_before(2026, 10, 31, 15).unwrap(), d("2024-03-15"));
        assert_eq!(months_before(2026, 10, 21, 20).unwrap(), d("2025-01-20"));
        assert_eq!(months_before(2026, 8, 31, 15).unwrap(), d("2024-01-15"));
    }
}
