//! The engine's print form registry: registration checks, `printForms` / `printable` in the
//! metadata, default form resolution, errors, and the read API of `PrintCtx` (details, entries,
//! display texts). Rendering is tested in the `print` crate.

use engine::PrintFormRef;
use engine::meta::FieldKind;
use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp};
use pretty_assertions::assert_eq;

/// A form that only echoes what it prints.
struct EchoForm(PrintFormMeta);

impl PrintForm for EchoForm {
    fn meta(&self) -> PrintFormMeta {
        self.0.clone()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let data = match input {
            PrintInput::Document(doc) => json!({"doc": doc.number, "today": ctx.today()}),
            PrintInput::Report {
                code,
                params,
                result,
            } => {
                json!({"report": code, "params": params, "title": result.title})
            }
            PrintInput::CatalogItem(item) => json!({"item": item.name, "type": item.catalog_type}),
        };
        Ok(PrintSource::new(
            "#[x]",
            data,
            format!("{} друк", self.0.code),
        ))
    }
}

fn form(meta: PrintFormMeta) -> EchoForm {
    EchoForm(meta)
}

fn delivery() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("t_delivery", "Доставка", "Доставки", "")
            .number_prefix("ДС-")
            .field(FieldMeta::reference(
                "counterparty",
                "Контрагент",
                "counterparty",
            ))
            .table(TableMeta::new(
                "lines",
                "Рядки",
                vec![FieldMeta::amount("amount", "Сума")],
            )),
        |_ctx, doc| {
            let mut set = MovementSet::new();
            for row in doc.rows("lines") {
                set.entry(
                    GlEntry::new("281", "631", row.get_amount("amount")?)
                        .cr_subs([doc.header.get_str("counterparty").unwrap()])
                        .content("Доставка"),
                );
            }
            Ok(set)
        },
    )
}

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(delivery());
        })
        // The core owns the form for any document.
        .configure_core(|c| {
            c.print_form(form(
                PrintFormMeta::new("any_doc", "Будь-який документ")
                    .any_document()
                    .default_form(),
            ));
        })
        .configure(|m| {
            m.print_form(form(
                PrintFormMeta::new("delivery_note", "Накладна на доставку")
                    .document("t_delivery")
                    .default_form(),
            ));
            m.print_form(form(
                PrintFormMeta::new("delivery_act", "Акт доставки").document("t_delivery"),
            ));
            m.print_form(form(
                PrintFormMeta::new("cp_card", "Картка контрагента")
                    .catalog("counterparty")
                    .default_form(),
            ));
            m.print_form(form(
                PrintFormMeta::new("tb_form", "ОСВ (форма)")
                    .report("trial_balance")
                    .landscape(),
            ));
        })
        .build()
}

fn refs(v: &[(&str, &str, bool)]) -> Vec<PrintFormRef> {
    v.iter()
        .map(|(code, label, default)| PrintFormRef {
            code: code.to_string(),
            label: label.to_string(),
            default: *default,
            languages: Vec::new(),
            language: None,
        })
        .collect()
}

#[test]
fn metadata_lists_forms_with_one_default() {
    let mut t = app();
    let types = t.ok("meta.documentTypes", json!({}));
    let of = |code: &str| {
        types
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .unwrap()
            .clone()
    };
    let delivery = of("t_delivery");
    assert_eq!(delivery["printable"], true);
    assert_eq!(
        delivery["printForms"],
        json!([
            {"code": "delivery_note", "label": "Накладна на доставку", "default": true},
            {"code": "delivery_act", "label": "Акт доставки", "default": false},
            {"code": "any_doc", "label": "Будь-який документ", "default": false},
        ])
    );
    // A core type gets only the form for any document, which is then its default.
    assert_eq!(
        of("manual_operation")["printForms"],
        json!([{"code": "any_doc", "label": "Будь-який документ", "default": true}])
    );
    let reports = t.ok("meta.reports", json!({}));
    let tb = reports
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "trial_balance")
        .unwrap();
    // Without a default flag the only specific form is the default one.
    assert_eq!(
        tb["printForms"],
        json!([{"code": "tb_form", "label": "ОСВ (форма)", "default": true}])
    );
    let card = reports
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "account_card")
        .unwrap();
    assert_eq!(card["printForms"], json!([]));
    let app = &t.app;
    assert_eq!(
        app.document_print_forms("t_delivery"),
        refs(&[
            ("delivery_note", "Накладна на доставку", true),
            ("delivery_act", "Акт доставки", false),
            ("any_doc", "Будь-який документ", false),
        ])
    );
    assert!(app.document_print_forms("nope").is_empty());
    assert_eq!(app.print_form_metas().count(), 5);
    assert_eq!(
        app.print_form_impl("tb_form").unwrap().meta().module,
        String::new()
    );
}

#[test]
fn without_forms_types_are_not_printable() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(delivery());
        })
        .build();
    let types = t.ok("meta.documentTypes", json!({}));
    for d in types.as_array().unwrap() {
        assert_eq!(d["printable"], false, "{}", d["code"]);
        assert_eq!(d["printForms"], json!([]));
    }
}

#[test]
fn registration_errors_are_reported_by_build() {
    let build_err = |f: &dyn Fn(&mut engine::app::CoreBuilder<'_>)| {
        TestApp::builder().configure_core(f).build_error()
    };
    let err = build_err(&|b| {
        b.print_form(form(PrintFormMeta::new("f", "Ф").document("missing")));
    });
    assert!(
        err.contains("print form `f`: document type `missing` is not registered"),
        "{err}"
    );
    let err = build_err(&|b| {
        b.print_form(form(PrintFormMeta::new("f", "Ф").report("missing")));
    });
    assert!(
        err.contains("print form `f`: report `missing` is not registered"),
        "{err}"
    );
    let err = build_err(&|b| {
        b.print_form(form(PrintFormMeta::new("f", "Ф").catalog("missing")));
    });
    assert!(
        err.contains("print form `f`: catalog type `missing` is not registered"),
        "{err}"
    );
    let err = build_err(&|b| {
        b.print_form(form(PrintFormMeta::new("f", "Ф").any_document()));
        b.print_form(form(PrintFormMeta::new("f", "Ф2").any_report()));
    });
    assert!(err.contains("друковану форму «f» оголошено двічі"), "{err}");
    let err = build_err(&|b| {
        b.print_form(form(PrintFormMeta::new("f", "Ф")));
    });
    assert!(err.contains("print form `f` has no targets"), "{err}");
}

fn saved_delivery(t: &mut TestApp, post: bool) -> (Id, Id, Id) {
    let org = t.org("ТОВ «Друк»");
    let cp = t.counterparty("ТОВ «Перевізник»");
    let doc = t.doc_json(
        "t_delivery",
        org,
        "2026-03-15",
        json!({"counterparty": cp}),
        json!({"lines": [{"amount": "100"}, {"amount": "0"}, {"amount": "50"}]}),
    );
    let saved = t.save_doc(doc, post);
    (org, cp, Id::parse(saved["id"].as_str().unwrap()).unwrap())
}

#[test]
fn sources_resolve_the_default_form_and_check_targets() {
    let mut t = app();
    let (org, _, id) = saved_delivery(&mut t, true);
    let src = t.read(|ctx| ctx.print_document_source(&id, None));
    assert_eq!(src.file_name, "delivery_note друк.pdf");
    assert_eq!(src.data["doc"], "ДС-000001");
    let src = t.read(|ctx| ctx.print_document_source(&id, Some("any_doc")));
    assert_eq!(src.file_name, "any_doc друк.pdf");
    let err = t.app.print_form_impl("nope").err().expect("unknown form");
    assert_eq!(err.code(), 1004);
    let err = t.read(|ctx| Ok(ctx.print_document_source(&id, Some("tb_form")).unwrap_err()));
    assert_eq!(err.code(), 1004);
    assert_eq!(
        err.to_string(),
        "Друкована форма «tb_form» не призначена для документа «Доставка»"
    );
    let err = t.read(|ctx| Ok(ctx.print_document_source(&Id::new(), None).unwrap_err()));
    assert_eq!(err.code(), 1004);

    let params = json!({"org": org, "from": "2026-01-01", "to": "2026-03-31"});
    let src = t.read(|ctx| ctx.print_report_source("trial_balance", &params, None));
    assert_eq!(src.data["report"], "trial_balance");
    assert_eq!(src.data["title"], "Оборотно-сальдова відомість");
    let err = t.read(|ctx| {
        Ok(ctx
            .print_report_source("account_card", &params, None)
            .unwrap_err())
    });
    assert_eq!(err.code(), 1004);
    assert_eq!(
        err.to_string(),
        "Для звіту «Картка рахунку» не зареєстровано друкованих форм"
    );
    let err = t.read(|ctx| Ok(ctx.print_report_source("nope", &params, None).unwrap_err()));
    assert_eq!(err.code(), 1004);
    // Report errors pass through (1001: the period is reversed).
    let bad = json!({"org": org, "from": "2026-03-31", "to": "2026-01-01"});
    let err = t.read(|ctx| {
        Ok(ctx
            .print_report_source("trial_balance", &bad, None)
            .unwrap_err())
    });
    assert_eq!(err.code(), 1001);
}

#[test]
fn print_ctx_gives_requisites_postings_and_display_texts() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(delivery());
        })
        .build();
    let org = t.catalog(
        "organization",
        "ТОВ «Друк»",
        json!({"edrpou": "12345678", "taxSystem": "SINGLE_3", "vatPayer": true,
               "ipn": "123456789012", "director": "Петренко Петро Петрович"}),
    );
    let usd = t.currency("USD");
    t.catalog(
        "bank_account",
        "Закритий",
        json!({"org": org, "iban": "UA493052990000026000000000001", "kind": "CURRENT",
               "closedOn": "2026-01-01"}),
    );
    t.catalog(
        "bank_account",
        "Валютний",
        json!({"org": org, "iban": "UA223052990000026000000000002", "currency": usd,
               "kind": "CURRENT", "bankName": "Банк USD"}),
    );
    t.catalog(
        "bank_account",
        "Поточний",
        json!({"org": org, "iban": "UA213223130000026007233566001", "kind": "CURRENT"}),
    );
    let cp = t.catalog(
        "counterparty",
        "ФОП Іванов",
        json!({"kind": "FOP", "edrpou": "1234567890", "iban": "UA913052990000026006000000011",
               "phone": "+380501112233"}),
    );
    let date = engine::testing::date("2026-03-15");
    let (o, uah_bank, usd_bank, p) = t.read(|ctx| {
        let pc = PrintCtx::new(*ctx);
        let o = pc.organization(&org, date)?;
        let usd = pc.organization_in(&org, date, "USD")?;
        let p = pc.party(&cp, date)?;
        Ok((o.clone(), o.iban.clone(), usd.bank.clone(), p))
    });
    assert_eq!(o.code, "12345678");
    assert_eq!(o.code_label, engine::print::PartyCode::Edrpou);
    // These are the captions of the `org-identity(p)` template helper.
    assert_eq!(o.code_caption, "код за ЄДРПОУ");
    assert_eq!(o.name_caption, "найменування підприємства");
    assert_eq!(o.tax_status, "платник єдиного податку групи 3, платник ПДВ");
    assert_eq!(o.director, "Петренко Петро Петрович");
    // The closed account is skipped, the hryvnia current account is chosen, and the bank is found
    // by МФО.
    assert_eq!(uah_bank, "UA213223130000026007233566001");
    assert_eq!(o.mfo, "322313");
    assert_eq!(o.bank, "АТ «Укрексімбанк»");
    assert_eq!(usd_bank, "Банк USD");
    // The kind is a type; its code is the wire of the templates.
    assert_eq!(String::from(p.kind.clone()), "FOP");
    assert!(p.is_entrepreneur());
    assert_eq!(p.code_label, engine::print::PartyCode::Rnokpp);
    assert_eq!(p.code_caption, "РНОКПП");
    assert_eq!(p.name_caption, "прізвище, ім'я, по батькові ФОП");
    assert_eq!(p.tax_status, "не є платником ПДВ");
    assert_eq!(p.bank, "АТ КБ «ПриватБанк»");
    assert_eq!(p.phone, "+380501112233");

    // postings: planned for a draft (zero lines skipped), stored for a posted document
    let doc = t.doc_json(
        "t_delivery",
        org,
        "2026-03-15",
        json!({"counterparty": cp}),
        json!({"lines": [{"amount": "100"}, {"amount": "0"}, {"amount": "50"}]}),
    );
    let saved = t.save_doc(doc, false);
    let id = Id::parse(saved["id"].as_str().unwrap()).unwrap();
    let planned = t.read(|ctx| PrintCtx::new(*ctx).document_entries(&ctx.document(&id)?));
    assert_eq!(planned.len(), 2);
    assert_eq!(planned[0].dr, "281");
    assert_eq!(planned[0].dr_name, "Товари на складі");
    assert_eq!(planned[0].cr_subs, vec!["ФОП Іванов".to_string()]);
    assert_eq!(planned[1].amount, engine::testing::amount("50"));
    assert_eq!(planned[1].line_no, 2);
    t.ok("doc.post", json!({"id": id}));
    let stored = t.read(|ctx| PrintCtx::new(*ctx).document_entries(&ctx.document(&id)?));
    assert_eq!(stored.len(), 2);
    assert_eq!(stored[0].content, "Доставка");

    // Display texts by field kind.
    let texts = t.read(|ctx| {
        let pc = PrintCtx::new(*ctx);
        let fields = vec![
            FieldMeta::reference("cp", "Контрагент", "counterparty"),
            FieldMeta::enumeration("mode", "Вид", &[("a", "Перший")]),
            FieldMeta::boolean("flag", "Ознака"),
            FieldMeta::date("on", "Дата"),
            FieldMeta::period("month", "Місяць"),
            FieldMeta::account("acc", "Рахунок"),
            FieldMeta::amount("sum", "Сума"),
            FieldMeta::new("addr", "Адреса", FieldKind::Composite),
        ];
        let row = json!({"cp": cp, "mode": "a", "flag": true, "on": "2026-03-05",
                         "month": "2026-02", "acc": "281", "sum": "12.50",
                         "addr": {"city": "Київ", "presentation": "м. Київ"}});
        let shown = pc.display_row(&fields, row.as_object().unwrap())?;
        Ok(fields
            .iter()
            .map(|f| (f.kind, pc.field_text(f, &shown)))
            .collect::<Vec<_>>())
    });
    assert_eq!(
        texts,
        vec![
            (FieldKind::Ref, "ФОП Іванов".to_string()),
            (FieldKind::Enum, "Перший".to_string()),
            (FieldKind::Bool, "Так".to_string()),
            (FieldKind::Date, "05.03.2026".to_string()),
            (FieldKind::Period, "02.2026".to_string()),
            (FieldKind::Account, "281 Товари на складі".to_string()),
            (FieldKind::Amount, "12.50".to_string()),
            // A composite by its one line, not by its JSON.
            (FieldKind::Composite, "м. Київ".to_string()),
        ]
    );
}

/// A form that prints only deliveries with a counterparty ([`PrintForm::applies`]).
struct WithCounterparty(EchoForm);

impl PrintForm for WithCounterparty {
    fn meta(&self) -> PrintFormMeta {
        self.0.meta()
    }

    fn applies(&self, _ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        Ok(!doc.header.is_blank("counterparty"))
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        self.0.build(ctx, input)
    }
}

#[test]
fn forms_that_do_not_apply_leave_the_menu_and_the_default() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(delivery());
        })
        .configure_core(|c| {
            c.print_form(form(
                PrintFormMeta::new("any_doc", "Будь-який документ")
                    .any_document()
                    .default_form(),
            ));
        })
        .configure(|m| {
            m.print_form(WithCounterparty(form(
                PrintFormMeta::new("delivery_note", "Накладна на доставку")
                    .document("t_delivery")
                    .default_form(),
            )));
            m.print_form(form(
                PrintFormMeta::new("delivery_act", "Акт доставки").document("t_delivery"),
            ));
        })
        .build();
    // With a counterparty, every form is listed and the note is the default.
    let (org, _, with) = saved_delivery(&mut t, true);
    let forms = t.read(|ctx| ctx.print_forms_of_document(&with));
    assert_eq!(
        forms,
        refs(&[
            ("delivery_note", "Накладна на доставку", true),
            ("delivery_act", "Акт доставки", false),
            ("any_doc", "Будь-який документ", false),
        ])
    );
    // Without one, the note leaves the menu and the act (the first specific form) is the default.
    let doc = t.doc_json(
        "t_delivery",
        org,
        "2026-03-16",
        json!({}),
        json!({"lines": [{"amount": "10"}]}),
    );
    let without = Id::parse(t.save_doc(doc, true)["id"].as_str().unwrap()).unwrap();
    let forms = t.read(|ctx| ctx.print_forms_of_document(&without));
    assert_eq!(
        forms,
        refs(&[
            ("delivery_act", "Акт доставки", true),
            ("any_doc", "Будь-який документ", false),
        ])
    );
    let src = t.read(|ctx| ctx.print_document_source(&without, None));
    assert_eq!(src.file_name, "delivery_act друк.pdf");
    // Requesting it explicitly fails with 1004, which names the document's forms.
    let err = t.read(|ctx| {
        Ok(ctx
            .print_document_source(&without, Some("delivery_note"))
            .unwrap_err())
    });
    assert_eq!(err.code(), 1004);
    assert_eq!(
        err.to_string(),
        "Друкована форма «Накладна на доставку» не застосовується до документа «Доставка» № ДС-000002 від 16.03.2026. Для нього призначено: «Акт доставки»"
    );
    // The type's metadata still lists every form.
    let types = t.ok("meta.documentTypes", json!({}));
    let delivery = types
        .as_array()
        .unwrap()
        .iter()
        .find(|ty| ty["code"] == "t_delivery")
        .unwrap();
    assert_eq!(delivery["printForms"].as_array().unwrap().len(), 3);
}

/// A print form of a catalog item: `print.form.list {catalogType}` lists it, and its source is
/// built from the item. An item of another type, a form with another target and an unknown type
/// fail with 1004.
#[test]
fn catalog_items_are_printed_with_their_forms() {
    let mut t = app();
    let id = t.counterparty("ТОВ «Друк»");
    t.read(|ctx| {
        assert_eq!(
            ctx.print_forms_of_catalog("counterparty")?,
            refs(&[("cp_card", "Картка контрагента", true)])
        );
        assert!(ctx.print_forms_of_catalog("warehouse")?.is_empty());
        assert_eq!(ctx.print_forms_of_catalog("nope").unwrap_err().code(), 1004);
        let src = ctx.print_catalog_source("counterparty", &id, None)?;
        assert_eq!(
            src.data,
            json!({"item": "ТОВ «Друк»", "type": "counterparty"})
        );
        assert_eq!(src.file_name, "cp_card друк.pdf");
        // The item is not a warehouse; the form of documents does not print catalogs.
        assert_eq!(
            ctx.print_catalog_source("warehouse", &id, None)
                .unwrap_err()
                .code(),
            1004
        );
        let err = ctx
            .print_catalog_source("counterparty", &id, Some("delivery_note"))
            .unwrap_err();
        assert_eq!(err.code(), 1004);
        assert!(
            err.to_string()
                .contains("не призначена для довідника «Контрагент»"),
            "{err}"
        );
        Ok(())
    });
}
