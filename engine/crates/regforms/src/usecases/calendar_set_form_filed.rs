//! `regforms.calendar.setFormFiled {org, form, files}`: in the reporting calendar, the accountant
//! switches a Держстат form off for the organization, or back on. Only a respondent of a form's
//! survey files it (1-ПВ and 3-борг: by the sample or the continuous survey; 9-ЗЕЗ: with operations
//! with non-residents), and the program does not know the respondent lists. A switched-off form
//! stays in the calendar as «не подаємо» and is not on the «Потребує уваги» panel. Whether a ДПС
//! form is filed follows from the organization's profile, so it cannot be switched off.

use engine::kinds::Organization;
use engine::typed::Kind;
use engine::usecase::{Access, Code, Command, ErrorCode, Target, WriteEffect};
use engine::{Error, InteractiveReads, Result, WriteCtx};
use kernel::Id;
use serde::Serialize;

use crate::format::XmlFormat;

engine::input! {
    pub struct SetFormFiledInput {
        org: ["required", "uuid"],
        form: ["trim", "to_uc", "required", {"like": "^[JFS][0-9]{7}$"}],
        files: ["required", "boolean"],
    }
}

/// Whether the organization files the form after the call.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformFormFiled")]
pub struct FormFiled {
    pub form: String,
    pub files: bool,
}

/// `regforms.calendar.setFormFiled`.
pub struct RegformsCalendarSetFormFiled;

engine::receipt! {
    /// What `regforms.calendar.setFormFiled` wrote: the form of `org` switched off or on.
    pub struct FormSwitched {
        pub org: Id,
        pub form: Code,
    }
}

impl Command for RegformsCalendarSetFormFiled {
    const NAME: &'static str = "regforms.calendar.setFormFiled";
    /// `SET_STATUS` of the form, as for the «подано» mark.
    const ACCESS: Access = Access::object(
        &crate::access::REGFORM,
        crate::access::SET_STATUS,
        Target::Param("form"),
    );
    const DESCRIPTION: &'static str = "Позначити, що організація не подає форму Держстату (не респондент), або увімкнути її знову";
    /// An unknown form or organization (a ДПС form gives 1001 on `form`).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["regforms.calendar.list"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    /// The journal group: the state of a report.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    /// It writes the list of the forms the organization does not file.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = SetFormFiledInput;
    /// The form switched; the answer reads whether the organization files it.
    type Output = FormSwitched;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<FormFiled>()
    }

    fn respond(
        &self,
        done: &FormSwitched,
        ctx: &dyn InteractiveReads,
    ) -> Result<serde_json::Value> {
        let off = crate::journal::forms_not_filed(ctx, &done.org)?;
        Ok(serde_json::to_value(FormFiled {
            form: done.form.as_str().to_string(),
            files: !off.iter().any(|f| f == done.form.as_str()),
        })?)
    }

    fn execute(&self, input: SetFormFiledInput, ctx: &mut WriteCtx<'_>) -> Result<FormSwitched> {
        let org = *input.org;
        let form = crate::registry::require(ctx, &input.form)?;
        ctx.catalog_item_of(Organization::CODE, &org)?;
        if form.package.format != XmlFormat::Derzhstat {
            return Err(Error::field(
                "form",
                format!(
                    "Форму {} ДПС організація подає за своїм профілем — вимкнути можна лише форму Держстату",
                    form.package.code
                ),
            ));
        }
        crate::journal::set_form_filed(
            ctx,
            &org,
            &form.package.code,
            input.files,
            &crate::service::now(),
        )?;
        ctx.notify(crate::RegformsEntity::Regforms, org, "CHANGED");
        Ok(FormSwitched {
            org,
            form: Code::new(form.package.code.as_str())?,
        })
    }
}
