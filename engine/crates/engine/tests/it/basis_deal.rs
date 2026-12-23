//! Every document type that moves the settlements «на підставі» declares whether its base document
//! sets the deal it settles or only fills its details (`Cap::Basis`, the `build` check
//! `settlements::invoice::basis_deal_check`): a new type gets neither meaning by default.

use engine::caps::BasisDeal;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};

/// The build errors of an application with `t_offset`, a type that moves `settlements` «на
/// підставі» `t_sale`, declaring `decls`; empty if it builds.
fn errors_with(decls: &'static [BasisDeal]) -> String {
    TestApp::builder()
        .configure(move |app| {
            app.document(FnDocument::new(
                DocumentTypeMeta::new("t_sale", "Реалізація", "Реалізації", "test")
                    .number_prefix("Р-"),
                |_, _| Ok(MovementSet::new()),
            ));
            let mut meta = DocumentTypeMeta::new("t_offset", "Залік", "Заліки", "test")
                .number_prefix("З-")
                .moves(&["settlements"])
                .based_on(&["t_sale"])
                // The side: not what these tests check.
                .base_side_none("the sale only fills the offset")
                .base_date(BaseDate::may_precede("the sale only fills the offset"));
            for d in decls {
                meta = meta.capability(engine::Cap::Basis(*d));
            }
            app.document(FnDocument::new(meta, |_, _| Ok(MovementSet::new())));
        })
        .try_build()
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default()
}

#[test]
fn a_type_that_settles_on_a_base_says_what_the_base_tells_of_the_deal() {
    let err = errors_with(&[]);
    assert!(
        err.contains("документ `t_offset` веде розрахунки й вводиться «на підставі»"),
        "{err}"
    );
    let err = errors_with(&[BasisDeal::Sets, BasisDeal::Fills]);
    assert!(
        err.contains("`t_offset`") && err.contains("не обидва"),
        "{err}"
    );
    assert_eq!(errors_with(&[BasisDeal::Fills]), "");
    assert_eq!(errors_with(&[BasisDeal::Sets]), "");
}
