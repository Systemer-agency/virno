//! `register_form`, the journal of submissions and the `regforms.*` methods through the
//! JSON-RPC dispatcher, on a test application with a module that registers two forms.

use base64::Engine as _;
use engine::Module;
use engine::testing::{TestApp, date};
use pretty_assertions::assert_eq;
use regforms::forms::{
    Dec0, Dec2, Int, J0200126, J0200126Code, J0200526, J0200526Code, J1201016, J1201016Code,
    J1201016Required, Number,
};
use regforms::{Check, FieldSpec, FieldType, Filled, FormData, FormPackage, RegformsModule};
use rust_decimal_macros::dec;
use serde_json::{Value, json};

fn sample(rel: &str) -> Vec<u8> {
    std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("xsd")
            .join(rel),
    )
    .unwrap()
}

fn sample_text(rel: &str) -> String {
    regforms::xml::decode(&sample(rel)).unwrap().0
}

/// A module with the VAT return (+ Д1) and the tax invoice, filled with the values of the
/// examples 3 and the tax invoice № 15.
struct TestForms;

impl Module for TestForms {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("testforms", "Тестові форми")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.contribute::<regforms::RegForms>(regforms::registry::form(
            FormPackage::new("J0200126")
                .norm("наказ МФУ від 28.01.2016 № 21 у ред. наказу від 09.08.2024 № 400")
                .periods(&[regforms::InYear::Month])
                .annex("J0200526")
                .field(FieldSpec::of(
                    J0200126::R11GB,
                    "1.1",
                    "ПДВ за основною ставкою",
                ))
                .field(FieldSpec::of(J0200126::R180GB, "18", "Сума ПДВ до сплати"))
                .check(Check::new(
                    "R180GB = max(0, R90GB - R170GB)",
                    "Рядок 18 = рядок 9 − рядок 17",
                )),
            |_ctx, req| {
                let p = &req.params;
                let mut f = J0200126::new();
                f.R11GA = Some(Dec0::from(100123));
                f.R11GB = Some(Dec0::from(20025));
                f.R71GA = Some(Dec0::from(-240));
                f.R71GB = Some(Dec0::from(-48));
                f.R90GB = Some(Dec0::from(19977));
                f.R101GA = Some(Dec0::from(60000));
                f.R101GB = Some(Dec0::from(12000));
                f.R111GA = Some(Dec0::from(10000));
                f.R111GB = Some(Dec0::from(2000));
                f.R160GB = Some(Dec0::from(1500));
                f.R161GB = Some(Dec0::from(1500));
                f.R170GB = Some(Dec0::from(15500));
                f.R180GB = Some(Dec0::from(
                    p.get("r180gb").and_then(Value::as_i64).unwrap_or(4477),
                ));
                f.HD1 = true;
                let mut d = f.into_data(J0200126Code::J0200126);
                // A value with kopecks that the structure cannot hold (`Dec0`), put by tag: the
                // serializer still reports it (the run-time line of defence stays).
                if let Some(v) = p.get("r11gb").and_then(Value::as_str) {
                    d.set(
                        J0200126::R11GB.name(),
                        v.parse::<rust_decimal::Decimal>().unwrap(),
                    );
                }
                let mut d1 = J0200526::new();
                let rows = [
                    ("111111111111", 10, dec!(45000.30), dec!(9000.06)),
                    ("222222222222", 9, dec!(15000.10), dec!(3000.02)),
                ];
                for (i, (ipn, m, base, vat)) in rows.into_iter().enumerate() {
                    let r = i as u32 + 1;
                    let (base, vat) = (Dec2::exact(base).unwrap(), Dec2::exact(vat).unwrap());
                    d1.T21RXXXXG2.set(r, Int::code(ipn));
                    d1.T21RXXXXG31.set(r, m);
                    d1.T21RXXXXG32.set(r, 2026);
                    d1.T21RXXXXG6.set(r, base);
                    d1.T21RXXXXG7.set(r, vat);
                    d1.T21RXXXXG10.set(r, vat);
                }
                d1.R021G6 = Some(Dec0::from(60000));
                d1.R021G7 = Some(Dec0::from(12000));
                d1.R021G10 = Some(Dec0::from(12000));
                let d1 = d1.into_data(J0200526Code::J0200526);
                Ok(Filled::new(d).annex(d1))
            },
        ));
        m.contribute::<regforms::RegForms>(regforms::registry::form(
            FormPackage::new("J1201016")
                .periods(&[regforms::InYear::Month])
                .per_document("vat.tax_invoice")
                .table(regforms::TableSpec::new("Б", "Розділ Б").column(
                    FieldSpec::column(J1201016::RXXXXG6.name(), "7", "Ціна").ty(
                        FieldType::Decimal {
                            min_scale: 2,
                            max_scale: 12,
                        },
                    ),
                )),
            |_ctx, req| {
                let n = req.params.get("hnum").and_then(Value::as_u64).unwrap_or(15) as u32;
                let mut f = J1201016::new(J1201016Required {
                    HNUM: Int::from(n),
                    HNAMESEL: req.taxpayer.name.clone(),
                    HNAMEBUY: "ТОВ \"ПОКУПЕЦЬ ПЛЮС\"".into(),
                    HKSEL: Int::code(req.taxpayer.ipn.as_str()),
                    HKBUY: "987654321098".into(),
                });
                f.HFILL = Some(date("2026-10-15"));
                f.R04G11 = Dec2::exact(dec!(600.00));
                f.R03G11 = Dec2::exact(dec!(100.00));
                f.R03G7 = Dec2::exact(dec!(100.00));
                f.R01G7 = Dec2::exact(dec!(500.00));
                f.RXXXXG3S.set(1, "Послуги з доставки товару");
                f.RXXXXG33.set(1, "49.41.1");
                f.RXXXXG4S.set(1, "послуга");
                f.RXXXXG5.set(1, Number::from(1i64));
                f.RXXXXG6.set(1, Number::from(dec!(500)));
                f.RXXXXG008.set(1, Int::code("20"));
                f.RXXXXG010.set(1, Dec2::exact(dec!(500.00)).unwrap());
                f.RXXXXG11_10.set(1, Number::from(dec!(100.00)));
                let d = f.into_data(J1201016Code::J1201016).with_doc_count(n);
                Ok(Filled::new(d))
            },
        ));
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .platform(RegformsModule)
        .module(TestForms)
        .today(date("2026-11-10"))
        .build()
}

/// The organization of the examples (fictional details from engine/crates/regforms/xsd).
fn org(t: &mut TestApp) -> String {
    let office = t.by_code("tax_office", "2650");
    t.catalog(
        "organization",
        "ТОВ «Приклад Трейд»",
        json!({
            "kind": "LEGAL",
            "fullName": "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ \"ПРИКЛАД ТРЕЙД\"",
            "edrpou": "12345678", "ipn": "123456789012", "vatPayer": true,
            "address": "м. Київ, вул. Прикладна, буд. 1", "zip": "01001",
            "taxOffice": office,
            "directorName": "Іван ПЕТРЕНКО", "directorRnokpp": "1234567890",
            "accountantName": "Олена ШЕВЧУК", "accountantRnokpp": "2345678901",
        }),
    )
    .to_string()
}

fn vat(org: &str) -> Value {
    json!({"org": org, "form": "J0200126", "period": "2026-10"})
}

fn with(mut v: Value, extra: Value) -> Value {
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn software(xml: &str) -> String {
    let v = env!("CARGO_PKG_VERSION");
    xml.replace(&format!("chekchek {v}"), "chekchek (sample)")
}

fn fields(err: &engine::testing::RpcError) -> Vec<String> {
    err.data["messages"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|m| m["field"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn forms_lists_the_registered_forms() {
    let mut t = app();
    let forms = t.ok("regforms.form.list", json!({}));
    let codes: Vec<&str> = forms
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["J0200126", "J1201016"]);
    let vat = &forms[0];
    assert_eq!(vat["module"], "testforms");
    // The client's filter shows the module's name, never its code.
    assert_eq!(vat["moduleLabel"], "Тестові форми");
    assert_eq!(vat["periodKinds"], json!(["MONTH"]));
    // The VAT return has no HZU: a clarifying one is the separate form J0217026.
    assert_eq!(vat["states"], json!(["ORIGINAL", "NEW"]));
    assert_eq!(vat["annexes"][0]["code"], "J0200526");
    assert_eq!(forms[1]["perDocument"], "vat.tax_invoice");
    assert_eq!(forms[1]["states"], json!(["ORIGINAL"]));
}

#[test]
fn build_gives_the_files_of_the_sample_without_saving() {
    let mut t = app();
    let org = org(&mut t);
    let b = t.ok("regforms.preview", vat(&org));
    assert_eq!(b["ok"], true, "{b:#}");
    assert_eq!(
        b["files"][0]["fileName"],
        "26500012345678J0200126100000000111020262650.xml"
    );
    assert_eq!(
        b["files"][1]["fileName"],
        "26500012345678J0200526100000000111020262650.xml"
    );
    assert_eq!(
        software(b["files"][0]["xml"].as_str().unwrap()),
        sample_text("J0200126/sample.xml")
    );
    assert_eq!(
        software(b["files"][1]["xml"].as_str().unwrap()),
        sample_text("J0200126/sample-J0200526.xml")
    );
    assert_eq!(b["files"][1]["role"], "ANNEX");
    assert_eq!(t.ok("regforms.submission.list", json!({})), json!([]));
}

#[test]
fn export_writes_the_journal_and_download_returns_the_same_bytes() {
    let mut t = app();
    let org = org(&mut t);
    let e = t.ok("regforms.export", vat(&org));
    assert_eq!(e["contentType"], "application/zip");
    assert_eq!(
        e["fileName"],
        "26500012345678J0200126100000000111020262650.zip"
    );
    let zip = base64::engine::general_purpose::STANDARD
        .decode(e["base64"].as_str().unwrap())
        .unwrap();
    let files = regforms::zip::read(&zip).unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(
        files[0].0,
        "26500012345678J0200126100000000111020262650.xml"
    );
    let (decl, _, _) = encoding_rs::WINDOWS_1251.decode(&files[0].1);
    assert_eq!(software(&decl), sample_text("J0200126/sample.xml"));
    let list = t.ok("regforms.submission.list", json!({"org": org}));
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert_eq!(list[0]["status"], "EXPORTED");
    let main = t.ok(
        "regforms.submission.list",
        json!({"org": org, "mainOnly": true}),
    );
    assert_eq!(main.as_array().unwrap().len(), 1);
    assert_eq!(main[0]["form"], "J0200126");
    assert_eq!(main[0]["periodLabel"], "жовтень 2026");
    let id = main[0]["id"].as_str().unwrap().to_string();
    let d = t.ok("regforms.submission.download", json!({"id": id}));
    assert_eq!(d["base64"], e["base64"], "the same bytes as exported");
    // Another file of the package downloads the package as well.
    let annex_id = list
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["form"] == "J0200526")
        .unwrap()["id"]
        .clone();
    assert_eq!(
        t.ok("regforms.submission.download", json!({"id": annex_id}))["base64"],
        e["base64"]
    );
}

#[test]
fn numbering_follows_the_journal() {
    let mut t = app();
    let org = org(&mut t);
    t.ok("regforms.export", vat(&org));
    // A second «звітний» for the same period is rejected (п. 50.1 ПКУ).
    let err = t.err("regforms.export", vat(&org));
    assert_eq!(err.code, 1006, "{err:?}");
    assert!(err.message.contains("звітний новий"), "{}", err.message);
    // The preview shows the same problem as a warning: the file itself has no error, and the export
    // rejects it because of the state.
    let b = t.ok("regforms.preview", vat(&org));
    assert_eq!(b["ok"], true);
    assert!(
        b["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["severity"] == "WARNING"
                && i["message"].as_str().unwrap().contains("звітний новий")),
        "{b}"
    );
    // «звітний новий»: C_DOC_STAN 2, C_DOC_TYPE 1
    let n = t.ok("regforms.export", with(vat(&org), json!({"state": "NEW"})));
    assert_eq!(
        n["fileName"],
        "26500012345678J0200126201000000111020262650.zip"
    );
    assert_eq!(n["submissions"][0]["cDocType"], 1);
    let n2 = t.ok("regforms.export", with(vat(&org), json!({"state": "NEW"})));
    assert_eq!(n2["submissions"][0]["cDocType"], 2);
    // A clarifying VAT return is a separate form.
    let err = t.err(
        "regforms.export",
        with(vat(&org), json!({"state": "CLARIFYING"})),
    );
    assert_eq!(err.code, 1001);
    assert!(err.message.contains("J0217026"), "{}", err.message);
}

#[test]
fn a_rejected_submission_is_filed_again_with_the_same_numbers() {
    let mut t = app();
    let org = org(&mut t);
    let e = t.ok("regforms.export", vat(&org));
    let id = e["packageId"].as_str().unwrap().to_string();
    let r = t.ok(
        "regforms.submission.setStatus",
        json!({"id": id, "status": "REJECTED", "note": "Квитанція № 2: помилка"}),
    );
    assert_eq!(r[0]["status"], "REJECTED");
    assert_eq!(r[0]["statusNote"], "Квитанція № 2: помилка");
    // «новий» needs a filed original, and there is none now
    let err = t.err("regforms.export", with(vat(&org), json!({"state": "NEW"})));
    assert_eq!(err.code, 1006);
    let again = t.ok("regforms.export", vat(&org));
    assert_eq!(again["fileName"], e["fileName"]);
    // The status of a final submission does not change.
    let err = t.err(
        "regforms.submission.setStatus",
        json!({"id": id, "status": "ACCEPTED"}),
    );
    assert_eq!(err.code, 1006);
    let acc = t.ok(
        "regforms.submission.setStatus",
        json!({"id": again["packageId"], "status": "ACCEPTED"}),
    );
    assert_eq!(acc[0]["statusLabel"], "прийнято ДПС");
    let only = t.ok(
        "regforms.submission.list",
        json!({"status": "ACCEPTED", "mainOnly": true}),
    );
    assert_eq!(only.as_array().unwrap().len(), 1);
}

#[test]
fn data_and_control_errors_block_the_export() {
    let mut t = app();
    let org = org(&mut t);
    let err = t.err(
        "regforms.export",
        with(
            vat(&org),
            json!({"params": {"r11gb": "20024.69", "r180gb": 4478}}),
        ),
    );
    assert_eq!(err.code, 1001);
    let f = fields(&err);
    assert!(f.contains(&"J0200126.R11GB".to_string()), "{err:?}");
    assert!(f.contains(&"J0200126.R180GB".to_string()), "{err:?}");
    assert!(err.message.contains("рядок 1.1"), "{}", err.message);
    assert_eq!(
        t.ok("regforms.submission.list", json!({})),
        json!([]),
        "nothing saved"
    );
}

#[test]
fn request_errors_are_reported_per_field() {
    let mut t = app();
    let err = t.err("regforms.preview", json!({"form": "Z12", "state": "draft"}));
    assert_eq!(err.code, 1001);
    let f = fields(&err);
    for want in ["org", "form", "period", "state"] {
        assert!(f.contains(&want.to_string()), "{want}: {err:?}");
    }
    let org = org(&mut t);
    let err = t.err(
        "regforms.preview",
        json!({"org": org, "form": "J0200126", "period": "2026-13"}),
    );
    assert_eq!(fields(&err), ["period"]);
    let err = t.err(
        "regforms.preview",
        json!({"org": org, "form": "J0200126", "period": "2026-Q3"}),
    );
    assert_eq!(fields(&err), ["period"]);
    assert!(err.message.contains("місяць"), "{}", err.message);
    let err = t.err(
        "regforms.preview",
        json!({"org": org, "form": "J0100130", "period": "2026"}),
    );
    assert_eq!(err.code, 1004);
    assert!(
        err.message.contains("J0200126, J1201016"),
        "{}",
        err.message
    );
    // A per-document form needs its document.
    let err = t.err(
        "regforms.preview",
        json!({"org": org, "form": "J1201016", "period": "2026-10"}),
    );
    assert_eq!(fields(&err), ["document"]);
}

#[test]
fn organization_without_tax_office_cannot_report() {
    let mut t = app();
    let org = t.org("ТОВ «Без ДПІ»");
    let err = t.err(
        "regforms.preview",
        json!({"org": org, "form": "J0200126", "period": "2026-10"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(fields(&err), ["organization.taxOffice"]);
    assert!(
        err.message.contains("податкову інспекцію"),
        "{}",
        err.message
    );
}

#[test]
fn per_document_form_uses_the_document_number() {
    let mut t = app();
    let org = org(&mut t);
    let doc = engine::kernel::Id::new().to_string();
    let p = json!({"org": org, "form": "J1201016", "period": "2026-10", "document": doc, "params": {"hnum": 21}});
    let e = t.ok("regforms.export", p.clone());
    assert_eq!(e["contentType"], "application/xml");
    assert_eq!(
        e["fileName"],
        "26500012345678J1201016100000002111020262650.xml"
    );
    let by_doc = t.ok("regforms.submission.list", json!({"document": doc}));
    assert_eq!(by_doc.as_array().unwrap().len(), 1);
    // Another invoice of the month has its own number and its own key.
    let other = with(
        p.clone(),
        json!({"document": engine::kernel::Id::new().to_string(), "params": {"hnum": 22}}),
    );
    assert_eq!(
        t.ok("regforms.export", other)["fileName"],
        "26500012345678J1201016100000002211020262650.xml"
    );
    // The same invoice again is rejected: a correction is an adjustment, not a new invoice.
    let err = t.err("regforms.export", p);
    assert_eq!(err.code, 1006);
}

#[test]
fn values_method_previews_the_values_of_a_form() {
    let mut t = app();
    let org = org(&mut t);
    let v = t.ok(
        "regforms.values.get",
        json!({"form": "j0200126", "org": org, "period": "2026-10"}),
    );
    assert_eq!(v["form"], "J0200126");
    assert_eq!(v["main"]["values"]["R180GB"], "4477");
    assert_eq!(
        v["main"]["values"]["HSTI"],
        "ГОЛОВНЕ УПРАВЛІННЯ ДПС У М.КИЄВІ, ЦЕНТРАЛЬНА ДЕРЖАВНА ПОДАТКОВА ІНСПЕКЦІЯ"
    );
    assert_eq!(v["main"]["values"]["HZ"], true);
    assert_eq!(v["annexes"][0]["code"], "J0200526");
    let err = t.err("regforms.values.get", json!({"period": "x"}));
    assert_eq!(err.code, 1001);
    assert_eq!(fields(&err), ["form", "org"], "every missing field at once");
    // A form the application does not register.
    let err = t.err(
        "regforms.values.get",
        json!({"form": "J0999999", "org": org, "period": "2026-10"}),
    );
    assert_eq!(err.code, 1004);
    assert!(err.message.contains("J0200126"), "{}", err.message);
    // One method for every form: no `regforms.fill.<CODE>`.
    let methods: Vec<String> = t.app.rpc_methods().map(|m| m.name().to_string()).collect();
    assert!(
        methods.iter().all(|m| !m.starts_with("regforms.fill.")),
        "{methods:?}"
    );
}

/// A form registered twice fails the build, like any code registered twice (D02 of the forms'
/// extension point).
#[test]
fn a_form_registered_twice_fails_the_build() {
    struct Twice;
    impl Module for Twice {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("twice", "Двічі")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            for _ in 0..2 {
                m.contribute::<regforms::RegForms>(regforms::registry::form(
                    FormPackage::new("J0200126"),
                    |_ctx, _req| Ok(Filled::new(FormData::new("J0200126"))),
                ));
            }
        }
    }
    let Err(err) = engine::App::builder()
        .platform(RegformsModule)
        .module(Twice)
        .build()
    else {
        panic!("a form registered twice must fail the build");
    };
    let err = err.to_string();
    assert!(
        err.contains("D02 [twice] форму «J0200126» оголошено двічі: модулями «twice» і «twice»"),
        "{err}"
    );
}

/// A package with a problem (an annex without an XSD) fails the build with the finding D10 of the
/// module, instead of a line of the log.
#[test]
fn a_form_with_a_problem_of_its_package_fails_the_build() {
    struct Broken;
    impl Module for Broken {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("broken", "broken")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
            m.contribute::<regforms::RegForms>(regforms::registry::form(
                FormPackage::new("J0200126").annex("J9999999"),
                |_ctx, _req| Ok(Filled::new(FormData::new("J0200126"))),
            ));
        }
    }
    let Err(err) = engine::App::builder()
        .platform(RegformsModule)
        .module(Broken)
        .build()
    else {
        panic!("a form with a problem must fail the build");
    };
    let err = err.to_string();
    assert!(
        err.contains("D10 [broken] форма «J0200126»: додаток J9999999: немає XSD"),
        "{err}"
    );
}

#[test]
fn validate_checks_any_file() {
    let mut t = app();
    let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let ok = t.ok(
        "regforms.validate",
        json!({"base64": b64(&sample("J0200126/sample.xml")), "fileName": "26500012345678J0200126100000000111020262650.xml"}),
    );
    assert_eq!(ok["valid"], true, "{ok:#}");
    assert_eq!(ok["form"], "J0200126");
    // Kopecks in a whole-hryvnia line: the XSD violation names the field.
    let text = sample_text("J0200126/sample.xml")
        .replace("<R11GB>20025</R11GB>", "<R11GB>20024.69</R11GB>");
    let bad = t.ok("regforms.validate", json!({"xml": text}));
    assert_eq!(bad["valid"], false);
    assert_eq!(bad["violations"][0]["field"], "R11GB");
    // The name does not match the head (another period).
    let wrong = t.ok(
        "regforms.validate",
        json!({"base64": b64(&sample("J0200126/sample.xml")), "fileName": "26500012345678J0200126100000000110920262650.xml"}),
    );
    assert_eq!(wrong["valid"], false);
    assert_eq!(wrong["format"][0]["code"], "fileName");
    // UTF-8 with indentation: XSD-valid, but not the format of наказ № 729
    let pretty = sample_text("J0500111/sample.xml")
        .replace("encoding=\"windows-1251\"", "encoding=\"UTF-8\"")
        .replace("<DECLARHEAD>", "\n  <DECLARHEAD>");
    let f = t.ok(
        "regforms.validate",
        json!({"base64": b64(pretty.as_bytes())}),
    );
    assert_eq!(f["valid"], false);
    let codes: Vec<&str> = f["format"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["encoding", "whitespace"]);
    assert_eq!(f["violations"], json!([]));
    let err = t.err("regforms.validate", json!({}));
    assert_eq!(err.code, 1001);
}

#[test]
fn unknown_submission_is_not_found() {
    let mut t = app();
    let id = engine::kernel::Id::new().to_string();
    assert_eq!(
        t.err("regforms.submission.download", json!({"id": id}))
            .code,
        1004
    );
    assert_eq!(
        t.err(
            "regforms.submission.setStatus",
            json!({"id": id, "status": "ACCEPTED"})
        )
        .code,
        1004
    );
    let err = t.err(
        "regforms.submission.setStatus",
        json!({"id": id, "status": "EXPORTED"}),
    );
    assert_eq!(fields(&err), ["status"]);
}

#[test]
fn journal_survives_a_reopen_of_the_database() {
    // Data persist across restarts: the journal is an ordinary table of the database file.
    let dir = std::env::var("TMPDIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir());
    let path = dir.join(format!("regforms-journal-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let build = || {
        engine::App::builder()
            .platform(engine::EngineModule)
            .platform(RegformsModule)
            .module(TestForms)
            .today(date("2026-11-10"))
            .build()
            .unwrap()
    };
    let exported = {
        let app = build();
        let mut conn = app.open(&path).unwrap();
        let tx = conn.transaction().unwrap();
        let mut ctx = engine::testing::write_ctx(&app, &tx);
        let office = ctx.catalog_by_code("tax_office", "2650").unwrap().unwrap();
        let org = ctx
            .create_catalog_item(
                "organization",
                "",
                "ТОВ «Приклад Трейд»",
                json!({"kind": "LEGAL", "edrpou": "12345678", "ipn": "123456789012", "taxOffice": office.id.to_string(),
                       "fullName": "ТОВ \"ПРИКЛАД ТРЕЙД\"", "address": "м. Київ", "directorName": "Іван ПЕТРЕНКО", "directorRnokpp": "1234567890"}),
            )
            .unwrap()
            .id;
        let p = regforms::service::BuildParams {
            org,
            form: "J0200126".into(),
            period: regforms::ReportPeriod::parse("2026-10").unwrap(),
            state: regforms::DocState::Original,
            doc_id: None,
            params: Default::default(),
        };
        let package = regforms::service::export(&mut ctx, &p, &[], None).unwrap();
        let e = regforms::service::exported(&ctx, &package).unwrap();
        drop(ctx);
        tx.commit().unwrap();
        e
    };
    let app = build();
    let conn = app.open(&path).unwrap();
    let ctx = engine::ReadCtx::new(&app, &conn);
    let d = regforms::service::download(&ctx, &exported.package_id).unwrap();
    assert_eq!(d.base64, exported.download.base64);
    drop(conn);
    let _ = std::fs::remove_file(&path);
}
