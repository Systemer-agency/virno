//! The JSON-RPC methods of the module as use cases, one file per method; every output is a typed
//! `Serialize` struct with `schemars::JsonSchema`.

mod calendar_get;
mod declaration_fill;
mod declaration_get;
mod income_limit_get;
mod kept;
mod receipt_classify;
mod status_get;

pub use calendar_get::{CalendarGet, CalendarInput};
pub use declaration_fill::DeclarationFill;
pub use declaration_get::{DeclarationFillInput, DeclarationGet};
pub use income_limit_get::{IncomeLimitGet, LimitInput};
pub use receipt_classify::{ClassifyReceiptInput, ClassifyReceiptOutput, ReceiptClassify};
pub use status_get::{StatusGet, StatusInput, StatusOutput};

use engine::prelude::*;
use engine::typed::Kind;
use schemars::JsonSchema;
use serde::Serialize;

/// The result of the command of the declaration form (`fop.declaration.fill`): the
/// document recalculated and not saved, exactly as `doc.get` returns it
/// (`engine::actions::document_response`). The body of a document is described by the metadata of its type
/// (the schemas of `doc.*` bodies come from `DocumentTypeMeta`; the
/// OpenRPC result of a form command is `Document`), so the type keeps the JSON as is.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct FilledDocument(pub Value);

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(StatusGet)
        .usecase(ReceiptClassify)
        .usecase(IncomeLimitGet)
        .usecase(DeclarationGet)
        .usecase(CalendarGet)
        .usecase(DeclarationFill);
    for kind in kept::memo_kinds() {
        m.memo(kind);
    }
}

/// The organization exists (1004 otherwise).
fn require_org(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
    ctx.catalog_item_of(engine::kinds::Organization::CODE, org)
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order; amounts, dates and the share of the limit are strings.

    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use super::{ClassifyReceiptOutput, FilledDocument, StatusOutput};
    use crate::queries::declaration::{DeclLine, Declaration, FixedAdvance};
    use crate::queries::esv::EsvMonth;
    use crate::queries::limit::LimitState;
    use crate::queries::obligations::Obligation;

    fn schema<T: schemars::JsonSchema>() -> Value {
        let schema = SchemaSettings::draft07()
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<T>();
        serde_json::to_value(schema).unwrap()
    }

    fn property_names<T: schemars::JsonSchema>() -> Vec<String> {
        schema::<T>()["properties"]
            .as_object()
            .expect("an object schema")
            .keys()
            .cloned()
            .collect()
    }

    fn keys(v: &impl serde::Serialize) -> Vec<String> {
        serde_json::to_value(v)
            .unwrap()
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn d(s: &str) -> Date {
        Date::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn limit_state() -> LimitState {
        LimitState {
            group: Some(3),
            limit: Some(a("10091049")),
            income: a("10200000"),
            remaining: Some(a("-108951")),
            share: Some("101.08".parse().unwrap()),
            exceeded_on: Some(d("2026-11-10")),
            transition_on: Some(d("2027-01-01")),
            mobilized_excess: Amount::ZERO,
            platform_income_note: Some("текст примітки".into()),
        }
    }

    fn esv_month() -> EsvMonth {
        EsvMonth {
            period: Period::new(2026, 3).unwrap(),
            days: 16,
            days_in_month: 31,
            base: a("8647"),
            esv: a("1902.34"),
            exempt: Some("MOBILIZED".into()),
            share: kernel::Share::WHOLE,
        }
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let limit = limit_state();
        assert_eq!(keys(&limit), property_names::<LimitState>());
        let v = serde_json::to_value(&limit).unwrap();
        assert_eq!(v["share"], json!("101.08"));
        assert_eq!(v["group"], json!(3));
        assert_eq!(v["income"], json!("10200000.00"));
        let status = StatusOutput {
            date: d("2026-11-30"),
            payer: true,
            system: Some("SINGLE".into()),
            group: Some(3),
            rate: Some("WITHOUT_VAT".into()),
            vat_payer: false,
            fixed_rate: Some(Amount::ZERO),
            label: Some("платник єдиного податку групи 3, ставка 5 %".into()),
            valid_from: Some(d("2026-01-01")),
            document: Some(Id::new()),
            limit: Some(limit),
        };
        assert_eq!(keys(&status), property_names::<StatusOutput>());
        let classified = ClassifyReceiptOutput {
            doc_id: Id::new(),
            kind: "SALE".into(),
        };
        assert_eq!(keys(&classified), property_names::<ClassifyReceiptOutput>());
        let obligation = Obligation {
            due: d("2026-05-20"),
            kind: crate::queries::obligations::ObligationKind::SingleTax,
            label: "Єдиний податок групи 3".into(),
            period: "I квартал 2026 року".into(),
            tax: Some(crate::model::taxes::FopTax::SingleTaxFop),
            accrued: a("4929.78"),
            paid: a("4929.78"),
            balance: Amount::ZERO,
            status: crate::queries::obligations::ObligationStatus::Paid,
            report: None,
        };
        assert_eq!(keys(&obligation), property_names::<Obligation>());
        let v = serde_json::to_value(&obligation).unwrap();
        assert_eq!(
            (&v["kind"], &v["tax"], &v["status"]),
            (
                &json!("single_tax"),
                &json!("single_tax_fop"),
                &json!("PAID")
            )
        );
        let esv = esv_month();
        assert_eq!(keys(&esv), property_names::<EsvMonth>());
        let line = DeclLine {
            code: "11".into(),
            label: "Податкове зобов'язання за ставкою 5 % (06 × 5 %)".into(),
            value: a("4929.78"),
        };
        assert_eq!(keys(&line), property_names::<DeclLine>());
        let declaration = Declaration {
            year: 2026,
            period: crate::domain::decl_period::DeclPeriod::Q1,
            period_label: "I квартал 2026 року".into(),
            form: crate::documents::fop_declaration::DeclForm::F0103309,
            legal: false,
            edition: Some("наказ Мінфіну № 578".into()),
            rows: crate::domain::declaration::DeclRows::Fop(
                [(crate::model::declaration_rows::fop::R11, a("4929.78"))]
                    .into_iter()
                    .collect(),
            ),
            lines: vec![line],
            ml_months: vec![1, 2, 3],
            advances: vec![FixedAdvance {
                group: 2,
                quarter: 1,
                amount: a("5188.20"),
            }],
            columns: Default::default(),
            column_split: crate::queries::declaration::ColumnSplit::Exact,
            esv: vec![esv],
            kveds: vec![("62.01".into(), "Комп'ютерне програмування".into(), true)],
            employees: 0,
            termination: false,
            to_general: false,
            prev_source: crate::queries::declaration::PrevSource::None,
            declared: None,
            deadline: d("2026-05-10"),
            submit: d("2026-05-11"),
            pay: d("2026-05-20"),
            status: Some("платник єдиного податку групи 3, ставка 5 %".into()),
        };
        assert_eq!(keys(&declaration), property_names::<Declaration>());
        let v = serde_json::to_value(&declaration).unwrap();
        assert_eq!(
            v["kveds"],
            json!([["62.01", "Комп'ютерне програмування", true]])
        );
        assert_eq!(v["rows"], json!({"11": "4929.78"}));
        assert_eq!(
            (&v["period"], &v["form"], &v["prevSource"]),
            (&json!("Q1"), &json!("F0103309"), &json!("none"))
        );
        let doc = json!({"type": "fop.declaration", "header": {"year": 2026}});
        assert_eq!(
            serde_json::to_value(FilledDocument(doc.clone())).unwrap(),
            doc
        );
    }

    /// The schema names are those of the module (`Fop…`), not the generic names of the Rust
    /// types, so they do not collide in `components.schemas` of the OpenRPC document.
    #[test]
    fn schema_names_are_prefixed() {
        assert_eq!(schema::<StatusOutput>()["title"], "FopStatus");
        assert_eq!(schema::<LimitState>()["title"], "FopLimit");
        assert_eq!(schema::<Obligation>()["title"], "FopObligation");
        assert_eq!(schema::<Declaration>()["title"], "FopDeclaration");
        assert_eq!(
            schema::<ClassifyReceiptOutput>()["title"],
            "FopReceiptClassification"
        );
    }
}
