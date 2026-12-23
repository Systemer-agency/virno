//! The arity of a point is one of three types, `One`, `Optional` or `Many`: the behaviour without a
//! contribution is defined once per arity, so no crate can add a fourth.
struct Twice;

impl engine::app::Arity for Twice {
    const KIND: engine::app::ArityKind = engine::app::ArityKind::Many;
}

fn main() {}
