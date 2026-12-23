//! «Акт приймання-передачі права вимоги», the default print form of «Відступлення права вимоги»
//! (`trade.claim_assignment`). In it the original creditor hands over to the new creditor the claim
//! against the debtor and the documents that certify it (ЦКУ ст. 517 ч. 1); it states the face
//! value of the claim, the price (ст. 656 ч. 3) and the agreement (ст. 513). This covers our claim
//! against a buyer, or against a supplier to deliver the goods for the advance we paid. When the
//! organization is the debtor (of a debt or of the goods for an advance), it is not a party to the
//! act: the form is then «Бухгалтерська довідка про заміну кредитора» on the notice it received
//! (ст. 516). The mandatory details are those of ст. 9 Закону № 996-XIV
//! (`crate::print::party_change`).

use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{Col, Table};
use print::{format, words};

use crate::documents::claim_assignment::{AssignmentRole, ClaimAssignmentHeader};
use crate::documents::codes::CLAIM_ASSIGNMENT;
use crate::print::common::{contract_text, under_contract};
use crate::print::party_change::{Act, ActParty, build, full_name};

/// Code of the form.
pub const CLAIM_ASSIGNMENT_ACT: &str = "trade.claim_assignment_act";

/// «Акт приймання-передачі права вимоги».
pub struct ClaimAssignmentAct;

impl PrintForm for ClaimAssignmentAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CLAIM_ASSIGNMENT_ACT, "Акт приймання-передачі права вимоги")
            .document(CLAIM_ASSIGNMENT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Акт приймання-передачі права вимоги» друкується з документа",
            ));
        };
        let f = ClaimAssignmentHeader::F;
        let role = doc.header.read_req(f.role)?;
        let cp = doc.header.read_req(f.counterparty)?.id();
        let new = doc.header.read_req(f.new_counterparty)?.id();
        // saturate: a blank field of a draft prints blank (zero)
        let amount = doc.header.read(f.amount)?.unwrap_or(Amount::ZERO);
        // saturate: a blank field of a draft prints blank (zero)
        let price = doc.header.read(f.price)?.unwrap_or(Amount::ZERO);
        let agreement = doc
            .header
            .read(f.assignment_agreement)?
            // saturate: a blank field of a draft prints blank (zero)
            .unwrap_or_default()
            .trim()
            .to_string();
        let (assignor, assignee, debtor) = match role {
            AssignmentRole::Assignor | AssignmentRole::AdvanceAssignor => (
                ActParty::Org("Первісний кредитор"),
                ActParty::Counterparty("Новий кредитор", new),
                ActParty::Counterparty("Боржник", cp),
            ),
            AssignmentRole::Debtor | AssignmentRole::AdvanceDebtor => (
                ActParty::Counterparty("Первісний кредитор", cp),
                ActParty::Counterparty("Новий кредитор", new),
                ActParty::Org("Боржник"),
            ),
            AssignmentRole::Assignee => (
                ActParty::Counterparty("Первісний кредитор", cp),
                ActParty::Org("Новий кредитор"),
                ActParty::Counterparty("Боржник", new),
            ),
        };
        let names = [
            full_name(ctx, doc, &assignor)?,
            full_name(ctx, doc, &assignee)?,
            full_name(ctx, doc, &debtor)?,
        ];
        // The contract the claim arose from, between the debtor and the original creditor: the
        // header's one for the assignor and the debtor; for the new creditor it is not in the
        // books.
        let contract = match role {
            AssignmentRole::Assignor
            | AssignmentRole::Debtor
            | AssignmentRole::AdvanceDebtor
            | AssignmentRole::AdvanceAssignor => contract_text(ctx, doc, f.contract.name())?,
            AssignmentRole::Assignee => String::new(),
        };
        let obligation = if contract.is_empty() {
            String::new()
        } else {
            format!(" {}", under_contract(&contract))
        };
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Право вимоги", 3),
            Col::text("Підстава (договір)", 2),
            Col::number("Сума вимоги, грн"),
        ]);
        // We assign our claim to the goods for the advance we paid the supplier.
        let goods = if role == AssignmentRole::AdvanceAssignor {
            " поставити товар на суму сплаченого авансу"
        } else {
            ""
        };
        table.row(vec![
            "1".into(),
            format!("Вимога до {} (Боржник){goods}", names[2]),
            contract.clone(),
            format::amount(amount),
        ]);
        let agreement_text = if agreement.is_empty() {
            String::new()
        } else {
            format!(" та договору відступлення права вимоги {agreement}")
        };
        if matches!(role, AssignmentRole::Debtor | AssignmentRole::AdvanceDebtor) {
            let advance = role == AssignmentRole::AdvanceDebtor;
            let notice = doc
                .header
                .read(f.notice)?
                // saturate: a blank field of a draft prints blank (zero)
                .unwrap_or_default()
                .trim()
                .to_string();
            let what = if advance {
                " поставити товар на суму сплаченого авансу"
            } else {
                ""
            };
            let points = vec![
                format!(
                    "{} (Первісний кредитор) відступив {} (Новий кредитор) право вимоги до {} (Боржник){what}{obligation} у сумі {} грн ({}) відповідно до статей 512–519 Цивільного кодексу України{agreement_text}.",
                    names[0],
                    names[1],
                    names[2],
                    format::amount(amount),
                    words::words_uah_lower(amount)
                ),
                if notice.is_empty() {
                    "Письмового повідомлення про заміну кредитора не зазначено: до нього виконання Первісному кредиторові є належним (стаття 516 Цивільного кодексу України).".to_string()
                } else {
                    format!(
                        "Боржника повідомлено про заміну кредитора: {notice} (стаття 516 Цивільного кодексу України)."
                    )
                },
                if advance {
                    // The tax documents do not change.
                    "Аванс, одержаний від Первісного кредитора, у тій самій сумі разом з податком на додану вартість переходить на розрахунки з Новим кредитором (стаття 514 Цивільного кодексу України). Податкова накладна на аванс лишається складеною на Первісного кредитора; розрахунок коригування до неї і податкова накладна на Нового кредитора на суму авансу не складаються (пункти 187.1, 192.1 Податкового кодексу України).".to_string()
                } else {
                    "Заборгованість Боржника за договором переходить на розрахунки з Новим кредитором у тій самій сумі (стаття 514 Цивільного кодексу України).".to_string()
                },
            ];
            return build(
                ctx,
                doc,
                Act {
                    title: "Бухгалтерська довідка про заміну кредитора",
                    subtitle: "(відступлення права вимоги)",
                    // The organization signs its own statement alone; the text names the creditors.
                    parties: vec![debtor],
                    basis: agreement,
                    preamble: String::new(),
                    points,
                    table,
                    total: ("Сума вимоги".to_string(), amount),
                    words_label: "Сума вимоги",
                },
            );
        }
        let mut points = vec![
            format!(
                "Відповідно до статей 512–519 Цивільного кодексу України{agreement_text} Первісний кредитор передає, а Новий кредитор приймає право вимоги до {} (Боржник){goods}{obligation} у сумі {} грн ({}).",
                names[2],
                format::amount(amount),
                words::words_uah_lower(amount)
            ),
            "До Нового кредитора переходять права Первісного кредитора в обсязі і на умовах, що існували на момент переходу цих прав (стаття 514 Цивільного кодексу України). Разом з цим актом Первісний кредитор передає документи, що засвідчують права, які передаються (стаття 517).".to_string(),
        ];
        points.push(if price.is_positive() {
            format!(
                "Ціна відступлення права вимоги — {} грн ({}).",
                format::amount(price),
                words::words_uah_lower(price)
            )
        } else {
            "Право вимоги відступлено без компенсації.".to_string()
        });
        points.push(
            "Акт складено у двох примірниках, що мають однакову юридичну силу, по одному для кожної зі Сторін."
                .to_string(),
        );
        let preamble = format!(
            "{} (далі — Первісний кредитор) і {} (далі — Новий кредитор) склали цей акт про таке:",
            names[0], names[1]
        );
        // The act is signed by the creditors; the debtor is named in its text.
        build(
            ctx,
            doc,
            Act {
                title: "Акт приймання-передачі права вимоги",
                subtitle: "(відступлення права вимоги)",
                parties: vec![assignor, assignee],
                basis: agreement,
                preamble,
                points,
                table,
                total: ("Сума вимоги".to_string(), amount),
                words_label: "Сума вимоги",
            },
        )
    }
}
