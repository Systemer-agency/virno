//! `regforms.submission.list {org?, form?, year?, status?, document?, mainOnly?}`: the journal of
//! submissions, newest first (without file bytes).

use engine::Result;
use engine::usecase::Query;

use crate::journal::{self, Filter, Status, Submission};

engine::input! {
    pub struct ListInput {
        org: "uuid",
        form: ["trim", "to_uc", {"like": "^[JFS][0-9]{7}$"}],
        // not-a-norm: technical: the year bounds in the request schema (2000–2099) check the input,
        // they are not a norm
        year: ["integer", {"number_between": [2000, 2099]}],
        status: {"one_of": Status},
        document: "uuid",
        mainOnly: "boolean",
    }
}

/// `regforms.submission.list`.
pub struct RegformsSubmissionList;

impl Query for RegformsSubmissionList {
    const NAME: &'static str = "regforms.submission.list";
    /// `VIEW` of the form `form`; without `form`, only the submissions of the forms the caller may
    /// view (`Target::Codes`).
    const ACCESS: engine::usecase::Access = engine::usecase::Access::object(
        &crate::access::REGFORM,
        crate::access::VIEW,
        engine::usecase::Target::Codes("form"),
    );
    const DESCRIPTION: &'static str = "Журнал подань форм звітності (новіші спершу)";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = engine::usecase::Fast;
    type Input = ListInput;
    type Output = Vec<Submission>;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ListInput,
        ctx: &dyn engine::InteractiveReads,
    ) -> Result<Vec<Submission>> {
        let filter = Filter {
            org: input.org.map(|o| *o),
            form: input.form,
            // saturate: the year is validated 2000–2099 by the schema of the input: it always fits i32
            year: input.year.and_then(|y| i32::try_from(y).ok()),
            status: input.status.map(|s| s.get()),
            // saturate: the filter «main only» is off unless asked
            main_only: input.main_only.unwrap_or(false),
            doc_id: input.document.map(|d| *d),
        };
        let mut list = journal::list(ctx, &filter)?;
        // The package is the object of the right: its main form (`submission_form`).
        list.retain(|s| crate::access::can(ctx, &s.package_form, crate::access::VIEW));
        let cal = engine::calendar::NormCalendar::load(ctx)?;
        // The deadline of the period (п. 49.18, 49.20 ПКУ), none for a form of a document.
        for s in &mut list {
            if s.doc_id.is_none()
                && let Ok(form) = crate::registry::require(ctx, &s.package_form)
            {
                s.deadline = form.package.deadline_for(ctx, &cal, &s.period)?;
                s.deadline_note = form.package.deadline_note_for(ctx, &cal, &s.period)?;
            }
        }
        Ok(list)
    }
}
