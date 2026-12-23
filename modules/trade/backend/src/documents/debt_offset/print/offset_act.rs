//! «Акт взаємозаліку», the default print form of «Взаємозалік заборгованостей»
//! (`trade.debt_offset`): an offset of counter homogeneous claims (Art. 601 of the Civil Code of
//! Ukraine).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title, number and date; both parties with their
//! codes, tax status, addresses and bank accounts; the content of the operation (the debts of each
//! party under its contract before the offset, the offset amount and the debts after it); the
//! amount in words; the positions and names of the representatives of both parties with places to
//! sign.

use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use print::data;
use print::data::{Col, Table};
use print::{format, words};

use crate::documents::codes::DEBT_OFFSET;
use crate::documents::common::Side;
use crate::print::common::{act_signatures, contract_text, under_contract};

/// Code of the form.
pub const OFFSET_ACT: &str = "trade.offset_act";

const TEMPLATE: &str = include_str!("../../../../templates/offset_act.typ");

/// «Акт взаємозаліку».
pub struct OffsetAct;

/// The settlement debt under a contract just before the document, in UAH (negative for an advance).
fn debt_before(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    counterparty: &Ref<Counterparty>,
    contract: Option<Ref<Contract>>,
    side: Side,
) -> Result<Amount> {
    let Some(contract) = contract else {
        return Ok(Amount::ZERO);
    };
    let filter = DimFilter::new()
        .eq("counterparty", counterparty)
        .eq("contract", contract)
        .eq("side", side.code());
    ctx.balance_total(
        "settlements",
        &doc.org,
        MomentBound::Before(doc.moment()),
        &filter,
    )?
    .amount(engine::settlements::SettlementRecord::F.amount.name())
}

impl PrintForm for OffsetAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(OFFSET_ACT, "Акт взаємозаліку")
            .document(DEBT_OFFSET)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal("«Акт взаємозаліку» друкується з документа"));
        };
        let title = "Акт взаємозаліку";
        let org = ctx.organization(&doc.org, doc.date)?;
        let cp_id = doc
            .header
            .read_req(super::super::model::DebtOffsetHeader::F.counterparty)?
            .id();
        let cp = ctx.party(&cp_id, doc.date)?;
        let h = super::super::model::DebtOffsetHeader::F;
        // saturate: a blank amount of the offset prints zero (saving rejects a non-positive one)
        let amount = doc.header.read(h.amount)?.unwrap_or(Amount::ZERO);
        // Our debt is offset against a future supply, so the part above the debt of the buyer is
        // its advance.
        let future_supply = doc
            .header
            .read(super::super::model::DebtOffsetHeader::F.offset_kind)?
            == Some(super::super::model::OffsetKind::FutureSupply);
        let customer_contract = contract_text(ctx, doc, h.customer_contract.name())?;
        let supplier_contract = contract_text(ctx, doc, h.supplier_contract.name())?;
        let receivable = debt_before(
            ctx,
            doc,
            &Ref::new(cp_id),
            doc.header.read(h.customer_contract)?,
            Side::Customer,
        )?;
        let payable = debt_before(
            ctx,
            doc,
            &Ref::new(cp_id),
            doc.header.read(h.supplier_contract)?,
            Side::Supplier,
        )?;

        let mut table = Table::new(vec![
            Col::center("№"),
            Col::text("Заборгованість", 2),
            Col::text("Підстава (договір)", 2),
            Col::number("До зарахування, грн"),
            Col::number("Зараховано, грн"),
            Col::number("Після зарахування, грн"),
        ]);
        table.row(vec![
            "1".into(),
            format!("{} перед {}", cp.name, org.name),
            customer_contract.clone(),
            format::amount(receivable),
            format::amount(amount),
            format::amount(receivable - amount),
        ]);
        table.row(vec![
            "2".into(),
            format!("{} перед {}", org.name, cp.name),
            supplier_contract.clone(),
            format::amount(payable),
            format::amount(amount),
            format::amount(payable - amount),
        ]);
        table.fit_width(data::PORTRAIT_WIDTH_MM);

        let preamble = format!(
            "{} (далі — Сторона 1), з одного боку, і {} (далі — Сторона 2), з другого боку, \
             склали цей акт про таке:",
            org.full_name, cp.full_name
        );
        let mut points = vec![
            format!(
                "Сторона 2 має заборгованість перед Стороною 1 {} у сумі {} грн.",
                or_missing(&under_contract(&customer_contract)),
                format::amount(receivable.max_of(Amount::ZERO))
            ),
            format!(
                "Сторона 1 має заборгованість перед Стороною 2 {} у сумі {} грн.",
                or_missing(&under_contract(&supplier_contract)),
                format::amount(payable.max_of(Amount::ZERO))
            ),
            if future_supply {
                format!(
                    "Відповідно до статті 601 Цивільного кодексу України Сторони зараховують \
                     заборгованість Сторони 1 на суму {} грн ({}) у рахунок майбутньої поставки \
                     Стороною 1 товарів (робіт, послуг) Стороні 2 {}.",
                    format::amount(amount),
                    words::words_uah_lower(amount),
                    or_missing(&under_contract(&customer_contract))
                )
            } else {
                format!(
                    "Відповідно до статті 601 Цивільного кодексу України Сторони зараховують \
                     зустрічні однорідні вимоги на суму {} грн ({}).",
                    format::amount(amount),
                    words::words_uah_lower(amount)
                )
            },
            format!(
                "Після зарахування заборгованість Сторони 2 перед Стороною 1 становить {} грн, \
                 заборгованість Сторони 1 перед Стороною 2 — {} грн.",
                format::amount((receivable - amount).max_of(Amount::ZERO)),
                format::amount((payable - amount).max_of(Amount::ZERO))
            ),
        ];
        let prepaid = amount - receivable.max_of(Amount::ZERO).min_of(amount);
        if future_supply && prepaid.is_positive() {
            points.push(format!(
                "Сума {} грн зараховується як попередня оплата Сторони 2 у рахунок майбутньої \
                 поставки {}.",
                format::amount(prepaid),
                or_missing(&under_contract(&customer_contract))
            ));
        }
        points.push(
            "Акт складено у двох примірниках, що мають однакову юридичну силу, по одному для \
             кожної зі Сторін."
                .to_string(),
        );
        let cp_role = format!("Від Сторони 2 ({})", cp.name);
        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "subtitle": "(зарахування зустрічних однорідних вимог)",
            "number": doc.number,
            "date": format::date_long(doc.date),
            "org": org,
            "counterparty": cp,
            "preamble": preamble,
            "points": points,
            "lines": table.to_json(),
            "totals": [["Сума зарахування", format::amount(amount)]],
            "words": words::words_uah(amount),
            "signatures": act_signatures(&format!("Від Сторони 1 ({})", org.name), &org, &cp_role, &cp),
            "comment": doc.comment,
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}

/// A placeholder for a missing contract.
fn or_missing(s: &str) -> &str {
    if s.is_empty() {
        "(договір не вказано)"
    } else {
        s
    }
}
