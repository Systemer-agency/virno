//! A condition of a form has one shape, `Condition`, in `visible_when` and in `when` of
//! a choice parameter, as in `required_when`; the retired pair «field, values» is not accepted.
use engine::meta::{ChoiceParam, FieldMeta};

fn main() {
    let _ = FieldMeta::string("rate", "Курс").visible_when("foreign", &["true"]);
    let _ = ChoiceParam::values("kind", &["SALE"]).when("operation", &["SALE"]);
}
