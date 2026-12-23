//! `production.plannedCost.fill {doc, item?}` is the «Заповнити за специфікацією» command of the
//! «Встановлення планової собівартості» form. It fills the articles from the product's
//! specification (or from those of every product in the calculation), using the material costs on
//! the document date, and returns the document recalculated, not saved.

use engine::access::DocAction;
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::usecase::{Access, DocInput, InputCtx, Rule, Target, Validate};

use super::{FilledDocument, PLANNED_FILL};
use crate::documents::PLANNED_COST_SETTING;
use crate::documents::planned_cost_setting::PlannedFillParams;
use crate::documents::planned_cost_setting::from_bom::fill_from_bom;

/// `{doc, item?}`.
#[derive(Debug, Clone)]
pub struct PlannedCostFillInput {
    pub doc: DocInput,
    pub params: PlannedFillParams,
}

/// The validation rules of `item`, an optional product id.
fn extra() -> Value {
    let mut rules = serde_json::Map::new();
    rules.insert(PlannedFillParams::F.item.name().into(), "uuid".into());
    Value::Object(rules)
}

impl Validate for PlannedCostFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let item = doc.params.read(PlannedFillParams::F.item)?;
        Ok(PlannedCostFillInput {
            doc,
            params: PlannedFillParams { item },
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

pub struct PlannedCostFill;

impl Query for PlannedCostFill {
    const NAME: &'static str = PLANNED_FILL;
    /// A command of the form: needs `EDIT` on the document in the body, or `CREATE` for a new one.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Статті специфікації продукту (або всіх продуктів калькуляції) за собівартістю матеріалів на дату документа, без запису";
    const LABELS: &'static [(&'static str, &'static str)] = &[("item", "Продукт")];
    /// A material without a cost on the date: the article «Матеріали» would be understated (1006).
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::Business];
    /// A form command builds the document and stores nothing, so it is a read (like every `fill`).
    /// It reads the specifications and the cost of the materials on the date across the
    /// organization, which makes it a computation.
    type Speed = SlowOnLargeData;
    type Input = PlannedCostFillInput;
    type Output = FilledDocument;

    fn execute(&self, input: PlannedCostFillInput, ctx: &ReadCtx<'_>) -> Result<FilledDocument> {
        let item = input.params.item;
        input.doc.run_read(|mut doc| {
            if doc.doc_type != PLANNED_COST_SETTING {
                return Err(Error::field(
                    "doc.type",
                    "Заповнити за специфікацією можна лише встановлення планової собівартості",
                ));
            }
            fill_from_bom(ctx, &mut doc, item)?;
            let doc = ctx.draft_recalc(doc, &[])?.0;
            engine::actions::document_response(ctx, &doc).map(FilledDocument)
        })
    }
}
