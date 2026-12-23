//! The register `closing.capital_withdrawal_tax` of the tax on withdrawn capital (turnovers by kind
//! and counterparty: the base, the credit of п. 141.4 ПКУ, the tax;
//! [`crate::queries::capital_tax`]) and the declaration of its mirror on the ledger ([`mirror`]):
//! 641 of the source `closing.capital_withdrawal_tax` (template Т1.1). From the mirror follow the
//! rule of the books `closing.capital_withdrawal_tax_matches_ledger` (the register = its entries on
//! 641) and the month-end rule `engine.register_matches_ledger_month_end`. The state rules of a
//! closed month (`engine.closed_month_income_expense_zero`, `engine.closed_year_result_zero`,
//! `engine.closed_month_is_current`) belong to the closing of the core
//! (`engine::closing::invariants`).

use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use engine::{Basis, Cost, Gate, Level, Measure, Mirror, Outcome, RuleDecl, RuleMeta};

use engine::closing::gl::acc;

use crate::queries::capital_tax::{CAPITAL_TAX_SOURCE, ReturnKind, WithdrawalKind};

/// A record of `closing.capital_withdrawal_tax`. A receipt (document `closing.capital_withdrawal`)
/// holds the base, the used credit of п. 141.4 ПКУ and the tax of an operation by its kind and
/// counterparty. An expense (document `closing.capital_withdrawal_return`, пп. 137.10.5 ПКУ, rows
/// 41–45 of the appendix ДІЯ) holds the return of its funds (property) and the decrease of the tax.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "closing.capital_withdrawal_tax",
    label = "Податок на виведений капітал",
    turnover
)]
pub struct CapitalTaxRecord {
    #[dim(label = "Вид операції")]
    pub kind: WithdrawalKind,
    #[dim(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
    /// What came back; empty for the operations themselves.
    #[dim(label = "Що повернуто")]
    pub return_kind: Option<ReturnKind>,
    #[resource(label = "База оподаткування")]
    pub base: Amount,
    #[resource(label = "Податок на доходи нерезидента (п. 141.4 ПКУ)")]
    pub credit: Amount,
    #[resource(label = "Податок")]
    pub tax: Amount,
    #[resource(label = "Повернуто коштів (майна) за операцією")]
    pub returned: Amount,
}

/// `closing.capital_withdrawal_tax_matches_ledger` (document rule): a document's turnover of the
/// resource `tax` in the register `closing.capital_withdrawal_tax` equals Кт 641 − Дт 641 (with
/// sub-accounts) in its entries of the source `closing.capital_withdrawal_tax`. So the liability
/// for the tax on withdrawn capital that the appendix ДІЯ sums is the one the ledger shows (Закон
/// № 996-XIV ст. 9 ч. 3–4; ПКУ пп. 137.10.1). The source distinguishes this tax on 641 from the
/// profit tax of ст. 134 (step `closing.profit_tax`) and from the other taxes.
pub const TAX_RULE: RuleDecl = RuleDecl {
    code: "closing.capital_withdrawal_tax_matches_ledger",
    label: "Податок на виведений капітал у регістрі відповідає проводкам Кт 641",
    norm: engine::invariants::LEDGER_NORM,
    meta: tax_meta,
};

/// A mirror of L2 with a filter of the source (template Т1.1), blocking before the commit
/// (`Cm·Bug`). It reads its register and 641.
fn tax_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    .also(Basis::verified(
        "Податковий кодекс України",
        "пп. 137.10.1, п. 141.9-1",
        2026,
        11,
        1,
    ))
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Bug)
    .since("0.5.0")
    .cost(Cost::PerRecorder)
    .legal_paths(&["closing.capital_withdrawal"])
    .violation_scenario(
        "closing/the-register-of-the-tax-on-withdrawn-capital-equals-the-entries-on-641",
    )
}

/// The register's mirror on the ledger takes 641 (Кт − Дт) only from entries with the source
/// `closing.capital_withdrawal_tax` (the profit tax of ст. 134, the other taxes and the payments on
/// 641 are other entries). It has no key (the document as a whole) and compares the tax. A mirror
/// limited to one source has no typed side, so an accountant's entry on 641 is not the tax of a
/// «ПнВК».
pub fn mirror() -> Mirror {
    Mirror::on(CAPITAL_TAX_REGISTER, &[acc::TAXES])
        .sign(-1)
        .source(CAPITAL_TAX_SOURCE)
        .res(CapitalTaxRecord::F.tax.name(), Measure::Amount, TAX_RULE)
}

/// Register of the tax by kind (turnovers).
pub const CAPITAL_TAX_REGISTER: &str = CapitalTaxRecord::CODE;

/// The register and its mirror (with its rule).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.register(CapitalTaxRecord::register_def())
        .mirror(mirror());
}
