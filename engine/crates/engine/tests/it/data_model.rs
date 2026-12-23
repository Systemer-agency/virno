//! The engine's data model: core catalogs, the chart of accounts, legislative norms with monthly
//! series, and the synchronization of their built-in versions in a database created by an earlier
//! version.

use engine::core_catalogs::{ItemAccounts, division_cost_account, item_accounts};
use engine::kernel::Percent;
use engine::norms::keys::{self, NormSeries};
use engine::norms::{BasisKind, NormKind, NormVersion, norm_def, parse_series_csv};
use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{TestApp, date};
use pretty_assertions::assert_eq;
use rust_decimal_macros::dec;

/// `(field, message)` pairs of a validation error.
fn messages(err: &engine::testing::RpcError) -> Vec<(String, String)> {
    assert_eq!(err.code, 1001, "{err:?}");
    err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().to_string(),
                m["message"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn fields(err: &engine::testing::RpcError) -> Vec<String> {
    messages(err).into_iter().map(|(f, _)| f).collect()
}

/// A monthly series of the `test` module, which tests the platform's series (writing, reading and
/// import) on data of its own; its built-in months are taken from the CPI, which belongs to
/// payroll.
const SERIES: NormSeries<Percent> = NormSeries::percent(keys::def(
    "test_cpi_monthly",
    "Тест: індекс споживчих цін за місяць, % до попереднього місяця",
    NormKind::MonthlySeries,
    Some(1),
));
pub(crate) const SERIES_CODE: &str = SERIES.code();

/// The built-in months of [`SERIES`]: February–September 2026.
const SERIES_DATA: &str = r#"
test_cpi_monthly:
  - {from: 2026-02-01, to: 2026-02-28, value: "101.0", article: "Тест: Держстат"}
  - {from: 2026-03-01, to: 2026-03-31, value: "101.7", article: "Тест: Держстат"}
  - {from: 2026-04-01, to: 2026-04-30, value: "101.4", article: "Тест: Держстат"}
  - {from: 2026-05-01, to: 2026-05-31, value: "100.9", article: "Тест: Держстат"}
  - {from: 2026-06-01, to: 2026-06-30, value: "99.9", article: "Тест: Держстат"}
  - {from: 2026-07-01, to: 2026-07-31, value: "100.3", article: "Тест: Держстат"}
  - {from: 2026-08-01, to: 2026-08-31, value: "100.1", article: "Тест: Держстат"}
  - {from: 2026-09-01, to: 2026-09-30, value: "102.1", article: "Тест: Держстат"}
"#;

/// The engine and the module `test` with [`SERIES`] and its built-in months.
pub(crate) fn with_series() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            const DEFS: &[engine::norms::NormDef] = &[SERIES.def()];
            m.norms(DEFS);
            m.norm_data(engine::norms::NormData {
                file: "test/norms/test.yaml",
                text: SERIES_DATA,
            });
        })
        .build()
}

fn save(t: &mut TestApp, ty: &str, name: &str, data: Value) -> Value {
    t.ok(
        "catalog.save",
        json!({"type": ty, "item": {"name": name, "data": data}}),
    )
}

fn save_err(t: &mut TestApp, ty: &str, name: &str, data: Value) -> engine::testing::RpcError {
    t.err(
        "catalog.save",
        json!({"type": ty, "item": {"name": name, "data": data}}),
    )
}

// ---- organization ----------------------------------------------------------------------

#[test]
fn organization_kind_is_inferred_from_the_code() {
    let mut t = TestApp::new();
    let legal = save(
        &mut t,
        "organization",
        "ТОВ «Тест»",
        json!({"edrpou": "30000001"}),
    );
    assert_eq!(legal["data"]["kind"], "LEGAL");
    let fop = save(
        &mut t,
        "organization",
        "ФОП Іваненко",
        json!({"edrpou": "3012345678", "taxSystem": "SINGLE_3"}),
    );
    assert_eq!(fop["data"]["kind"], "FOP");
    // Profile flags of a new organization.
    assert_eq!(legal["data"]["hasInventory"], true);
    assert_eq!(legal["data"]["hasProduction"], false);
    assert_eq!(legal["data"]["hasRetail"], false);
    assert_eq!(legal["data"]["esvPayerKind"], "EMPLOYER");
}

#[test]
fn organization_codes_follow_the_kind() {
    let mut t = TestApp::new();
    let err = save_err(
        &mut t,
        "organization",
        "ТОВ",
        json!({"kind": "LEGAL", "edrpou": "3012345678", "ipn": "1234567890", "vatPayer": true}),
    );
    assert_eq!(
        messages(&err),
        vec![
            (
                "data.edrpou".to_string(),
                "Код ЄДРПОУ юридичної особи має містити 8 цифр".to_string()
            ),
            (
                "data.ipn".to_string(),
                "ІПН платника ПДВ — юридичної особи має містити 12 цифр".to_string()
            ),
        ]
    );
    let err = save_err(
        &mut t,
        "organization",
        "ФОП",
        json!({"kind": "FOP", "edrpou": "30000001", "ipn": "123456789012"}),
    );
    assert_eq!(fields(&err), vec!["data.edrpou", "data.ipn"]);
    // ФОП: ІПН платника ПДВ збігається з РНОКПП
    let err = save_err(
        &mut t,
        "organization",
        "ФОП",
        json!({"kind": "FOP", "edrpou": "3012345678", "ipn": "3012345679", "vatPayer": true,
               "taxSystem": "SINGLE_3"}),
    );
    assert_eq!(
        messages(&err)[0].1,
        "ІПН платника ПДВ — ФОП збігається з його РНОКПП"
    );
    save(
        &mut t,
        "organization",
        "ФОП",
        json!({"kind": "FOP", "edrpou": "3012345678", "ipn": "3012345678", "vatPayer": true,
               "taxSystem": "SINGLE_3"}),
    );
}

#[test]
fn single_tax_groups_one_and_two_are_for_individuals_only() {
    let mut t = TestApp::new();
    // пп. 1, 2 п. 291.4 ПКУ
    let err = save_err(
        &mut t,
        "organization",
        "ТОВ",
        json!({"kind": "LEGAL", "edrpou": "30000001", "taxSystem": "SINGLE_2"}),
    );
    assert_eq!(fields(&err), vec!["data.taxSystem"]);
    // пп. 297.1.3 ПКУ (unverified): 1–2 групи не є платниками ПДВ
    let err = save_err(
        &mut t,
        "organization",
        "ФОП",
        json!({"edrpou": "3012345678", "ipn": "3012345678", "vatPayer": true,
               "taxSystem": "SINGLE_2"}),
    );
    assert_eq!(fields(&err), vec!["data.vatPayer"]);
    let ok = save(
        &mut t,
        "organization",
        "ФОП",
        json!({"edrpou": "3012345678", "taxSystem": "SINGLE_1"}),
    );
    assert_eq!(ok["data"]["kind"], "FOP");
    // The 4th group is not a system of an organization in the program: a counterparty keeps it.
    let err = save_err(
        &mut t,
        "organization",
        "Агрофірма",
        json!({"edrpou": "30000002", "taxSystem": "SINGLE_4"}),
    );
    assert_eq!(fields(&err), vec!["data.taxSystem"]);
}

/// An organization in an old database whose card has the 4th group (with no status document, since
/// the ФОП module never took it) is still read as a single tax payer of that group, although the
/// group is no longer in the list; it does not silently become a profit tax payer (the closing
/// would add its steps). Only saving the card again rejects the code.
#[test]
fn an_old_card_with_the_fourth_group_stays_a_single_tax_payer() {
    let mut t = TestApp::new();
    let org = save(
        &mut t,
        "organization",
        "ТОВ «Агро»",
        json!({"edrpou": "30000013", "taxSystem": "SINGLE_3"}),
    );
    let id: Id = serde_json::from_value(org["id"].clone()).expect("the id of the organization");
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute(
                "UPDATE pri_core_catalog_items SET data = json_set(data, '$.taxSystem', 'SINGLE_4') WHERE id = ?1",
                [&id],
            )
        })?;
        Ok(())
    });
    let system = t.read(|ctx| Ok(ctx.tax_profile(&id, date("2026-03-15"))?.tax_system));
    assert_eq!(system, engine::TaxSystem::SingleTax { group: 4 });
}

#[test]
fn organization_signatories_and_header_codes() {
    let mut t = TestApp::new();
    let org = save(
        &mut t,
        "organization",
        "ТОВ «Тест»",
        json!({"edrpou": "30000001", "director": "Бондаренко Олег Іванович",
               "accountant": "Шевченко Марія Петрівна", "koatuu": "8000000000", "zip": "01001",
               "email": "info@example.com", "phone": "+380 44 000 0000",
               "accountingStartDate": "2026-01-01", "directorRnokpp": "1234567890"}),
    );
    assert_eq!(org["data"]["directorName"], "Олег БОНДАРЕНКО");
    assert_eq!(org["data"]["accountantName"], "Марія ШЕВЧЕНКО");
    assert_eq!(
        org["data"]["director"], "Бондаренко Олег Іванович",
        "the full name is kept"
    );
    // All problems are reported together.
    let err = save_err(
        &mut t,
        "organization",
        "ТОВ «Тест-2»",
        json!({"edrpou": "30000002", "directorName": "Олег Бондаренко", "koatuu": "80",
               "zip": "0100", "email": "info", "phone": "12", "accountingStartDate": "2026-01-15",
               "directorRnokpp": "12345", "kopfg": "24", "kved": "46.3",
               "katottg": "UA8000000000009331"}),
    );
    assert_eq!(
        fields(&err),
        vec![
            "data.koatuu",
            "data.kopfg",
            "data.kved",
            "data.zip",
            "data.phone",
            "data.email",
            "data.directorRnokpp",
            // «Олег Бондаренко» is not refused: the name is a warning of the card
            // (`engine.org_signatory_name_as_edr`)
            "data.accountingStartDate",
            // The typed КАТОТТГ (`kernel::Katottg`): after the rules of the card.
            "data.katottg",
        ]
    );
}

#[test]
fn reporting_framework_cannot_be_simpler_than_the_category() {
    let mut t = TestApp::new();
    // ст. 11 Закону № 996-XIV
    let err = save_err(
        &mut t,
        "organization",
        "ТОВ",
        json!({"edrpou": "30000001", "enterpriseCategory": "MEDIUM", "reportingFramework": "SMALL"}),
    );
    assert_eq!(fields(&err), vec!["data.reportingFramework"]);
    let err = save_err(
        &mut t,
        "organization",
        "ТОВ",
        json!({"edrpou": "30000001", "enterpriseCategory": "SMALL", "reportingFramework": "MICRO"}),
    );
    assert_eq!(fields(&err), vec!["data.reportingFramework"]);
    save(
        &mut t,
        "organization",
        "ТОВ",
        json!({"edrpou": "30000001", "enterpriseCategory": "MICRO", "reportingFramework": "FULL"}),
    );
}

#[test]
fn tax_office_reference_resolves() {
    let mut t = TestApp::new();
    let kyiv = t.by_code("tax_office", "2650");
    let org = save(
        &mut t,
        "organization",
        "ТОВ",
        json!({"edrpou": "30000001", "taxOffice": kyiv}),
    );
    assert!(
        org["data"]["taxOffice$"]
            .as_str()
            .unwrap()
            .contains("КИЄВІ"),
        "{}",
        org["data"]["taxOffice$"]
    );
}

// ---- counterparty and contract ---------------------------------------------------

#[test]
fn counterparty_tax_system_and_person_link() {
    let mut t = TestApp::new();
    let cp = save(
        &mut t,
        "counterparty",
        "ТОВ «Альфа»",
        json!({"kind": "LEGAL"}),
    );
    assert_eq!(cp["data"]["taxSystem"], "UNKNOWN");
    let err = save_err(
        &mut t,
        "counterparty",
        "ТОВ «Бета»",
        json!({"kind": "LEGAL", "taxSystem": "SINGLE_2"}),
    );
    assert_eq!(fields(&err), vec!["data.taxSystem"]);
    let person = save(
        &mut t,
        "person",
        "",
        json!({"lastName": "Мельник", "firstName": "Іван", "rnokpp": "2345678901"}),
    );
    let pid = person["id"].clone();
    // The person's RNOKPP fills the empty code.
    let linked = save(
        &mut t,
        "counterparty",
        "Мельник Іван",
        json!({"kind": "PERSON", "person": pid}),
    );
    assert_eq!(linked["data"]["edrpou"], "2345678901");
    let err = save_err(
        &mut t,
        "counterparty",
        "ТОВ «Гамма»",
        json!({"kind": "LEGAL", "person": pid}),
    );
    assert_eq!(fields(&err), vec!["data.person"]);
}

#[test]
fn contract_activity_and_export_mode() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Нерезидент");
    let c = save(
        &mut t,
        "contract",
        "Експорт",
        json!({"org": org, "counterparty": cp, "kind": "SALE", "vatMode": "EXPORT"}),
    );
    assert_eq!(c["data"]["activity"], "OPERATING");
    assert_eq!(
        c["data"]["vatMode$"],
        "Експорт: ставка 0 %, податкова накладна на дату митної декларації"
    );
    let err = save_err(
        &mut t,
        "contract",
        "Імпорт",
        json!({"org": org, "counterparty": cp, "kind": "PURCHASE", "vatMode": "EXPORT",
               "paymentDays": -1}),
    );
    assert_eq!(fields(&err), vec!["data.paymentDays", "data.vatMode"]);
    let inv = save(
        &mut t,
        "contract",
        "Обладнання",
        json!({"org": org, "counterparty": cp, "kind": "PURCHASE", "activity": "INVESTING"}),
    );
    assert_eq!(inv["data"]["activity$"], "Інвестиційна");
}

// ---- item ------------------------------------------------------------------------------

#[test]
fn item_kinds_and_stock_accounts() {
    let mut t = TestApp::new();
    let product = save(
        &mut t,
        "item",
        "Хліб",
        json!({"kind": "PRODUCT", "stockAccount": "26"}),
    );
    assert_eq!(product["data"]["kind$"], "Готова продукція");
    save(
        &mut t,
        "item",
        "Борошно",
        json!({"kind": "MATERIAL", "stockAccount": "203"}),
    );
    let err = save_err(
        &mut t,
        "item",
        "Цукор",
        json!({"kind": "MATERIAL", "stockAccount": "281"}),
    );
    assert_eq!(
        messages(&err),
        vec![(
            "data.stockAccount".to_string(),
            "Рахунок 281 не підходить для виду «Сировина й матеріали»: очікується рахунок 20"
                .to_string()
        )]
    );
    // 20 is not a leaf; 283 has no warehouse subconto
    let err = save_err(
        &mut t,
        "item",
        "Цукор",
        json!({"kind": "MATERIAL", "stockAccount": "20"}),
    );
    assert_eq!(fields(&err), vec!["data.stockAccount"]);
    let err = save_err(
        &mut t,
        "item",
        "Товар на комісії",
        json!({"kind": "GOODS", "stockAccount": "283"}),
    );
    assert_eq!(fields(&err), vec!["data.stockAccount"]);
    let err = save_err(
        &mut t,
        "item",
        "Доставка",
        json!({"kind": "SERVICE", "stockAccount": "281", "dkpp": "49.41-1", "vatBenefitCode": "123"}),
    );
    assert_eq!(
        fields(&err),
        vec!["data.vatBenefitCode", "data.stockAccount"]
    );
    let err = save_err(
        &mut t,
        "item",
        "Освіта",
        json!({"kind": "SERVICE", "vatBenefitCode": "14060404", "vatRate": "20", "dkpp": "85.5x"}),
    );
    assert_eq!(fields(&err), vec!["data.dkpp", "data.vatBenefitCode"]);
    let edu = save(
        &mut t,
        "item",
        "Освіта",
        json!({"kind": "SERVICE", "vatBenefitCode": "14060404", "vatRate": "EXEMPT",
               "dkpp": "85.59"}),
    );
    assert_eq!(
        edu["data"]["vatRate$"],
        "Звільнено від ПДВ (ст. 197, підрозд. 2 розд. XX ПКУ)"
    );
}

#[test]
fn zero_vat_rates_are_split() {
    let mut t = TestApp::new();
    for code in ["0_export", "0_domestic"] {
        let item = save(
            &mut t,
            "item",
            &format!("Товар {code}"),
            json!({"vatRate": code}),
        );
        assert_eq!(item["data"]["vatRate"], code);
    }
    // A bare `0` does not say which zero rate it is (ст. 195 ПКУ): no such code (E8d6).
    let err = save_err(&mut t, "item", "Товар 0", json!({"vatRate": "0"}));
    assert_eq!(err.code, 1001, "{err:?}");
    // «Без ПДВ — продавець не є платником» is a `VatRate` code, but it is the status of a person,
    // not an item's rate (`ITEM_VAT_RATES`), so the card's typed field still rejects it.
    let err = save_err(&mut t, "item", "Товар Н", json!({"vatRate": "NON_PAYER"}));
    assert_eq!(err.code, 1001, "{err:?}");
    let meta = t.ok("meta.catalogTypes", json!({}));
    let item = meta
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "item")
        .unwrap();
    let rate = item["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "vatRate")
        .unwrap();
    let values: Vec<&str> = rate["enumValues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["value"].as_str().unwrap())
        .collect();
    assert_eq!(
        values,
        vec![
            "20",
            "14",
            "7",
            "0_export",
            "0_domestic",
            "EXEMPT",
            "NOT_OBJECT"
        ]
    );
}

/// An item's account codes (only `item_accounts` makes the witnesses).
type Codes = (Option<String>, String, String);

fn accounts(stock: Option<&str>, cost: &str, revenue: &str) -> Codes {
    (
        stock.map(str::to_string),
        cost.to_string(),
        revenue.to_string(),
    )
}

fn codes(a: ItemAccounts) -> Codes {
    (
        a.stock.map(|s| s.code().to_string()),
        a.cost.to_string(),
        a.revenue.code().to_string(),
    )
}

#[test]
fn item_accounts_by_kind_and_policy() {
    let mut t = TestApp::new();
    let mk = |t: &mut TestApp, kind: &str, extra: Value| {
        let mut data = json!({"kind": kind});
        data.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let id = t.catalog("item", kind, data);
        t.read(|ctx| ctx.catalog_item(&id))
    };
    let policy = AccountingPolicy::default();
    let cases = [
        ("PRODUCT", accounts(Some("26"), "901", "701")),
        ("SEMI", accounts(Some("25"), "901", "701")),
        ("MATERIAL", accounts(Some("201"), "943", "712")),
        ("LOW_VALUE", accounts(Some("22"), "943", "712")),
        ("GOODS", accounts(Some("281"), "902", "702")),
        ("SERVICE", accounts(None, "903", "703")),
    ];
    for (kind, expected) in cases {
        let item = mk(&mut t, kind, json!({}));
        assert_eq!(
            codes(item_accounts(&item, &policy).unwrap()),
            expected,
            "{kind}"
        );
    }
    // explicit stock account
    let fuel = mk(&mut t, "MATERIAL", json!({"stockAccount": "203"}));
    assert_eq!(
        codes(item_accounts(&fuel, &policy).unwrap()),
        accounts(Some("203"), "943", "712")
    );
    // The accounts of goods and services of the policy (`item_accounts` of the core; once keys of
    // `trade_accounts` of mod-trade).
    let policy: AccountingPolicy = serde_json::from_value(json!({
        "item_accounts": {"goodsRevenue": "701", "goodsStock": "282", "goodsCost": "9021",
                         "servicesRevenue": "7031"}
    }))
    .unwrap();
    let goods = mk(&mut t, "GOODS", json!({}));
    assert_eq!(
        codes(item_accounts(&goods, &policy).unwrap()),
        accounts(Some("282"), "9021", "701")
    );
    let service = mk(&mut t, "SERVICE", json!({}));
    assert_eq!(
        codes(item_accounts(&service, &policy).unwrap()),
        accounts(None, "903", "7031")
    );
    // The core does not read a module's key.
    let trade: AccountingPolicy =
        serde_json::from_value(json!({"trade_accounts": {"goodsRevenue": "701"}})).unwrap();
    assert_eq!(item_accounts(&goods, &trade).unwrap().revenue, "702");
    // An item stored by an earlier version without `kind` counts as goods.
    let legacy = t.read(|ctx| {
        let mut i = ctx.catalog_item(&goods.id)?;
        i.data.remove("kind");
        Ok(i)
    });
    assert_eq!(
        codes(item_accounts(&legacy, &AccountingPolicy::default()).unwrap()).0,
        Some("281".to_string())
    );
}

// ---- division --------------------------------------------------------------------------

#[test]
fn divisions_are_organization_scoped() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Пекарня»");
    let main = save(
        &mut t,
        "division",
        "Основне виробництво",
        json!({"org": org}),
    );
    assert_eq!(main["data"]["kind"], "MAIN");
    let admin = save(
        &mut t,
        "division",
        "Адміністрація",
        json!({"org": org, "kind": "ADMIN"}),
    );
    let err = save_err(
        &mut t,
        "division",
        "Склад",
        json!({"org": org, "defaultCostAccount": "361"}),
    );
    assert_eq!(fields(&err), vec!["data.defaultCostAccount"]);
    let err = save_err(&mut t, "division", "Без організації", json!({}));
    assert_eq!(fields(&err), vec!["data.org"]);
    let item = |t: &TestApp, v: &Value| {
        let id = Id::parse(v["id"].as_str().unwrap()).unwrap();
        t.read(|ctx| ctx.catalog_item(&id))
    };
    assert_eq!(division_cost_account(&item(&t, &main)).unwrap(), "23");
    assert_eq!(division_cost_account(&item(&t, &admin)).unwrap(), "92");
    let shop = save(
        &mut t,
        "division",
        "Цех 2",
        json!({"org": org, "kind": "AUXILIARY", "defaultCostAccount": "91"}),
    );
    assert_eq!(division_cost_account(&item(&t, &shop)).unwrap(), "91");
    let list = t.ok("catalog.list", json!({"type": "division", "org": org}));
    assert_eq!(list["total"], 3);
    let kinds = t.ok("meta.subcontoKinds", json!({}));
    let codes: Vec<&str> = kinds
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["code"].as_str().unwrap())
        .collect();
    for k in ["division", "equity_movement", "term", "cash_flow_item"] {
        assert!(codes.contains(&k), "{k}");
    }
}

// ---- person ----------------------------------------------------------------------------

#[test]
fn person_card() {
    let mut t = TestApp::new();
    let p = save(
        &mut t,
        "person",
        "",
        json!({"lastName": " Петренко ", "firstName": "Петро", "middleName": "Петрович",
               "rnokpp": "1234 567 890", "sex": "MALE", "birthDate": "1990-05-01",
               "children": [{"name": "Петренко Ганна Петрівна", "birthDate": "2015-02-01"}],
               "pspBenefits": [{"kind": "CHILDREN", "from": "2026-01-01", "basis": "Заява"}],
               "disabilities": [{"group": "3", "from": "2025-01-01", "to": "2027-01-01"}]}),
    );
    assert_eq!(p["name"], "Петренко Петро Петрович");
    assert_eq!(p["data"]["lastName"], "Петренко");
    assert_eq!(p["data"]["rnokpp"], "1234567890");
    assert_eq!(p["data"]["citizenship"], "UA");
    assert_eq!(p["data"]["children"][0]["birthDate"], "2015-02-01");
    // Without name parts, the name is split into them.
    let q = save(
        &mut t,
        "person",
        "Коваль Ганна Іванівна",
        json!({"rnokpp": "2234567890"}),
    );
    assert_eq!(q["data"]["firstName"], "Ганна");
    assert_eq!(q["data"]["middleName"], "Іванівна");
    // duplicate RNOKPP
    let err = save_err(
        &mut t,
        "person",
        "Інший Петро",
        json!({"rnokpp": "1234567890"}),
    );
    assert_eq!(
        messages(&err),
        vec![(
            "data.rnokpp".to_string(),
            "Фізична особа з РНОКПП 1234567890 уже існує: «Петренко Петро Петрович»".to_string()
        )]
    );
}

#[test]
fn person_validation_reports_every_problem() {
    let mut t = TestApp::new();
    let err = save_err(
        &mut t,
        "person",
        "Сидоренко Олена",
        json!({"rnokpp": "12345", "passport": "AA123", "birthDate": "2027-01-01",
               "email": "x",
               "children": [{"name": "", "birthDate": "2030-01-01"}, {"name": "Син"}],
               "pspBenefits": [{"kind": "UNKNOWN", "from": "2026-02-01", "to": "2026-01-01"}],
               "disabilities": [{"group": "4"}]}),
    );
    assert_eq!(
        fields(&err),
        vec![
            "data.rnokpp",
            "data.passport",
            "data.birthDate",
            "data.email",
            "data.children[0].name",
            "data.children[0].birthDate",
            "data.children[1].birthDate",
            "data.pspBenefits[0].kind",
            "data.pspBenefits[0].to",
            "data.disabilities[0].group",
            "data.disabilities[0].from",
        ]
    );
    // Without RNOKPP: refusal and a passport.
    let err = save_err(&mut t, "person", "Сидоренко Олена", json!({}));
    assert_eq!(fields(&err), vec!["data.rnokpp"]);
    let err = save_err(
        &mut t,
        "person",
        "Сидоренко Олена",
        json!({"noRnokpp": true}),
    );
    assert_eq!(fields(&err), vec!["data.passport"]);
    let ok = save(
        &mut t,
        "person",
        "Сидоренко Олена",
        json!({"noRnokpp": true, "passport": "кв 123456"}),
    );
    assert_eq!(ok["data"]["passport"], "КВ123456");
    save(
        &mut t,
        "person",
        "Ткаченко Ірина",
        json!({"noRnokpp": true, "passport": "001234567", "citizenship": "FOREIGN"}),
    );
}

#[test]
fn name_helpers() {
    // The name under a signature is «Власне ім'я ПРІЗВИЩЕ», never initials.
    assert_eq!(
        engine::kernel::SignatoryName::of("Петренко Петро Петрович").as_str(),
        "Петро ПЕТРЕНКО"
    );
}

// ---- tax offices -----------------------------------------------------------------------

#[test]
fn tax_offices_come_from_the_pack() {
    // The cards of the set `engine.tax_offices` of the test pack (the whole SPR_STI is in the
    // official pack; its count is a test of the builder).
    let mut t = TestApp::new();
    let list = t.ok("catalog.list", json!({"type": "tax_office", "limit": 1000}));
    assert!(list["total"].as_i64().unwrap() > 0, "{}", list["total"]);
    let large = t.read(|ctx| ctx.require_catalog_by_code("tax_office", "3100"));
    assert_eq!(large.data.get_i64("cReg").unwrap(), 31);
    assert_eq!(large.data.get_i64("cRaj").unwrap(), 0);
    let crimea = t.read(|ctx| ctx.require_catalog_by_code("tax_office", "0101"));
    assert_eq!(crimea.data.get_str("regionName").unwrap(), "АР КРИМ");
    // C_STI = C_REG·100 + C_RAJ
    let err = t.err(
        "catalog.save",
        json!({"type": "tax_office", "item": {"code": "2651", "name": "ДПІ",
               "data": {"cReg": 26, "cRaj": 50}}}),
    );
    assert_eq!(fields(&err), vec!["code"]);
}

// ---- cash flow items -------------------------------------------------------------------

#[test]
fn cash_flow_items_carry_form3_lines() {
    let mut t = TestApp::new();
    let get =
        |t: &TestApp, code: &str| t.read(|ctx| ctx.require_catalog_by_code("cash_flow_item", code));
    let advances = get(&t, "advances_paid");
    assert_eq!(advances.data.get_str("f3LineOut").unwrap(), "3135");
    assert_eq!(
        get(&t, "customer_receipts")
            .data
            .get_str("f3LineIn")
            .unwrap(),
        "3000"
    );
    assert_eq!(
        get(&t, "own_transfers").data.get_str("kind").unwrap(),
        "INTERNAL"
    );
    assert_eq!(
        get(&t, "fx_revaluation").data.get_str("kind").unwrap(),
        "FX"
    );
    assert_eq!(get(&t, "subsidies").data.get_str("memo").unwrap(), "3011");
    assert_eq!(
        get(&t, "borrowings_repaid")
            .data
            .get_str("f3LineOut")
            .unwrap(),
        "3350"
    );
    let total = t.ok(
        "catalog.list",
        json!({"type": "cash_flow_item", "limit": 500}),
    )["total"]
        .as_i64()
        .unwrap();
    assert!(total >= 57, "{total}");
    // Lines wrong for the activity, a memo without its base line, lines of an internal item.
    let err = save_err(
        &mut t,
        "cash_flow_item",
        "Продаж обладнання",
        json!({"direction": "IN", "activity": "INVESTING", "f3LineIn": "3000", "memo": "3011"}),
    );
    assert_eq!(fields(&err), vec!["data.f3LineIn", "data.memo"]);
    let err = save_err(
        &mut t,
        "cash_flow_item",
        "Внутрішнє",
        json!({"direction": "BOTH", "kind": "INTERNAL", "f3LineIn": "3095"}),
    );
    assert_eq!(fields(&err), vec!["data.f3LineIn"]);
    let err = save_err(
        &mut t,
        "cash_flow_item",
        "Оплата",
        json!({"direction": "OUT", "activity": "OPERATING"}),
    );
    assert_eq!(
        messages(&err),
        vec![(
            "data.f3LineOut".to_string(),
            "Вкажіть рядок форми № 3 для витрачання".to_string()
        )]
    );
    save(
        &mut t,
        "cash_flow_item",
        "Оренда приміщення",
        json!({"direction": "OUT", "activity": "OPERATING", "f3LineOut": "3100"}),
    );
}

// ---- chart of accounts, equity movements and terms -------------------------------------

#[test]
fn chart_has_the_spec2_subconto() {
    let t = TestApp::new();
    let sub = |code: &str| t.read(|ctx| Ok(ctx.account(code)?.unwrap().subconto));
    assert_eq!(sub("23"), vec!["expense_item", "division", "item"]);
    assert_eq!(sub("24"), vec!["division", "item"]);
    assert_eq!(sub("91"), vec!["expense_item", "division"]);
    for code in ["333", "334", "335", "351"] {
        assert_eq!(sub(code), vec!["cash_flow_item"], "{code}");
    }
    assert_eq!(sub("401"), vec!["counterparty", "equity_movement"]);
    assert_eq!(sub("441"), vec!["equity_movement"]);
    assert_eq!(sub("46"), vec!["counterparty", "equity_movement"]);
    // The expense item tells the part of the vacation provision: the pay or its ESV.
    assert_eq!(sub("471"), vec!["term", "expense_item"]);
    let dividends = t.read(|ctx| ctx.require_catalog_by_code("equity_movement", "dividends"));
    assert_eq!(dividends.data.get_str("f4Line").unwrap(), "4200");
    let long = t.read(|ctx| ctx.require_catalog_by_code("term", "long"));
    assert!(long.name.starts_with("Довгострокові"));
}

#[test]
fn entries_use_the_new_subconto() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Пекарня»");
    let division = t.catalog("division", "Цех", json!({"org": org}));
    let bread = t.catalog("item", "Хліб", json!({"kind": "PRODUCT"}));
    let wages = t.by_code("expense_item", "salary");
    let dividends = t.by_code("equity_movement", "dividends");
    let current = t.by_code("term", "current");
    let mut doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-10",
        json!({}),
        json!({"entries": [
            {"dr": "23", "drSub1": wages, "drSub2": division, "drSub3": bread,
             "cr": "661", "amount": "1000.00"},
            {"dr": "443", "drSub1": dividends, "cr": "671", "amount": "500.00"},
            {"dr": "93", "cr": "471", "crSub1": current, "crSub2": wages, "amount": "200.00"},
            // An entry from an earlier version: only the first subconto of 23 is filled.
            {"dr": "23", "drSub1": wages, "cr": "661", "amount": "300.00"}
        ]}),
    );
    doc["comment"] = json!("Перевірка нових субконто");
    let saved = t.save_doc(doc, true);
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    let entries = t.entries(id);
    assert_eq!(entries.len(), 4);
    assert_eq!(t.net(org, "23", "2026-03-31"), amount("1300.00"));
    let tb = t.trial_balance(org, "2026-03-01", "2026-03-31");
    assert_eq!(tb.total("closeDr"), tb.total("closeCr"));
}

fn amount(s: &str) -> Amount {
    engine::testing::amount(s)
}

// ---- norms of the legislation -------------------------------------------------------------

#[test]
fn esv_max_base_history() {
    let t = TestApp::new();
    let mult = |d: &str| t.read(|ctx| engine::testing::norm(ctx, "esv_max_base_mult", date(d)));
    // Закон № 2464-VI: 15 МЗП; 20 МЗП only for 2025–2027 (the State Budget laws).
    assert_eq!(mult("2024-12-01"), dec!(15));
    assert_eq!(mult("2025-01-01"), dec!(20));
    assert_eq!(mult("2026-12-31"), dec!(20));
    // Закон № 5119-IX (Держбюджет-2027), ст. 46: 20 МЗП «у 2027 році»; the law names that year
    // alone, so the 15 of Закон № 2464-VI resumes on 01.01.2028.
    assert_eq!(mult("2027-01-01"), dec!(20));
    assert_eq!(mult("2027-12-31"), dec!(20));
    assert_eq!(mult("2028-01-01"), dec!(15));
    // Sick leave from 13.01.2025: the cap is based on December 2024, 15 × 8 000 = 120 000,00. The
    // core seeds the 2024 МЗП (7 100 / 8 000, Закон про Держбюджет-2024, ст. 8); params.set with
    // the same value changes nothing.
    let mut t = t;
    t.ok(
        "norms.versions.set",
        json!({"code": "min_wage", "validFrom": "2024-04-01", "value": "8000.00",
               "legalRef": "Закон про Держбюджет-2024, ст. 8"}),
    );
    let base = t.read(|ctx| {
        let d = date("2024-12-01");
        Ok(engine::testing::norm(ctx, "min_wage", d)?
            * engine::testing::norm(ctx, "esv_max_base_mult", d)?)
    });
    assert_eq!(base, dec!(120000.00));
    let versions = t.read(|ctx| engine::testing::norm_versions(ctx, Some("esv_max_base_mult")));
    assert!(versions.iter().any(|p| p.valid_from == date("2027-01-01")
        && p.status == BasisKind::Enacted
        && p.value == "20"));
}

/// The values of 2027 come from Закон № 5119-IX (Держбюджет-2027: ст. 7 — мінімальна заробітна
/// плата 9 546 грн, ст. 6 — прожитковий мінімум для працездатних осіб 3 691 грн) and the
/// calculations of 2027 read them. A version from a draft act is still never applied (C-30): the
/// accountant's draft of 2028 (an invented value) changes nothing.
#[test]
fn values_of_2027_are_enacted_and_a_draft_is_never_applied_c30() {
    let mut t = TestApp::new();
    for (code, value) in [("min_wage", "9546.00"), ("subsistence_min_able", "3691.00")] {
        let list = t.read(|ctx| engine::testing::norm_versions(ctx, Some(code)));
        let p = list
            .iter()
            .find(|p| p.valid_from == date("2027-01-01"))
            .unwrap_or_else(|| panic!("{code}"));
        assert_eq!((p.status, p.value.as_str()), (BasisKind::Enacted, value));
    }
    let min_wage =
        |t: &TestApp, d: &str| t.read(|ctx| engine::testing::norm(ctx, "min_wage", date(d)));
    assert_eq!(min_wage(&t, "2026-12-31"), dec!(8647.00));
    assert_eq!(min_wage(&t, "2027-02-01"), dec!(9546.00));
    t.ok(
        "norms.versions.set",
        json!({"code": "min_wage", "validFrom": "2028-01-01", "value": "10000.00",
               "status": "PROPOSED", "legalRef": "Проєкт закону (вигадане значення для тесту)"}),
    );
    let list = t.read(|ctx| engine::testing::norm_versions(ctx, Some("min_wage")));
    let draft = list
        .iter()
        .find(|p| p.valid_from == date("2028-01-01"))
        .expect("the draft of 2028");
    assert_eq!(draft.status, BasisKind::Proposed);
    // The draft is shown and not used: 2028 goes on with the value of 2027.
    assert_eq!(min_wage(&t, "2028-02-01"), dec!(9546.00));
}

// The norms for payroll and HR records, the single tax and enterprise categories belong to their
// modules, and the modules test them.

#[test]
fn param_values_are_checked_against_their_kind() {
    let mut t = with_series();
    let err = t.err(
        "norms.versions.set",
        json!({"code": "min_wage", "validFrom": "2028-01-01", "value": "багато"}),
    );
    assert_eq!(
        messages(&err),
        vec![(
            "value".to_string(),
            "Норма «Мінімальна заробітна плата (місячна)»: значення має бути числом".to_string()
        )]
    );
    let err = t.err(
        "norms.versions.set",
        json!({"code": "min_wage", "validFrom": "2028-01-01", "value": "9000.001"}),
    );
    assert_eq!(fields(&err), vec!["value"]);
    let err = t.err(
        "norms.versions.set",
        json!({"code": "audit_retention_days", "validFrom": "2028-01-01", "value": "7.5"}),
    );
    assert_eq!(fields(&err), vec!["value"]);
    // A monthly series starts on the first day of a month.
    let err = t.err(
        "norms.versions.set",
        json!({"code": SERIES_CODE, "validFrom": "2026-09-15", "value": "100.5"}),
    );
    assert_eq!(fields(&err), vec!["validFrom"]);
    let err = t.err(
        "norms.versions.set",
        json!({"code": SERIES_CODE, "validFrom": "2026-09-01", "validTo": "2026-10-31",
               "value": "100,55"}),
    );
    assert_eq!(fields(&err), vec!["value", "validTo"]);
    // A code no module declares is not written (D11; before, it was stored without a check).
    let err = t.err(
        "norms.versions.set",
        json!({"code": "shop_bonus_kind", "validFrom": "2026-01-01", "value": "points"}),
    );
    assert_eq!(fields(&err), vec!["code"]);
    // A series value is valid exactly for its month.
    t.ok(
        "norms.versions.set",
        json!({"code": SERIES_CODE, "validFrom": "2026-09-01", "value": "100,4"}),
    );
    let v = t.read(|ctx| engine::testing::norm_version(ctx, SERIES_CODE, date("2026-09-30")));
    let v = v.unwrap();
    assert_eq!(
        (v.value.as_str(), v.valid_to),
        ("100.4", Some(date("2026-09-30")))
    );
    assert!(
        t.read(|ctx| engine::testing::norm_version(ctx, SERIES_CODE, date("2026-10-01")))
            .is_none()
    );
}

#[test]
fn monthly_series_cpi() {
    let mut t = with_series();
    let feb: Period = "2026-02".parse().unwrap();
    let aug: Period = "2026-08".parse().unwrap();
    assert_eq!(
        t.read(|ctx| engine::testing::norm_month(ctx, SERIES_CODE, feb)),
        Some(dec!(101.0))
    );
    assert_eq!(
        t.read(|ctx| engine::testing::norm_month(ctx, SERIES_CODE, "2026-01".parse().unwrap())),
        None
    );
    let series = t.read(|ctx| engine::testing::norm_series(ctx, SERIES_CODE, feb, aug, false));
    let values: Vec<String> = series.iter().map(|p| p.value.to_string()).collect();
    assert_eq!(
        values,
        vec!["101.0", "101.7", "101.4", "100.9", "99.9", "100.3", "100.1"]
    );
    // import: a header, both month formats, a decimal comma; replaces and adds
    let csv = "Місяць;ІСЦ\n2026-08;100,2\n09.2026;100,6\n# коментар\n\n2026-10;101.1\n";
    let report =
        t.write(|ctx| ctx.import_norm_series(SERIES_CODE, csv, BasisKind::Enacted, "Держстат"));
    // August and September are built in (September 2026 is 102.1); October is new.
    let sep: Period = "2026-09".parse().unwrap();
    assert_eq!(report.replaced, vec![aug, sep]);
    assert_eq!(report.added.len(), 1);
    assert_eq!(
        t.read(|ctx| engine::testing::norm_month(ctx, SERIES_CODE, "2026-10".parse().unwrap())),
        Some(dec!(101.1))
    );
    // Importing the same file again changes nothing.
    let again =
        t.write(|ctx| ctx.import_norm_series(SERIES_CODE, csv, BasisKind::Enacted, "Держстат"));
    assert_eq!(again.unchanged.len(), 3);
    // Proposed values are separate from enacted ones.
    t.write(|ctx| {
        ctx.set_norm_month(
            SERIES_CODE,
            "2026-11".parse().unwrap(),
            dec!(100.8),
            BasisKind::Proposed,
            "Прогноз",
        )
    });
    let nov: Period = "2026-11".parse().unwrap();
    assert_eq!(
        t.read(|ctx| engine::testing::norm_month(ctx, SERIES_CODE, nov)),
        None
    );
    assert_eq!(
        t.read(|ctx| engine::testing::norm_series(ctx, SERIES_CODE, nov, nov, true))
            .len(),
        1
    );
    // Errors: every bad line is reported together, and nothing is written.
    let err = t
        .try_write(|ctx| {
            ctx.import_norm_series(
                SERIES_CODE,
                "2026-12;100.5\n13.2026;100\n2026-12;101\n2027-01;abc\n",
                BasisKind::Enacted,
                "",
            )
        })
        .unwrap_err();
    let engine::Error::Validation { messages } = err else {
        panic!("validation error expected")
    };
    let fields: Vec<&str> = messages.iter().map(|m| m.field.as_str()).collect();
    assert_eq!(fields, vec!["csv[2]", "csv[3]", "csv[4]"]);
    assert_eq!(
        t.read(|ctx| engine::testing::norm_month(ctx, SERIES_CODE, "2026-12".parse().unwrap())),
        None
    );
    // Only monthly series can be imported.
    let err = t
        .try_write(|ctx| ctx.import_norm_series("min_wage", "2026-01;1", BasisKind::Enacted, ""))
        .unwrap_err();
    assert!(err.to_string().contains("не є помісячним рядом"), "{err}");
}

#[test]
fn series_csv_parsing() {
    let rows = parse_series_csv("2026.02,101.0\n03.2026\t101,7").unwrap();
    assert_eq!(
        rows,
        vec![
            ("2026-02".parse().unwrap(), dec!(101.0)),
            ("2026-03".parse().unwrap(), dec!(101.7)),
        ]
    );
    assert!(parse_series_csv("# порожньо\n").is_err());
}

#[test]
fn builtin_params_satisfy_their_kinds() {
    // Seeding validates every value, so a fresh database proves that the built-in list is
    // consistent.
    let t = with_series();
    let list = t.read(|ctx| engine::testing::norm_versions(ctx, None));
    for p in &list {
        if let Some(def) = norm_def(&p.code).or((p.code == SERIES_CODE).then(|| SERIES.def()))
            && def.kind == NormKind::MonthlySeries
        {
            assert_eq!(
                p.valid_to,
                Some(Period::of(p.valid_from).last_day()),
                "{}",
                p.code
            );
        }
    }
    assert!(list.iter().any(|p| p.code == "audit_retention_days"));
}

// ---- built-in norm versions in a database of an earlier version -------------------------------

/// Turns a fresh database into one created by the previous version: old built-in versions of the
/// norms (the synchronization `engine.norms_sync` not run for the built-in versions of this
/// build).
fn downgrade(t: &mut TestApp) {
    engine::testing::unguarded(|| {
        t.conn.execute_batch(
            r#"
DELETE FROM pri_core_norm_versions WHERE code = 'esv_max_base_mult';
INSERT INTO pri_core_norm_versions(code, valid_from, origin, status, valid_to, value, article)
VALUES ('esv_max_base_mult', '2021-01-01', 'BUILTIN', 'ENACTED', NULL, '20',
  'Закон №2464-VI, п. 4 ч. 1 ст. 1');
DELETE FROM sys_core_seeders WHERE name LIKE 'engine.norms_sync@%';
"#,
        )
    })
    .unwrap();
    // The next release has another revision, so the database is not current for it.
    engine::platform::base_meta::forget_revision(&t.conn).unwrap();
}

fn reinit(t: &mut TestApp) {
    let app = t.app.clone();
    app.init(&mut t.conn).unwrap();
}

#[test]
fn upgrade_keeps_user_changes() {
    let mut t = TestApp::new();
    // The accountant's version in the old database: the sync of the program's layer does not touch
    // it.
    downgrade(&mut t);
    engine::testing::unguarded(|| {
        t.conn.execute(
            "INSERT INTO pri_core_norm_versions(code, valid_from, origin, status, valid_to, value, article)
             VALUES ('esv_max_base_mult', '2021-01-01', 'USER', 'ENACTED', NULL, '25', '')",
            [],
        )
    })
    .unwrap();
    reinit(&mut t);
    let list = t.read(|ctx| engine::testing::norm_versions(ctx, Some("esv_max_base_mult")));
    assert!(
        list.iter()
            .any(|p| p.valid_from == date("2021-01-01") && p.value == "25")
    );
    // The new values are added next to it.
    assert!(list.iter().any(|p| p.valid_from == date("2025-01-01")));
}

#[test]
fn a_new_database_is_not_logged_as_upgraded() {
    let t = TestApp::new();
    let n: i64 = t
        .conn
        .query_row(
            "SELECT COUNT(*) FROM pri_core_audit_entries WHERE action = 'MIGRATE'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
}

#[test]
fn param_value_struct_roundtrip() {
    let p = NormVersion::new(
        "payroll.cpi_monthly",
        date("2026-02-01"),
        None,
        "101.0",
        BasisKind::Enacted,
        "",
    );
    let v = serde_json::to_value(&p).unwrap();
    assert_eq!(v["validFrom"], "2026-02-01");
}

// ---- print details -----------------------------------------------------------------------

#[test]
fn print_requisites_of_an_individual_entrepreneur() {
    use engine::TaxSystem;
    use engine::core_catalogs::OrgKind;
    use engine::print::{PrintCtx, VatPayer, org_tax_status};
    let mut t = TestApp::new();
    let fop = t.catalog(
        "organization",
        "ФОП Левченко Ірина Олегівна",
        json!({"edrpou": "3012345678", "taxSystem": "SINGLE_3",
               "fullName": "Фізична особа — підприємець Левченко Ірина Олегівна"}),
    );
    let llc = t.catalog(
        "organization",
        "ТОВ «Агро»",
        json!({"edrpou": "30000013", "taxSystem": "SINGLE_3", "director": "Бондаренко Олег Іванович"}),
    );
    let d = date("2026-03-15");
    let (f, l) = t.read(|ctx| {
        let pc = PrintCtx::new(*ctx);
        Ok((pc.organization(&fop, d)?, pc.organization(&llc, d)?))
    });
    assert_eq!(f.name, "ФОП Левченко Ірина Олегівна");
    assert_eq!(f.code_label, engine::print::PartyCode::Rnokpp);
    assert_eq!(f.director, "Левченко Ірина Олегівна");
    assert_eq!(f.director_name.as_str(), "Ірина ЛЕВЧЕНКО");
    assert_eq!(f.signatory, "ФОП Ірина ЛЕВЧЕНКО");
    assert_eq!(
        f.tax_status,
        "фізична особа — підприємець, платник єдиного податку групи 3 за ставкою 5 %"
    );
    assert_eq!(l.tax_status, "платник єдиного податку групи 3");
    assert_eq!(l.director_name.as_str(), "Олег БОНДАРЕНКО");
    assert_eq!(l.signatory, "Олег БОНДАРЕНКО");
    // п. 293.3 ПКУ: 3 % для платника ПДВ
    assert_eq!(
        org_tax_status(
            TaxSystem::SingleTax { group: 3 },
            VatPayer::Yes,
            OrgKind::Fop
        ),
        "фізична особа — підприємець, платник єдиного податку групи 3 за ставкою 3 %, платник ПДВ"
    );
    assert_eq!(
        org_tax_status(
            TaxSystem::SingleTax { group: 2 },
            VatPayer::No,
            OrgKind::Fop
        ),
        "фізична особа — підприємець, платник єдиного податку групи 2"
    );
    assert_eq!(
        org_tax_status(TaxSystem::General, VatPayer::No, OrgKind::Fop),
        "фізична особа — підприємець, не є платником ПДВ"
    );
    // Legal entities keep the texts of earlier versions.
    assert_eq!(
        org_tax_status(
            TaxSystem::SingleTax { group: 3 },
            VatPayer::Yes,
            OrgKind::Legal
        ),
        "платник єдиного податку групи 3, платник ПДВ"
    );
    assert_eq!(
        org_tax_status(TaxSystem::General, VatPayer::Yes, OrgKind::Legal),
        "платник ПДВ"
    );
    // A counterparty shows its own tax system.
    let cp = t.catalog(
        "counterparty",
        "ФОП Савчук Олег",
        json!({"kind": "FOP", "edrpou": "3123456789", "taxSystem": "SINGLE_2"}),
    );
    let p = t.read(|ctx| PrintCtx::new(*ctx).party(&cp, d));
    assert_eq!(p.tax_status, "платник єдиного податку групи 2");
}
