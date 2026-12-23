//! Additions to report rows and register records: a column's type as `ColumnKind`, report totals as
//! a structure of its row's columns (`ReportTotals`), an amount in a currency as a column and the
//! attributes of a movement (`#[attr]`).

use chrono::NaiveDate;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::registers::{MovementQuery, ResValue};
use engine::report::{Column, ColumnKind, ReportResult};
use engine::testing::{FnDocument, TestApp};
use engine::typed::*;
use kernel::{CurAmount, Currency};
use pretty_assertions::assert_eq;
use serde_json::json;

// --- the report row and its totals -------------------------------------------------------------

#[derive(ReportRow, Debug, Clone, PartialEq)]
struct SettlementRow {
    #[column(label = "Дата")]
    date: NaiveDate,
    #[column(label = "Зміст", kind = ColumnKind::Text)]
    content: String,
    #[column(label = "Валюта")]
    currency: Option<String>,
    #[column(label = "Сума у валюті", currency_of(Self::F.currency))]
    cur_amount: Option<CurAmount>,
    #[column(label = "Сума, грн")]
    amount: Amount,
}

#[derive(ReportTotals, Debug, Clone, PartialEq)]
#[totals(of = SettlementRow)]
struct SettlementTotals {
    amount: Amount,
    cur_amount: Option<CurAmount>,
}

#[test]
fn a_column_has_a_kind_and_the_totals_are_the_columns_of_the_row() {
    assert_eq!(ColumnKind::Text.code(), "text");
    assert_eq!(
        SettlementRow::columns(),
        vec![
            Column::new("date", "Дата", "date"),
            Column::of_kind("content", "Зміст", ColumnKind::Text),
            Column::new("currency", "Валюта", "string"),
            Column::new("curAmount", "Сума у валюті", "amount").currency_of("currency"),
            Column::new("amount", "Сума, грн", "amount"),
        ]
    );
    let usd = CurAmount::parse_in("100", Currency::USD).unwrap();
    let r = SettlementRow {
        date: NaiveDate::from_ymd_opt(2026, 3, 10).unwrap(),
        content: "Оплата".into(),
        currency: Some("USD".into()),
        cur_amount: Some(usd),
        amount: Amount::from_int(4125),
    };
    let cells = r.cells();
    assert_eq!(cells["curAmount"], json!("100.00"));
    assert_eq!(cells["currency"], json!("USD"));

    let mut result = ReportResult::new("Розрахунки", "", SettlementRow::columns());
    result.set_totals(&SettlementTotals {
        amount: Amount::from_int(4125),
        cur_amount: Some(usd),
    });
    assert_eq!(
        serde_json::to_value(&result.totals).unwrap(),
        json!({"amount": "4125.00", "curAmount": "100.00"})
    );
}

// --- the attributes of a movement --------------------------------------------------------------

#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "test_attrs", label = "Атрибути (тест)", turnover)]
struct VatLike {
    #[dim(label = "Контрагент")]
    counterparty: Ref<Counterparty>,
    #[resource(label = "ПДВ")]
    vat: Amount,
    #[attr(rename = "vatRate")]
    vat_rate: Option<String>,
    #[attr(default)]
    revaluation: bool,
}

/// The attributes a reader expects in every movement (`#[attr(always)]`): the data of a sold
/// service line, that is, its rate and exemption, blank or not.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "test_attrs_always", label = "Атрибути завжди (тест)", turnover)]
struct SaleLike {
    #[dim(label = "Контрагент")]
    counterparty: Ref<Counterparty>,
    #[resource(label = "Сума")]
    amount: Amount,
    #[attr(always)]
    rate: String,
    #[attr(always)]
    exempt: String,
}

#[test]
fn an_attribute_always_written_is_written_blank() {
    let rec = SaleLike {
        counterparty: Ref::new(kernel::Id::new()),
        amount: Amount::from_int(100),
        rate: "20".into(),
        exempt: String::new(),
    };
    // Both keys are written, the blank one too, which matches the JSON of `ServiceSaleData`
    // (mod-trade).
    assert_eq!(
        rec.receipt().attrs,
        Some(json!({"rate": "20", "exempt": ""}))
    );
}

engine::document_kind!(AttrsDoc = "test_attrs_doc");

#[test]
fn the_attributes_of_a_movement_are_fields_of_the_record() {
    let cp = kernel::Id::new();
    let rec = VatLike {
        counterparty: Ref::new(cp),
        vat: Amount::from_int(200),
        vat_rate: Some("20".into()),
        revaluation: false,
    };
    let mv = rec.receipt();
    // The default is not written, so the JSON matches a hand-written `.attrs(json!({…}))`.
    assert_eq!(mv.attrs, Some(json!({"vatRate": "20"})));
    assert_eq!(
        mv.values,
        vec![("vat".to_string(), ResValue::Amount(Amount::from_int(200)))]
    );
    let bare = VatLike {
        vat_rate: None,
        ..rec.clone()
    };
    assert_eq!(bare.receipt().attrs, None);

    // Stored and read back with the attributes.
    let mut t = TestApp::builder()
        .configure(|m| {
            m.register(VatLike::register_def());
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new(AttrsDoc::CODE, "Тест", "Тести", "test")
                        .moves(&[VatLike::CODE])
                        .field(engine::meta::FieldMeta::reference(
                            "counterparty",
                            "Контрагент",
                            "counterparty",
                        )),
                    |_ctx, doc| {
                        let cp = doc.header.req_id("counterparty", "Контрагент")?;
                        let mut set = MovementSet::new();
                        set.movement(
                            VatLike {
                                counterparty: Ref::new(cp),
                                vat: Amount::from_int(200),
                                vat_rate: Some("20".into()),
                                revaluation: true,
                            }
                            .receipt(),
                        );
                        Ok(set)
                    },
                )
                .checked(),
            );
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Покупець");
    t.post_doc(
        AttrsDoc::CODE,
        org,
        "2026-03-10",
        json!({"counterparty": cp}),
        json!({}),
    );
    let got = t.read(|ctx| ctx.movements_of::<VatLike>(MovementQuery::new("", org)));
    assert_eq!(got.len(), 1);
    assert_eq!(
        got[0].1,
        VatLike {
            counterparty: Ref::new(cp),
            vat: Amount::from_int(200),
            vat_rate: Some("20".into()),
            revaluation: true,
        }
    );
    // A balance row has no attributes.
    let row = &got[0].0.row;
    assert_eq!(VatLike::from_reg_row(row).unwrap().vat_rate, None);
}

// --- writing keeps the same JSON -----------------------------------------

#[derive(DocFields, Debug, Clone, PartialEq)]
struct Flags {
    #[field(label = "Переоцінка")]
    revaluation: bool,
    /// The hand code always wrote it: `false` too.
    #[field(label = "Без ПДВ", explicit)]
    no_vat: bool,
    #[field(label = "Сума", default, explicit)]
    sum: Amount,
    #[field(label = "Примітка")]
    note: Option<String>,
}

#[test]
fn the_writing_keeps_the_order_of_the_keys_and_an_explicit_field_writes_false() {
    let mut row = serde_json::json!({"a": 1, "note": "x", "b": 2, "c": 3})
        .as_object()
        .cloned()
        .unwrap();
    // Removing a key keeps the order of the others (not the swap of `remove`).
    row.unset(Flags::F.note);
    assert_eq!(
        row.keys().map(String::as_str).collect::<Vec<_>>(),
        ["a", "b", "c"]
    );
    let mut row2 = serde_json::json!({"a": 1, "note": "x", "b": 2})
        .as_object()
        .cloned()
        .unwrap();
    Flags {
        revaluation: false,
        no_vat: false,
        sum: Amount::ZERO,
        note: None,
    }
    .write(&mut row2);
    // `revaluation` (not explicit): a missing key stays missing; `noVat` and `sum` (explicit):
    // written.
    assert_eq!(
        serde_json::Value::Object(row2.clone()),
        json!({"a": 1, "b": 2, "noVat": false, "sum": "0.00"})
    );
    // An unchanged stored value is kept as it is.
    let mut row3 = serde_json::json!({"noVat": "так", "sum": 0})
        .as_object()
        .cloned()
        .unwrap();
    Flags::read(&row3).unwrap().write(&mut row3);
    assert_eq!(
        serde_json::Value::Object(row3.clone()),
        json!({"noVat": "так", "sum": 0})
    );
    // one field
    let mut one = Row::new();
    one.write(Flags::F.revaluation, false);
    assert!(one.is_empty());
    one.write_explicit(Flags::F.revaluation, false);
    assert_eq!(
        serde_json::Value::Object(one),
        json!({"revaluation": false})
    );
}
