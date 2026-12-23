//! The core adapters of «Перевірка обліку». Each reads one source the program already checks and
//! maps every field of it into a remark. It destructures the source struct without `..`, so a new
//! field does not compile until it is mapped. The adapters that read the closing (its stored
//! diagnostics, its dry run, the checks of a year) belong to the layer above
//! (`accounting::review`); the core registers all of them in the order of the screen.

pub(crate) mod document_warnings;
pub(crate) mod reconciliation;
pub(crate) mod repost;
pub(crate) mod rules;
pub(crate) mod rules_recalculated;
#[cfg(test)]
pub(crate) mod tests;

pub(crate) use document_warnings::DocumentWarnings;
pub(crate) use reconciliation::Reconciliation;
pub(crate) use repost::Repost;
pub(crate) use rules::Rules;
pub(crate) use rules_recalculated::RulesRecalculated;
