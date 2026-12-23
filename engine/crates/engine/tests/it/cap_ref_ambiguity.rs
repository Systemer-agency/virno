//! A reference by a capability names one type: `FieldMeta::document_ref_with` / `CapRef<C>` become
//! a `refType` of one document type. With two types declaring the capability, such a reference is
//! error D05 of `build`, the same in every order of the modules; one type with the capability
//! resolves to that type. Taking the first registered type would make the field type, and the data
//! a module writes into it, follow the order of the modules: with trade before assets, the incoming
//! tax invoice of vat would name «Надходження товарів і послуг», in the reverse order the receipt
//! of assets, and the demo databases would lose 3–26 references.
//!
//! **A field of a document is a link**: it states its link kind, and a link by a capability names
//! every document type with it (`refTypes` in the order of their codes, `refType` `document`), the
//! same in every order of the modules, so two types are not an error. A document field by a
//! capability without a link kind is D21.

use engine::prelude::*;
use engine::testing::FnDocument;
use engine::{Capability, EngineModule};

/// The capability two modules declare (a purchase of goods and a receipt of assets are both a
/// purchase).
const SUPPLY: Capability = Capability::new("TEST_SUPPLY");
/// The narrower capability only the purchase of goods declares.
const GOODS: Capability = Capability::new("TEST_GOODS_RECEIPT");

/// A module with one document type that declares `caps`.
struct Owner {
    code: &'static str,
    ty: &'static str,
    caps: &'static [Capability],
}

impl Module for Owner {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(self.code, "Власник типу")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        let mut meta = DocumentTypeMeta::new(self.ty, "Надходження", "Надходження", self.code);
        for c in self.caps {
            meta = meta.capability(c.clone());
        }
        m.document(FnDocument::new(meta, |_, _| Ok(MovementSet::new())));
    }
}

/// The goods receipt (`t_goods.receipt`): a purchase, and the narrower capability.
const GOODS_OWNER: Owner = Owner {
    code: "t_goods",
    ty: "t_goods_receipt",
    caps: &[SUPPLY, GOODS],
};
/// The receipt of assets (`t_assets.receipt`): a purchase only.
const ASSETS_OWNER: Owner = Owner {
    code: "t_assets",
    ty: "t_assets_receipt",
    caps: &[SUPPLY],
};

/// The consumer: a document with a reference to «the purchase» by the capability `cap`.
struct Consumer(Capability);

impl Module for Consumer {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("t_vat", "Споживач")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        let meta = DocumentTypeMeta::new("t_vat_invoice", "Реєстрація", "Реєстрації", "t_vat")
            .field(
                FieldMeta::document_ref_with("purchase", "Документ надходження", self.0.clone())
                    .link(engine::links::LinkKind::TaxDocument),
            );
        m.document(FnDocument::new(meta, |_, _| Ok(MovementSet::new())));
    }
}

/// Builds the engine, then the modules in the order given.
fn build(modules: &[&dyn Module]) -> Result<App> {
    let mut b = AppBuilder::new().platform(EngineModule);
    for m in modules {
        b.add_module(*m);
    }
    b.db_path(":memory:").build()
}

/// The `refType` of the field `purchase` of the consumer.
fn ref_type(app: &App) -> Option<String> {
    let meta = app
        .document_meta("t_vat_invoice")
        .expect("the consumer is registered");
    let field = meta.fields.iter().find(|f| f.name == "purchase");
    field.and_then(|f| f.ref_type.clone())
}

/// The refTypes of the consumer's field `purchase`.
fn ref_types(app: &App) -> Vec<String> {
    let meta = app
        .document_meta("t_vat_invoice")
        .expect("the consumer is registered");
    let field = meta.fields.iter().find(|f| f.name == "purchase");
    field.map(|f| f.ref_types.clone()).unwrap_or_default()
}

/// A link by a capability of two types names both, the same in both orders (the «Документ
/// надходження» field of the incoming tax invoice accepts every purchase), rather than the first
/// registered type (`t_goods_receipt` in one order, `t_assets_receipt` in the other).
#[test]
fn a_link_by_a_capability_of_two_types_names_both_in_every_order() {
    let consumer = Consumer(SUPPLY);
    for order in [
        [&GOODS_OWNER as &dyn Module, &ASSETS_OWNER, &consumer],
        [&ASSETS_OWNER as &dyn Module, &GOODS_OWNER, &consumer],
    ] {
        let app = build(&order).expect("a link by a capability of two types builds");
        assert_eq!(ref_type(&app).as_deref(), Some("document"));
        assert_eq!(ref_types(&app), ["t_assets_receipt", "t_goods_receipt"]);
        let links = &app.document_meta("t_vat_invoice").expect("consumer").links;
        assert_eq!(
            links.outgoing[0].types,
            ["t_assets_receipt", "t_goods_receipt"]
        );
    }
}

/// With one type of the capability, the reference is that type, in any order.
#[test]
fn a_reference_by_a_capability_of_one_type_is_that_type() {
    let consumer = Consumer(SUPPLY);
    for order in [
        [&GOODS_OWNER as &dyn Module, &consumer],
        [&consumer as &dyn Module, &GOODS_OWNER],
    ] {
        let app = build(&order).expect("one type of the capability builds");
        assert_eq!(ref_type(&app).as_deref(), Some("t_goods_receipt"));
    }
}

/// The way out of the ambiguity is a narrower capability that only the wanted type declares; the
/// other purchase stays a purchase (its own queries by `TEST_SUPPLY` see both).
#[test]
fn a_narrower_capability_names_the_same_type_in_every_order() {
    let consumer = Consumer(GOODS);
    for order in [
        [&GOODS_OWNER as &dyn Module, &ASSETS_OWNER, &consumer],
        [&ASSETS_OWNER as &dyn Module, &GOODS_OWNER, &consumer],
    ] {
        let app = build(&order).expect("a capability of one type builds");
        assert_eq!(ref_type(&app).as_deref(), Some("t_goods_receipt"));
        let mut purchases = app.documents_with(SUPPLY);
        purchases.sort();
        assert_eq!(purchases, ["t_assets_receipt", "t_goods_receipt"]);
    }
}

/// With no type of the capability (the owner is not in the build), the reference accepts any
/// document.
#[test]
fn a_reference_by_a_capability_without_a_type_is_any_document() {
    let consumer = Consumer(SUPPLY);
    let app = build(&[&consumer]).expect("a capability without a type builds");
    assert_eq!(ref_type(&app).as_deref(), Some("document"));
}
