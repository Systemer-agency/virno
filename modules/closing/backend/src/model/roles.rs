//! The party roles of the module's documents (each with its glossary entry). The lender of a loan
//! schedule uses the shared role of the core (`PartyRole::LENDER`).

use engine::meta::PartyRole;

use crate::domain::withdrawal::WithdrawalKind;

/// Дебітор: the debtor whose current receivable the commission assesses as doubtful (the rows
/// of «Оцінка сумнівної дебіторської заборгованості»).
pub const DEBTOR: PartyRole = PartyRole::new(
    "DEBTOR",
    "Дебітор",
    "НП(С)БО 10 «Дебіторська заборгованість», п. 4 (дебітори), п. 8 (сумнівна заборгованість) (норму ще звіряємо)",
);

/// Отримувач виведеного капіталу: the person to whom an operation equated to the withdrawal of
/// capital pays (provides) the funds or property: the participant paid the dividends, the
/// non-resident, or the person given the aid (`closing.capital_withdrawal`,
/// `closing.capital_withdrawal_return`).
pub const CAPITAL_RECIPIENT: PartyRole = PartyRole::new(
    "CAPITAL_RECIPIENT",
    "Отримувач виведеного капіталу",
    "ПКУ, п. 135.2, пп. 141.9¹.2 (операції, прирівняні до виведення капіталу) (норму ще звіряємо)",
);

/// The role of the counterparty of an «Операція з виведення капіталу (Дія Сіті)» by its kind
/// (`capital_withdrawal.counterparty`, the deal party; `engine::meta::PartyMeta::by_value`, by
/// design): a participant paid the dividends or the payment on their exit (пп. 141.9¹.2.1,
/// 141.9¹.2.2 ПКУ) is [`PartyRole::PARTICIPANT`]; a creditor paid the interest or the debt of a
/// loan (пп. 141.9¹.2.4–2.5, 2.7 «а») is [`PartyRole::LENDER`]; a lessor paid the lease payments
/// (пп. 137.10.6) is [`PartyRole::LESSOR`]; any other person the capital is paid (provided) to is
/// [`CAPITAL_RECIPIENT`]. A blank kind means the recipient.
pub fn withdrawal_role(kind: Option<WithdrawalKind>) -> Option<PartyRole> {
    use WithdrawalKind as K;
    Some(match kind {
        Some(K::Dividends | K::ParticipantExit) => PartyRole::PARTICIPANT,
        Some(K::InterestNonresidentRelated | K::InterestOther | K::LoanNotCreditedNonresident) => {
            PartyRole::LENDER
        }
        Some(K::FinanceLeaseNotImported) => PartyRole::LESSOR,
        Some(
            K::FinAidNonresident
            | K::FreeTransferNonresident
            | K::InvestmentAbroad
            | K::NonresidentOverdue365
            | K::RoyaltyExcess
            | K::CapitalContribution
            | K::JointActivityContribution
            | K::TrustManagement
            | K::SingleTaxPaymentsExcess
            | K::OwnAccountsAbroad
            | K::PenaltiesRelated
            | K::ArmLengthSale
            | K::ArmLengthPurchase
            | K::ImproperAdvantageOfficial
            | K::ImproperAdvantageCrime
            | K::CfcAdjustedProfit
            | K::OwnSecuritiesRedemption
            | K::JointActivityPayment
            | K::PenaltiesNonresident
            | K::ServicesNonresident
            | K::CommissionNonresident
            | K::Other,
        )
        | None => CAPITAL_RECIPIENT,
    })
}
