//! Tests what a form says about itself besides its values: its filing deadline and report-source,
//! its lines in `regforms.form.list`, the linked forms chosen by the fill function and the screen
//! in the sections.

use engine::Module;
use engine::testing::{TestApp, date};
use pretty_assertions::assert_eq;
use regforms::forms::{Dec0, J0200126, J0200126Code, J0200526};
use regforms::{
    FieldSpec, Filled, FormData, FormPackage, RegformsModule, ReportPeriod, TaxPeriodKind,
};
use serde_json::{Value, json};

#[test]
fn filing_deadlines_follow_article_49_18_and_move_off_days_off() {
    let t = app();
    t.read(|ctx| {
        let cal = engine::calendar::NormCalendar::builtin();
        let monthly = FormPackage::new("J0200126").periods(&[regforms::InYear::Month]);
        // п. 49.18.1: 20 calendar days after the month; 20.11.2026 is a Friday
        assert_eq!(
            monthly
                .deadline_for(ctx, &cal, &ReportPeriod::parse("2026-10").unwrap())
                .unwrap(),
            Some(date("2026-11-20"))
        );
        // 20.12.2026 is a Sunday → Monday 21.12.2026 (п. 49.20)
        assert_eq!(
            monthly
                .deadline_for(ctx, &cal, &ReportPeriod::parse("2026-11").unwrap())
                .unwrap(),
            Some(date("2026-12-21"))
        );
        let quarterly = FormPackage::new("F0103309").from_year_start(
            &[
                TaxPeriodKind::Quarter,
                TaxPeriodKind::HalfYear,
                TaxPeriodKind::Year,
            ],
            regforms::PreStart::Warn, /* a test form */
        );
        // п. 49.18.2: 40 days; FOP-1: for І квартал 2026, 10.05 is a Sunday → 11.05.2026
        assert_eq!(
            quarterly
                .deadline_for(ctx, &cal, &ReportPeriod::parse("2026-Q1").unwrap())
                .unwrap(),
            Some(date("2026-05-11"))
        );
        // half-year: 09.08.2026 is a Sunday → 10.08.2026
        assert_eq!(
            quarterly
                .deadline_for(ctx, &cal, &ReportPeriod::parse("2026-H1").unwrap())
                .unwrap(),
            Some(date("2026-08-10"))
        );
        // п. 49.18.3: 60 days after the year, 01.03.2027 (Monday)
        assert_eq!(
            quarterly
                .deadline_for(ctx, &cal, &ReportPeriod::parse("2026-Y").unwrap())
                .unwrap(),
            Some(date("2027-03-01"))
        );
        // A form with its own rule (the number of days of a quarter for a month: 31.10 + 40 =
        // 10.12.2026, a Thursday); a document-based form has no deadline.
        let own = FormPackage::new("J0200126")
            .periods(&[regforms::InYear::Month])
            .deadline(
                &[TaxPeriodKind::Month],
                regforms::Term::FilingDays(engine::calendar::FilingPeriod::Quarter),
                "",
            );
        assert_eq!(
            own.deadline_for(ctx, &cal, &ReportPeriod::parse("2026-10").unwrap())
                .unwrap(),
            Some(date("2026-12-10"))
        );
        let per_doc = FormPackage::new("J1201016")
            .periods(&[regforms::InYear::Month])
            .per_document("vat.tax_invoice");
        assert_eq!(
            per_doc
                .deadline_for(ctx, &cal, &ReportPeriod::parse("2026-10").unwrap())
                .unwrap(),
            None
        );
        let none = FormPackage::new("J0200126")
            .periods(&[regforms::InYear::Month])
            .no_deadline();
        assert_eq!(
            none.deadline_for(ctx, &cal, &ReportPeriod::parse("2026-10").unwrap())
                .unwrap(),
            None
        );
        Ok(())
    });
}

/// A VAT return with a described line and a report source, linking the two financial statement
/// forms; the fill function files only the one named in the params.
struct Forms;

impl Module for Forms {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("forms", "forms")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.contribute::<regforms::RegForms>(regforms::registry::form(
            FormPackage::new("J0200126")
                .periods(&[regforms::InYear::Month])
                .annex("J0200526")
                .linked("J0901107")
                .linked("J0901205")
                .source("closing.vat_declaration", json!({}))
                .field(
                    FieldSpec::of(J0200126::R11GB, "1.1", "ПДВ за основною ставкою")
                        .source("vat.register_out", json!({"rate": "20"})),
                )
                .field_of(
                    "J0200526",
                    FieldSpec::of(J0200526::R021G7, "2.1", "Разом ПДВ"),
                ),
            |_ctx, req| {
                let mut d = J0200126::new();
                d.R11GA = Some(Dec0::from(100));
                d.R11GB = Some(Dec0::from(20));
                d.R90GB = Some(Dec0::from(20));
                d.R180GB = Some(Dec0::from(20));
                let filled = Filled::new(d.into_data(J0200126Code::J0200126));
                Ok(match req.params.get("linked").and_then(Value::as_str) {
                    Some(code) => filled.linked(&[code]),
                    None => filled,
                })
            },
        ));
        for code in ["J0901107", "J0901205"] {
            m.contribute::<regforms::RegForms>(regforms::registry::form(
                FormPackage::new(code).from_year_start(
                    &[TaxPeriodKind::Month, TaxPeriodKind::Year],
                    regforms::PreStart::Warn, /* a test form */
                ),
                move |_ctx, _req| Ok(Filled::new(FormData::new(code))),
            ));
        }
        // The screen of the module's forms in its section.
        m.menu(engine::app::Menu::processor(regforms::screen(
            m.id(),
            "vat",
            5,
        )));
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .platform(RegformsModule)
        .module(Forms)
        .today(date("2026-11-10"))
        .build()
}

fn org(t: &mut TestApp) -> String {
    let office = t.by_code("tax_office", "2650");
    t.catalog(
        "organization",
        "ТОВ «Приклад Трейд»",
        json!({"kind": "LEGAL", "edrpou": "12345678", "ipn": "123456789012", "vatPayer": true,
               "address": "м. Київ, вул. Прикладна, буд. 1", "zip": "01001", "taxOffice": office,
               "directorName": "Іван ПЕТРЕНКО", "accountantName": "Олена ШЕВЧУК"}),
    )
    .to_string()
}

#[test]
fn forms_publish_their_lines_deadline_and_source() {
    let mut t = app();
    let forms = t.ok("regforms.form.list", json!({}));
    let vat = forms
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "J0200126")
        .unwrap()
        .clone();
    assert_eq!(
        vat["fields"],
        json!([{"tag": "R11GB", "line": "1.1", "label": "ПДВ за основною ставкою",
                "keepZero": false,
                "source": {"report": "vat.register_out", "params": {"rate": "20"}}}])
    );
    assert_eq!(vat["annexes"][0]["fields"][0]["line"], "2.1");
    assert_eq!(
        vat["deadlineDays"],
        json!([{"periodKind": "MONTH", "days": 20}])
    );
    assert_eq!(
        vat["source"],
        json!({"report": "closing.vat_declaration", "params": {}})
    );
    assert_eq!(vat["linked"][0]["code"], "J0901107");
    assert!(vat["linked"][0].get("fields").is_none());
}

#[test]
fn build_reports_the_deadline_of_the_period() {
    let mut t = app();
    let org = org(&mut t);
    let october = t.ok(
        "regforms.preview",
        json!({"org": org, "form": "J0200126", "period": "2026-10"}),
    );
    assert_eq!(october["deadline"], "2026-11-20");
    assert_eq!(october["afterDeadline"], false);
    let september = t.ok(
        "regforms.preview",
        json!({"org": org, "form": "J0200126", "period": "2026-09"}),
    );
    assert_eq!(september["deadline"], "2026-10-20");
    assert_eq!(september["afterDeadline"], true);
}

#[test]
fn the_fill_function_chooses_the_linked_forms_of_the_package() {
    let mut t = app();
    let org = org(&mut t);
    let forms_of = |b: &Value| -> Vec<String> {
        b["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["form"].as_str().unwrap().to_string())
            .collect()
    };
    let all = t.ok(
        "regforms.preview",
        json!({"org": org, "form": "J0200126", "period": "2026-10"}),
    );
    assert_eq!(forms_of(&all), vec!["J0200126", "J0901107", "J0901205"]);
    let micro = t.ok(
        "regforms.preview",
        json!({"org": org, "form": "J0200126", "period": "2026-10",
               "params": {"linked": "J0901205"}}),
    );
    assert_eq!(forms_of(&micro), vec!["J0200126", "J0901205"]);
    // Choosing a form that the package does not link is a package error.
    let wrong = t.ok(
        "regforms.preview",
        json!({"org": org, "form": "J0200126", "period": "2026-10",
               "params": {"linked": "J0900108"}}),
    );
    assert_eq!(forms_of(&wrong), vec!["J0200126"]);
    assert_eq!(wrong["ok"], false);
    assert!(
        wrong["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["message"]
                .as_str()
                .unwrap()
                .contains("Форму J0900108 не описано серед пов'язаних форм J0200126")),
        "{wrong:#}"
    );
}

#[test]
fn the_screen_is_placed_in_reporting_and_in_the_section_of_the_module_with_forms() {
    let mut t = app();
    let sections = t.ok("meta.sections", json!({}));
    let mut found = Vec::new();
    for s in sections.as_array().unwrap() {
        for g in s["groups"].as_array().unwrap() {
            for i in g["items"].as_array().unwrap() {
                if i["route"]
                    .as_str()
                    .is_some_and(|r| r.starts_with("/regforms"))
                {
                    found.push(format!(
                        "{}/{}: {} {} ({})",
                        s["code"].as_str().unwrap(),
                        g["code"].as_str().unwrap(),
                        i["code"].as_str().unwrap(),
                        i["route"].as_str().unwrap(),
                        i["module"].as_str().unwrap()
                    ));
                }
            }
        }
    }
    // The screen in a module's section belongs to that module (D01), and the screen of all forms
    // stays with `regforms`.
    assert_eq!(
        found,
        vec![
            "vat/regulatory: vat.regforms /regforms?module=forms (forms)",
            "reporting/regulatory: reporting.regforms /regforms (regforms)",
            "reporting/regulatory: reporting.calendar /regforms/calendar (regforms)",
        ]
    );
}
