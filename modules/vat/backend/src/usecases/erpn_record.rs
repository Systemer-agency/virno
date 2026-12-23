//! `vat.erpn.record {id, date, status?, regNumber?, reason?}`: the ЄРПН state of an issued tax
//! invoice or adjustment as M.E.Doc shows it, entered by the accountant in the external mode of the
//! accounting policy (`vat.erpnExternal = true`). It holds the real registration number and date of
//! the receipt, or a suspension, or a rejection. The deadlines and penalties of п. 201.10 and
//! ст. 120¹ ПКУ run to that date, and a decreasing adjustment reduces the liabilities on it
//! (п. 192.1.1 ПКУ).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use crate::invoices::registers::erpn::simulator::{self, Recorded, Registration};
use crate::invoices::registers::erpn::{ErpnStored, Submitted};

engine::input! {
    /// `{id, date, status?, regNumber?, reason?}`: `status` is `REGISTERED` by default.
    #[derive(Debug)]
    pub struct ErpnRecordInput {
        id: ["required", "uuid"],
        date: ["required", "date"],
        status: {"one_of": RecordedStatus},
        regNumber: ["trim", "string", {"max_length": 20}],
        reason: ["trim", "string", {"max_length": 1000}],
    }
}

/// The states the accountant enters from M.E.Doc (`status`): registered, suspended, refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, engine::CodeEnum)]
pub enum RecordedStatus {
    #[default]
    #[value(code = ErpnStored::Registered.code())]
    Registered,
    #[value(code = ErpnStored::Suspended.code())]
    Suspended,
    #[value(code = ErpnStored::Rejected.code())]
    Rejected,
}

impl RecordedStatus {
    fn submitted(self) -> Submitted {
        match self {
            RecordedStatus::Registered => Submitted::Registered,
            RecordedStatus::Suspended => Submitted::Suspended,
            RecordedStatus::Rejected => Submitted::Rejected,
        }
    }
}

pub struct ErpnRecord;

impl Command for ErpnRecord {
    const NAME: &'static str = "vat.erpn.record";
    /// Changing a tax invoice's ЄРПН state is an action of the «Реєстр ПН і ЄРПН» register, not a
    /// change of the document, so it needs `RUN` (the access plan baseline).
    const ACCESS: Access = Access::processor("vat.registry", ProcAction::Run);
    const DESCRIPTION: &'static str = "Ввести стан ПН / РК в ЄРПН з M.E.Doc: реєстраційний номер і дату квитанції, зупинення чи відмову";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["regforms.documents.export"],
        next: &["vat.erpnStatus.list"],
        ..engine::usecase::Workflow::NONE
    };
    const STABILITY: engine::usecase::Stability = engine::usecase::Stability::Beta;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("id", "Податкова накладна / розрахунок коригування"),
        ("date", "Дата реєстрації (квитанції)"),
        ("status", "Стан у ЄРПН"),
        ("regNumber", "Реєстраційний номер у ЄРПН"),
        ("reason", "Примітка"),
    ];
    /// No such document (1004); not a posted issued tax document, or the policy is in simulator
    /// mode (1006); the registration date is in a closed period (1002).
    const ERRORS: &'static [ErrorCode] = &[
        ErrorCode::NotFound,
        ErrorCode::Business,
        ErrorCode::PeriodLocked,
    ];
    /// A registration books the entries dated with it (a decreasing adjustment, the tax credit of
    /// a tax invoice of type 14).
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    /// The journal group: the registration of a tax invoice in the ЄРПН.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    type Input = ErpnRecordInput;
    /// The ЄРПН state record and the call's warnings; [`simulator::answer`] builds the response.
    type Output = Registration;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<simulator::SubmitResult>()
    }

    fn respond(&self, done: &Registration, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(simulator::answer(ctx, done)?)?)
    }

    fn execute(&self, input: ErpnRecordInput, ctx: &mut WriteCtx<'_>) -> Result<Registration> {
        let status = input.status.map(|s| s.get());
        // saturate: no status means registered, the method's default (`status?`)
        let status = status.unwrap_or_default().submitted();
        simulator::record(
            ctx,
            &input.id,
            &Recorded {
                status,
                reg_number: input.reg_number.map(|v| v.to_string()),
                on: *input.date,
                reason: input.reason.map(|v| v.to_string()),
            },
        )
    }
}
