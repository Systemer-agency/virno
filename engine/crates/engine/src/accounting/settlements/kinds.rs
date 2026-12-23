//! An open registry of the contract kinds (`contract.kind`) by settlement side.
//!
//! The core registers «З покупцем» (`SALE`, customers), «З постачальником» (`PURCHASE`, suppliers)
//! and «Інший» (`OTHER`, both sides). A module adds its own kind (a commission agent, a processor
//! of tolling raw materials) with
//! `m.contribute::<ContractKinds>(ContractKindDecl { value, sides })`. The value joins the
//! enumeration of the field `contract.kind`, and every runtime check that asks for the contracts of
//! a side accepts it through `ctx.settlements().contract_kinds(side)`: the contract of a document
//! ([`super::load_deal`]), the default contract of a manual entry ([`super::default_contract`]) and
//! the choice for a payment.
//!
//! **Profile and hints**: every kind has a short hint with its meaning and norm
//! ([`EnumValue::hint`]). A module kind is offered only to the organizations whose profile enables
//! the module (its contribution to [`ContractKinds`] with [`EnumValue::visible`]). For the others,
//! `fieldStates.kind.options` of a contract leave it out, saving it for a new contract is a 1001
//! error, and a contract that already has it keeps it.
//!
//! [`SALE_CONTRACTS`] / [`PURCHASE_CONTRACTS`] are the built-in kinds of a side for the static
//! field metadata of documents (choice conditions built in `DocumentType::meta`, before the
//! application exists); runtime checks use the registry.

use crate::kinds::Contract;
use crate::platform::app::{App, AppBuilder, CoreBuilder};
use crate::platform::meta::EnumValue;
use crate::posting::PostingReads;
use crate::typed::Kind;

use super::Side;

/// Contract kinds of a sale (`contract.kind`): «З покупцем» or «Інший».
pub const SALE_CONTRACTS: &[&str] = &["SALE", "OTHER"];
/// Contract kinds of a purchase (`contract.kind`): «З постачальником» or «Інший».
pub const PURCHASE_CONTRACTS: &[&str] = &["PURCHASE", "OTHER"];

/// The contract kinds for settlements with a customer, as the registry holds them once every module
/// has registered: the built-in «З покупцем» and «Інший», plus the kinds of the modules that serve
/// the customer side («З комісіонером»). `build` completes a choice condition with this list
/// (`ChoiceParam::values("kind", CUSTOMER_SIDE)`, also in a `map`; [`expand_side_kinds`]). The
/// documents of settlements (money, VAT, offsets) use it, while the documents of a supply keep
/// [`SALE_CONTRACTS`] (a commission agent gets the goods by the documents of its module, not by a
/// sale).
pub const CUSTOMER_SIDE: &[&str] = &[CUSTOMER_SIDE_MARK];
/// [`CUSTOMER_SIDE`] for the supplier side: «З постачальником», «Інший» and the kinds of the
/// modules («З комісіонером» for its fee, «З переробником»).
pub const SUPPLIER_SIDE: &[&str] = &[SUPPLIER_SIDE_MARK];
const CUSTOMER_SIDE_MARK: &str = "$customerSideKinds";
const SUPPLIER_SIDE_MARK: &str = "$supplierSideKinds";

/// The built-in kinds as `(code, label, sides)`, in the order of the field's enumeration.
const BUILT_IN: &[(&str, &str, &[Side])] = &[
    ("SALE", "З покупцем", &[Side::Customer]),
    ("PURCHASE", "З постачальником", &[Side::Supplier]),
    ("OTHER", "Інший", &[Side::Customer, Side::Supplier]),
];

/// The hints of the built-in kinds ([`EnumValue::hint`]): the side of settlements, the
/// subaccounts of Інструкція № 291 (наказ Мінфіну від 30.11.1999 № 291) and the contract of ЦКУ.
const BUILT_IN_HINTS: &[(&str, &str)] = &[
    (
        "SALE",
        "Продаж товарів, робіт, послуг: розрахунки з покупцем на субрахунку 361, аванси — 681 (ЦКУ ст. 655, 837, 901)",
    ),
    (
        "PURCHASE",
        "Закупівля товарів, робіт, послуг, оренда, де організація — орендар: розрахунки з постачальником на субрахунку 631, аванси — 371 (ЦКУ ст. 655, 759, 901)",
    ),
    (
        "OTHER",
        "Інші розрахунки з контрагентом (позика, фінансова допомога, претензії): рахунки 377, 685; документи обох сторін — і продажу, і закупівлі",
    ),
];

/// A contract kind and the settlement sides its contracts serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractKind {
    pub code: String,
    pub label: String,
    pub sides: Vec<Side>,
    /// Module that registered the kind.
    pub module: String,
}

/// The extension point for contract kinds (`Many`): a module contributes a kind (a contribution to
/// [`ContractKinds`]). `build` resolves the registry (the built-in kinds first, then the
/// contributions in their order) and the values of `contract.kind`.
pub struct ContractKinds;

/// What [`ContractKinds`] takes: a value of the field `contract.kind` and the settlement sides its
/// contracts serve.
pub struct ContractKindDecl {
    pub value: EnumValue,
    pub sides: Vec<Side>,
}

// surface: the point ContractKinds — the extension point for contract kinds (`Many`)
impl crate::platform::app::Point for ContractKinds {
    type Item = ContractKindDecl;
    type Arity = crate::platform::app::Many;
    const NAME: &'static str = "contract_kinds";
}

/// The registry of the built application (a slot `build` fills from [`ContractKinds`]).
#[derive(Debug, Default)]
pub(crate) struct ContractKindRegistry(Vec<ContractKind>);

impl ContractKindRegistry {
    fn with_built_in() -> Self {
        ContractKindRegistry(
            BUILT_IN
                .iter()
                .map(|(code, label, sides)| ContractKind {
                    code: (*code).to_string(),
                    label: (*label).to_string(),
                    sides: sides.to_vec(),
                    module: "engine".to_string(),
                })
                .collect(),
        )
    }
}

/// The error text of a contract of the wrong kind for a side (the texts of the built-in kinds;
/// a module kind joins the list).
pub fn contract_kind_message(kinds: &[&str]) -> String {
    if kinds == CUSTOMER_SIDE {
        "Договір має бути з покупцем (вид «З покупцем» або «Інший»). Оберіть договір продажу або договір іншого виду, що веде розрахунки з покупцем."
            .to_string()
    } else if kinds == SUPPLIER_SIDE {
        "Договір має бути з постачальником (вид «З постачальником» або «Інший»). Оберіть договір закупівлі або договір іншого виду, що веде розрахунки з постачальником."
            .to_string()
    } else if kinds == SALE_CONTRACTS {
        "Договір має бути з покупцем (вид «З покупцем» або «Інший»). Оберіть договір продажу."
            .to_string()
    } else if kinds == PURCHASE_CONTRACTS {
        "Договір має бути з постачальником (вид «З постачальником» або «Інший»). Оберіть договір закупівлі."
            .to_string()
    } else {
        "Договір «{value}» має вид «{actual}», потрібно: {expected}.".to_string()
    }
}

/// A `build` step (the first of the core's own steps, before [`expand_side_kinds`]) that builds the
/// registry of kinds, the built-in ones first and then the contributions in their order, and puts
/// their values into the field `contract.kind`. A code given twice is an error.
fn resolve_kinds(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let mut registry = ContractKindRegistry::with_built_in();
    let decls: Vec<(EnumValue, Vec<Side>, String)> = app
        .contributed::<ContractKinds>()
        .iter()
        .map(|c| {
            (
                c.item().value.clone(),
                c.item().sides.clone(),
                c.module().as_str().to_string(),
            )
        })
        .collect();
    for (value, sides, module) in decls {
        let (code, label) = (value.value.as_str(), value.label.as_str());
        // A kind given twice is reported as D02, and the first one stays.
        if let Some(k) = registry.0.iter().find(|k| k.code == code) {
            let body = format!(
                "вид договору «{code}» оголошено двічі: модулями «{}» і «{module}»",
                k.module
            );
            crate::platform::declare::push_as(
                app,
                crate::platform::declare::Check::D02,
                crate::platform::declare::Mode::Error,
                &module,
                format!("contract_kind:{code}"),
                body,
            );
            continue;
        }
        registry.0.push(ContractKind {
            code: code.to_string(),
            label: label.to_string(),
            sides,
            module,
        });
        // The value of the field `contract.kind` (the core registers the catalog).
        if let Some(entry) = app.catalogs.get_mut(Contract::CODE)
            && let Some(field) = entry.meta.fields.iter_mut().find(|f| f.name == "kind")
        {
            let values = field.enum_values.get_or_insert_with(Vec::new);
            if !values.iter().any(|v| v.value == code) {
                values.push(value.clone());
            }
        } else {
            errors.push(format!(
                "contract kind `{code}`: the catalog `contract` of the core is not registered"
            ));
        }
    }
    *app.slot_mut::<ContractKindRegistry>() = registry;
}

/// The settlements of an application as a module sees them (`ctx.settlements()`).
pub struct SettlementsView<'a> {
    kinds: &'a [ContractKind],
}

impl<'a> SettlementsView<'a> {
    /// The contract kinds of a side, in registration order (built-in first).
    pub fn contract_kinds(&self, side: Side) -> Vec<&'a str> {
        if self.kinds.is_empty() {
            return BUILT_IN
                .iter()
                .filter(|(_, _, sides)| sides.contains(&side))
                .map(|(c, _, _)| *c)
                .collect();
        }
        self.kinds
            .iter()
            .filter(|k| k.sides.contains(&side))
            .map(|k| k.code.as_str())
            .collect()
    }

    /// Whether a contract of `kind` serves `side`.
    pub fn kind_fits(&self, kind: &str, side: Side) -> bool {
        self.contract_kinds(side).contains(&kind)
    }

    /// Every registered kind.
    pub fn kinds(&self) -> Vec<ContractKind> {
        if self.kinds.is_empty() {
            return ContractKindRegistry::with_built_in().0;
        }
        self.kinds.to_vec()
    }
}

/// `app.settlements()` / `ctx.settlements()`.
pub trait SettlementsReadExt {
    fn settlements(&self) -> SettlementsView<'_>;
}

impl SettlementsReadExt for App {
    fn settlements(&self) -> SettlementsView<'_> {
        SettlementsView {
            kinds: self
                .slot::<ContractKindRegistry>()
                .map(|k| k.0.as_slice())
                // saturate: an application without the registry of contract kinds takes the
                // built-in ones
                .unwrap_or_default(),
        }
    }
}

/// Every context that reads like a posting (`ReadCtx`, `PostingCtx`, `WriteCtx`, `PrintCtx`).
impl<R: PostingReads> SettlementsReadExt for R {
    fn settlements(&self) -> SettlementsView<'_> {
        self.app().settlements()
    }
}

impl SettlementsReadExt for dyn PostingReads + '_ {
    fn settlements(&self) -> SettlementsView<'_> {
        self.app().settlements()
    }
}

/// Registers the built-in kinds (the enumeration of `contract.kind` already has them) and the
/// step of `build` that completes the side lists ([`CUSTOMER_SIDE`], [`SUPPLIER_SIDE`]).
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.build_step(resolve_kinds);
    app.build_step(expand_side_kinds);
    app.build_step(describe_built_in);
    // This keeps a buyer's settlements and their first event by the invoice for payment.
    crate::platform::document::posting::refine::PostingRefineExt::posting_refinement(
        app.app(),
        super::invoice::key_movements,
    );
}

/// A step of `build`: the values of the built-in kinds of `contract.kind` get their hints
/// ([`BUILT_IN_HINTS`]) unless the field already has them.
fn describe_built_in(app: &mut AppBuilder, _errors: &mut Vec<String>) {
    let Some(field) = app
        .catalogs
        .get_mut(Contract::CODE)
        .and_then(|e| e.meta.fields.iter_mut().find(|f| f.name == "kind"))
    else {
        return;
    };
    for v in field.enum_values.iter_mut().flatten() {
        if v.hint.is_none()
            && let Some((_, hint)) = BUILT_IN_HINTS.iter().find(|(c, _)| *c == v.value)
        {
            v.hint = Some((*hint).to_string());
        }
    }
}

/// A `build` step: in every choice condition whose expected values contain the mark of
/// [`CUSTOMER_SIDE`] / [`SUPPLIER_SIDE`], the registered kinds of that side replace the mark, so
/// the client and the check of the condition see the codes.
fn expand_side_kinds(app: &mut AppBuilder, _errors: &mut Vec<String>) {
    let kinds = app
        .slot_mut::<ContractKindRegistry>()
        .0
        .iter()
        .map(|k| (k.code.clone(), k.sides.clone()))
        .collect::<Vec<_>>();
    let side_codes = |side: Side| -> Vec<serde_json::Value> {
        kinds
            .iter()
            .filter(|(_, s)| s.contains(&side))
            .map(|(c, _)| serde_json::Value::String(c.clone()))
            .collect()
    };
    let (customer, supplier) = (side_codes(Side::Customer), side_codes(Side::Supplier));
    let expand = |v: &mut serde_json::Value| {
        let serde_json::Value::Array(list) = v else {
            return;
        };
        let mut out = Vec::with_capacity(list.len());
        for x in list.drain(..) {
            match x.as_str() {
                Some(CUSTOMER_SIDE_MARK) => out.extend(customer.iter().cloned()),
                Some(SUPPLIER_SIDE_MARK) => out.extend(supplier.iter().cloned()),
                _ => out.push(x),
            }
        }
        *list = out;
    };
    let fix = |fields: &mut Vec<crate::meta::FieldMeta>| {
        for f in fields.iter_mut() {
            for c in f.choice.iter_mut() {
                match &mut c.source {
                    crate::meta::ChoiceSource::Value { value } => expand(value),
                    crate::meta::ChoiceSource::Map { map, .. } => map.values_mut().for_each(expand),
                    // The other sources name a field or the context, not the codes of kinds.
                    crate::meta::ChoiceSource::Attr { .. }
                    | crate::meta::ChoiceSource::Field { .. }
                    | crate::meta::ChoiceSource::Context { .. } => {}
                }
            }
        }
    };
    for e in app.documents.values_mut() {
        fix(&mut e.meta.fields);
        for t in &mut e.meta.tables {
            fix(&mut t.fields);
        }
    }
    for e in app.catalogs.values_mut() {
        fix(&mut e.meta.fields);
        for t in &mut e.meta.tables {
            fix(&mut t.fields);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Module;

    struct Consignment;
    impl Module for Consignment {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("consignment", "Комісія")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            m.contribute::<ContractKinds>(ContractKindDecl {
                value: EnumValue::new("COMMISSION_AGENT", "З комісіонером"),
                sides: vec![Side::Customer],
            });
        }
    }

    #[test]
    fn built_in_kinds_by_side() {
        let app = AppBuilder::default()
            .platform(crate::EngineModule)
            .build()
            .unwrap();
        let s = app.settlements();
        assert_eq!(s.contract_kinds(Side::Customer), SALE_CONTRACTS.to_vec());
        assert_eq!(
            s.contract_kinds(Side::Supplier),
            PURCHASE_CONTRACTS.to_vec()
        );
        assert!(s.kind_fits("OTHER", Side::Supplier));
        assert!(!s.kind_fits("SALE", Side::Supplier));
    }

    #[test]
    fn a_module_adds_a_kind_to_the_registry_and_the_field() {
        let app = AppBuilder::default()
            .platform(crate::EngineModule)
            .module(Consignment)
            .build()
            .unwrap();
        let s = app.settlements();
        assert_eq!(
            s.contract_kinds(Side::Customer),
            vec!["SALE", "OTHER", "COMMISSION_AGENT"]
        );
        assert_eq!(
            s.contract_kinds(Side::Supplier),
            PURCHASE_CONTRACTS.to_vec()
        );
        let field = app
            .catalog_meta(Contract::CODE)
            .unwrap()
            .fields
            .iter()
            .find(|f| f.name == "kind")
            .unwrap()
            .clone();
        let values: Vec<String> = field
            .enum_values
            .unwrap()
            .into_iter()
            .map(|v| v.value)
            .collect();
        assert_eq!(values, ["SALE", "PURCHASE", "OTHER", "COMMISSION_AGENT"]);
    }

    struct Processing;
    impl Module for Processing {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("processing", "Переробка")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            m.contribute::<ContractKinds>(ContractKindDecl {
                value: EnumValue::new("PROCESSOR", "З переробником")
                    .hint("Давальницька сировина: 206")
                    .visible(
                        crate::platform::meta::sections::Visibility::flag(
                            crate::ProfileFlag::HasInventory,
                        ),
                        "немає запасів",
                    ),
                sides: vec![Side::Supplier],
            });
        }
    }

    #[test]
    fn kinds_carry_hints_and_the_profile_of_their_module() {
        let app = AppBuilder::default()
            .platform(crate::EngineModule)
            .module(Processing)
            .build()
            .unwrap();
        let field = app
            .catalog_meta(Contract::CODE)
            .unwrap()
            .fields
            .iter()
            .find(|f| f.name == "kind")
            .unwrap()
            .clone();
        let values = field.enum_values.unwrap();
        assert!(values.iter().all(|v| v.hint.is_some()), "{values:?}");
        let processor = values.iter().find(|v| v.value == "PROCESSOR").unwrap();
        assert_eq!(processor.hidden_hint.as_deref(), Some("немає запасів"));
        assert!(
            values
                .iter()
                .filter(|v| v.value != "PROCESSOR")
                .all(|v| v.visible.is_none())
        );
        assert!(app.settlements().kind_fits("PROCESSOR", Side::Supplier));
    }
}
