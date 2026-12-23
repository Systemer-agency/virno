//! `vat.erpn.registerByBuyer {id, date?}`: the buyer registers a decreasing adjustment (simulator).
//! The liabilities decrease on that registration (пп. 192.1.1 ПКУ, the last paragraph), with the
//! entry Дт 641 Кт 643 on the registration date.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use super::erpn_submit::ErpnSubmitInput;
use crate::invoices::registers::erpn::simulator::{self, Registration};

pub struct ErpnRegisterByBuyer;

impl Command for ErpnRegisterByBuyer {
    const NAME: &'static str = "vat.erpn.registerByBuyer";
    /// Changing a tax invoice's ЄРПН state is an action of the «Реєстр ПН і ЄРПН» register, not a
    /// change of the document, so it needs `RUN` (the access plan baseline).
    const ACCESS: Access = Access::processor("vat.registry", ProcAction::Run);
    const DESCRIPTION: &'static str = "Реєстрація РК на зменшення покупцем (симулятор)";
    const STABILITY: engine::usecase::Stability = engine::usecase::Stability::Beta;
    const LABELS: &'static [(&'static str, &'static str)] = super::ERPN_LABELS;
    /// No such document (1004); not a decreasing adjustment waiting for the buyer (1006); the
    /// registration date is in a closed period (1002).
    const ERRORS: &'static [ErrorCode] = &[
        ErrorCode::NotFound,
        ErrorCode::Business,
        ErrorCode::PeriodLocked,
    ];
    /// The registration books the decrease of the liabilities (Dt 641 Ct 643) on its date.
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    /// The journal group: the registration of a tax invoice in the ЄРПН.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    type Input = ErpnSubmitInput;
    /// The ЄРПН state record and the call's warnings; [`simulator::answer`] builds the response.
    type Output = Registration;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<simulator::SubmitResult>()
    }

    fn respond(&self, done: &Registration, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(simulator::answer(ctx, done)?)?)
    }

    fn execute(&self, input: ErpnSubmitInput, ctx: &mut WriteCtx<'_>) -> Result<Registration> {
        simulator::buyer_register(ctx, &input.id, input.date.map(Valid::into_inner))
    }
}
