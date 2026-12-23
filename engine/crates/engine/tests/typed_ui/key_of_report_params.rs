//! A key of search is a field of a document or of a catalog card, not a parameter of a
//! report.
use engine::kinds::Counterparty;
use engine::typed::{Ref, ReportParams};

#[derive(ReportParams)]
struct Params {
    #[field(label = "Контрагент", key)]
    counterparty: Option<Ref<Counterparty>>,
}

fn main() {}
