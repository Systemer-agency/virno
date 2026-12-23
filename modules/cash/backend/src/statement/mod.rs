//! Bank statement import (`cash.bankStatement.preview` / `cash.bankStatement.import`), a
//! sub-feature of the module kept in one folder. The file is parsed ([`parser`],
//! 1CClientBankExchange in CP1251, UTF-8 or CP866) and each payment is recognized ([`matcher`]:
//! counterparty, contract, invoice, tax, fee, own account). Duplicates of lines imported before are
//! detected by an import key stored in the document header (`importKey`), lines entered by hand
//! before the import are matched with their documents by date, amount and direction of the money
//! ([`entered`]), and the file is checked against the ledger ([`analysis`]). The import creates
//! draft documents (optionally posted, [`import`]). The results are typed ([`output`]); the RPC
//! methods are in [`usecases`].

pub mod documents;
pub mod domain;
pub mod model;
pub mod queries;
pub mod usecases;

pub use documents::import;
pub use domain::parser;
pub use model::output;
pub use queries::{analysis, matcher};

pub use analysis::{Analysis, AnalyzedLine, StatementParams, analyze, parse_statement};
pub use import::import_statement;
