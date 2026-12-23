//! `hr.tckNotice.fill {doc, from?, to?}`: a command of the «Повідомлення до ТЦК» form. It collects
//! the posted hires and dismissals of conscripts, persons liable for military service and
//! reservists that have no posted notice, for the header's ТЦК (п. 34 Порядку № 1487).

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, InputCtx, Validate};

use crate::hr::documents::tck_notice::{FILL, TCK_NOTICE, fill};

#[derive(Debug, Clone)]
pub struct TckNoticeFillInput {
    pub doc: DocInput,
    pub from: Option<Date>,
    pub to: Option<Date>,
}

fn extra() -> Value {
    json!({"from": "date", "to": "date"})
}

impl Validate for TckNoticeFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let d = |k: &str| {
            doc.params
                .get(k)
                .and_then(Value::as_str)
                // saturate: a report or a read method shows a missing value as empty (0 / blank);
                // it writes nothing to the books
                .and_then(|s| kernel::parse_date(s).ok())
        };
        let (from, to) = (d("from"), d("to"));
        Ok(TckNoticeFillInput { doc, from, to })
    }

    fn schema() -> Value {
        let mut schema = DocInput::schema();
        if let (Some(m), Value::Object(extra)) = (schema.as_object_mut(), extra()) {
            m.extend(extra);
        }
        schema
    }
}

pub struct TckNoticeFill;

impl Query for TckNoticeFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Повідомлення до ТЦК з проведених прийнять і звільнень осіб на військовому обліку без повідомлення, без запису";
    const LABELS: &'static [(&'static str, &'static str)] = &[("from", "З"), ("to", "По")];
    /// A form command builds the document and stores nothing, so it is a read. It is a computation
    /// because it reads the posted hires and dismissals of the period.
    type Speed = SlowOnLargeData;
    type Input = TckNoticeFillInput;
    type Output = Value;

    fn execute(&self, input: TckNoticeFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        let (from, to) = (input.from, input.to);
        input.doc.run_read(|mut doc| {
            if doc.doc_type != TCK_NOTICE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити можна лише повідомлення ТЦК",
                ));
            }
            fill(ctx, &mut doc, from, to)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc)
        })
    }
}
