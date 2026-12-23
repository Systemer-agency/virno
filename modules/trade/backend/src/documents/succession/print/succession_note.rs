//! «Бухгалтерська довідка про перенесення розрахунків до правонаступника»: the default print form
//! of «Правонаступництво» (`trade.succession`). It shows the act of the reorganization (the act of
//! transfer or the distribution balance, ЦКУ ст. 107 ч. 2, ст. 109) and, contract by contract, the
//! predecessor's balance that passes and the successor's contract; it is signed by the organization
//! (the mandatory details of ст. 9 Закону № 996-XIV, `crate::print::party_change`).

use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{Col, Table};
use print::format;

use crate::documents::codes::SUCCESSION;
use crate::documents::succession::{SuccessionHeader, SuccessionTables};
use crate::print::party_change::{Act, ActParty, build};

/// Code of the form.
pub const SUCCESSION_NOTE: &str = "trade.succession_note";

/// «Бухгалтерська довідка про перенесення розрахунків до правонаступника».
pub struct SuccessionNote;

impl PrintForm for SuccessionNote {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            SUCCESSION_NOTE,
            "Бухгалтерська довідка про перенесення розрахунків до правонаступника",
        )
        .document(SUCCESSION)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Бухгалтерська довідка про перенесення розрахунків до правонаступника» друкується з документа",
            ));
        };
        let f = SuccessionHeader::F;
        let predecessor = doc.header.read_req(f.counterparty)?.id();
        let successor = doc.header.read(f.successor)?.map(|s| s.id());
        let kind = doc
            .header
            .read(f.reorganization)?
            .map(|k| k.label().to_lowercase())
            // saturate: a blank field of a draft prints blank (zero)
            .unwrap_or_default();
        let basis = doc
            .header
            .read(f.basis)?
            // saturate: a blank field of a draft prints blank (zero)
            .unwrap_or_default()
            .trim()
            .to_string();
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Розрахунки", 2),
            Col::text("Договір попередника", 2),
            Col::text("Правонаступник, договір", 3),
            Col::number("Сума, грн"),
        ]);
        let rows = doc.table_draft(SuccessionTables::F.rows).strict()?;
        let mut total = Amount::ZERO;
        for (i, row) in rows.iter().enumerate() {
            // saturate: a blank field of a draft prints blank (zero)
            let amount = row.amount.unwrap_or(Amount::ZERO);
            total += amount;
            // saturate: a blank field of a draft prints blank (zero)
            let balance = row.rest.unwrap_or(Amount::ZERO);
            let what = match (row.side, balance.is_negative()) {
                (Some(engine::settlements::Side::Customer), false) => "Борг покупця (361)",
                (Some(engine::settlements::Side::Customer), true) => "Аванс одержаний (681)",
                (Some(engine::settlements::Side::Supplier), false) => "Борг постачальнику (631)",
                (Some(engine::settlements::Side::Supplier), true) => "Аванс виданий (371)",
                (None, _) => "",
            };
            let name = |id: Option<Id>| -> Result<String> {
                Ok(match id {
                    Some(id) => ctx.repr(&id.to_string())?,
                    None => String::new(),
                })
            };
            let to = row.successor.map(|s| s.id()).or(successor);
            table.row(vec![
                (i + 1).to_string(),
                what.to_string(),
                name(row.contract.map(|c| c.id()))?,
                format!(
                    "{}, {}",
                    name(to)?,
                    name(row.successor_contract.map(|c| c.id()))?
                ),
                format::amount(amount),
            ]);
        }
        let predecessor_name = ctx.party(&predecessor, doc.date)?.full_name;
        let successor_name = match successor {
            Some(s) => ctx.party(&s, doc.date)?.full_name,
            None => String::new(),
        };
        let points = vec![
            format!(
                "{predecessor_name} (попередник) реорганізовано{}; права та обов'язки попередника переходять до правонаступника {successor_name} (стаття 104 Цивільного кодексу України){}.",
                if kind.is_empty() {
                    String::new()
                } else {
                    format!(" шляхом: {kind}")
                },
                if basis.is_empty() {
                    String::new()
                } else {
                    format!(" за документом: {basis}")
                }
            ),
            "Розрахунки з попередником за кожним договором перенесено на договори правонаступника на тих самих рахунках; зобов'язання переходять в обсязі й на умовах, що існували на дату переходу, перебіг позовної давності не змінюється (статті 262, 514 Цивільного кодексу України).".to_string(),
            "Реорганізація не є об'єктом оподаткування ПДВ (підпункт 196.1.7 Податкового кодексу України); податкові накладні, складені на попередника, не коригуються.".to_string(),
        ];
        build(
            ctx,
            doc,
            Act {
                title: "Бухгалтерська довідка",
                subtitle: "(перенесення розрахунків до правонаступника)",
                parties: vec![ActParty::Org("Організація")],
                basis,
                preamble: String::new(),
                points,
                table,
                total: ("Разом перенесено".to_string(), total),
                words_label: "Разом перенесено",
            },
        )
    }
}
