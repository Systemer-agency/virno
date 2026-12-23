//! The VAT liabilities of a disposal that is a use «в операціях, що не є господарською діяльністю
//! платника податку» (пп. «г» п. 198.5 ПКУ): a non-current asset bought with VAT leaves the books
//! without a supply (a shortage found by a count, a written-off low-value asset).
//!
//! **Basis** (ПКУ, ред. від 26.11.2026). Under п. 198.5 абз. 1 the payer charges the liabilities
//! «виходячи з бази оподаткування, визначеної відповідно до пункту 189.1 …, та скласти не пізніше
//! останнього дня звітного (податкового) періоду … зведену податкову накладну за … необоротними
//! активами, придбаними/виготовленими з податком на додану вартість …, у разі якщо такі …
//! необоротні активи … починають використовуватися: … г) в операціях, що не є господарською
//! діяльністю платника податку (крім випадків, передбачених пунктом 189.9 …)». Under п. 189.1 the
//! base of a non-current asset is «балансової (залишкової) вартості, що склалася станом на початок
//! звітного (податкового) періоду». The liabilities go to the consolidated tax invoice of type 13
//! with the conditional ІПН 600000000000 (Порядок № 1307, п. 8, 11) and to lines 4.1–4.3 of the
//! return.
//!
//! **Which disposal** ([`ground`]): a liquidation by an organization that is a VAT payer on the
//! date, when the header names no ground of п. 189.9 абз. 2 (`vatExemption`: a destruction by force
//! majeure, a liquidation without the consent of the payer, such as a theft confirmed by a
//! document, or a document of the dismantling filed to the tax authority; with such a ground
//! neither п. 189.9 nor пп. «г» applies):
//! * **a shortage**: the residual value of a tangible asset goes to 947 «Нестачі і втрати від
//!   псування цінностей» ([`super::liquidation_vat::is_shortage`]). It is not a liquidation by the
//!   decision of the payer (п. 189.9 абз. 1), so the exception in пп. «г» does not cover it.
//!   Whether a shortage of a fixed asset without a document of a theft falls under пп. «г» (and not
//!   a supply of п. 189.9 at the carrying amount at the liquidation, tax invoice of type 05) is an
//!   open reading of the norm. Variant (а) applies, as the tax service holds: ЗІР 101.07 № 43739
//!   (`zir-43739`: «знищене, втрачене … — податкові зобов'язання відповідно до п. 198.5 … виходячи
//!   з бази … п. 189.1») and 101.15 № 35874 (a theft confirmed by a document gives no liabilities);
//! * **a written-off low-value asset** (tax groups 10, 11: not a fixed asset by пп. 14.1.138, so
//!   not a liquidation of п. 189.9): an open reading. Variant (а) applies, the liabilities on the
//!   residual value at the start of the month ([`LOW_VALUE_WRITE_OFF`]), as the tax service holds:
//!   ЗІР 101.04 № 31493 and № 43859. With the method 100 % in the month of the commissioning the
//!   residual value is zero, so there is nothing to charge.
//!
//! An intangible asset gives nothing (a provisional decision; a shortage of one is hardly a fact).
//! A fixed asset liquidated by the decision of the payer is the supply of п. 189.9
//! ([`super::liquidation_vat`]), not this.
//!
//! **Booking** ([`super::compensating::post_on`]): Dt <the account of the residual value, 947 or
//! 976, with its expense item> Ct 641 and the event `CONDITIONAL` of `vat_events` without a
//! counterparty. «Сформувати ПН» of `mod-vat` draws up the consolidated tax invoice of type 13 for
//! it on the last day of the month. The rate is that of the purchase (`inputVat`, required for a
//! row with a positive base: the program does not know how the asset came).

use engine::vat::conditional::Use;

use super::{VatExemption, liquidation_vat};
use crate::model::AssetCard;

/// Why a liquidation is a use not in the business activity (пп. «г» п. 198.5 ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ground {
    /// A shortage found by a count (the residual value on 947).
    Shortage,
    /// A low-value asset (tax groups 10, 11) written off.
    LowValueWriteOff,
}

impl Ground {
    /// The text of the operation in the entry.
    pub const fn what(self) -> &'static str {
        match self {
            Ground::Shortage => "нестача",
            Ground::LowValueWriteOff => "списання малоцінного необоротного активу",
        }
    }
}

/// The reading in force for a low-value asset written off by wear or breakage: (а) the liabilities
/// of пп. «г» п. 198.5 ПКУ on the residual value at the start of the month, or (б) none. Variant
/// (а) applies; this is the one place to change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LowValueWriteOff {
    Liable,
    NotLiable,
}

/// Variant (а) of the write-off of a low-value asset.
pub const LOW_VALUE_WRITE_OFF: LowValueWriteOff = LowValueWriteOff::Liable;

/// The use that the liabilities go to: пп. «г», the consolidated tax invoice of type 13.
pub const USE: Use = Use::NonBusiness;

/// The ground for the liabilities of пп. «г» п. 198.5 ПКУ in a liquidation row of `card` (`None` if
/// there is none). `payer`: the organization is a VAT payer on the date; `residual_account`: the
/// account of the residual value; `exemption`: the ground of п. 189.9 абз. 2 in the header.
pub fn ground(
    card: &AssetCard,
    payer: bool,
    residual_account: &str,
    exemption: VatExemption,
) -> Option<Ground> {
    if !payer || card.is_intangible() {
        return None;
    }
    match exemption {
        VatExemption::Liable => {}
        VatExemption::ForceMajeure
        | VatExemption::WithoutConsent
        | VatExemption::DismantlingDoc => {
            return None;
        }
    }
    if liquidation_vat::is_shortage(residual_account) {
        return Some(Ground::Shortage);
    }
    if card.tax_one_off() && !in_production_cost(card) {
        return match LOW_VALUE_WRITE_OFF {
            LowValueWriteOff::Liable => Some(Ground::LowValueWriteOff),
            LowValueWriteOff::NotLiable => None,
        };
    }
    None
}

/// Whether the cost of a low-value asset goes into the cost of the products (its expense account is
/// 23 «Виробництво» or 91 «Загальновиробничі витрати»). The tax service exempts such an asset from
/// the liabilities of its write-off: ЗІР 101.04 № 31493 (a reading of the position, not a norm: «…
/// нараховуються, якщо вартість таких МНМА не включається до вартості іншої готової продукції»).
/// The write-off warns about it ([`PRODUCTION_TEXT`]).
pub fn in_production_cost(card: &AssetCard) -> bool {
    let account = card.expense.account.code();
    account.starts_with(engine::acc::PRODUCTION.code())
        || account.starts_with(engine::acc::OVERHEADS.code())
}

/// The warning of a low-value asset of the production written off ([`in_production_cost`]).
pub const PRODUCTION_TEXT: &str = "Малоцінний необоротний актив виробництва (рахунок витрат 23 чи 91): його вартість входить до собівартості продукції, тож ПЗ за пп. «г» п. 198.5 ПКУ при списанні не нараховано — так ДПС (ЗІР, категорія 101.04, № 31493: ПЗ нараховуються, «якщо вартість таких МНМА не включається до вартості іншої готової продукції»). Це позиція податкового органу, а не норма; тимчасове рішення, правило уточнюється. Якщо продукція звільнена від ПДВ чи не є об'єктом оподаткування, нарахуйте ПЗ самі";

/// The error for a row with a ground and a positive base but no «ПДВ при придбанні».
pub const INPUT_VAT_REQUIRED: &str = "Вкажіть «ПДВ при придбанні»: нестача необоротного активу чи списання малоцінного необоротного активу, придбаного або виготовленого з ПДВ, — операція поза господарською діяльністю, що дає податкові зобов'язання за пп. «г» п. 198.5 ПКУ від залишкової вартості на початок місяця. Придбано без ПДВ або ПЗ уже нараховано — «Без ПЗ за п. 198.5 ПКУ»";
