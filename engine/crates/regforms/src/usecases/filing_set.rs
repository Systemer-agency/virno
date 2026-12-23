//! `regforms.filing.set {org, form, period, key?, document?, filed, filedOn?, receipt?, state?}`:
//! the accountant states that a report is filed, or removes that mark. The program files nothing
//! itself and gets no receipt, so a report filed through filing software, the electronic cabinet or
//! on paper becomes «подано» by this mark. The mark applies to the report (the reporting calendar,
//! the «Регламентована звітність» grid) or to its declaration document (`document`: a posted
//! document of a type in [`crate::filing::FiledDocuments`], which gives the form, the period and
//! the state). The mark is a row of the journal of submissions ([`crate::filing::mark`]), dated by
//! `filedOn` (the business date by default), with the registration number of the receipt; the
//! receipt of an exported file is still set with `regforms.submission.setStatus`.

use engine::kinds::Organization;
use engine::platform::api::target::RegformState;
use engine::typed::Kind;
use engine::usecase::{Access, Code, Command, ErrorCode, Target, WriteEffect};
use engine::{Error, FieldError, InteractiveReads, Result, WriteCtx};
use kernel::Id;

use crate::filing::{self, FilingState, Mark};

engine::input! {
    pub struct SetInput {
        org: ["required", "uuid"],
        form: ["trim", "to_uc", "required", {"like": "^[JFS][0-9]{7}$"}],
        period: ["trim", "required", "string"],
        key: ["trim", "string", {"max_length": 200}],
        document: "uuid",
        filed: ["required", "boolean"],
        filedOn: "iso_date",
        receipt: ["trim", "string", {"max_length": 40}],
        state: {"one_of": RegformState},
    }
}

/// `regforms.filing.set`.
pub struct RegformsFilingSet;

engine::receipt! {
    /// What `regforms.filing.set` wrote: the mark of the report `form` for `period` of `org` (and
    /// of its submission key, whose parts are separated by `|`; a blank part is `None`), set or
    /// removed.
    pub struct FilingWritten {
        pub org: Id,
        pub form: Code,
        pub period: Code,
        pub key: Option<Vec<Option<Code>>>,
    }
}

/// The parts of a submission key (`<community>|<kind>`, `doc:<id>`) as codes of a receipt; a key
/// that is not made of codes is refused on the field before anything is written.
fn key_parts(key: &str) -> Result<Vec<Option<Code>>> {
    key.split('|')
        .map(|part| {
            if part.is_empty() {
                return Ok(None);
            }
            Code::new(part).map(Some).map_err(|_| {
                Error::field(
                    "key",
                    format!("Ключ подання «{key}» — очікуються коди, розділені «|»"),
                )
            })
        })
        .collect()
}

impl FilingWritten {
    /// The submission key again.
    fn key(&self) -> Option<String> {
        self.key.as_ref().map(|parts| {
            parts
                .iter()
                .map(|p| match p {
                    Some(code) => code.as_str(),
                    // A blank part of the key, as `key_parts` reads it.
                    None => "",
                })
                .collect::<Vec<_>>()
                .join("|")
        })
    }
}

impl Command for RegformsFilingSet {
    const NAME: &'static str = "regforms.filing.set";
    /// `SET_STATUS` of the form, as the receipt of a submission.
    const ACCESS: Access = Access::object(
        &crate::access::REGFORM,
        crate::access::SET_STATUS,
        Target::Param("form"),
    );
    const DESCRIPTION: &'static str =
        "Позначити звіт чи документ декларації поданим (дата, квитанція) або зняти позначку";
    /// An unknown form, organization or document (a period the form is not filed for, or a document
    /// of another report, gives 1001); a report that is filed already or a correction without a
    /// filed report gives 1006.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    /// The journal group: the state of a report.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    /// Writes the «подано» mark into the journal of submissions, or removes it.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = SetInput;
    /// The report marked; the answer is its state of the filing read again.
    type Output = FilingWritten;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<FilingState>()
    }

    fn respond(
        &self,
        done: &FilingWritten,
        ctx: &dyn InteractiveReads,
    ) -> Result<serde_json::Value> {
        let period = super::period(done.period.as_str())?;
        let key = done.key();
        let state =
            filing::filing_state(ctx, &done.org, done.form.as_str(), &period, key.as_deref())?;
        Ok(serde_json::to_value(state)?)
    }

    fn execute(&self, input: SetInput, ctx: &mut WriteCtx<'_>) -> Result<FilingWritten> {
        let org = *input.org;
        let period = super::period(&input.period)?;
        let form = crate::registry::require(ctx, &input.form)?;
        ctx.catalog_item_of(Organization::CODE, &org)?;
        if let Err(why) = form.package.applies_to(&period) {
            return Err(Error::field("period", why));
        }
        let key = input.key.as_deref().filter(|k| !k.is_empty());
        let key_receipt = key.map(key_parts).transpose()?;
        let mut state = super::state(input.state);
        let doc = match input.document {
            None => None,
            Some(id) => {
                let doc = ctx.document(&id)?;
                let report = filing::report_of(ctx, &doc)?;
                let fits = doc.org == org
                    && report
                        .as_ref()
                        .is_some_and(|r| r.form == form.package.code && r.period == period);
                if !fits {
                    return Err(Error::Validation {
                        messages: vec![FieldError::new(
                            "document",
                            format!(
                                "Документ {} — не звіт {} за {}",
                                doc.number,
                                form.package.code,
                                period.label()
                            ),
                        )],
                    });
                }
                if input.filed && !doc.is_posted() {
                    return Err(Error::business(format!(
                        "Документ {} не проведено: поданим позначають проведений документ — саме він зберігає подані рядки",
                        doc.number
                    )));
                }
                if let Some(r) = report {
                    state = r.state;
                }
                Some(doc.id)
            }
        };
        if input.filed {
            let filed_on = match input.filed_on.as_deref() {
                Some(d) => super::date(d, "filedOn")?,
                None => ctx.today(),
            };
            filing::mark(
                ctx,
                &Mark {
                    org,
                    form: &form.package.code,
                    period,
                    key,
                    doc,
                    state,
                    filed_on,
                    receipt: input.receipt.as_deref(),
                },
            )?;
        } else {
            filing::unmark(ctx, &org, &form.package.code, &period, key, doc.as_ref())?;
        }
        ctx.notify(crate::RegformsEntity::Regforms, org, "CHANGED");
        if let Some(d) = doc {
            ctx.notify(engine::audit::AuditEntity::Document, d, "CHANGED");
        }
        Ok(FilingWritten {
            org,
            form: Code::new(form.package.code.as_str())?,
            period: Code::new(period.to_string())?,
            key: key_receipt,
        })
    }
}
