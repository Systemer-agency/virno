//! `trade.customsDeclaration.fill {doc, receipt}` — the command «Заповнити за надходженням»
//! (Alt+F) of the form «Митна декларація (імпорт)»: the goods of the receipt chosen in the dialog of the
//! command (the rows of the other receipts of the same contract stay), not declared yet by the other posted declarations, each
//! row naming the receipt (the receipt is a field of the rows, so the command asks for it);
//! the document is returned recalculated and not saved. A receipt the declaration cannot clear
//! (not an import, not posted, declared in full) is the error of the parameter `receipt`.

use engine::access::DocAction;
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::usecase::{Access, DocInput, InputCtx, Rule, Target, Validate};

use super::{CUSTOMS_DECLARATION_FILL, FilledDocument};
use crate::documents::codes::CUSTOMS_DECLARATION;
use crate::documents::customs_declaration::{CustomsFillParams, fill_by_receipt};

/// `{doc, receipt}`.
#[derive(Debug, Clone)]
pub struct CustomsDeclarationFillInput {
    pub doc: DocInput,
    pub receipt: Id,
}

/// The rules for `receipt`: a document id.
fn extra() -> Value {
    let mut rules = serde_json::Map::new();
    rules.insert(
        CustomsFillParams::F.receipt.name().to_string(),
        json!(["required", "uuid"]),
    );
    Value::Object(rules)
}

impl Validate for CustomsDeclarationFillInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let doc = DocInput::validate_with(data, ctx, &extra())?;
        let Some(receipt) = doc.params.read(CustomsFillParams::F.receipt)? else {
            // The `required` rule above already rejects a blank one.
            return Err(Error::field(
                CustomsFillParams::F.receipt.name(),
                "Оберіть надходження товарів: рядки декларації заповнюються з нього",
            ));
        };
        Ok(CustomsDeclarationFillInput {
            doc,
            receipt: receipt.id(),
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

pub struct CustomsDeclarationFill;

impl Query for CustomsDeclarationFill {
    const NAME: &'static str = CUSTOMS_DECLARATION_FILL;
    /// A form command needs `EDIT` on the type of the document in the body, or `CREATE` for an
    /// unsaved one (the baseline access rule). A document that the body newly points to needs its
    /// `READ` (the object stage).
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Рядки митної декларації з товарів обраного надходження, ще не оформлених іншими деклараціями, без запису";
    const DETAILS: &'static str = "Заповнює рядки митної декларації товарами надходження `receipt` (проведеного, імпортного), лишаючи рядки інших надходжень того самого договору, з кількістю, ще не оформленою іншими проведеними деклараціями, фактурною вартістю й ставкою ПДВ; кожен рядок називає надходження. Документ не записується.";
    const LABELS: &'static [(&'static str, &'static str)] = &[("receipt", "Надходження товарів")];
    /// A form command builds the document and stores nothing, so it is a read. It reads the receipt
    /// and its posted declarations, so it counts as a computation.
    type Speed = SlowOnLargeData;
    type Input = CustomsDeclarationFillInput;
    type Output = FilledDocument;

    fn execute(
        &self,
        input: CustomsDeclarationFillInput,
        ctx: &ReadCtx<'_>,
    ) -> Result<FilledDocument> {
        let receipt = input.receipt;
        input
            .doc
            .fill_read(ctx, CUSTOMS_DECLARATION_FILL, |mut doc| {
                if doc.doc_type != CUSTOMS_DECLARATION {
                    return Err(Error::field(
                        "doc.type",
                        "За надходженням так заповнюється лише митна декларація (імпорт)",
                    ));
                }
                fill_by_receipt(ctx, &mut doc, &receipt)?;
                let doc = ctx.draft_recalc(doc, &[])?.0;
                engine::actions::document_response(ctx, &doc).map(FilledDocument)
            })
    }
}
