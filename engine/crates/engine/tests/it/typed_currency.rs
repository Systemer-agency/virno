//! A currency amount as a field and a resource:
//! `#[field(currency_of = Self::F.<field>)] amount: CurAmount` reads the number with the currency
//! from a reference to a currency, from an object that has a currency (a contract, a bank account)
//! or from a code. It writes only the number (the same JSON), and `App::build` checks the currency
//! field.

use engine::kinds::{BankAccount, Contract, Currency as CurrencyItem, Division};
use engine::meta::{Condition, FieldMeta};
use engine::prelude::*;
use engine::registers::{RegRow, ResValue};
use engine::testing::{FnDocument, TestApp};
use engine::typed::*;
use kernel::{CurAmount, Currency};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

fn row(v: Value) -> Row {
    v.as_object().cloned().unwrap()
}

fn usd(s: &str) -> CurAmount {
    CurAmount::parse_in(s, Currency::USD).unwrap()
}

fn uah(s: &str) -> CurAmount {
    CurAmount::parse_in(s, Currency::UAH).unwrap()
}

// --- the structures ---------------------------------------------------------------------------

#[derive(DocFields, Debug, Clone, PartialEq)]
struct FxHeader {
    #[field(label = "Договір")]
    contract: Option<Ref<Contract>>,
    /// Derived: the currency of the contract (no `currencyOf` in the metadata).
    #[field(label = "Сума", currency_of = Self::F.contract)]
    amount: CurAmount,
    #[field(label = "Валюта")]
    currency: Option<Ref<CurrencyItem>>,
    /// A reference to a currency: `currencyOf` as `FieldMeta::currency_of` wrote it.
    #[field(label = "Сума у валюті", currency_of(Self::F.currency))]
    cur_amount: Option<CurAmount>,
    #[field(label = "Аванс", default, currency_of = Self::F.contract)]
    advance: CurAmount,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct FxLine {
    #[field(label = "Кількість")]
    qty: Qty,
    /// A row amount in the currency of the header's contract.
    #[field(label = "Сума", currency_of = FxHeader::F.contract)]
    sum: CurAmount,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
struct FxTables {
    #[table(label = "Товари")]
    goods: Vec<FxLine>,
}

#[derive(DocTotals, Debug, Clone, PartialEq)]
struct FxTotals {
    #[field(label = "Всього", default, currency_of = FxHeader::F.contract)]
    total: CurAmount,
}

engine::document_kind!(FxDoc = "test_fx_doc");
engine::typed_document!(FxDoc => header = FxHeader, tables = FxTables, totals = FxTotals);

fn fx_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new(FxDoc::CODE, "Тест", "Тести", "test")
                        .header_of::<FxHeader>()
                        .tables_of::<FxTables>()
                        .totals_of::<FxTotals>(),
                    |_ctx, _doc| Ok(MovementSet::new()),
                )
                .checked(),
            )
            .typed::<FxDoc>();
        })
        .build()
}

#[test]
fn the_metadata_of_an_amount_in_a_currency_is_that_of_the_builders() {
    assert_eq!(
        FxHeader::field_metas(),
        vec![
            FieldMeta::reference("contract", "Договір", "contract"),
            FieldMeta::amount("amount", "Сума").required(),
            FieldMeta::reference("currency", "Валюта", "currency"),
            FieldMeta::amount("curAmount", "Сума у валюті").currency_of("currency"),
            FieldMeta::amount("advance", "Аванс"),
        ]
    );
    let metas = FxHeader::field_metas();
    assert_eq!(
        metas[1].typed.currency_source(),
        Some(CurrencySource {
            key: "contract",
            field: CurrencyField::Object("contract")
        })
    );
    assert_eq!(
        metas[3].typed.currency_source(),
        Some(CurrencySource {
            key: "currency",
            field: CurrencyField::Currency
        })
    );
}

#[test]
fn an_amount_reads_the_currency_of_its_field_and_writes_the_number_only() {
    let mut t = fx_app();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Покупець");
    let usd_id = t.currency("USD");
    let eur_id = t.currency("EUR");
    let contract = t.catalog(
        "contract",
        "Договір у USD",
        json!({"org": org, "counterparty": cp, "kind": "SALE", "currency": usd_id}),
    );
    let header = row(json!({
        "contract": contract.to_string(),
        "amount": "1250,5",
        "currency": eur_id.to_string(),
        "curAmount": 10,
    }));
    let h = t.read(|ctx| FxHeader::read_in(&header, &ctx.currencies()));
    assert_eq!(h.amount, usd("1250.50"));
    assert_eq!(
        h.cur_amount,
        Some(CurAmount::parse_in("10", Currency::EUR).unwrap())
    );
    // A blank amount is zero in the currency of the field.
    assert_eq!(h.advance, usd("0"));

    // The JSON is the same: nothing changed, so nothing is written (the number stays a number).
    let mut written = header.clone();
    h.write(&mut written);
    assert_eq!(written, header);
    // A changed amount is the number only.
    let mut h2 = h.clone();
    h2.amount = usd("99");
    h2.write(&mut written);
    assert_eq!(written["amount"], json!("99.00"));
    assert_eq!(written["contract"], json!(contract.to_string()));

    // A blank currency field means the hryvnia, even without the database.
    let plain = row(json!({"amount": "5"}));
    let h = FxHeader::read(&plain).unwrap();
    assert_eq!(h.amount, uah("5"));
    assert_eq!(h.cur_amount, None);

    // A filled one is not read as hryvnias silently.
    let err = FxHeader::read(&header).unwrap_err().to_string();
    assert!(err.contains("read_in"), "{err}");
    let draft = FxHeader::read_draft(&header);
    assert_eq!(draft.value.amount, None);
    assert!(!draft.is_clean());

    // A draft with the database.
    let d = t.read(|ctx| Ok(FxHeader::read_draft_in(&header, &ctx.currencies())));
    assert!(d.is_clean(), "{:?}", d.problems);
    assert_eq!(d.value.amount, Some(usd("1250.50")));

    // required: the text of `Fields`
    let err = t
        .read(|ctx| Ok(FxHeader::read_in(&row(json!({})), &ctx.currencies())))
        .unwrap_err();
    assert_eq!(err.to_string(), "Не заповнено поле «Сума»");
}

#[test]
fn a_contract_without_a_currency_is_the_hryvnia() {
    let mut t = fx_app();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Покупець");
    let contract = t.contract(org, engine::typed::Ref::new(cp), "SALE");
    let header = row(json!({"contract": contract.to_string(), "amount": "7"}));
    let h = t.read(|ctx| FxHeader::read_in(&header, &ctx.currencies()));
    assert_eq!(h.amount, uah("7"));
}

/// Writing one amount in a currency by its identifier (`TypedRow::write_cur`) stores only the
/// number, as writing the structure does; the same amount keeps the stored JSON, and `None` removes
/// it.
#[test]
fn one_amount_in_a_currency_is_written_by_its_identifier() {
    let mut header = row(json!({"contract": "x", "amount": "12.5"}));
    header.write_cur(FxHeader::F.amount, usd("12.50"));
    assert_eq!(header.get("amount"), Some(&json!("12.5")));
    header.write_cur(FxHeader::F.amount, usd("40"));
    header.write_cur_opt(FxHeader::F.cur_amount, Some(uah("3.1")));
    assert_eq!(
        header,
        row(json!({"contract": "x", "amount": "40.00", "curAmount": "3.10"}))
    );
    header.write_cur_opt(FxHeader::F.cur_amount, None);
    assert_eq!(header.get("curAmount"), None);
}

#[test]
fn the_rows_and_the_totals_take_the_currency_of_the_header() {
    let mut t = fx_app();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Покупець");
    let usd_id = t.currency("USD");
    let contract = t.catalog(
        "contract",
        "Договір у USD",
        json!({"org": org, "counterparty": cp, "kind": "SALE", "currency": usd_id}),
    );
    let doc = t.doc_json(
        FxDoc::CODE,
        org,
        "2026-03-10",
        json!({"contract": contract, "amount": "100"}),
        json!({"goods": [{"qty": "1", "sum": "60"}, {"qty": "2", "sum": "40"}]}),
    );
    let saved = t.ok("doc.save", json!({"doc": doc}));
    let id: kernel::Id = serde_json::from_value(saved["id"].clone()).unwrap();
    let mut stored = t.read(|ctx| ctx.document(&id));
    stored.totals.insert("total".into(), json!("100.00"));

    let d = t.read(|ctx| doc_in::<FxDoc>(stored.clone(), &ctx.currencies()));
    assert_eq!(d.header.amount, usd("100"));
    assert_eq!(d.tables.goods[1].sum, usd("40"));
    assert_eq!(d.totals.total, usd("100"));
    let goods = t.read(|ctx| stored.table_in(FxTables::F.goods, &ctx.currencies()));
    assert_eq!(goods[0].sum, usd("60"));
    let totals: FxTotals = t.read(|ctx| stored.totals_in(&ctx.currencies()));
    assert_eq!(totals.total, usd("100"));
    // `ctx.load` supplies the currencies itself.
    let loaded = t.read(|ctx| ctx.load(Ref::<FxDoc>::new(id)));
    assert_eq!(loaded.tables.goods[0].sum, usd("60"));

    // The rule «тіло відповідає структурі» reads it with the database.
    let problems = t.read(|ctx| {
        Ok(engine::typed::bodies::body_problems_in(
            ctx.app(),
            &stored,
            &ctx.currencies(),
        ))
    });
    assert_eq!(problems, Some(vec![]));
    let changed = t.read(|ctx| {
        Ok(engine::typed::bodies::roundtrip_problems_in(
            ctx.app(),
            &stored,
            &ctx.currencies(),
        ))
    });
    assert_eq!(changed, Some(vec![]));
}

// --- a code, an operation ---------------------------------------------------------------------

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ByCode {
    #[field(label = "Код валюти")]
    code: Option<Currency>,
    #[field(label = "Сума", currency_of = Self::F.code)]
    amount: Option<CurAmount>,
}

#[test]
fn a_code_of_a_currency_reads_without_the_database() {
    let r = ByCode::read(&row(json!({"code": "usd", "amount": "3"}))).unwrap();
    assert_eq!(r.amount, Some(usd("3")));
    let err = ByCode::read(&row(json!({"code": "ДОЛ", "amount": "3"})))
        .unwrap_err()
        .to_string();
    assert!(err.contains("ISO 4217"), "{err}");
}

#[derive(DocOperation, Debug, Clone, PartialEq)]
enum PayOp {
    #[op(code = "SUPPLIER", label = "Оплата постачальнику")]
    Supplier {
        #[field(label = "Договір")]
        contract: Ref<Contract>,
        #[field(label = "Сума", currency_of = Self::F.contract)]
        sum: CurAmount,
    },
    #[op(code = "OTHER", label = "Інше")]
    Other { sum: Option<CurAmount> },
}

#[test]
fn a_field_of_an_operation_is_an_amount_in_a_currency_too() {
    assert_eq!(
        PayOp::variant_metas("operation"),
        vec![
            FieldMeta::reference("contract", "Договір", "contract")
                .visible_when(Condition::field_in("operation", &["SUPPLIER"]))
                .required_when(Condition::field_in("operation", &["SUPPLIER"])),
            FieldMeta::amount("sum", "Сума")
                .visible_when(Condition::field_in("operation", &["SUPPLIER", "OTHER"]))
                .required_when(Condition::field_in("operation", &["SUPPLIER"])),
        ]
    );
    let mut t = fx_app();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Постачальник");
    let usd_id = t.currency("USD");
    let contract = t.catalog(
        "contract",
        "Договір у USD",
        json!({"org": org, "counterparty": cp, "kind": "PURCHASE", "currency": usd_id}),
    );
    let r = row(json!({"operation": "SUPPLIER", "contract": contract.to_string(), "sum": "12"}));
    let op = t.read(|ctx| {
        let mut errors = Vec::new();
        let op = PayOp::read_op_in(&r, "operation", "Вид", &ctx.currencies(), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        Ok(op)
    });
    assert_eq!(
        op,
        Some(PayOp::Supplier {
            contract: Ref::new(contract),
            sum: usd("12")
        })
    );
}

// --- a resource of a register -----------------------------------------------------------------

#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "test_fx_settlements", label = "Розрахунки (тест)", balance)]
struct FxMove {
    #[dim(label = "Договір")]
    contract: Ref<Contract>,
    #[resource(label = "Сума, грн")]
    amount: Amount,
    #[resource(label = "Сума у валюті", currency_of = Self::F.contract)]
    cur_amount: CurAmount,
}

#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "test_fx_cash", label = "Гроші (тест)", balance)]
struct CashMoveByCode {
    #[dim(label = "Валюта")]
    currency: Currency,
    #[resource(label = "Сума у валюті", currency_of = Self::F.currency)]
    cur_amount: CurAmount,
}

#[test]
fn a_resource_in_a_currency_is_the_number_with_the_currency_of_a_dimension() {
    let def = FxMove::register_def();
    assert_eq!(def.resources[1].currency_of.as_deref(), Some("contract"));
    let contract = kernel::Id::new();
    let mv = FxMove {
        contract: Ref::new(contract),
        amount: Amount::from_int(4125),
        cur_amount: usd("100"),
    }
    .receipt();
    assert_eq!(
        mv.values,
        vec![
            (
                "amount".to_string(),
                ResValue::Amount(Amount::from_int(4125))
            ),
            (
                "curAmount".to_string(),
                ResValue::Amount(Amount::from_int(100))
            ),
        ]
    );
    // A code dimension: without the database.
    let def = CashMoveByCode::register_def();
    assert_eq!(def.resources[0].currency_of.as_deref(), Some("currency"));
    let r = RegRow {
        dims: vec![("currency".into(), Some("USD".into()))],
        values: vec![("curAmount".into(), ResValue::Amount(Amount::from_int(7)))],
    };
    assert_eq!(
        CashMoveByCode::from_reg_row(&r).unwrap(),
        CashMoveByCode {
            currency: Currency::USD,
            cur_amount: usd("7")
        }
    );
    // A reference dimension: the currency of the contract from the database.
    let mut t = fx_app();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Покупець");
    let usd_id = t.currency("USD");
    let contract = t.catalog(
        "contract",
        "Договір у USD",
        json!({"org": org, "counterparty": cp, "kind": "SALE", "currency": usd_id}),
    );
    let r = RegRow {
        dims: vec![("contract".into(), Some(contract.to_string()))],
        values: vec![
            ("amount".into(), ResValue::Amount(Amount::from_int(4125))),
            ("curAmount".into(), ResValue::Amount(Amount::from_int(100))),
        ],
    };
    let rec = t.read(|ctx| FxMove::from_reg_row_in(&r, &ctx.currencies()));
    assert_eq!(rec.cur_amount, usd("100"));
    assert!(FxMove::from_reg_row(&r).is_err());
}

// --- what App::build refuses ------------------------------------------------------------------

struct Probe(fn(&mut ModuleBuilder<'_>));

impl Module for Probe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("probe", "probe")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

fn build_error(register: fn(&mut ModuleBuilder<'_>)) -> String {
    match AppBuilder::new()
        .platform(engine::EngineModule)
        .module(Probe(register))
        .db_path(":memory:")
        .build()
    {
        Ok(_) => panic!("the application was built"),
        Err(e) => e.to_string(),
    }
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ByDivision {
    // A card without a currency (the counterparty has «Валюта розрахунків»).
    #[field(label = "Підрозділ")]
    division: Option<Ref<Division>>,
    #[field(label = "Сума", currency_of = Self::F.division)]
    amount: Option<CurAmount>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct BareHeader {
    #[field(label = "Примітка")]
    note: Option<String>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ContractLine {
    #[field(label = "Договір")]
    contract: Option<Ref<Contract>>,
    #[field(label = "Сума", currency_of = FxHeader::F.contract)]
    sum: Option<CurAmount>,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
struct ContractTables {
    #[table(label = "Рядки")]
    rows: Vec<ContractLine>,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
struct OrphanTables {
    #[table(label = "Рядки")]
    goods: Vec<FxLine>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct WithAccount {
    #[field(label = "Рахунок")]
    bank_account: Option<Ref<BankAccount>>,
    #[field(label = "Сума", currency_of = Self::F.bank_account)]
    amount: Option<CurAmount>,
}

fn probe_doc<H: FieldSet>(code: &str) -> DocumentTypeMeta {
    DocumentTypeMeta::new(code, "Проба", "Проби", "test").header_of::<H>()
}

fn fn_doc(meta: DocumentTypeMeta) -> FnDocument {
    FnDocument::new(meta, |_ctx, _doc| Ok(MovementSet::new()))
}

#[test]
fn app_build_checks_the_currency_field_of_an_amount() {
    // A card without a currency.
    let e = build_error(|app| {
        app.document(fn_doc(probe_doc::<ByDivision>("probe_div")));
    });
    assert!(
        e.contains("the card of `division` has no field `currency`"),
        "{e}"
    );
    // A row amount in the currency of a field of the header the document does not have.
    let e = build_error(|app| {
        app.document(fn_doc(
            probe_doc::<BareHeader>("probe_orphan").tables_of::<OrphanTables>(),
        ));
    });
    assert!(
        e.contains("the amount `sum` is in the currency of the unknown field `contract`"),
        "{e}"
    );
    // The field in both the row and the header.
    let e = build_error(|app| {
        app.document(fn_doc(
            probe_doc::<FxHeader>("probe_both").tables_of::<ContractTables>(),
        ));
    });
    assert!(e.contains("a field of both the row and the header"), "{e}");
    // The totals: their header is that of the typed document.
    let e = build_error(|app| {
        app.document(fn_doc(probe_doc::<BareHeader>("test_fx_totals")))
            .typed::<TotalsOnly>();
    });
    assert!(
        e.contains("totals: the amount `total` is in the currency of the unknown field `contract`"),
        "{e}"
    );
    // A bank account has a currency: it builds.
    let _ = TestApp::builder()
        .configure(|m| {
            m.document(fn_doc(probe_doc::<WithAccount>("probe_bank")));
        })
        .build();
}

engine::document_kind!(TotalsOnly = "test_fx_totals");
engine::typed_document!(TotalsOnly => header = BareHeader, totals = FxTotals);
