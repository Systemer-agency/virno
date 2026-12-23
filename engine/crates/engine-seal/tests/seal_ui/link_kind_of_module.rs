//! The kinds of a link are a closed list of the core (`engine::links`): a module cannot declare its
//! own kind, because the client handles every kind with an exhaustive `switch`.
use engine::links::{LinkKind, LinkKindMarker};

pub struct Gifts;

impl LinkKindMarker for Gifts {
    const KIND: LinkKind = LinkKind::Mentions;
}

fn main() {}
