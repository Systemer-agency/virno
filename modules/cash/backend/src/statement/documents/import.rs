//! `cash.bankStatement.import`: creates a draft document for every new recognized line of the
//! statement (posted if `post` is set) and, with `createCounterparties`, a counterparty for an
//! unknown ЄДРПОУ / РНОКПП code. Lines imported before are skipped with a link to their document.

use engine::cash::Holder;
use engine::prelude::*;

use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::kinds::Counterparty;
use engine::typed::{Kind, Link, Ref, TypedRow};

use crate::documents::currency_purchase::model::{CurrencyPurchase, CurrencyPurchaseHeader};
use crate::documents::money_common::MoneyDocSpec;
use crate::documents::money_common::model::BankRequisites;
use crate::documents::money_common::shared::{BankAmount, MoneyShared, PaymentRate};
use crate::documents::{BANK_RECEIPT, money_spec};
use crate::statement::analysis::{AnalyzedLine, StatementParams, analyze};
use crate::statement::matcher::LineMatch;
use crate::statement::output::{StatementImported, line_notice};
use crate::statement::parser;

/// Creates a counterparty for a statement line (`createCounterparties`). Returns `Ok(Ok(card))`, or
/// `Ok(Err(why))` if the card is not created: the line is then imported without it (to be chosen by
/// hand) and the reason goes to the errors of the import. A database failure is the error of the
/// call (`WriteCtx::try_savepoint`).
fn create_counterparty(
    ctx: &mut WriteCtx<'_>,
    party: &parser::Party,
) -> Result<std::result::Result<(Id, String), String>> {
    let code = party.code.trim();
    let name = party.name.trim().to_string();
    let digits = code.chars().all(|c| c.is_ascii_digit());
    let kind = match code.len() {
        8 if digits => CounterpartyKind::Legal,
        10 if digits => CounterpartyKind::Fop,
        _ => {
            return Ok(Err(format!(
                "Контрагента не створено: у рядку немає коду ЄДРПОУ (8 цифр) чи РНОКПП (10 цифр){} — оберіть контрагента вручну",
                if code.is_empty() {
                    String::new()
                } else {
                    format!(", а є «{code}»")
                }
            )));
        }
    };
    if name.is_empty() {
        return Ok(Err(format!(
            "Контрагента з кодом {code} не створено: у рядку немає найменування — оберіть контрагента вручну"
        )));
    }
    let f = CounterpartyData::F;
    let mut data = Row::new();
    data.write(f.kind, kind);
    data.write(f.edrpou, code.to_string());
    data.write(f.full_name, name.clone());
    // A wrong IBAN of the statement is not written into the card (`Party::account`).
    if let Some(account) = party.account() {
        data.write(f.iban, account.iban().as_str().to_string());
    }
    Ok(
        match ctx.try_savepoint(|c| {
            c.create_catalog_item(Counterparty::CODE, "", &name, Value::Object(data))
        })? {
            Ok(item) => Ok((item.id, item.name)),
            // The checks of the card reject it: the line stays without a counterparty.
            Err(e) if e.is_refusal() => Err(format!(
                "Контрагента «{name}» (код {code}) не створено: {e} — оберіть контрагента вручну"
            )),
            Err(e) => return Err(e),
        },
    )
}

fn fill_draft(
    doc: &mut Document,
    line: &AnalyzedLine,
    m: &LineMatch,
    holder: &Holder,
    spec: Option<&MoneyDocSpec>,
) {
    let h = &mut doc.header;
    let other = line.other();
    let f = MoneyShared::F;
    let req = BankRequisites::F;
    if m.doc_type == CurrencyPurchase::CODE {
        let c = CurrencyPurchaseHeader::F;
        h.write(c.bank_account, Ref::new(holder.id));
        h.write(c.uah_amount, line.doc.amount);
    } else {
        // A bank receipt or payment: the account of the line (the amount in its currency).
        let b = BankAmount::F;
        // saturate: a line without its own account belongs to the account of the statement
        h.write(b.bank_account, Ref::new(m.holder.unwrap_or(holder.id)));
        if let (Some(op), Some(spec)) = (m.operation, spec) {
            spec.set_op(doc, op);
        }
        let h = &mut doc.header;
        // The line's amount in the account's currency
        // saturate: an account without a currency is a hryvnia account.
        let currency = holder.currency_code().unwrap_or(kernel::Currency::UAH);
        h.write_cur(b.amount, kernel::CurAmount::new(line.doc.amount, currency));
        if let Some(id) = m.counterparty {
            h.write(f.counterparty, Ref::new(id));
        }
        if let Some(id) = m.contract {
            h.write(f.contract, Ref::new(id));
        }
        if let Some(id) = m.tax {
            h.write(f.tax, Ref::new(id));
        }
        if let Some(id) = m.employee {
            h.write(f.employee, Ref::new(id));
        }
        if let Some(id) = m.target {
            h.write(f.target_bank_account, Ref::new(id));
        }
        if let Some(inv) = m.invoice
            && m.doc_type == BANK_RECEIPT.code
        {
            h.write(f.invoice, Link::new(inv));
        }
        if let Some(rate) = m.vat_rate.and_then(PaymentRate::of_code) {
            h.write(f.vat_rate, rate);
        }
        h.write(req.ext_number, line.doc.number.clone());
        if !other.iban.is_empty() {
            // The account as the bank wrote it (a wrong IBAN is shown for the accountant).
            h.write(req.counterparty_iban, other.iban.clone());
        }
    }
    let h = &mut doc.header;
    h.write(f.purpose, line.doc.purpose.clone());
    h.write(req.import_key, line.key.clone());
    doc.date = line.date;
    doc.comment = format!("Імпорт виписки: {}", m.reason);
}

/// `cash.bankStatement.import`: creates draft documents for new lines (optionally posts them).
pub fn import_statement(ctx: &mut WriteCtx<'_>, p: &StatementParams) -> Result<StatementImported> {
    let read = ctx.read();
    let mut a = analyze(&read, p)?;
    let mut created = Vec::new();
    let mut posted = Vec::new();
    let mut skipped = Vec::new();
    let mut errors = Vec::new();
    let mut counterparties = Vec::new();
    for i in 0..a.lines.len() {
        let line = &a.lines[i];
        if let Some(reason) = &line.skip_reason {
            skipped.push(line_notice(line.doc.index, None, reason.clone())?);
            continue;
        }
        if let Some(dup) = line.duplicate_of {
            skipped.push(line_notice(
                line.doc.index,
                Some(dup),
                format!(
                    "Уже відображено документом «{}»",
                    read.repr(&dup.to_string())?
                ),
            )?);
            continue;
        }
        let Some(mut m) = line.matched.clone() else {
            continue;
        };
        if p.create_counterparties
            && m.kind == "unknown"
            && let Some(dir) = line.direction
        {
            let party = line.other().clone();
            let index = line.doc.index;
            let created = match create_counterparty(ctx, &party)? {
                Ok(card) => Some(card),
                Err(why) => {
                    errors.push(line_notice(index, None, why)?);
                    None
                }
            };
            if let Some((id, name)) = created {
                counterparties.push(id);
                a.lookup.remember_counterparty(id, &name, &party);
                let purpose = line.doc.purpose.to_lowercase();
                let party = crate::statement::matcher::KnownParty {
                    id,
                    name: &name,
                    how: "за кодом ЄДРПОУ/РНОКПП",
                };
                let mut nm =
                    a.lookup
                        .counterparty_match(&ctx.read(), &line.doc, dir, party, &purpose)?;
                nm.created_counterparty = true;
                nm.confidence = nm.confidence.min(50);
                nm.reason = format!("Створено нового контрагента «{name}»; {}", nm.reason);
                nm.vat_rate = m.vat_rate;
                m = nm;
            }
        }
        a.lines[i].matched = Some(m.clone());
        if !p.create_drafts {
            continue;
        }
        let line = a.lines[i].clone();
        let mut doc = ctx.new_document(m.doc_type, &p.org, None)?;
        fill_draft(&mut doc, &line, &m, &a.holder, money_spec(m.doc_type));
        let saved = match ctx.try_savepoint(|c| c.save_document(doc, false))? {
            Ok(d) => d,
            Err(e) => {
                errors.push(line_notice(line.doc.index, None, e.to_string())?);
                continue;
            }
        };
        created.push(saved.id);
        if p.post {
            match ctx.try_savepoint(|c| c.post_document(&saved.id))? {
                Ok(_) => posted.push(saved.id),
                Err(e) => errors.push(line_notice(
                    line.doc.index,
                    Some(saved.id),
                    format!("Чернетку {} збережено, але не проведено: {e}", saved.number),
                )?),
            }
        }
    }
    ctx.notify(crate::CashEntity::BankStatement, a.holder.id, "IMPORTED");
    Ok(StatementImported {
        created,
        posted,
        counterparties,
        skipped: engine::usecase::Messages::new(skipped),
        errors: engine::usecase::Messages::new(errors),
    })
}
