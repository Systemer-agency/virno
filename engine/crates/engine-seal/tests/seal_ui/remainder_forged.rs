//! What a factory «на підставі» gives is the remainder of its base document or the declared whole,
//! made only by `Taken::rest` (the base document less what the posted documents on it took) and
//! `Taken::whole`. A module builds neither one bypassing them, so no factory copies its base
//! document whole while saying it took the rest.
use engine::document::fill::Take;
use engine::typed::Remainder;

fn forge<T>(value: T) -> Remainder<T> {
    Remainder(value, Take::Rest)
}

fn main() {
    let _ = forge::<()>;
}
