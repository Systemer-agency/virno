//! «Акт переведення боргу», the default print form of «Переведення боргу» (`trade.debt_transfer`):
//! the three parties of the transfer (the creditor, the original and the new debtor, ЦКУ ст. 520),
//! the obligation and its contract, the amount, the transfer agreement (ст. 521, 513) and the
//! consent of the creditor (ст. 520 ч. 1), with the mandatory details of ст. 9 Закону № 996-XIV
//! (`crate::print::party_change`).

use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{Col, Table};
use print::{format, words};

use crate::documents::codes::DEBT_TRANSFER;
use crate::documents::debt_transfer::{DebtTransferHeader, DebtTransferRole};
use crate::print::common::{contract_text, under_contract};
use crate::print::party_change::{Act, ActParty, build, full_name};

/// Code of the form.
pub const DEBT_TRANSFER_ACT: &str = "trade.debt_transfer_act";

/// «Акт переведення боргу».
pub struct DebtTransferAct;

impl PrintForm for DebtTransferAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(DEBT_TRANSFER_ACT, "Акт переведення боргу")
            .document(DEBT_TRANSFER)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Акт переведення боргу» друкується з документа",
            ));
        };
        let f = DebtTransferHeader::F;
        let role = doc
            .header
            .read(f.role)?
            // saturate: a blank field of a draft prints blank (zero)
            .unwrap_or(DebtTransferRole::Creditor);
        let cp = doc.header.read_req(f.counterparty)?.id();
        let new = doc.header.read_req(f.new_counterparty)?.id();
        // saturate: a blank field of a draft prints blank (zero)
        let amount = doc.header.read(f.amount)?.unwrap_or(Amount::ZERO);
        let contract = contract_text(ctx, doc, f.contract.name())?;
        let (creditor, original, new_debtor) = match role {
            DebtTransferRole::Creditor => (
                ActParty::Org("Кредитор"),
                ActParty::Counterparty("Первісний боржник", cp),
                ActParty::Counterparty("Новий боржник", new),
            ),
            DebtTransferRole::OriginalDebtor => (
                ActParty::Counterparty("Кредитор", cp),
                ActParty::Org("Первісний боржник"),
                ActParty::Counterparty("Новий боржник", new),
            ),
            DebtTransferRole::NewDebtor => (
                ActParty::Counterparty("Кредитор", cp),
                ActParty::Counterparty("Первісний боржник", new),
                ActParty::Org("Новий боржник"),
            ),
        };
        let names = [
            full_name(ctx, doc, &creditor)?,
            full_name(ctx, doc, &original)?,
            full_name(ctx, doc, &new_debtor)?,
        ];
        // saturate: a blank field of a draft prints blank (zero)
        let agreement = doc.header.read(f.transfer_agreement)?.unwrap_or_default();
        // saturate: a blank field of a draft prints blank (zero)
        let consent = doc.header.read(f.creditor_consent)?.unwrap_or_default();
        let obligation = if contract.is_empty() {
            "(договір не вказано)".to_string()
        } else {
            under_contract(&contract)
        };
        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Зобов'язання", 3),
            Col::text("Підстава (договір)", 2),
            Col::number("Сума, грн"),
        ]);
        table.row(vec![
            "1".into(),
            "Борг Первісного боржника перед Кредитором, що переходить до Нового боржника"
                .to_string(),
            contract.clone(),
            format::amount(amount),
        ]);
        let mut points = vec![
            format!(
                "Первісний боржник має перед Кредитором заборгованість {obligation} у сумі {} грн.",
                format::amount(amount)
            ),
            format!(
                "Відповідно до статей 520–523 Цивільного кодексу України{} Первісний боржник переводить, а Новий боржник приймає борг перед Кредитором у сумі {} грн ({}).",
                if agreement.trim().is_empty() {
                    String::new()
                } else {
                    format!(" та договору про переведення боргу {}", agreement.trim())
                },
                format::amount(amount),
                words::words_uah_lower(amount)
            ),
        ];
        if !consent.trim().is_empty() {
            points.push(format!(
                "Кредитор надав згоду на переведення боргу: {} (стаття 520 Цивільного кодексу України).",
                consent.trim()
            ));
        }
        points.push(
            "Борг переходить до Нового боржника в обсязі й на умовах, що існували на момент переведення (стаття 522 Цивільного кодексу України); заміна боржника не змінює порядку обчислення та перебігу позовної давності (стаття 262)."
                .to_string(),
        );
        points.push(
            "Акт складено у трьох примірниках, що мають однакову юридичну силу, по одному для кожної зі Сторін."
                .to_string(),
        );
        let preamble = format!(
            "{} (далі — Кредитор), {} (далі — Первісний боржник) і {} (далі — Новий боржник) склали цей акт про таке:",
            names[0], names[1], names[2]
        );
        build(
            ctx,
            doc,
            Act {
                title: "Акт переведення боргу",
                subtitle: "(заміна боржника у зобов'язанні)",
                parties: vec![creditor, original, new_debtor],
                basis: agreement.trim().to_string(),
                preamble,
                points,
                table,
                total: ("Сума боргу".to_string(), amount),
                words_label: "Сума боргу",
            },
        )
    }
}
