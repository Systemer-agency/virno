//! Module code calls a method in the transaction of
//! a call only with the mark that its context is inside a checked call. The mark is made by the
//! proof of that call or by the root of the composition with `&mut App`; module code makes
//! neither, so a context without the mark calls no method.
use engine::platform::api::access::key::{Root, Within};

fn mark() -> Within<'static> {
    Within::Root(Root(()))
}

fn main() {
    let _ = mark;
}
