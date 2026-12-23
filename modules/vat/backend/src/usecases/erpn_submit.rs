//! `vat.erpn.submit {id, date?}`: submits a posted tax invoice or adjustment to the ЄРПН
//! (simulator). The result is registration, suspension or rejection, with the deadline and the
//! penalty for late registration (п. 201.10 ПКУ, ст. 120¹ ПКУ).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use crate::invoices::registers::erpn::simulator::{self, Registration};

engine::input! {
    /// `{id, date?}` of the ЄРПН actions (`date`: the day of the action, today by default).
    #[derive(Debug)]
    pub struct ErpnSubmitInput {
        id: ["required", "uuid"],
        date: "date",
    }
}

pub struct ErpnSubmit;

impl Command for ErpnSubmit {
    const NAME: &'static str = "vat.erpn.submit";
    /// Changing a tax invoice's ЄРПН state is an action of the «Реєстр ПН і ЄРПН» register, not a
    /// change of the document, so it needs `RUN` (the access plan baseline).
    const ACCESS: Access = Access::processor("vat.registry", ProcAction::Run);
    const DESCRIPTION: &'static str = "Надіслати ПН / РК на реєстрацію в ЄРПН (симулятор)";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["vat.taxInvoice.generate"],
        next: &["vat.erpnStatus.list"],
        ..engine::usecase::Workflow::NONE
    };
    const STABILITY: engine::usecase::Stability = engine::usecase::Stability::Beta;
    const LABELS: &'static [(&'static str, &'static str)] = super::ERPN_LABELS;
    /// No such document (1004); not a posted issued tax document (1006); the registration date is
    /// in a closed period (1002).
    const ERRORS: &'static [ErrorCode] = &[
        ErrorCode::NotFound,
        ErrorCode::Business,
        ErrorCode::PeriodLocked,
    ];
    /// A registration books the entries dated with it (a decreasing adjustment registered by the
    /// supplier, the tax credit of a tax invoice of type 14).
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = ErpnSubmitInput;
    /// The ЄРПН state record, with the call's warnings and missing limit; [`simulator::answer`]
    /// builds the response.
    type Output = Registration;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<simulator::SubmitResult>()
    }

    fn respond(&self, done: &Registration, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(simulator::answer(ctx, done)?)?)
    }

    fn execute(&self, input: ErpnSubmitInput, ctx: &mut WriteCtx<'_>) -> Result<Registration> {
        simulator::submit(ctx, &input.id, input.date.map(Valid::into_inner))
    }
}
