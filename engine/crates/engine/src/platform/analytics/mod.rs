//! The analytics of the books by concept R: the format of epoch 9, that is, the code space of the
//! analytic types ([`codes`]), the sets of dimensions and their key ([`dim_set`]) and the ceiling
//! of the cost object ([`ceiling`]). What is stored is frozen with the release of epoch 9; an
//! organization's rules, the document fields, closing by cost object and the reports build on it
//! without changing the stored form.

pub mod address;
pub mod codes;
pub mod decl;
pub mod derived;
pub(crate) mod dim_set;
pub mod doc;
pub mod org_rules;
pub mod prices;
pub mod registers;
pub(crate) mod regulated;
pub mod resolve;
pub mod rules;
pub mod side;
pub mod split;
pub(crate) mod usage;

pub use address::{CostAddress, DraftAddress};
pub use codes::AnalyticTypeCode;
pub use decl::{AnalyticTypeDecl, FromCatalog, OwnList, Regulated, TypeDeclaration};
pub use dim_set::DimSetKey;
pub use doc::{AnalyticValue, Analytics, DefaultSource, DefaultValue, KindValue, LineRef};
pub use resolve::Ceiling;
pub use side::{EntrySides, SideView};
pub use split::{AnalyticsSplit, PartPlace, SplitPart, SplitShare};
