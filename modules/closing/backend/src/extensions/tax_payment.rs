//! The kind of a profit tax payment: «Авансовий внесок при виплаті дивідендів» (ПКУ пп. 57.1-1.2)
//! goes to the same budget account as the profit tax (Дт 641 Кт 311), but it is not the tax of a
//! declared period: it is credited against the tax of the payment year's return (додаток ЗП, рядки
//! 16.2–16.4.2). The extension adds the field «Вид платежу» to every bank payment of a tax; blank
//! means a payment of the tax. Posting an advance payment records it as paid in the register
//! `closing.dividend_advance` (the rule of the payment «до/або одночасно з виплатою дивідендів»).

use engine::extension::{Anchor, Checks, Draft, Extension, Moves, Phase, Read, RegisterKey};
use engine::kinds::Tax;
use engine::meta::Condition;
use engine::ports::{TaxPaymentBank, TaxPaymentOp, TaxPaymentView};
use engine::prelude::*;
use engine::typed::{ByCap, DocFields, FieldEnum, Kind, NoTables, RegisterRecord};

use crate::registers::dividend_advance::{AdvanceOp, DividendAdvanceRecord};

/// The kind of a payment of the profit tax other than the tax of a declared period.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaxPaymentKind {
    #[value(
        code = "DIVIDEND_ADVANCE",
        label = "Авансовий внесок при виплаті дивідендів"
    )]
    DividendAdvance,
}

/// The module's field on a bank payment of a tax.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ProfitTaxPaymentKind {
    #[field(
        label = "Вид платежу",
        hint = "Для податку на прибуток: «Авансовий внесок при виплаті дивідендів» (пп. 57.1-1.2 ПКУ) — порожньо, якщо це сплата податку за звітний період",
        visible_when(Condition::field_in(TaxPaymentView::F.operation, &[TaxPaymentOp::TaxPayment.code()]))
    )]
    pub tax_payment_kind: Option<TaxPaymentKind>,
}

impl Extension for ProfitTaxPaymentKind {
    type On = ByCap<TaxPaymentBank>;
    type Fields = Self;
    type Tables = NoTables;
    // Before the tax field, because «Громада» of the module of local taxes comes after it (a single
    // anchor of two modules would depend on their order, D12).
    const ANCHOR: Anchor = Anchor::Before(TaxPaymentView::F.tax.name());
    const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<DividendAdvanceRecord>()];

    /// Posting: the advance payment is a payment of the profit tax.
    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase != Phase::Commit || ext.tax_payment_kind.is_none() {
            return Ok(());
        }
        let profit_tax = r.catalog_by_code(Tax::CODE, Tax::PROFIT_TAX.code())?;
        let is_profit_tax = on.view.operation == Some(TaxPaymentOp::TaxPayment)
            && on
                .view
                .tax
                .is_some_and(|t| profit_tax.as_ref().is_some_and(|p| p.id == t.id()));
        if !is_profit_tax {
            out.error(
                Self::F.tax_payment_kind,
                "Вид «Авансовий внесок при виплаті дивідендів» — лише для сплати податку на прибуток підприємств",
            );
        }
        Ok(())
    }

    /// Posting: the advance payment is recorded paid (the payment of the profit tax of another
    /// kind is refused by `check`).
    fn contribute(
        _r: &PostingCtx<'_>,
        on: &Read<Self>,
        ext: &Draft<Self>,
        out: &mut Moves<Self>,
    ) -> Result<()> {
        if ext.tax_payment_kind == Some(TaxPaymentKind::DividendAdvance)
            && on.view.operation == Some(TaxPaymentOp::TaxPayment)
            && let Some(amount) = on.view.amount.filter(|a| a.is_positive())
        {
            out.movement(
                DividendAdvanceRecord {
                    operation: AdvanceOp::Paid,
                    amount,
                    excess: Amount::ZERO,
                    base: Amount::ZERO,
                }
                .receipt(),
            )?;
        }
        Ok(())
    }
}
