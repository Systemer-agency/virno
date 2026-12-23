//! The domain model derives (`engine::typed`): the generated metadata equals what the builders
//! write by hand, reading follows the rules of `Fields` with their messages, and writing changes
//! only the keys of the structure. The `engine.body_matches_structure` rule reads every stored body
//! of a typed type.

use chrono::NaiveDate;
use engine::meta::{Condition, FieldMeta, TotalMeta};
use engine::prelude::*;
use engine::registers::{DimFormat, RegMovement, RegRow, RegisterDef, ResValue, ResourceKind};
use engine::report::Column;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp};
use engine::typed::*;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use engine::kinds::{Contract, Counterparty, Tax};
engine::document_kind!(TestDoc = "test_typed");

fn row(v: Value) -> Row {
    v.as_object().cloned().unwrap()
}

// --- a header: values, defaults, flatten, an operation ------------------------------------

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Tail {
    #[field(label = "Курс", read_only, hint = "Курс НБУ", visible_when(Condition::field_in(Head::F.foreign, &["true"])))]
    rate: Option<Rate>,
    #[field(label = "Призначення", ctor = text)]
    purpose: Option<String>,
}

#[derive(DocOperation, Debug, Clone, PartialEq)]
#[op_fields(order(counterparty, contract, tax))]
enum PayOp {
    #[op(code = "SUPPLIER_PAYMENT", label = "Оплата постачальнику")]
    SupplierPayment {
        #[field(label = "Контрагент", fill_from("contract", "counterparty"))]
        counterparty: Ref<Counterparty>,
        #[field(label = "Договір", auto_fill, meta = |f: FieldMeta| f.hint("Договір з постачальником"))]
        contract: Ref<Contract>,
    },
    #[op(code = "TAX_PAYMENT", label = "Сплата податку")]
    TaxPayment {
        #[field(label = "Податок")]
        tax: Ref<Tax>,
        counterparty: Option<Ref<Counterparty>>,
    },
    #[op(code = "LOAN", label = "Кредит")]
    Loan {
        counterparty: Ref<Counterparty>,
        contract: Option<Ref<Contract>>,
    },
    #[op(code = "OTHER", label = "Інше")]
    Other,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Head {
    #[field(label = "Вид операції", op, fields_after = amount, default_value(json!("SUPPLIER_PAYMENT")))]
    operation: PayOp,
    #[field(label = "Сума", hint = "У гривнях", facet = "Сума")]
    amount: Amount,
    #[field(label = "Кількість", default)]
    qty: Qty,
    #[field(label = "Дата оплати")]
    paid_on: Option<NaiveDate>,
    #[field(label = "У валюті", hidden)]
    foreign: bool,
    #[field(flatten)]
    tail: Tail,
}

fn hand_written() -> Vec<FieldMeta> {
    let shown_cp = ["SUPPLIER_PAYMENT", "TAX_PAYMENT", "LOAN"];
    vec![
        FieldMeta::enumeration(
            "operation",
            "Вид операції",
            &[
                ("SUPPLIER_PAYMENT", "Оплата постачальнику"),
                ("TAX_PAYMENT", "Сплата податку"),
                ("LOAN", "Кредит"),
                ("OTHER", "Інше"),
            ],
        )
        .required()
        .default_value(json!("SUPPLIER_PAYMENT"))
        // `#[field(op)]`: the column «Вид операції» of the journals
        .role(engine::meta::FieldRole::Operation),
        FieldMeta::amount("amount", "Сума")
            .required()
            .hint("У гривнях")
            .facet("Сума"),
        FieldMeta::reference("counterparty", "Контрагент", "counterparty")
            .fill_from("contract", "counterparty")
            .visible_when(Condition::field_in("operation", &shown_cp))
            .required_when(Condition::field_in(
                "operation",
                &["SUPPLIER_PAYMENT", "LOAN"],
            )),
        FieldMeta::reference("contract", "Договір", "contract")
            .auto_fill()
            .visible_when(Condition::field_in(
                "operation",
                &["SUPPLIER_PAYMENT", "LOAN"],
            ))
            .required_when(Condition::field_in("operation", &["SUPPLIER_PAYMENT"]))
            .hint("Договір з постачальником"),
        FieldMeta::reference("tax", "Податок", "tax")
            .visible_when(Condition::field_in("operation", &["TAX_PAYMENT"]))
            .required_when(Condition::field_in("operation", &["TAX_PAYMENT"])),
        FieldMeta::qty("qty", "Кількість"),
        FieldMeta::date("paidOn", "Дата оплати"),
        FieldMeta::boolean("foreign", "У валюті").hidden(),
        FieldMeta::rate("rate", "Курс")
            .read_only()
            .hint("Курс НБУ")
            .visible_when(Condition::field_in("foreign", &["true"])),
        FieldMeta::text("purpose", "Призначення"),
    ]
}

#[test]
fn the_metadata_of_a_structure_is_the_hand_written_one() {
    let generated = Head::field_metas();
    let expected = hand_written();
    assert_eq!(
        serde_json::to_value(&generated).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
    assert_eq!(generated, expected);
    assert_eq!(
        Head::key_list(),
        [
            "operation",
            "counterparty",
            "contract",
            "tax",
            "amount",
            "qty",
            "paidOn",
            "foreign",
            "rate",
            "purpose"
        ]
    );
}

#[test]
fn the_identifiers_name_the_keys() {
    assert_eq!(Head::F.amount.name(), "amount");
    assert_eq!(Head::F.paid_on.name(), "paidOn");
    assert_eq!(Head::F.tail.rate.name(), "rate");
    assert_eq!(PayOp::F.counterparty.name(), "counterparty");
    assert_eq!(
        PayOp::codes_having("contract"),
        ["SUPPLIER_PAYMENT", "LOAN"]
    );
    assert_eq!(PayOp::codes_having("tax"), ["TAX_PAYMENT"]);
    assert_eq!(PayOpKind::parse("LOAN"), Some(PayOpKind::Loan));
    assert_eq!(PayOpKind::Loan.label(), "Кредит");
}

#[test]
fn reading_follows_the_rules_of_fields() {
    let cp = kernel::Id::new();
    let ct = kernel::Id::new();
    let h = Head::read(&row(json!({
        "operation": "SUPPLIER_PAYMENT",
        "counterparty": cp.to_string(),
        "contract": ct.to_string(),
        "amount": "1 200,5",
        "paidOn": "2026-03-01",
        "foreign": "так",
        "rate": 41.5,
        "purpose": "  ",
        "unknown": "ignored"
    })))
    .unwrap();
    assert_eq!(h.amount, "1200.50".parse().unwrap());
    assert_eq!(h.qty, Qty::ZERO);
    assert_eq!(h.paid_on, NaiveDate::from_ymd_opt(2026, 3, 1));
    assert!(h.foreign);
    assert_eq!(h.tail.rate, Some("41.5".parse().unwrap()));
    assert_eq!(h.tail.purpose, None);
    // The variant guarantees its required fields.
    match h.operation {
        PayOp::SupplierPayment {
            counterparty,
            contract,
        } => {
            assert_eq!(counterparty.id(), cp);
            assert_eq!(contract.id(), ct);
        }
        PayOp::TaxPayment { .. } | PayOp::Loan { .. } | PayOp::Other => {
            panic!("another operation")
        }
    }
}

#[test]
fn every_error_of_the_fields_at_once_with_the_texts_of_fields() {
    let err = Head::read(&row(json!({
        "operation": "TAX_PAYMENT",
        "amount": true,
        "rate": "x"
    })))
    .unwrap_err();
    let Error::Validation { messages } = err else {
        panic!("validation")
    };
    let got: Vec<(String, String)> = messages.into_iter().map(|m| (m.field, m.message)).collect();
    assert_eq!(
        got,
        [
            ("tax".to_string(), "Не заповнено поле «Податок»".to_string()),
            // The fields are named by their labels, as the form shows them.
            (
                "amount".to_string(),
                "Поле «Сума»: очікується число".to_string()
            ),
            (
                "rate".to_string(),
                format!(
                    "Поле «Курс»: н{}",
                    row(json!({"rate": "x"}))
                        .get_rate("rate")
                        .unwrap_err()
                        .to_string()
                        .strip_prefix('Н')
                        .unwrap()
                )
            ),
        ]
    );
    let err = Head::read(&row(json!({"amount": "1"}))).unwrap_err();
    assert_eq!(err.to_string(), "Не заповнено поле «Вид операції»");
    let err = Head::read(&row(json!({"operation": "NOPE", "amount": "1"}))).unwrap_err();
    assert_eq!(
        err.to_string(),
        "Поле «Вид операції»: недопустиме значення «NOPE»"
    );
}

#[test]
fn a_draft_may_be_blank() {
    let d = Head::read_draft(&row(json!({"operation": "TAX_PAYMENT"})))
        .strict()
        .unwrap();
    assert_eq!(
        d.operation,
        Some(PayOpDraft::TaxPayment {
            tax: None,
            counterparty: None
        })
    );
    assert_eq!(d.amount, None);
    assert_eq!(d.foreign, None);
    // An unknown code and a malformed value are blank in the draft, and each adds a problem (the
    // form keeps working on the draft, as with hand-written getters).
    let d = Head::read_draft(&row(
        json!({"operation": "NOPE", "amount": "x", "qty": "2"}),
    ));
    assert_eq!(d.value.operation, None);
    assert_eq!(d.value.amount, None);
    assert_eq!(d.value.qty, Some("2".parse().unwrap()));
    let problems: Vec<&str> = d.problems.iter().map(|p| p.field.as_str()).collect();
    assert_eq!(problems, ["operation", "amount"]);
    assert_eq!(
        d.problems[0].message,
        "Поле «Вид операції»: недопустиме значення «NOPE»"
    );
    assert!(d.strict().is_err());
}

#[test]
fn writing_changes_only_the_keys_of_the_structure() {
    let cp = kernel::Id::new();
    let h = Head {
        operation: PayOp::Loan {
            counterparty: Ref::new(cp),
            contract: None,
        },
        amount: "5".parse().unwrap(),
        qty: Qty::ZERO,
        paid_on: None,
        foreign: false,
        tail: Tail {
            rate: None,
            purpose: Some("Оплата".into()),
        },
    };
    // The keys of the structure that are `None` are removed (the contract of the loan, the date); a
    // key of another module stays; a field of another variant stays as it is; a default (the
    // quantity, the boolean) is not added for a missing key.
    let mut r =
        row(json!({"contract": "old", "paidOn": "2026-01-01", "community": "keep", "tax": "t"}));
    h.write(&mut r);
    assert_eq!(
        Value::Object(r.clone()),
        json!({
            "tax": "t",
            "community": "keep",
            "operation": "LOAN",
            "counterparty": cp.to_string(),
            "amount": "5.00",
            "purpose": "Оплата"
        })
    );
    let mut back = r.clone();
    back.remove("tax");
    assert_eq!(Head::read(&back).unwrap().operation, h.operation);
}

#[test]
fn writing_keeps_the_json_of_the_values_that_did_not_change() {
    let cp = kernel::Id::new().to_string();
    let stored = row(json!({
        "operation": "LOAN",
        "counterparty": cp,
        "contract": null,
        "amount": 5,
        "qty": "",
        "paidOn": "2026-01-01",
        "foreign": "так",
        "purpose": "Оплата"
    }));
    // Reading and then writing gives the same body: a number stays a number, a blank stays blank
    // and «так» stays.
    let h = Head::read(&stored).unwrap();
    let mut r = stored.clone();
    h.write(&mut r);
    assert_eq!(r, stored);
    // A changed value is written under its key; `None` removes a filled value of the key.
    let mut changed = h.clone();
    changed.paid_on = NaiveDate::from_ymd_opt(2026, 2, 1);
    changed.amount = "6".parse().unwrap();
    let mut r = stored.clone();
    changed.write(&mut r);
    assert_eq!(r["paidOn"], json!("2026-02-01"));
    assert_eq!(r["amount"], json!("6.00"));
    changed.paid_on = None;
    let mut r = stored.clone();
    changed.write(&mut r);
    assert!(!r.contains_key("paidOn"));
    assert_eq!(r["contract"], json!(null), "a blank key stays as it is");
}

#[test]
fn a_row_is_read_and_written_by_identifiers() {
    let mut r = row(json!({"amount": "1,5"}));
    assert_eq!(
        r.read(Head::F.amount).unwrap(),
        Some("1.50".parse().unwrap())
    );
    r.write(Head::F.tail.rate, "2".parse().unwrap());
    assert_eq!(
        r.read(Head::F.tail.rate).unwrap(),
        Some("2".parse().unwrap())
    );
    r.unset(Head::F.amount);
    assert!(r.blank_at(Head::F.amount));
    assert_eq!(
        r.read_req(Head::F.amount).unwrap_err().to_string(),
        "Не заповнено поле «Сума»"
    );
}

// --- totals, report params, report rows --------------------------------------------------------

#[derive(DocTotals, Debug, Clone, PartialEq)]
struct Sums {
    #[field(no_meta, default)]
    total: Amount,
    #[field(label = "Аванс", default)]
    advance: Amount,
    #[field(label = "Курсова різниця")]
    fx_difference: Option<Amount>,
}

#[test]
fn totals_give_their_labels() {
    assert_eq!(
        Sums::total_metas(),
        vec![
            TotalMeta {
                key: "advance".into(),
                label: "Аванс".into()
            },
            TotalMeta {
                key: "fxDifference".into(),
                label: "Курсова різниця".into()
            },
        ]
    );
    let s = Sums::read(&row(json!({"total": "3"}))).unwrap();
    assert_eq!(s.advance, Amount::ZERO);
    assert_eq!(s.fx_difference, None);
}

#[derive(ReportParams, Debug, Clone, PartialEq)]
struct BookParams {
    #[field(label = "З")]
    from: NaiveDate,
    #[field(label = "По")]
    to: Option<NaiveDate>,
}

#[test]
fn report_params_are_read_from_the_call() {
    let p = BookParams::from_params(&json!({"from": "2026-01-01"})).unwrap();
    assert_eq!(p.from, NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    assert_eq!(
        BookParams::from_params(&Value::Null)
            .unwrap_err()
            .to_string(),
        "Не заповнено поле «З»"
    );
    assert_eq!(
        BookParams::field_metas(),
        vec![
            FieldMeta::date("from", "З").required(),
            FieldMeta::date("to", "По")
        ]
    );
}

#[derive(ReportRow)]
struct BookRow {
    #[column(label = "Дата")]
    date: NaiveDate,
    #[column(label = "Зміст", kind = "text")]
    content: String,
    #[column(label = "Сальдо", state, group("Залишок"))]
    balance: Amount,
    #[column(label = "Сума у валюті", currency_of("currency"))]
    cur_amount: Option<Amount>,
}

#[test]
fn a_report_row_gives_its_columns_and_cells() {
    assert_eq!(
        BookRow::columns(),
        vec![
            Column::new("date", "Дата", "date"),
            Column::new("content", "Зміст", "text"),
            Column::new("balance", "Сальдо", "amount")
                .state()
                .group("Залишок"),
            Column::new("curAmount", "Сума у валюті", "amount").currency_of("currency"),
        ]
    );
    let r = BookRow {
        date: NaiveDate::from_ymd_opt(2026, 1, 2).unwrap(),
        content: "Каса".into(),
        balance: "7".parse().unwrap(),
        cur_amount: None,
    };
    assert_eq!(
        Value::Object(r.cells()),
        json!({"date": "2026-01-02", "content": "Каса", "balance": "7.00"})
    );
    assert_eq!(BookRow::F.cur_amount.name(), "curAmount");
}

// --- registers --------------------------------------------------------------------------

const SIDES: &[(&str, &str)] = &[("CUSTOMER", "Покупець"), ("SUPPLIER", "Постачальник")];

#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "test_settlements", label = "Розрахунки", balance)]
#[register(control_negative(&["counterparty"], &["amount"]), unless_policy("allowNegative"))]
struct SettlementMove {
    #[dim(label = "Контрагент")]
    counterparty: Ref<Counterparty>,
    #[dim(label = "Договір")]
    contract: Option<Ref<Contract>>,
    #[dim(label = "Сторона", ctor = enumeration(SIDES))]
    side: String,
    #[dim(label = "Валюта", ctor = code(DimFormat::Currency))]
    currency: Option<String>,
    #[resource(label = "Сума")]
    amount: Amount,
    #[resource(label = "Сума у валюті", currency_of("currency"))]
    cur_amount: Amount,
    #[resource(label = "Ставка", basis_points)]
    rate_bp: i64,
}

#[test]
fn a_register_record_gives_the_definition_and_the_movements() {
    let expected = RegisterDef::balance("test_settlements", "Розрахунки")
        .dim("counterparty", "Контрагент", Some("counterparty"))
        .dim("contract", "Договір", Some("contract"))
        .dim_enum("side", "Сторона", SIDES)
        .dim_code("currency", "Валюта", DimFormat::Currency)
        .resource("amount", "Сума", ResourceKind::Amount)
        .resource("curAmount", "Сума у валюті", ResourceKind::Amount)
        .currency_of("currency")
        .resource("rateBp", "Ставка", ResourceKind::Int)
        .basis_points()
        .control_negative(&["counterparty"], &["amount"])
        .unless_policy("allowNegative");
    assert_eq!(SettlementMove::register_def(), expected);

    let cp = kernel::Id::new();
    let m = SettlementMove {
        counterparty: Ref::new(cp),
        contract: None,
        side: "SUPPLIER".into(),
        currency: Some("USD".into()),
        amount: "10".parse().unwrap(),
        cur_amount: "1".parse().unwrap(),
        rate_bp: 2000,
    };
    let expected = RegMovement::expense("test_settlements")
        .dim("counterparty", cp)
        .dim("side", "SUPPLIER")
        .dim("currency", "USD")
        .amount("amount", "10".parse().unwrap())
        .amount("curAmount", "1".parse().unwrap())
        .int("rateBp", 2000);
    let got = m.expense();
    assert_eq!(
        (got.register.clone(), got.sign, got.dims.clone()),
        (
            expected.register.clone(),
            expected.sign,
            expected.dims.clone()
        )
    );
    assert_eq!(
        format!("{:?}", got.values),
        format!("{:?}", expected.values)
    );

    let back = SettlementMove::from_reg_row(&RegRow {
        dims: vec![
            ("counterparty".into(), Some(cp.to_string())),
            ("contract".into(), None),
            ("side".into(), Some("SUPPLIER".into())),
            ("currency".into(), Some("USD".into())),
        ],
        values: vec![
            ("amount".into(), ResValue::Amount("10".parse().unwrap())),
            ("curAmount".into(), ResValue::Amount("1".parse().unwrap())),
            ("rateBp".into(), ResValue::Int(2000)),
        ],
    })
    .unwrap();
    assert_eq!(back, m);
}

#[test]
fn a_filter_names_the_dimensions_of_a_record_by_its_fields() {
    let cp: Ref<Counterparty> = Ref::new(kernel::Id::new());
    assert_eq!(
        engine::registers::DimFilter::new().dim(SettlementMove::F.counterparty, &cp),
        engine::registers::DimFilter::new().eq("counterparty", cp.id())
    );
    assert_eq!(
        engine::registers::DimFilter::new().dim_opt(SettlementMove::F.contract, None),
        engine::registers::DimFilter::new()
    );
}

#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "test_rates", label = "Ставки", info, overlap = exclusive, class = closing_input, org_scoped)]
struct RateRecord {
    #[dim(label = "Податок")]
    tax: Ref<Tax>,
    #[value(label = "Ставка, %")]
    percent: Decimal,
    #[value(label = "Примітка")]
    note: Option<String>,
}

#[test]
fn an_information_record_gives_the_definition_and_the_value() {
    let expected = engine::info_meta::InfoRegisterDef::new(
        "test_rates",
        "Ставки",
        engine::Overlap::Exclusive,
        engine::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .dim("tax", "Податок", Some("tax"))
    .value(FieldMeta::decimal("percent", "Ставка, %"))
    .value(FieldMeta::string("note", "Примітка"));
    assert_eq!(RateRecord::info_def(), expected);
    let tax = kernel::Id::new();
    let r = RateRecord {
        tax: Ref::new(tax),
        percent: "18".parse().unwrap(),
        note: None,
    };
    assert_eq!(r.dims(), [Some(tax.to_string()), None, None]);
    assert_eq!(r.value(), json!({"percent": "18"}));
    let back = RateRecord::from_parts(&InfoParts {
        dims: &r.dims(),
        value: &r.value(),
    })
    .unwrap();
    assert_eq!(back, r);
}

/// The header a record keeps whole (`#[value(flatten)]`) and the rows it keeps
/// (`#[value(rows)]`).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct StatusHead {
    #[field(label = "Група")]
    group: i64,
    #[field(label = "Платник ПДВ")]
    vat_payer: bool,
    #[field(label = "Рішення ради")]
    decision: Option<String>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct StatusLine {
    #[field(label = "Код")]
    code: String,
    #[field(label = "Основний")]
    main: bool,
}

#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "test_status", label = "Статус", info, overlap = exclusive, class = closing_input, org_scoped)]
struct StatusRecord {
    #[dim(label = "Документ")]
    doc: String,
    #[value(flatten)]
    head: StatusHead,
    #[value(rows, label = "Види діяльності")]
    lines: Vec<StatusLine>,
    /// A rate in the currency fixed by the declaration; in JSON, the digits without trailing zeros.
    #[value(label = "Курс євро", currency_of = kernel::Currency::EUR)]
    eur_rate: Option<kernel::FxRate>,
    /// An intermediate value with all its digits.
    #[value(label = "Середньооблікова кількість")]
    headcount: kernel::Exact,
}

#[test]
fn an_information_record_keeps_a_whole_structure_rows_a_rate_and_an_exact_value() {
    let expected = engine::info_meta::InfoRegisterDef::new(
        "test_status",
        "Статус",
        engine::Overlap::Exclusive,
        engine::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .dim("doc", "Документ", None)
    .value(FieldMeta::int("group", "Група").required())
    .value(FieldMeta::boolean("vatPayer", "Платник ПДВ"))
    .value(FieldMeta::string("decision", "Рішення ради"))
    .value(FieldMeta::decimal("eurRate", "Курс євро"))
    .value(FieldMeta::decimal(
        "headcount",
        "Середньооблікова кількість",
    ));
    assert_eq!(StatusRecord::info_def(), expected);
    let rate = kernel::FxRate::parse(kernel::Currency::EUR, "45.1200", None).unwrap();
    let r = StatusRecord {
        doc: "d1".into(),
        head: StatusHead {
            group: 3,
            vat_payer: true,
            decision: None,
        },
        lines: vec![
            StatusLine {
                code: "62.01".into(),
                main: true,
            },
            StatusLine {
                code: "62.02".into(),
                main: false,
            },
        ],
        eur_rate: Some(rate),
        headcount: kernel::Exact::new("12.5".parse().unwrap()),
    };
    assert_eq!(
        r.value(),
        json!({
            "group": 3,
            "vatPayer": true,
            // A `false` flag is blank, as the structure writes it.
            "lines": [{"code": "62.01", "main": true}, {"code": "62.02"}],
            "eurRate": "45.12",
            "headcount": "12.5",
        })
    );
    let back = StatusRecord::from_parts(&InfoParts {
        dims: &r.dims(),
        value: &r.value(),
    })
    .unwrap();
    assert_eq!(back, r);
    assert_eq!(
        back.eur_rate.map(kernel::FxRate::currency),
        Some(kernel::Currency::EUR)
    );
    assert_eq!(StatusRecord::F.lines.name(), "lines");
    assert_eq!(StatusRecord::F.head.group.name(), "group");

    // Missing rows mean none; a rate that is not positive and a malformed row are reported together
    // as errors.
    let bad = json!({
        "group": 3,
        "lines": [{"code": "62.01"}, "x"],
        "eurRate": "0",
        "headcount": "1",
    });
    let err = StatusRecord::from_parts(&InfoParts {
        dims: &r.dims(),
        value: &bad,
    })
    .unwrap_err();
    let Error::Validation { messages } = err else {
        panic!("validation expected");
    };
    let fields: Vec<&str> = messages.iter().map(|m| m.field.as_str()).collect();
    assert_eq!(fields, ["lines[1]", "eurRate"]);
    let empty = StatusRecord::from_parts(&InfoParts {
        dims: &r.dims(),
        value: &json!({"group": 1, "headcount": "0"}),
    })
    .unwrap();
    assert!(empty.lines.is_empty());
    assert_eq!(empty.eur_rate, None);
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct RateHead {
    #[field(label = "Валюта")]
    currency: Option<Ref<engine::kinds::Currency>>,
    /// A rate in the currency of the `currency` field; a blank currency means the hryvnia.
    #[field(label = "Курс", currency_of = Self::F.currency)]
    rate: kernel::FxRate,
}

#[test]
fn a_rate_of_a_currency_reads_with_the_currency_of_its_field() {
    let metas = RateHead::field_metas();
    assert_eq!(metas[1].kind, engine::meta::FieldKind::Decimal);
    assert_eq!(metas[1].currency_of.as_deref(), Some("currency"));
    let h = RateHead::read(&row(json!({"rate": "1"}))).unwrap();
    assert_eq!(h.rate, kernel::FxRate::uah());
    let err = RateHead::read(&row(json!({"rate": "2"})))
        .unwrap_err()
        .to_string();
    assert!(err.contains("Курс гривні до гривні — 1"), "{err}");
    let err = RateHead::read(&row(json!({}))).unwrap_err().to_string();
    assert_eq!(err, "Не заповнено поле «Курс»");
    let mut out = Row::new();
    h.write(&mut out);
    assert_eq!(Value::Object(out), json!({"rate": "1"}));
}

// --- the composite field ----------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Default)]
struct Name {
    surname: String,
    given: Option<String>,
    text: Option<String>,
}

impl Composite for Name {
    const SEMANTIC: engine::meta::FieldSemantic = engine::meta::FieldSemantic::PersonName;
    fn parts() -> Vec<FieldMeta> {
        vec![
            FieldMeta::string("surname", "Прізвище").required(),
            FieldMeta::string("given", "Ім'я"),
        ]
    }
    fn from_parts(parts: &Row) -> Result<Self> {
        Ok(Name {
            surname: parts.req_str("surname", "Прізвище")?,
            given: parts.opt_str("given").unwrap(),
            text: None,
        })
    }
    fn from_text(text: &str) -> Self {
        Name {
            text: Some(text.to_string()),
            ..Name::default()
        }
    }
    fn to_parts(&self) -> Row {
        let mut r = Row::new();
        if !self.surname.is_empty() {
            r.put("surname", &self.surname);
        }
        if let Some(g) = &self.given {
            r.put("given", g);
        }
        r
    }
    fn presentation(&self) -> String {
        match (&self.text, &self.given) {
            (Some(t), _) => t.clone(),
            (None, Some(g)) => format!("{} {g}", self.surname),
            (None, None) => self.surname.clone(),
        }
    }
    fn stored_text(&self) -> Option<String> {
        self.text.clone()
    }
}

engine::composite_value!(Name);

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Person {
    #[field(label = "ПІБ")]
    name: Option<Name>,
}

#[test]
fn a_composite_field_reads_the_parts_or_the_old_string() {
    let meta = &Person::field_metas()[0];
    assert_eq!(meta.kind, engine::meta::FieldKind::Composite);
    assert_eq!(meta.parts.len(), 2);
    assert_eq!(meta.semantic, Some(engine::meta::FieldSemantic::PersonName));
    // The old string: unparsed text, printed and stored as it is.
    let p = Person::read(&row(json!({"name": "Іваненко І. І."}))).unwrap();
    let old = p.name.unwrap();
    assert_eq!(old.presentation(), "Іваненко І. І.");
    assert_eq!(write_composite(&old), json!("Іваненко І. І."));
    // When the client sends an object, `presentation` and the `…$` keys are dropped.
    let p = Person::read(&row(json!({"name": {
        "surname": "Іваненко", "given": "Іван", "given$": "x", "presentation": "stale"
    }})))
    .unwrap();
    let n = p.name.unwrap();
    assert_eq!(n.presentation(), "Іваненко Іван");
    assert_eq!(
        write_composite(&n),
        json!({"surname": "Іваненко", "given": "Іван", "presentation": "Іваненко Іван"})
    );
    // If every part is blank, there is no value.
    let p = Person::read(&row(json!({"name": {"surname": null, "given": ""}}))).unwrap();
    assert_eq!(p.name, None);
    // The error of a part is bound to `<field>.<part>`.
    let err = Person::read(&row(json!({"name": {"given": "Іван"}}))).unwrap_err();
    let Error::Validation { messages } = err else {
        panic!()
    };
    assert_eq!(messages[0].field, "name.surname");
    assert_eq!(messages[0].message, "Не заповнено поле «Прізвище»");
}

/// The general code shows a composite value by its presentation («Складене значення
/// в загальному коді»): the search of a catalog, the history of changes.
#[test]
fn the_general_code_shows_a_composite_value_by_its_presentation() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.catalog(
                engine::meta::CatalogTypeMeta::new("test_person", "Особа", "Особи")
                    .search_by(&["code", "name", "person"])
                    .fields(vec![engine::typed::composite_meta::<Name>("person", "ПІБ")]),
            );
        })
        .configure_core(|c| {
            c.composite::<Name>();
        })
        .build();
    t.ok(
        "catalog.save",
        json!({"type": "test_person", "item": {"name": "Картка 1",
            "data": {"person": {"surname": "Шевчук", "given": "Остап"}}}}),
    );
    t.ok(
        "catalog.save",
        json!({"type": "test_person", "item": {"name": "Картка 2",
            "data": {"person": "Коваль О. О."}}}),
    );
    let names = |t: &mut TestApp, search: &str| -> Vec<String> {
        let v = t.ok(
            "catalog.list",
            json!({"type": "test_person", "search": search}),
        );
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["name"].as_str().unwrap().to_string())
            .collect()
    };
    // Search matches the single line made of the parts, not the keys of its JSON.
    assert_eq!(names(&mut t, "Шевчук Остап"), vec!["Картка 1"]);
    assert!(names(&mut t, "surname").is_empty());
    // An old string of the field as it is.
    assert_eq!(names(&mut t, "Коваль"), vec!["Картка 2"]);
    // The history of changes shows «Було / Стало» by the presentation.
    t.read(|ctx| {
        let v = json!({"surname": "Шевчук", "given": "Остап", "presentation": "Шевчук Остап"});
        assert_eq!(
            engine::platform::audit::diff::value_text(ctx, None, &v),
            "Шевчук Остап"
        );
        Ok(())
    });
}

// --- the rule «тіло відповідає структурі», the typed storage ----------------------------------

#[derive(DocFields, Debug, Clone, PartialEq)]
struct TestHeader {
    #[field(label = "Сума")]
    amount: Amount,
    #[field(label = "Примітка")]
    note: Option<String>,
}

engine::typed_document!(TestDoc => header = TestHeader);

fn typed_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new(TestDoc::CODE, "Тест", "Тести", "test")
                        .writes_entries()
                        .header_of::<TestHeader>(),
                    |_ctx, doc| {
                        let h = TestHeader::read(&doc.header)?;
                        let mut set = MovementSet::new();
                        set.entry(GlEntry::new("949", "719", h.amount));
                        Ok(set)
                    },
                )
                .checked(),
            )
            .typed::<TestDoc>();
        })
        .build()
}

fn body_findings(t: &mut TestApp) -> Vec<Value> {
    rule_findings(t, "engine.body_matches_structure")
}

fn rule_findings(t: &mut TestApp, rule: &str) -> Vec<Value> {
    let r = t.ok("integrity.start", json!({}));
    ["violations", "findings"]
        .iter()
        .flat_map(|l| {
            r[*l]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(move |mut v| {
                    v["list"] = json!(l);
                    v
                })
        })
        .filter(|v| v["code"] == rule || v["rule"] == rule)
        .collect()
}

#[test]
fn a_body_that_does_not_match_its_structure_is_reported() {
    let mut t = typed_app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        TestDoc::CODE,
        org,
        "2026-03-10",
        json!({"amount": "10"}),
        json!({}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc, "post": true}));
    assert!(body_findings(&mut t).is_empty());
    let id: kernel::Id = serde_json::from_value(saved["id"].clone()).unwrap();
    let r: Ref<TestDoc> = Ref::new(id);
    let loaded = t.read(|ctx| ctx.load(r));
    assert_eq!(loaded.header.amount, "10".parse().unwrap());
    // Another program removes the amount of the posted document.
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute_batch(
                "UPDATE pri_core_documents SET body = json_remove(body, '$.header.amount')",
            )
        })?;
        Ok(())
    });
    let found = body_findings(&mut t);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(
        found[0]["message"]
            .as_str()
            .unwrap()
            .contains("amount: Не заповнено поле «Сума»"),
        "{:#}",
        found[0]
    );
    // The accountant corrects it: a violation of the outcome BUSINESS, not a defect of the program.
    assert_eq!(found[0]["list"], json!("violations"), "{:#}", found[0]);
    assert!(rule_findings(&mut t, "engine.draft_body_matches_structure").is_empty());
    // A draft with a value that does not read: a warning of the drafts' rule only.
    let draft = t.doc_json(
        TestDoc::CODE,
        org,
        "2026-03-11",
        json!({"amount": "5"}),
        json!({}),
    );
    t.ok("doc.save", json!({"doc": draft}));
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn().execute_batch(
                "UPDATE pri_core_documents SET body = json_set(body, '$.header.amount', 'пять') WHERE status = 'DRAFT'",
            )
        })?;
        Ok(())
    });
    let drafts = rule_findings(&mut t, "engine.draft_body_matches_structure");
    assert_eq!(drafts.len(), 1, "{drafts:#?}");
    assert_eq!(drafts[0]["list"], json!("findings"), "{:#}", drafts[0]);
    assert_eq!(body_findings(&mut t).len(), 1);
}

/// A stored body with a part of the wrong shape (the header is not an object; the database itself
/// rejects text that is not JSON) is a damaged row: `doc.get` fails with a plain description of
/// what is damaged instead of returning an empty document. The message quotes neither the stored
/// text nor the parser.
#[test]
fn a_damaged_body_is_an_error_in_words_not_an_empty_document() {
    let mut t = typed_app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        TestDoc::CODE,
        org,
        "2026-03-10",
        json!({"amount": "10"}),
        json!({}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc}));
    t.write(|ctx| {
        engine::testing::unguarded(|| {
            ctx.test_conn()
                .execute_batch(r#"UPDATE pri_core_documents SET body = '{"header": ["таємне"]}'"#)
        })?;
        Ok(())
    });
    let err = t.err("doc.get", json!({"id": saved["id"]}));
    assert!(
        err.message
            .contains("пошкоджений запис бази (тіло документа)"),
        "{}",
        err.message
    );
    assert!(!err.message.contains("таємне"), "{}", err.message);
    assert!(!err.message.contains("Conversion error"), "{}", err.message);
}

#[test]
fn a_typed_document_is_saved_through_its_structure() {
    let mut t = typed_app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        TestDoc::CODE,
        org,
        "2026-03-10",
        json!({"amount": "10"}),
        json!({}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc}));
    let id: kernel::Id = serde_json::from_value(saved["id"].clone()).unwrap();
    let mut d = t.read(|ctx| ctx.load(Ref::<TestDoc>::new(id)));
    d.header.note = Some("Перевірено".into());
    let stored = t.write(|tx| tx.save(&d));
    assert_eq!(stored.header["note"], json!("Перевірено"));
    assert_eq!(stored.header["amount"], json!("10.00"));
}

// --- markers of closing steps and calculators ---------------------------------------------------

engine::closing_step_kind!(TestStep = "test_step");
engine::calculator_kind!(TestCalc = "test_calc");

#[test]
fn the_markers_of_steps_and_calculators_carry_their_codes() {
    use engine::calc::CalculatorKind;
    use engine::closing::StepKind;
    const AFTER: &[&str] = &[TestStep::CODE];
    assert_eq!(AFTER, ["test_step"]);
    assert_eq!(TestCalc::CODE, "test_calc");
}
