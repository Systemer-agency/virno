//! Tests of «Наказ про облікову політику» (`policy_order`, report `accounting_policy`): the details
//! of the order, the numbered clauses with the chosen values, a section that does not apply, a
//! retired clause, a section left out of the order, the draft of an edition without an order, the
//! order that changes an approved edition, a long order spanning several pages.

use engine::meta::Condition;
use engine::prelude::*;
use engine::testing::TestApp;
use print::PrintModule;
use print::testing::{assert_text, count, render_report, report_source};

/// The registrations of the tests under the module `test` that owns the sections of the policy
/// they declare: a section outside the namespace of its module fails `build` (D03).
struct Sections<F: Fn(&mut ModuleBuilder<'_>)>(&'static [&'static str], F);

impl<F: Fn(&mut ModuleBuilder<'_>)> Module for Sections<F> {
    fn manifest(&self) -> engine::Manifest {
        self.0.iter().fold(
            engine::Manifest::new("test", "Тестові реєстрації")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0"),
            |m, s| m.owns_policy_section(s),
        )
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.1)(m)
    }
}

/// The engine (sections 1 «Основні положення» and 2 «Облік витрат») plus a test section 20 «Пробний
/// модуль», which applies to an organization with production: two options, a fixed clause, a
/// retired one and an option that keeps its number unprinted; a section 21 that the order does not
/// print; and a section 22, a reference appendix with a clause printed apart from the section its
/// value is kept in.
pub(crate) fn app() -> TestApp {
    TestApp::builder()
        .platform(PrintModule)
        .module(Sections(&["probe", "hidden"], |m| {
            m.policy(engine::app::Policy::section(
                PolicyOrderSection::new("probe", 20, "Пробний модуль")
                    .applies(Visibility::flag(engine::ProfileFlag::HasProduction)),
            ));
            m.policy(engine::app::Policy::section(
                PolicyOrderSection::new("probe_terms", 22, "Умови пробного модуля")
                    .appendix()
                    .note("Додаток довідковий: елементами облікової політики його пункти не є."),
            ));
            m.policy(engine::app::Policy::section(
                PolicyOrderSection::new("hidden", 21, "Прихований розділ").printed(false),
            ));
            m.policy(engine::app::Policy::stub_clause_in(
                "probe",
                FieldMeta::enumeration(
                    "method",
                    "Метод пробного модуля",
                    &[("FIRST", "Перший спосіб"), ("SECOND", "Другий спосіб")],
                )
                .default_value(json!("FIRST"))
                .clause(1)
                .norm("Пробний закон", "ст. 1")
                .value_note("FIRST", "лише для малих підприємств"),
            ));
            m.policy(engine::app::Policy::stub_clause_in(
                "probe",
                FieldMeta::decimal("percent", "Відсоток пробного модуля, %")
                    .visible_when(Condition::field_in("method", &["SECOND"]))
                    .clause(2),
            ));
            m.policy(engine::app::Policy::statement(
                "probe",
                3,
                "fixedMethod",
                "Пробний облік вести єдиним способом",
                Some(engine::Basis::verified(
                    "Пробний закон",
                    "ст. 2",
                    2026,
                    1,
                    1,
                )),
            ));
            m.policy(engine::app::Policy::stub_clause_in(
                "probe",
                FieldMeta::int("depth", "Глибина пробного модуля")
                    .default_value(json!(12))
                    .clause(1)
                    .of_section("probe_terms"),
            ));
            // Numbered, never printed: the number is a property of the option.
            m.policy(engine::app::Policy::stub_clause_in(
                "probe",
                FieldMeta::boolean("silent", "Непублічна опція")
                    .default_value(json!(true))
                    .clause(4)
                    .class(engine::policy::OptionClass::OrgSetting),
            ));
            m.policy(engine::app::Policy::stub_clause_in(
                "hidden",
                FieldMeta::boolean("flag", "Прихована опція")
                    .default_value(json!(true))
                    .clause(1),
            ));
        }))
        .build()
}

pub(crate) fn org(t: &mut TestApp, production: bool) -> Id {
    t.catalog(
        "organization",
        "ТОВ «Наказ»",
        json!({"fullName": "Товариство з обмеженою відповідальністю «Наказ»", "edrpou": "12345678",
               "kind": "LEGAL", "hasProduction": production, "accountingStartDate": "2026-01-01",
               "director": "Петренко Петро Петрович", "accountant": "Коваль Ганна Іванівна"}),
    )
}

/// Records an edition of the policy: the keys of `set` replace those of the edition in force.
fn edition(t: &mut TestApp, org: Id, valid_from: &str, set: Value) {
    let mut policy = t.ok("policy.get", json!({"org": org, "date": valid_from}));
    let object = policy.as_object_mut().unwrap();
    for key in ["validFrom", "org", "warnings"] {
        object.remove(key);
    }
    for (k, v) in set.as_object().unwrap() {
        object.insert(k.clone(), v.clone());
    }
    t.ok(
        "policy.set",
        json!({"org": org, "validFrom": valid_from, "policy": policy}),
    );
}

pub(crate) fn params(org: Id, date: &str) -> Value {
    json!({"org": org, "date": date})
}

#[test]
fn the_order_prints_its_requisites_and_the_numbered_clauses() {
    let mut t = app();
    let org = org(&mut t, true);
    edition(
        &mut t,
        org,
        "2026-01-01",
        json!({"inventoryMethod": "AVERAGE",
               "probe": {"method": "SECOND", "percent": "12.50"},
               "engine": {"orderNumber": "1-ОП", "orderDate": "2026-01-02", "orderPlace": "м. Київ"}}),
    );
    let src = report_source(&t, "accounting_policy", params(org, "2026-03-31"), None);
    assert_eq!(
        src.file_name,
        "Наказ про облікову політику, редакція з 01.01.2026.pdf"
    );
    assert_eq!(src.data["date"], "02.01.2026");
    assert_eq!(src.data["number"], "1-ОП");
    assert_eq!(src.data["place"], "м. Київ");
    assert_eq!(src.data["title"], "Про облікову політику підприємства");
    assert_eq!(src.data["frame"]["watermark"], Value::Null);
    assert_eq!(src.data["change"], false);
    assert_eq!(
        src.data["opening"],
        "Затвердити Облікову політику підприємства, що додається, і застосовувати її з 01.01.2026."
    );
    // The operative part: three numbered clauses (Правила № 1000/5 розд. II гл. 10 п. 6, 9).
    let points: Vec<&str> = src.data["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["number"].as_str().unwrap())
        .collect();
    assert_eq!(points, ["1", "2", "3"]);
    assert_eq!(
        src.data["points"][2]["text"],
        "Контроль за виконанням цього наказу залишаю за собою."
    );
    assert_eq!(src.data["policy"]["approvedBy"], "Наказ");
    assert_eq!(
        src.data["org"],
        json!({"name": "Товариство з обмеженою відповідальністю «Наказ»", "code": "12345678", "codeLabel": "ЄДРПОУ"})
    );
    // Sections by their numbers; the section the order does not print is left out, the appendix
    // goes after the signatures. The block of the tax decisions comes last and has no number.
    let numbers: Vec<&str> = src.data["sections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["no"].as_str().unwrap())
        .collect();
    assert_eq!(numbers, ["1", "2", "20", ""]);
    assert_eq!(src.data["appendices"].as_array().unwrap().len(), 1);
    assert_eq!(src.data["appendixOf"], "до наказу від 02.01.2026 № 1-ОП");
    assert_eq!(
        src.data["appendixNote"],
        "Умови пробного модуля: довідковий додаток до цього наказу."
    );
    let core = &src.data["sections"][0];
    assert_eq!(core["title"], "Основні положення");
    assert_eq!(
        core["clauses"][0],
        // The weighted average names its periodicity (НП(С)БО 9 п. 19): МР № 635 п. 2.1.
        json!({"number": "1.1", "text": "Оцінка запасів при вибутті: Середньозважена собівартість — на дату кожної операції з вибуття запасів за п. 19 НП(С)БО 9",
               "norm": "НП(С)БО 9 «Запаси», п. 16"})
    );
    // 1.2 is not an element of the policy, so it is numbered but not printed; module options are
    // clauses in their owners' sections, and removed options leave no gaps in the numbering
    let numbers: Vec<&str> = core["clauses"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["number"].as_str().unwrap())
        .collect();
    assert_eq!(numbers, ["1.1", "1.3", "1.4", "1.5"]);
    assert_eq!(
        core["clauses"][1]["text"],
        "Закривати рахунок 79 щомісяця: ні"
    );
    assert_eq!(core["clauses"][1]["norm"], "Інструкція № 291, рахунок 79");
    // The test section: the chosen values in words, the fixed one with a checked norm.
    let probe = &src.data["sections"][2];
    assert_eq!(
        probe["clauses"],
        json!([
            // A norm not checked against the primary source is not printed: the head signs the
            // order.
            {"number": "20.1", "text": "Метод пробного модуля: Другий спосіб", "norm": null},
            {"number": "20.2", "text": "Відсоток пробного модуля, %: 12,5", "norm": null},
            {"number": "20.3", "text": "Пробний облік вести єдиним способом", "norm": "Пробний закон, ст. 2"},
        ])
    );
    // The appendix: a clause printed apart from the section its value is kept in, under the note.
    let terms = &src.data["appendices"][0];
    assert_eq!(terms["title"], "Умови пробного модуля");
    assert_eq!(
        terms["note"],
        "Додаток довідковий: елементами облікової політики його пункти не є."
    );
    assert_eq!(
        terms["clauses"],
        json!([{"number": "22.1", "text": "Глибина пробного модуля: 12", "norm": null}])
    );

    let form = render_report(&t, "accounting_policy", params(org, "2026-03-31"), None);
    assert_text(
        &form.text,
        &[
            "Товариство з обмеженою відповідальністю «Наказ»",
            "Код за ЄДРПОУ 12345678",
            "НАКАЗ",
            "02.01.2026",
            "м. Київ",
            "№ 1-ОП",
            "Про облікову політику підприємства",
            "частини п'ятої статті 8 Закону України від 16.07.1999",
            "НАКАЗУЮ:",
            "1.",
            "Затвердити Облікову політику підприємства, що додається, і застосовувати її з 01.01.2026.",
            "2.",
            "Головному бухгалтерові забезпечити ведення бухгалтерського обліку",
            "3.",
            "ЗАТВЕРДЖЕНО",
            "ОБЛІКОВА ПОЛІТИКА",
            "(редакція з 01.01.2026)",
            "пропущені номери не використовуються",
            "1. Основні положення",
            "1.1.",
            "Оцінка запасів при вибутті: Середньозважена собівартість",
            "(НП(С)БО 9 «Запаси», п. 16)",
            "1.4.",
            "журнально-ордерною формою",
            "2. Облік витрат",
            "20. Пробний модуль",
            "20.3.",
            "Пробний облік вести єдиним способом",
            "(Пробний закон, ст. 2)",
            "Умови пробного модуля: довідковий додаток до цього наказу.",
            "Контроль за виконанням цього наказу залишаю за собою.",
            "Директор",
            "Петро ПЕТРЕНКО",
            "ПОГОДЖЕНО",
            "власник (власники) або уповноважений ним орган",
            "З наказом ознайомлений(а)",
            "Головний бухгалтер",
            "Ганна КОВАЛЬ",
        ],
    );
    assert_eq!(count(&form.text, "ПРОЄКТ"), 0);
    // The head signs the order: an unchecked norm is not printed.
    assert_eq!(count(&form.text, "перевірити"), 0);
    assert_eq!(count(&form.text, "Пробний закон, ст. 1"), 0);
    assert_eq!(count(&form.text, "Прихований розділ"), 0);
    assert_eq!(count(&form.text, "Непублічна опція"), 0);
    assert_eq!(count(&form.text, "20.4."), 0);
    // Page 1: the order with its signatures; page 2: the policy under the stamp «ЗАТВЕРДЖЕНО»; then
    // the reference appendix on a separate page.
    assert_eq!(form.pages, 3);
    assert_text(
        &form.page_texts[0],
        &[
            "НАКАЗУЮ:",
            "Контроль за виконанням цього наказу",
            "ПОГОДЖЕНО",
            "Ганна КОВАЛЬ",
        ],
    );
    assert_eq!(count(&form.page_texts[0], "1.1."), 0);
    assert_text(
        &form.page_texts[1],
        &[
            "ЗАТВЕРДЖЕНО",
            "Наказ від 02.01.2026 № 1-ОП",
            "ОБЛІКОВА ПОЛІТИКА",
            "1.1.",
            "20.3.",
        ],
    );
    assert_eq!(count(&form.page_texts[1], "ПОГОДЖЕНО"), 0);
    assert_text(
        &form.page_texts[2],
        &[
            "Додаток (довідковий)",
            "до наказу від 02.01.2026 № 1-ОП",
            "Умови пробного модуля",
            "Додаток довідковий: елементами облікової політики його пункти не є.",
            "22.1.",
            "Глибина пробного модуля: 12.",
        ],
    );
    assert_eq!(count(&form.page_texts[1], "22.1."), 0);
    assert_eq!(count(&form.page_texts[2], "ПОГОДЖЕНО"), 0);
    assert_eq!(count(&form.text, "Підстава зміни"), 0);
    // deterministic
    assert_eq!(
        form.pdf,
        render_report(&t, "accounting_policy", params(org, "2026-03-31"), None).pdf
    );
}

#[test]
fn a_section_that_does_not_apply_and_a_hidden_option_say_so() {
    let mut t = app();
    let org = org(&mut t, false);
    let src = report_source(&t, "accounting_policy", params(org, "2026-01-31"), None);
    let probe = &src.data["sections"][2];
    assert_eq!(probe["notApplicable"], "не застосовується");
    assert_eq!(probe["clauses"], json!([]));
    let form = render_report(&t, "accounting_policy", params(org, "2026-01-31"), None);
    assert_text(&form.text, &["20. Пробний модуль", "— не застосовується."]);
    assert_eq!(count(&form.text, "20.1."), 0);

    // With production: the option hidden by the chosen method is «не застосовується».
    let mut t = app();
    let org = self::org(&mut t, true);
    let src = report_source(&t, "accounting_policy", params(org, "2026-01-31"), None);
    let probe = &src.data["sections"][2];
    assert_eq!(probe["notApplicable"], "");
    // The ground the law gives for the chosen value follows it.
    assert_eq!(
        probe["clauses"][0]["text"],
        "Метод пробного модуля: Перший спосіб — лише для малих підприємств"
    );
    assert_eq!(
        probe["clauses"][1]["text"],
        "Відсоток пробного модуля, %: не застосовується"
    );
}

#[test]
fn the_typical_policy_is_printed_as_a_draft() {
    let mut t = app();
    let org = org(&mut t, true);
    // The typical policy of a new organization: no order approved it.
    let src = report_source(&t, "accounting_policy", params(org, "2026-01-31"), None);
    assert_eq!(src.data["frame"]["watermark"], "ПРОЄКТ");
    assert_eq!(src.data["date"], Value::Null);
    assert_eq!(src.data["number"], "");
    assert_eq!(src.data["place"], "");
    let form = render_report(&t, "accounting_policy", params(org, "2026-01-31"), None);
    assert_text(
        &form.text,
        &["ПРОЄКТ", "НАКАЗ", "Оцінка запасів при вибутті: ФІФО"],
    );
    // Before the first edition there is nothing to print.
    let err = t
        .read(|ctx| {
            Ok(ctx.print_report_source("accounting_policy", &params(org, "2025-12-31"), None))
        })
        .unwrap_err();
    assert!(err.to_string().contains("ще не діяла"), "{err}");
}

#[test]
fn a_new_edition_changes_the_previous_order_and_names_it() {
    let mut t = app();
    let org = org(&mut t, true);
    edition(
        &mut t,
        org,
        "2026-01-01",
        json!({"engine": {"orderNumber": "1-ОП", "orderDate": "2026-01-02", "orderPlace": "м. Київ"}}),
    );
    // The second edition is recorded with the details of the first one, so it has no separate
    // order.
    edition(
        &mut t,
        org,
        "2026-04-01",
        json!({"inventoryMethod": "AVERAGE"}),
    );
    let draft = report_source(&t, "accounting_policy", params(org, "2026-04-30"), None);
    assert_eq!(draft.data["frame"]["watermark"], "ПРОЄКТ");
    assert_eq!(draft.data["number"], "");
    assert_eq!(
        draft.data["title"],
        "Про внесення змін до наказу від 02.01.2026 № 1-ОП «Про облікову політику підприємства»"
    );
    // The order about the change is entered.
    edition(
        &mut t,
        org,
        "2026-04-01",
        json!({"engine": {"orderNumber": "7-ОП", "orderDate": "2026-03-25", "orderPlace": "м. Київ",
                          "changeGround": "зміни забезпечать достовірніше відображення операцій"}}),
    );
    let second = report_source(&t, "accounting_policy", params(org, "2026-04-30"), None);
    assert_eq!(
        second.file_name,
        "Наказ про облікову політику, редакція з 01.04.2026.pdf"
    );
    assert_eq!(second.data["frame"]["watermark"], Value::Null);
    assert_eq!(second.data["number"], "7-ОП");
    assert_eq!(second.data["date"], "25.03.2026");
    assert_eq!(second.data["change"], true);
    assert_eq!(
        second.data["opening"],
        "Внести зміни до Облікової політики підприємства, затвердженої наказом від 02.01.2026 № 1-ОП, виклавши її в новій редакції, що додається, і застосовувати її з 01.04.2026."
    );
    assert_eq!(
        second.data["sections"][0]["clauses"][0]["text"],
        "Оцінка запасів при вибутті: Середньозважена собівартість — на дату кожної операції з вибуття запасів за п. 19 НП(С)БО 9"
    );
    let form = render_report(&t, "accounting_policy", params(org, "2026-04-30"), None);
    assert_text(
        &form.text,
        &[
            "Про внесення змін до наказу від 02.01.2026 № 1-ОП",
            "№ 7-ОП",
            "Підстава зміни облікової політики: зміни забезпечать достовірніше відображення операцій.",
        ],
    );
    // The date before the change still prints the first order.
    let first = report_source(&t, "accounting_policy", params(org, "2026-03-31"), None);
    assert_eq!(first.data["number"], "1-ОП");
    assert_eq!(first.data["title"], "Про облікову політику підприємства");
    assert_eq!(
        first.data["sections"][0]["clauses"][0]["text"],
        "Оцінка запасів при вибутті: ФІФО"
    );
}

#[test]
fn a_long_order_takes_several_pages_with_the_signatures_at_the_end() {
    let mut t = TestApp::builder()
        .platform(PrintModule)
        .module(Sections(&["long"], |m| {
            m.policy(engine::app::Policy::section(PolicyOrderSection::new("long", 30, "Довгий розділ")));
            for no in 1..=70u16 {
                m.policy(engine::app::Policy::statement(
                    "long",
                    no,
                    &format!("clause{no}"),
                    "Пробний пункт наказу з довгим текстом, який займає на сторінці не менше одного рядка",
                    None,
                ));
            }
        }))
        .build();
    let org = org(&mut t, true);
    let form = render_report(&t, "accounting_policy", params(org, "2026-01-31"), None);
    assert!(form.pages >= 2, "pages: {}", form.pages);
    for (i, page) in form.page_texts.iter().enumerate() {
        assert_eq!(
            count(page, &format!("Сторінка {} з {}", i + 1, form.pages)),
            1,
            "page {}",
            i + 1
        );
    }
    // The order and its signatures on the first page, the policy after it.
    assert_text(
        &form.page_texts[0],
        &["НАКАЗУЮ:", "ПОГОДЖЕНО", "З наказом ознайомлений(а)"],
    );
    assert_text(&form.page_texts[1], &["ЗАТВЕРДЖЕНО", "ОБЛІКОВА ПОЛІТИКА"]);
    let last = form.page_texts.last().unwrap();
    assert_text(last, &["30.70."]);
    assert_eq!(count(last, "ПОГОДЖЕНО"), 0);
}

/// The head signs what the enterprise decided: an option without a value and without a default
/// is left out of the order (the report keeps «не встановлено»), and an option whose missing
/// value has a meaning for the program prints that meaning.
#[test]
fn an_option_that_is_not_set_is_left_out_of_the_order() {
    let mut t = TestApp::builder()
        .platform(PrintModule)
        .module(Sections(&["gaps", "blank"], |m| {
            m.policy(engine::app::Policy::section(PolicyOrderSection::new(
                "gaps",
                40,
                "Розділ з незаданими опціями",
            )));
            m.policy(engine::app::Policy::section(PolicyOrderSection::new(
                "blank",
                41,
                "Розділ без жодного значення",
            )));
            m.policy(engine::app::Policy::stub_clause_in(
                "gaps",
                FieldMeta::decimal("percent", "Відсоток без типового значення, %").clause(1),
            ));
            m.policy(engine::app::Policy::stub_clause_in(
                "gaps",
                FieldMeta::boolean("byRule", "Опція з правилом для незаданого значення")
                    .clause(2)
                    .value_note("null", "за правилом програми"),
            ));
            m.policy(engine::app::Policy::stub_clause_in(
                "blank",
                FieldMeta::decimal("rate", "Ставка без типового значення").clause(1),
            ));
        }))
        .build();
    let org = org(&mut t, true);
    // The report shows what is still to be set.
    let report = t.ok(
        "report.run",
        json!({"code": "accounting_policy", "params": params(org, "2026-01-31")}),
    );
    let text = report.to_string();
    assert!(text.contains("не встановлено"), "{text}");
    // The order prints the clause with a rule and leaves the blank one out; a section with nothing
    // to print is left out as well.
    let src = report_source(&t, "accounting_policy", params(org, "2026-01-31"), None);
    let sections = src.data["sections"].as_array().unwrap();
    let numbers: Vec<&str> = sections.iter().map(|s| s["no"].as_str().unwrap()).collect();
    assert_eq!(numbers, ["1", "2", "40", ""]);
    assert_eq!(
        sections[2]["clauses"],
        json!([{"number": "40.2", "text": "Опція з правилом для незаданого значення: за правилом програми", "norm": null}])
    );
    let form = render_report(&t, "accounting_policy", params(org, "2026-01-31"), None);
    assert_eq!(count(&form.text, "не встановлено"), 0);
    assert_eq!(count(&form.text, "40.1."), 0);
    assert_eq!(count(&form.text, "Розділ без жодного значення"), 0);
    // Once the value is set, the clause is printed.
    edition(
        &mut t,
        org,
        "2026-01-01",
        json!({"gaps": {"percent": "7.50", "byRule": true}}),
    );
    let src = report_source(&t, "accounting_policy", params(org, "2026-01-31"), None);
    assert_eq!(
        src.data["sections"][2]["clauses"],
        json!([
            {"number": "40.1", "text": "Відсоток без типового значення, %: 7,5", "norm": null},
            {"number": "40.2", "text": "Опція з правилом для незаданого значення: так", "norm": null},
        ])
    );
}

/// The head's signature is never on a page without text of the order, and «ПОГОДЖЕНО» stays under
/// it on the same page (Типова інструкція № 55 п. 63). Whatever the length of the policy, the
/// operative clauses, the signature, the agreement and the acknowledgement are on the first page,
/// and the approved policy starts on the next one under its stamp (Правила № 1000/5 розд. II гл. 7
/// п. 1, 5; гл. 10 п. 6, 9).
#[test]
fn the_signatures_stay_on_the_page_of_the_operative_clauses() {
    for clauses in (24..=52u16).step_by(14) {
        let mut t = TestApp::builder()
            .platform(PrintModule)
            .module(Sections(&["long"], |m| {
                m.policy(engine::app::Policy::section(PolicyOrderSection::new("long", 30, "Довгий розділ")));
                for no in 1..=clauses {
                    m.policy(engine::app::Policy::statement(
                        "long",
                        no,
                        &format!("clause{no}"),
                        "Пробний пункт наказу з довгим текстом, який займає на сторінці не менше одного рядка",
                        None,
                    ));
                }
            }))
            .build();
        let org = org(&mut t, true);
        let form = render_report(&t, "accounting_policy", params(org, "2026-01-31"), None);
        let signed: Vec<&String> = form
            .page_texts
            .iter()
            .filter(|p| count(p, "Петро ПЕТРЕНКО") > 0)
            .collect();
        assert_eq!(
            signed.len(),
            1,
            "{clauses} clauses: one page with the signature"
        );
        assert_eq!(signed[0], &form.page_texts[0], "{clauses} clauses");
        assert_text(&form.page_texts[1], &["ЗАТВЕРДЖЕНО", "ОБЛІКОВА ПОЛІТИКА"]);
        assert_text(
            signed[0],
            &[
                "НАКАЗУЮ:",
                "Затвердити Облікову політику підприємства, що додається",
                "Головному бухгалтерові забезпечити",
                "Контроль за виконанням цього наказу залишаю за собою.",
                "Директор",
                "Петро ПЕТРЕНКО",
                "ПОГОДЖЕНО",
                "З наказом ознайомлений(а)",
                "Ганна КОВАЛЬ",
            ],
        );
    }
}
