//! A section's workplace: what the engine keeps for it.
//!
//! * **A module declares its actions and signals as data** (`Menu::action`, `m.signals`,
//!   `m.deadline_signal`) and gets its workplace with no client code: the module builds on its own,
//!   and `meta.sections` gives its section a `workspace` with its actions in order and its signal.
//! * **`review.signal.list`** reports all field errors together (1001: an unknown section, an
//!   unknown signal or one of another section), then checks the organization (1004). A signal that
//!   fails or panics is listed in `failed` while the others are returned; `signals` and
//!   `cost: LIGHT` select them; the same input gives the same response except for `checkedAt` (what
//!   a caller with a role does not see is not covered here).
//! * **A group of deadlines** gives the number and the nearest date of `review.attention.list` for
//!   the same day (one source).
//! * **The core's «Непроведені документи»** counts the drafts of the working period without the
//!   deletion mark, by the types of the section of the menu.
//! * **The checks of `build`** (D02, D03, D05, D06, D12, D16) catch every broken declaration.

use engine::access::{Perm, ProcAction};
use engine::app::Menu;
use engine::prelude::*;
use engine::review::{
    Deadline, DeadlineAction, DeadlineMeta, DeadlineSignal, DeadlineSource, ReviewCtx, SignalMeta,
    SignalScope, SignalSource, SignalValue,
};
use engine::sections::{Action, Section, SectionRef};
use engine::testing::TestApp;
use serde_json::{Value, json};

/// A test module whose registration is a function.
struct Probe(fn(&mut ModuleBuilder<'_>));

impl Module for Probe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("probe", "probe")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

/// Another module, to name its objects from `probe`.
struct Other;

impl Module for Other {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("other", "other")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.menu(Menu::processor(
            ProcessorMeta::new("other.screen", "Екран іншого модуля", "sales", 90).route("/other"),
        ));
    }
}

const SCREEN: &str = "probe.screen";
const SUBJECTS: &[Perm] = &[Perm::processor(SCREEN, ProcAction::View)];

/// The module's section, its screen and two actions on it.
fn section(m: &mut ModuleBuilder<'_>) {
    m.menu(Menu::section(SectionMeta::new(
        "probe",
        "Проба",
        "science",
        200,
        "probe",
        AccountingArea::Service,
        "Розділ проби: екран і показники",
    )));
    m.menu(Menu::processor(
        ProcessorMeta::new(SCREEN, "Екран проби", "probe", 10).route("/probe"),
    ));
}

/// A counter: three of something, on 1 000,00.
struct Three;

impl SignalSource for Three {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            "probe.three",
            "Три пробні",
            "Скільки пробних записів чекає роботи",
            SUBJECTS,
        )
        .task("Розібрати пробні записи")
        .place(SectionRef::own("probe"), 20)
    }
    fn count(&self, _: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        assert_eq!(scope.section.as_deref(), Some("probe"));
        Ok(SignalValue::new(
            3,
            "Три записи",
            engine::Severity::Warning,
            engine::platform::api::target::Target::Processor {
                code: SCREEN.to_string(),
                period: None,
            },
        )
        .amount(Amount::new(Decimal::from(1000))))
    }
}

/// A counter that fails.
struct Fails;

impl SignalSource for Fails {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            "probe.fails",
            "Пробний з помилкою",
            "Показник, що завжди падає",
            SUBJECTS,
        )
        .task("Виправити пробну помилку")
        .place(SectionRef::own("probe"), 30)
        .heavy()
    }
    fn count(&self, _: &ReviewCtx<'_>, _: &SignalScope) -> Result<SignalValue> {
        Err(Error::internal("пробна помилка"))
    }
}

/// A counter that panics.
struct Panics;

impl SignalSource for Panics {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            "probe.panics",
            "Пробний з панікою",
            "Показник, що завжди панікує",
            SUBJECTS,
        )
        .task("Виправити пробну паніку")
        .place(SectionRef::own("probe"), 40)
    }
    #[expect(
        clippy::panic,
        reason = "the isolation of a panic is the subject of the test"
    )]
    fn count(&self, _: &ReviewCtx<'_>, _: &SignalScope) -> Result<SignalValue> {
        panic!("пробна паніка")
    }
}

/// A source of deadlines: one due in three days, one overdue by two.
struct Due;

impl DeadlineSource for Due {
    fn meta(&self) -> DeadlineMeta {
        DeadlineMeta::new("probe.due", "Строки проби", SUBJECTS)
    }
    fn list(
        &self,
        ctx: &ReviewCtx<'_>,
        _: &Id,
        _: Date,
        _: Date,
        out: &mut Vec<Deadline>,
    ) -> Result<()> {
        let today = ctx.today();
        out.push(
            Deadline::new(
                "file",
                DeadlineAction::File,
                "Подати звіт",
                today + chrono::Duration::days(3),
            )
            .key(json!({"form": "X"}))
            .amount(Amount::new(Decimal::from(100))),
        );
        out.push(
            Deadline::new(
                "file",
                DeadlineAction::File,
                "Подати звіт",
                today - chrono::Duration::days(2),
            )
            .key(json!({"form": "Y"}))
            .amount(Amount::new(Decimal::from(50))),
        );
        Ok(())
    }
}

fn probe(m: &mut ModuleBuilder<'_>) {
    section(m);
    m.menu(Menu::action(
        Action::processor(SCREEN, SectionRef::own("probe"), 20).hint("другий"),
    ));
    m.menu(Menu::action(
        Action::processor(SCREEN, Section::Sales, 90)
            .label("Екран проби в продажу")
            .hint("з розділу «Продаж»"),
    ));
    m.signals(Three)
        .signals(Fails)
        .signals(Panics)
        .deadlines(Due);
    m.deadline_signal(
        DeadlineSignal::new(
            "probe.due_group",
            "Строки проби",
            "Звіти проби, строк яких минув або настане в горизонті панелі",
            "probe.due",
            engine::platform::api::target::Target::Processor {
                code: SCREEN.to_string(),
                period: None,
            },
        )
        .task("Подати звіти проби")
        .place(SectionRef::own("probe"), 50),
    );
}

fn app() -> TestApp {
    TestApp::builder().module(Probe(probe)).build()
}

fn section_of(menu: &Value, code: &str) -> Value {
    menu.as_array()
        .unwrap()
        .iter()
        .find(|s| s["code"] == code)
        .cloned()
        .unwrap_or_else(|| panic!("{code}: {menu}"))
}

#[test]
fn a_module_gets_its_workplace_from_its_declarations() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let menu = t.ok("meta.sections", json!({"org": org}));
    let ws = &section_of(&menu, "probe")["workspace"];
    assert_eq!(ws["summary"], "Розділ проби: екран і показники");
    assert_eq!(
        ws["actions"],
        json!([{"code": SCREEN, "label": "Екран проби", "hint": "другий", "order": 20,
                "target": {"kind": "PROCESSOR", "code": SCREEN}}])
    );
    let signals: Vec<&str> = ws["signals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        signals,
        [
            "probe.three",
            "probe.fails",
            "probe.panics",
            "probe.due_group"
        ]
    );
    assert_eq!(
        ws["signals"][0]["explain"],
        "Скільки пробних записів чекає роботи"
    );
    assert_eq!(ws["signals"][1]["cost"], "HEAVY");
    assert_eq!(ws["signals"][3]["scope"], "TODAY");
    // The module's action in a core section comes after the core's actions there.
    let sales = &section_of(&menu, "sales")["workspace"];
    let last = sales["actions"]
        .as_array()
        .unwrap()
        .last()
        .cloned()
        .unwrap();
    assert_eq!(last["label"], "Екран проби в продажу");
    // The core: «Ручна операція», «Введення залишків» in «Головне», by their numbers.
    let main = &section_of(&menu, "main")["workspace"];
    let codes: Vec<&str> = main["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["manual_operation", "opening_balance"]);
    assert_eq!(main["actions"][0]["label"], "Ручна операція");
    assert_eq!(
        main["actions"][0]["target"],
        json!({"kind": "NEW_DOCUMENT", "type": "manual_operation"})
    );
    // «Непроведені документи» appears in every section with journals, but not in «Довідники».
    assert_eq!(main["signals"][0]["code"], "engine.unposted_documents");
    let catalogs = &section_of(&menu, "catalogs")["workspace"];
    assert_eq!(catalogs["signals"], json!([]));
    // «Довідники»: the lists opened every day, ahead of the index of every catalog.
    let codes: Vec<&str> = catalogs["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        ["counterparty", "item", "contract", "employee", "warehouse"]
    );
    assert_eq!(catalogs["actions"][0]["label"], "Контрагенти");
    assert_eq!(
        catalogs["actions"][0]["target"],
        json!({"kind": "CATALOG", "type": "counterparty"})
    );
}

#[test]
fn a_hidden_section_has_no_workplace() {
    let mut t = app();
    // Not a payer of VAT: «ПДВ» is hidden for the profile; with «Показати всі розділи» it is in the
    // menu, without a workplace.
    let org = t.catalog(
        "organization",
        "ТОВ «Неплатник»",
        json!({"edrpou": "30000077", "vatPayer": false, "taxSystem": "GENERAL"}),
    );
    let menu = t.ok("meta.sections", json!({"org": org, "all": true}));
    let vat = section_of(&menu, "vat");
    assert_eq!(vat["visible"], false);
    assert!(vat.get("workspace").is_none(), "{vat}");
    // The trial balance of a legal entity: an action of «Звітність».
    let reporting = &section_of(&menu, "reporting")["workspace"];
    let codes: Vec<&str> = reporting["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["trial_balance", "reporting.allReports"]);
}

#[test]
fn the_signals_are_counted_and_one_that_fails_does_not_take_the_others() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let r = t.ok(
        "review.signal.list",
        json!({"org": org, "section": "probe"}),
    );
    assert_eq!(r["section"], "probe");
    let codes: Vec<&str> = r["signals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["probe.three", "probe.due_group"]);
    let three = &r["signals"][0];
    assert_eq!(
        (three["count"].as_u64(), three["severity"].as_str()),
        (Some(3), Some("WARNING"))
    );
    assert_eq!(three["amount"], "1000.00");
    assert_eq!(three["task"], "Розібрати пробні записи");
    assert_eq!(
        three["target"],
        json!({"kind": "PROCESSOR", "code": SCREEN})
    );
    assert!(three["link"].as_str().unwrap().starts_with("/#/open?t="));
    let failed: Vec<&str> = r["failed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["code"].as_str().unwrap())
        .collect();
    assert_eq!(failed, ["probe.fails", "probe.panics"]);
    let reason = r["failed"][0]["reason"].as_str().unwrap();
    assert!(reason.contains("Не вдалося порахувати"), "{reason}");
    assert!(!reason.contains("пробна помилка"), "{reason}");
    // Only the light ones; only the named ones.
    let light = t.ok(
        "review.signal.list",
        json!({"org": org, "section": "probe", "cost": "LIGHT"}),
    );
    assert!(
        !light["failed"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["code"] == "probe.fails")
    );
    let one = t.ok(
        "review.signal.list",
        json!({"org": org, "section": "probe", "signals": ["probe.three"]}),
    );
    assert_eq!(one["signals"].as_array().unwrap().len(), 1);
    assert_eq!(one["failed"], json!([]));
    // The same input gives the same response, except for the timestamps.
    let strip = |mut v: Value| {
        for s in v["signals"].as_array_mut().unwrap() {
            s.as_object_mut().unwrap().remove("checkedAt");
        }
        v
    };
    let again = t.ok(
        "review.signal.list",
        json!({"org": org, "section": "probe"}),
    );
    assert_eq!(strip(r), strip(again));
}

/// Without `section`, one call counts the signals of every section (the list «Що зробити» of the
/// desktop): each signal once, however many sections show it, and the drafts of all of them
/// together, leading to the whole journal.
#[test]
fn without_a_section_the_signals_of_every_section_are_counted_once() {
    fn twice(m: &mut ModuleBuilder<'_>) {
        section(m);
        m.deadlines(Due);
        m.deadline_signal(
            DeadlineSignal::new(
                "probe.due_group",
                "Строки проби",
                "Звіти проби, строк яких минув або настане в горизонті панелі",
                "probe.due",
                engine::platform::api::target::Target::Dashboard,
            )
            .task("Подати звіти проби")
            .place(SectionRef::own("probe"), 50)
            .place(Section::Sales, 95),
        );
        m.signals(Three);
    }
    let mut t = TestApp::builder().module(Probe(twice)).build();
    let org = t.org("ТОВ «Тест»");
    let doc =
        |t: &TestApp, kind: &str, data: Value| t.doc_json(kind, org, "2026-03-03", json!({}), data);
    let manual = doc(
        &t,
        "manual_operation",
        json!({"entries": [{"dr": "92", "cr": "401", "amount": "10"}]}),
    );
    t.save_doc(manual, false);
    let opening = doc(
        &t,
        "opening_balance",
        json!({"accounts": [{"account": "401", "cr": "10"}]}),
    );
    t.save_doc(opening, false);
    let r = t.ok(
        "review.signal.list",
        json!({"org": org, "period": "2026-03"}),
    );
    assert!(r.get("section").is_none(), "{r}");
    let count = |code: &str| {
        r["signals"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["code"] == code)
            .count()
    };
    assert_eq!(count("probe.three"), 1, "{r}");
    assert_eq!(count("probe.due_group"), 1, "{r}");
    assert_eq!(count("engine.unposted_documents"), 1, "{r}");
    let drafts = r["signals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["code"] == "engine.unposted_documents")
        .unwrap();
    assert_eq!(drafts["count"], 2);
    assert_eq!(drafts["task"], "Провести документи");
    assert_eq!(
        drafts["target"],
        json!({"kind": "DOCUMENT_JOURNAL", "status": "DRAFT", "from": "2026-03-01",
               "to": "2026-03-31", "postable": true, "includeDeleted": false})
    );
    // The filters are the same as for one section.
    let named = t.ok(
        "review.signal.list",
        json!({"org": org, "signals": ["probe.three"]}),
    );
    assert_eq!(named["signals"].as_array().unwrap().len(), 1);
    let e = t.err(
        "review.signal.list",
        json!({"org": org, "signals": ["probe.none"]}),
    );
    assert_eq!(e.code, 1001, "{}", e.message);
}

#[test]
fn a_group_of_deadlines_counts_the_lines_of_the_panel() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let panel = t.ok("review.attention.list", json!({"org": org}));
    let lines: Vec<&Value> = panel["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["deadline"]["source"] == "probe.due")
        .collect();
    let nearest = lines
        .iter()
        .map(|i| i["deadline"]["due"].as_str().unwrap())
        .min()
        .unwrap();
    let r = t.ok(
        "review.signal.list",
        json!({"org": org, "section": "probe", "signals": ["probe.due_group"]}),
    );
    let g = &r["signals"][0];
    assert_eq!(g["count"].as_u64(), Some(lines.len() as u64));
    assert_eq!(g["date"], nearest);
    assert_eq!(g["overdue"], 1);
    assert_eq!(g["severity"], "ERROR");
    assert_eq!(g["amount"], "150.00");
    let text = g["text"].as_str().unwrap();
    assert!(
        text.starts_with("Прострочено — 1, найдавніший строк — "),
        "{text}"
    );
    assert!(text.ends_with("на суму 150,00 грн"), "{text}");
}

#[test]
fn every_error_of_the_fields_at_once_then_the_organization() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let e = t.err(
        "review.signal.list",
        json!({"org": org, "section": "nowhere", "signals": ["probe.none"]}),
    );
    assert_eq!(e.code, 1001, "{}", e.message);
    let fields = e.data.to_string();
    for f in ["\"section\"", "signals[0]"] {
        assert!(fields.contains(f), "{f}: {fields}");
    }
    assert!(fields.contains("Розділу «nowhere» немає"), "{fields}");
    let e = t.err(
        "review.signal.list",
        json!({"org": org, "section": "probe", "cost": "SOME", "period": "2026-13"}),
    );
    assert_eq!(e.code, 1001);
    for f in ["\"cost\"", "\"period\""] {
        assert!(e.data.to_string().contains(f), "{f}: {}", e.data);
    }
    // A signal of another section is rejected.
    let e = t.err(
        "review.signal.list",
        json!({"org": org, "section": "sales", "signals": ["probe.three"]}),
    );
    assert_eq!(e.code, 1001);
    assert!(
        e.data.to_string().contains("не належить розділу"),
        "{}",
        e.data
    );
    let e = t.err(
        "review.signal.list",
        json!({"org": "00000000-0000-7000-8000-000000000099", "section": "probe"}),
    );
    assert_eq!(e.code, 1004, "{}", e.message);
}

#[test]
fn the_unposted_documents_of_the_period_are_counted_by_type() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Тест»");
    let draft = |t: &mut TestApp, date: &str| {
        let doc = t.doc_json(
            "manual_operation",
            org,
            date,
            json!({}),
            json!({"entries": [{"dr": "92", "cr": "401", "amount": "10"}]}),
        );
        t.save_doc(doc, false)["id"].as_str().unwrap().to_string()
    };
    draft(&mut t, "2026-03-03");
    draft(&mut t, "2026-03-04");
    let marked = draft(&mut t, "2026-03-05");
    t.ok("doc.markDeleted", json!({"id": marked, "mark": true}));
    draft(&mut t, "2026-02-27");
    t.manual(org, "2026-03-06", &[("92", "401", "10")]);
    let r = t.ok(
        "review.signal.list",
        json!({"org": org, "section": "main", "period": "2026-03"}),
    );
    let s = &r["signals"][0];
    assert_eq!(s["code"], "engine.unposted_documents");
    assert_eq!(s["count"], 2);
    assert_eq!(s["severity"], "INFO");
    assert_eq!(s["text"], "Ручні операції — 2");
    assert_eq!(
        s["target"],
        json!({"kind": "DOCUMENT_JOURNAL", "type": "manual_operation", "status": "DRAFT",
               "from": "2026-03-01", "to": "2026-03-31", "includeDeleted": false})
    );
    // The target the client opens is a target of the API.
    let resolved = t.ok("ui.target.resolve", json!({"targets": [s["target"]]}));
    assert_eq!(resolved["items"][0]["available"], true, "{resolved}");
    assert_eq!(
        resolved["items"][0]["label"],
        "Журнал: Ручні операції, непроведені, без позначки на вилучення, 01.03.2026–31.03.2026"
    );
}

/// The errors of `build` of a module `f` (its section and screen registered first).
fn build_error(f: fn(&mut ModuleBuilder<'_>)) -> String {
    TestApp::builder()
        .module(Other)
        .module(Probe(f))
        .build_error()
}

#[test]
fn build_catches_every_broken_action() {
    let err = build_error(|m| {
        section(m);
        // A section that does not exist, and a section of the core named as the module's own.
        m.menu(Menu::action(Action::processor(
            SCREEN,
            SectionRef::own("nowhere"),
            10,
        )));
        m.menu(Menu::action(Action::processor(
            SCREEN,
            SectionRef::own("sales"),
            10,
        )));
        // Actions on an object of the core, of another module, or not in the build.
        m.menu(Menu::action(Action::create::<
            engine::core_docs::ManualOperation,
        >(Section::Main, 90)));
        m.menu(Menu::action(Action::processor(
            "other.screen",
            Section::Sales,
            91,
        )));
        m.menu(Menu::action(Action::report(
            "probe.none",
            Section::Sales,
            92,
        )));
        m.menu(Menu::action(Action::processor(SCREEN, Section::Sales, 91)));
        // Twice in a section; one place twice.
        m.menu(Menu::action(Action::processor(
            SCREEN,
            SectionRef::own("probe"),
            1,
        )));
        m.menu(Menu::action(Action::processor(
            SCREEN,
            SectionRef::own("probe"),
            2,
        )));
        // `preset` of a processor
        m.menu(Menu::action(
            Action::processor(SCREEN, Section::Cash, 93).preset("operation", "X"),
        ));
    });
    for text in [
        "D05 [probe] дія «Створити» (обробка «probe.screen») у розділі «nowhere»: розділу «nowhere» немає в меню",
        "D06 [probe] дія «Створити» (обробка «probe.screen») у розділі «sales»: розділ «sales» — не розділ модуля «probe»",
        "D05 [probe] дія «Створити» (новий документ «manual_operation») у розділі «main»: об'єкт ядра",
        "D06 [probe] дія «Створити» (обробка «other.screen») у розділі «sales»: об'єкт модуля «other»",
        "D05 [probe] дія «Створити» (звіт «probe.none») у розділі «sales»: такого об'єкта в застосунку немає",
        "D02 [probe] дія «Створити» (обробка «probe.screen») у розділі «probe»: дію над тим самим об'єктом оголошено в розділі двічі",
        "D12 [probe] дія «Створити» (обробка «probe.screen») у розділі «sales»: місце 91 у розділі вже має дія модуля «probe»",
        "D05 [probe] дія «Створити» (обробка «probe.screen») у розділі «cash»: значення шапки (preset) — лише для нового документа",
    ] {
        assert!(err.contains(text), "{text}\n{err}");
    }
}

#[test]
fn build_checks_the_preset_and_the_count_of_the_actions() {
    let err = build_error(|m| {
        section(m);
        // The core declares its own actions, so this test module names a core type to reach the
        // check of `preset` (D05 of the object is reported on a separate line).
        m.menu(Menu::action(
            Action::create::<engine::core_docs::ManualOperation>(Section::Purchases, 90)
                .preset("nofield", "X"),
        ));
        for order in 1..=6 {
            m.menu(Menu::action(Action::processor(
                SCREEN,
                Section::Inventory,
                order,
            )));
        }
    });
    assert!(
        err.contains("у шапці документа немає поля «nofield»"),
        "{err}"
    );
    assert!(
        err.contains("D16 [probe] розділ «inventory»: модуль оголошує понад 5 дій «Створити»"),
        "{err}"
    );
}

/// A test signal declared by `meta`.
struct Declared(fn() -> SignalMeta);

impl SignalSource for Declared {
    fn meta(&self) -> SignalMeta {
        (self.0)()
    }
    fn count(&self, _: &ReviewCtx<'_>, _: &SignalScope) -> Result<SignalValue> {
        Err(Error::internal("не рахується"))
    }
}

const NO_SUBJECTS: &[Perm] = &[];
const UNKNOWN: &[Perm] = &[Perm::processor("probe.nothing", ProcAction::View)];

#[test]
fn build_catches_every_broken_signal() {
    let err = build_error(|m| {
        section(m);
        m.signals(Declared(|| {
            SignalMeta::new("probe.same", "Однаково", "Однаково", NO_SUBJECTS)
        }));
        m.signals(Declared(|| {
            SignalMeta::new("probe.same", "Ще раз", "Що рахує", SUBJECTS)
                .task("Ще раз")
                .place(SectionRef::own("probe"), 10)
        }));
        m.signals(Declared(|| {
            SignalMeta::new("alien.code", "Чужий", "Що рахує", UNKNOWN)
                .place(Section::Sales, 20)
                .place(SectionRef::own("sales"), 30)
        }));
        m.deadline_signal(
            DeadlineSignal::new(
                "probe.group",
                "Група",
                "Строки",
                "other.none",
                engine::platform::api::target::Target::Dashboard,
            )
            .place(SectionRef::own("probe"), 50),
        );
    });
    for text in [
        "D16 [probe] сигнал «probe.same»: пояснення повторює назву",
        "D16 [probe] сигнал «probe.same»: не сказано, що зробити (task)",
        "D16 [probe] сигнал «probe.same»: справа повторює назву",
        "D16 [probe] сигнал «probe.same»: не названо, хто його бачить (subjects)",
        "D16 [probe] сигнал «probe.same»: не названо жодного розділу (place)",
        "D02 [probe] сигнал «probe.same»: код оголошено двічі",
        "D03 [probe] сигнал «alien.code»: код поза простором модуля",
        "D05 [probe] сигнал «alien.code»: права «processor:probe.nothing:VIEW» немає в каталозі прав",
        "D06 [probe] сигнал «alien.code»: розділ «sales» — не розділ модуля «probe»",
        "D12 [probe] сигнал «probe.same»: місце 10 у розділі «probe» вже має сигнал «engine.unposted_documents»",
        "D05 [probe] сигнал «probe.group»: джерела строків «other.none» немає",
    ] {
        assert!(err.contains(text), "{text}\n{err}");
    }
}

#[test]
fn a_group_of_deadlines_is_of_the_owner_of_the_source() {
    struct Owner;
    impl Module for Owner {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("owner", "owner")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            m.deadlines(Due2);
        }
    }
    struct Due2;
    impl DeadlineSource for Due2 {
        fn meta(&self) -> DeadlineMeta {
            DeadlineMeta::new("owner.due", "Строки власника", SUBJECTS)
        }
        fn list(
            &self,
            _: &ReviewCtx<'_>,
            _: &Id,
            _: Date,
            _: Date,
            _: &mut Vec<Deadline>,
        ) -> Result<()> {
            Ok(())
        }
    }
    let err = TestApp::builder()
        .module(Owner)
        .module(Probe(|m| {
            section(m);
            m.deadline_signal(
                DeadlineSignal::new(
                    "probe.group",
                    "Група",
                    "Строки власника в розділі проби",
                    "owner.due",
                    engine::platform::api::target::Target::Dashboard,
                )
                .place(SectionRef::own("probe"), 50),
            );
        }))
        .build_error();
    assert!(
        err.contains(
            "D06 [probe] сигнал «probe.group»: джерело строків «owner.due» — модуля «owner»"
        ),
        "{err}"
    );
}
