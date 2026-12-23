//! The `Adapter` that builds the remarks
//! of the diagnostics of a source with their `ERROR` and block is made by the core for an adapter
//! of the platform only (`CoreBuilder::review_adapter`) — a module cannot write one as a literal.
//! (`Adapter::stub` exists only with `engine/test-stubs`, which a product build has not —
//! `review_adapter_bypass.rs`.)
use engine::review::Adapter;

fn literal() -> Adapter {
    Adapter { remarks: Vec::new() }
}

fn main() {
    let _ = literal;
}
