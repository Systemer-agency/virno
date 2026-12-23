//! Aggregates (`engine::typed::aggregate`): the invariants of a document type and a catalog type on
//! their structures run in the save pipeline with the generic checks (every error at once, 1001,
//! with field paths); the typed storage `ctx.find::<K>(…)`, `tx.save(&Doc::new(…))`,
//! `tx.save(&Card::new_in(…))`; and the «на підставі» factory `FromBasis`, registered for
//! `doc.new {basedOn}`.

use engine::catalog::CatalogFilter;
use engine::kinds::Counterparty;
use engine::meta::base_date::BaseDate;
use engine::prelude::*;
use engine::testing::{FnDocument, RpcError, TestApp};
use engine::typed::*;
use serde_json::{Value, json};

engine::document_kind!(AggAct = "t_agg_act");
engine::document_kind!(AggReturn = "t_agg_return");
engine::catalog_kind!(AggPlace = "t_agg_place");

/// The header of both documents.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct ActHeader {
    #[field(label = "Контрагент")]
    counterparty: Ref<Counterparty>,
    #[field(label = "Місце")]
    place: Option<Ref<AggPlace>>,
    #[field(label = "Строк")]
    term: Option<Date>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ActLine {
    #[field(label = "Кількість")]
    qty: Qty,
    #[field(label = "Ціна")]
    price: Price,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
struct ActTables {
    #[table(label = "Цінності")]
    goods: Vec<ActLine>,
}

engine::typed_document!(AggAct => header = ActHeader, tables = ActTables);
engine::typed_document!(AggReturn => header = ActHeader, tables = ActTables);

#[derive(CatalogFields, Debug, Clone, PartialEq)]
struct PlaceData {
    #[field(label = "Місткість")]
    capacity: Option<Qty>,
}

engine::typed_catalog!(AggPlace => PlaceData);

/// The act's invariants run on its draft, where every field may be blank, so their errors come with
/// the generic errors.
impl DocInvariants for AggAct {
    type Reading = DocDraft<AggAct>;
    fn check_reads(
        doc: &Self::Reading,
        _r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let goods = ActTables::F.goods;
        if doc.tables.goods.is_empty() {
            errors.push(FieldError::new(
                goods.name(),
                "Додайте хоча б одну цінність",
            ));
        }
        for (i, l) in doc.tables.goods.iter().enumerate() {
            if !l.qty.unwrap_or(Qty::ZERO).is_positive() {
                errors.push(goods.row_error(
                    i,
                    ActLine::F.qty,
                    "кількість має бути більшою за нуль",
                ));
            }
        }
        if doc.header.term.is_some_and(|t| t < doc.doc.date) {
            errors.push(ActHeader::F.term.error("Строк раніший за дату акта"));
        }
        Ok(())
    }
}

/// The return's invariants are strict: a document that cannot be read is rejected by reading it, so
/// the invariants see only a complete one.
impl DocInvariants for AggReturn {
    type Reading = Doc<AggReturn>;
    fn check_reads(
        doc: &Self::Reading,
        r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        if let Some(place) = doc.header.place {
            // The typed storage reads through `&dyn PostingReads` as through `&ReadCtx`.
            let card = r.load(place)?;
            let total: Qty = doc.tables.goods.iter().map(|l| l.qty).sum();
            if card.data.capacity.is_some_and(|c| total > c) {
                errors.push(ActHeader::F.place.error("Більше, ніж уміщує місце"));
            }
        }
        Ok(())
    }
}

impl CatalogInvariants for AggPlace {
    type Reading = Card<AggPlace>;
    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        if card.data.capacity.is_some_and(|c| !c.is_positive()) {
            errors.push(FieldError::new(
                format!("data.{}", PlaceData::F.capacity.name()),
                "Місткість має бути більшою за нуль",
            ));
        }
        Ok(())
    }
}

/// A return created «на підставі» an act: the same owner and place, the same values.
impl FromBasis<AggAct> for AggReturn {
    fn from_basis(
        basis: &DocDraft<AggAct>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let f = ActHeader::F;
        doc.header
            .write_opt(f.counterparty, basis.header.counterparty);
        doc.header.write_opt(f.place, basis.header.place);
        let rows: Vec<ActLine> = basis
            .tables
            .goods
            .iter()
            .filter_map(|l| {
                Some(ActLine {
                    qty: l.qty?,
                    price: l.price?,
                })
            })
            .collect();
        doc.set_table(ActTables::F.goods, &rows);
        Ok(taken.whole())
    }
}

fn post_nothing(_ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
    Ok(MovementSet::new())
}

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.catalog(
                CatalogTypeMeta::new(AggPlace::CODE, "Місце", "Місця")
                    .org_scoped()
                    .data_of::<PlaceData>(),
            )
            .typed::<AggPlace>()
            .invariants();
            m.document(FnDocument::new(
                DocumentTypeMeta::new(AggAct::CODE, "Акт", "Акти", "test")
                    .header_of::<ActHeader>()
                    .tables_of::<ActTables>(),
                post_nothing,
            ))
            .typed::<AggAct>()
            .invariants();
            // The base document is not listed here because `from_basis` lists it; its side and date
            // are declared in the metadata.
            m.document(FnDocument::new(
                DocumentTypeMeta::new(AggReturn::CODE, "Повернення", "Повернення", "test")
                    .header_of::<ActHeader>()
                    .tables_of::<ActTables>()
                    .base_side_none("the act only fills the return")
                    .base_date(BaseDate::may_precede("повернення за актом")),
                post_nothing,
            ))
            .typed::<AggReturn>()
            .invariants()
            .based_on::<AggAct>();
        })
        .build()
}

fn errors(e: &RpcError) -> Vec<(String, String)> {
    e.data["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            (
                m["field"].as_str().unwrap_or_default().to_string(),
                m["message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

fn id_of(v: &Value) -> Id {
    serde_json::from_value(v["id"].clone()).unwrap()
}

#[test]
fn the_invariants_of_a_document_come_with_the_generic_errors_on_posting() {
    let mut t = app();
    let org = t.org("ТОВ «Зберігач»");
    // The input has a blank counterparty (a generic check), a row without a quantity (an invariant)
    // and a term before the date.
    let doc = t.doc_json(
        AggAct::CODE,
        org,
        "2026-03-10",
        json!({"term": "2026-03-01"}),
        json!({"goods": [{"qty": "0", "price": "5"}]}),
    );
    // A draft is saved: the invariants are the rules of the posting.
    t.ok("doc.save", json!({"doc": doc}));
    let e = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(e.code, 1001, "{e:?}");
    assert_eq!(
        errors(&e),
        vec![
            (
                "counterparty".to_string(),
                "Не заповнено поле «Контрагент»".to_string()
            ),
            ("term".to_string(), "Строк раніший за дату акта".to_string()),
            (
                "goods[0].qty".to_string(),
                "Цінності, рядок 1: кількість має бути більшою за нуль".to_string()
            ),
        ]
    );
}

#[test]
fn the_strict_invariants_read_a_whole_document_and_the_storage() {
    let mut t = app();
    let org = t.org("ТОВ «Зберігач»");
    let cp = t.counterparty("Поклажодавець");
    // A place is stored by its structure; a capacity that is not positive is rejected.
    let e = t.err(
        "catalog.save",
        json!({"type": AggPlace::CODE, "item": {"name": "Склад", "data": {"org": org, "capacity": "0"}}}),
    );
    assert_eq!(
        errors(&e),
        vec![(
            "data.capacity".to_string(),
            "Місткість має бути більшою за нуль".to_string()
        )]
    );
    let place = t.write(|tx| {
        let data = PlaceData {
            capacity: Some(Qty::from_int(10)),
        };
        tx.save(&Card::<AggPlace>::new_in(org, "Склад № 1", data))
    });
    assert_eq!(place.item.org, Some(org));
    let found = t.read(|ctx| {
        ctx.find::<AggPlace>(&CatalogFilter {
            org: Some(org),
            ..Default::default()
        })
    });
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].data.capacity, Some(Qty::from_int(10)));
    // A return over the capacity: the strict invariant reads the place through `ctx.load`.
    let header = ActHeader {
        counterparty: Ref::new(cp),
        place: Some(place.r()),
        term: None,
    };
    let lines = ActTables {
        goods: vec![ActLine {
            qty: Qty::from_int(12),
            price: Price::from_int(1),
        }],
    };
    let saved = t.write(|tx| {
        tx.save(&Doc::<AggReturn>::new(
            org,
            kernel::date!(2026, 3, 10),
            header.clone(),
            lines.clone(),
            NoFields,
        ))
    });
    let e = t.err("doc.post", json!({"id": saved.id}));
    assert_eq!(
        errors(&e),
        vec![("place".to_string(), "Більше, ніж уміщує місце".to_string())]
    );
    // A return without a counterparty does not read strictly: its reading is the error, once.
    let mut doc = t.ok("doc.get", json!({"id": saved.id}));
    doc["header"]["counterparty"] = Value::Null;
    let e = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(
        errors(&e),
        vec![(
            "counterparty".to_string(),
            "Не заповнено поле «Контрагент»".to_string()
        )]
    );
    let docs = t.read(|ctx| {
        ctx.find::<AggReturn>(&DocFilter {
            org: Some(org),
            ..Default::default()
        })
    });
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0].header, header);
    assert_eq!(docs[0].tables, lines);
}

#[test]
fn the_factory_from_basis_fills_the_new_document() {
    let mut t = app();
    let org = t.org("ТОВ «Зберігач»");
    let cp = t.counterparty("Поклажодавець");
    let act = t.doc_json(
        AggAct::CODE,
        org,
        "2026-03-10",
        json!({"counterparty": cp}),
        json!({"goods": [{"qty": "3", "price": "7.50"}]}),
    );
    let act = t.ok("doc.save", json!({"doc": act, "post": true}));
    // Registration listed the base document in the metadata.
    let metas = t.ok("meta.documentTypes", json!({}));
    let ret = metas
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == AggReturn::CODE)
        .unwrap()
        .clone();
    assert_eq!(ret["basedOn"], json!([AggAct::CODE]), "{ret:#}");
    let draft = t.ok(
        "doc.new",
        json!({"type": AggReturn::CODE, "org": org, "basedOn": id_of(&act), "date": "2026-03-20"}),
    );
    assert_eq!(draft["header"]["counterparty"], json!(cp.to_string()));
    assert_eq!(draft["tables"]["goods"][0]["qty"], json!("3.000"));
    assert_eq!(draft["basedOn"], act["id"]);
    // A type with no factory for this base document cannot be created from it.
    let e = t.err(
        "doc.new",
        json!({"type": AggAct::CODE, "org": org, "basedOn": id_of(&act)}),
    );
    assert_eq!(e.code, 1001, "{e:?}");
}

#[test]
fn a_registration_twice_fails_the_build() {
    // Invariants cannot be written for an unknown type: they are declared on the handle of a
    // registered type.
    let built = std::panic::catch_unwind(|| {
        TestApp::builder()
            .configure(|m| {
                m.document(FnDocument::new(
                    DocumentTypeMeta::new(AggAct::CODE, "Акт", "Акти", "test")
                        .header_of::<ActHeader>()
                        .tables_of::<ActTables>(),
                    post_nothing,
                ))
                .typed::<AggAct>()
                .invariants()
                .invariants();
            })
            .build()
    });
    let message = match built {
        Ok(_) => String::new(),
        Err(p) => p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default(),
    };
    assert!(
        message.contains("інваріанти типу документа «t_agg_act» оголошено двічі"),
        "{message}"
    );
}
