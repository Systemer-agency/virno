//! An analytic type of a module over the books is never «Регламентований»: the
//! declaration has no such switch, and no method makes one.
use module_sdk::decl::{AnalyticTypeDecl, AnalyticValues};

fn main() {
    let _ = AnalyticTypeDecl {
        code: "projects.project".parse().unwrap(),
        label: "Проєкт".to_string(),
        values: AnalyticValues::OwnList,
        cost_object: true,
        hierarchy: false,
        place: None,
        regulated: true,
    };
}
