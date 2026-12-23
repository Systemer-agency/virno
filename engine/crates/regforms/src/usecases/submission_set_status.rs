//! `regforms.submission.setStatus {id, status, note?, filedOn?, receipt?}`: marks an exported
//! package as accepted by the DPS (on `filedOn`, the business date by default, with the
//! registration number of the receipt) or not accepted, as the receipt says (automatic exchange is
//! outside the MVP). A rejected package does not count for numbering: the document is filed again
//! as before. A «прийнято» receipt is a «подано» fact in the journal ([`crate::filing`]).

use engine::usecase::{Command, WriteEffect};
use engine::{InteractiveReads, Result, WriteCtx};
use kernel::Id;

use crate::journal::{Status, Submission};
use crate::service;

engine::input! {
    pub struct StatusInput {
        id: ["required", "uuid"],
        status: ["required", {"one_of": Receipt}],
        note: ["trim", "string", {"max_length": 500}],
        filedOn: "iso_date",
        receipt: ["trim", "string", {"max_length": 40}],
    }
}

/// The DPS receipt outcomes a submission can be marked with (`status`): accepted or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum Receipt {
    #[value(code = Status::Accepted.code())]
    Accepted,
    #[value(code = Status::Rejected.code())]
    Rejected,
}

impl Receipt {
    /// The status of the submission.
    fn status(self) -> Status {
        match self {
            Receipt::Accepted => Status::Accepted,
            Receipt::Rejected => Status::Rejected,
        }
    }
}

/// `regforms.submission.setStatus`.
pub struct RegformsSubmissionSetStatus;

impl Command for RegformsSubmissionSetStatus {
    const NAME: &'static str = "regforms.submission.setStatus";
    /// `SET_STATUS` of the main form of the submission's package.
    const ACCESS: engine::usecase::Access = engine::usecase::Access::object(
        &crate::access::REGFORM,
        crate::access::SET_STATUS,
        engine::usecase::Target::Via("id", crate::access::submission_form),
    );
    const DESCRIPTION: &'static str = "Позначити подання як прийняте або не прийняте ДПС";
    /// No such submission; the status cannot change so.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["regforms.export"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    /// The journal group: the status of a submission.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    /// Stores the receipt of the package in the journal of submissions.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = StatusInput;
    /// The package; the answer is its submissions read again.
    type Output = Id;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Vec<Submission>>()
    }

    fn respond(&self, package: &Id, ctx: &dyn InteractiveReads) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(service::package_submissions(
            ctx, package,
        )?)?)
    }

    fn execute(&self, input: StatusInput, ctx: &mut WriteCtx<'_>) -> Result<Id> {
        let status = input.status.status();
        let filed_on = input
            .filed_on
            .as_deref()
            .map(|d| super::date(d, "filedOn"))
            .transpose()?;
        service::set_status(
            ctx,
            &input.id,
            status,
            input.note.as_deref(),
            filed_on,
            input.receipt.as_deref(),
        )
    }
}
