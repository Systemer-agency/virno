//! Two operations with the same code (codes given by expressions are an error of `App::build`).
use engine::typed::DocOperation;

#[derive(DocOperation)]
enum PayOp {
    #[op(code = "BANK_FEE", label = "Комісія")]
    BankFee,
    #[op(code = "BANK_FEE", label = "Комісія банку")]
    Fee,
}

fn main() {}
