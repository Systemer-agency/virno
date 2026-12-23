//! `hr.salaryChange.fill {doc, scope, division?, position?, method, value, rounding?}`: a command
//! of the «Зміна окладів» form. It takes the employees in scope (all / division / position) working
//! on the date and gives each a new salary by percent, by amount or as a set value, rounded to the
//! kopeck, hryvnia or 10 hryvnias, half away from zero. The document is returned recalculated, not
//! saved.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, InputCtx, Validate, one_of};

use engine::typed::TypedRow;

use crate::hr::documents::salary_change::{
    FILL, FillChange, FillMethod, FillRounding, FillScope, FillSpec, SALARY_CHANGE,
    SalaryChangeFillParams, fill,
};

#[derive(Debug, Clone)]
pub struct SalaryChangeFillInput {
    pub doc: DocInput,
    pub scope: FillScope,
    pub division: Option<Id>,
    pub position: Option<Id>,
    pub change: FillChange,
    pub rounding: FillRounding,
}

/// The LIVR rules of the parameters (the names of [`SalaryChangeFillParams`]).
fn extra() -> Value {
    let f = SalaryChangeFillParams::F;
    let mut rules = serde_json::Map::new();
    rules.insert(
        f.scope.name().into(),
        json!(["required", one_of::<FillScope>()]),
    );
    rules.insert(f.division.name().into(), json!("uuid"));
    rules.insert(f.position.name().into(), json!("uuid"));
    rules.insert(
        f.method.name().into(),
        json!(["required", one_of::<FillMethod>()]),
    );
    rules.insert(f.value.name().into(), json!(["required", "number"]));
    rules.insert(f.rounding.name().into(), one_of::<FillRounding>());
    Value::Object(rules)
}

impl Validate for SalaryChangeFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let f = SalaryChangeFillParams::F;
        let p = &doc.params;
        // LIVR has checked the values (`one_of`, `uuid`, `number`, the required scope and method),
        // so a typed read that fails is an error of its field.
        // saturate: the scope is required by LIVR, so the default (all the employees) is never used
        let scope = p.read(f.scope)?.unwrap_or(FillScope::All);
        let division = p.read(f.division)?.map(|r| r.id());
        let position = p.read(f.position)?.map(|r| r.id());
        let mut errors = Vec::new();
        if scope == FillScope::Division && division.is_none() {
            errors.push(FieldError::new(
                f.division.name(),
                "Підрозділ потрібен для охоплення «підрозділ»",
            ));
        }
        if scope == FillScope::Position && position.is_none() {
            errors.push(FieldError::new(
                f.position.name(),
                "Посада потрібна для охоплення «посада»",
            ));
        }
        Error::check(errors)?;
        let value = p.read_or_default(f.value)?;
        let rounding = p
            .read(f.rounding)?
            // saturate: without a rounding the parameter's default applies: to a kopeck
            .unwrap_or(FillRounding::Kopeck);
        Ok(SalaryChangeFillInput {
            division,
            position,
            change: FillChange::of(
                p.read(f.method)?
                    // saturate: the method is required by LIVR, so the default (a percent) is never
                    // used
                    .unwrap_or(FillMethod::Percent),
                value,
            ),
            scope,
            rounding,
            doc,
        })
    }

    fn schema() -> Value {
        let mut schema = DocInput::schema();
        if let (Some(m), Value::Object(extra)) = (schema.as_object_mut(), extra()) {
            m.extend(extra);
        }
        schema
    }
}

pub struct SalaryChangeFill;

impl Query for SalaryChangeFill {
    const NAME: &'static str = FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Рядки зміни окладів з працівників за охопленням, без запису";
    const DETAILS: &'static str = "Заповнити зміну окладів працівниками за охопленням (усі, підрозділ, посада) і способом (відсоток, сума, нове значення) з округленням (KOP, UAH, TEN).";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("scope", "Охоплення"),
        ("method", "Спосіб"),
        ("value", "Значення"),
        ("rounding", "Округлення"),
        ("division", "Підрозділ"),
        ("position", "Посада"),
    ];
    /// A form command builds the document and stores nothing, so it is a read. It is a computation
    /// because it reads every employee of the organization.
    type Speed = SlowOnLargeData;
    type Input = SalaryChangeFillInput;
    type Output = Value;

    fn execute(&self, input: SalaryChangeFillInput, ctx: &ReadCtx<'_>) -> Result<Value> {
        let SalaryChangeFillInput {
            doc,
            scope,
            division,
            position,
            change,
            rounding,
        } = input;
        doc.run_read(|mut d| {
            if d.doc_type != SALARY_CHANGE {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити можна лише зміну окладів",
                ));
            }
            let spec = FillSpec {
                scope,
                division,
                position,
                change,
                rounding,
            };
            fill(ctx, &mut d, &spec)?;
            let d = ctx.draft_recalc(d, &[])?.0;
            engine::actions::document_response(ctx, &d)
        })
    }
}
