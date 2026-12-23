//! What the module adds to objects it does not own, one file per target.
//!
//! * [`contract`]: the «Фінансові умови» section of the core catalog `contract` and its checks;
//! * [`debt_on_bank`]: the debt and interest registers that bank documents move when they pay or
//!   receive under a financial contract (the movements come from the port `DebtSettlement`,
//!   [`crate::ports`]).

pub mod contract;
pub mod debt_on_bank;

use engine::ModuleBuilder;

/// Registers the extensions; keep the order of the extensions of one target.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<contract::ContractTerms>()
        .extend::<debt_on_bank::DebtOnBankReceipt>()
        .extend::<debt_on_bank::DebtOnBankPayment>();
    // «Вид договору» and «Вид діяльності» of a contract derived from «Вид фінансового договору»
    m.contribute::<engine::core_catalogs::ContractTermSources>(
        engine::core_catalogs::ContractTermSource {
            field: contract::ContractTerms::F.fin_kind.name(),
            hint: contract::terms_of,
        },
    );
}
