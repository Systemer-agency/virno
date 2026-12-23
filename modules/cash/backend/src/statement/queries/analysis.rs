//! The analysis of a statement. The file is decoded and parsed ([`crate::statement::parser`]), and
//! the lines of the chosen account get their direction, booking date and import key. Lines imported
//! before are found (by the key, or as an own transfer recorded on the other account), each line is
//! recognized ([`super::matcher`]) and lines already entered by hand are matched with their
//! documents ([`super::entered`]). The totals and balances of the file are checked for internal
//! consistency and against the ledger.

use std::collections::HashSet;

use base64::Engine as _;
use engine::cash::{Holder, HolderKind, normalize_iban};
use engine::format;
use engine::prelude::*;
use serde::Deserialize;

use super::matcher::{LineMatch, Lookup};
use crate::documents::bank_payment::model::BankPaymentHeader;
use crate::documents::currency_purchase::model::CurrencyPurchase;
use crate::documents::money_common::model::BankRequisites;
use crate::documents::money_common::shared::{BankAmount, MoneyShared};
use crate::documents::{BANK_PAYMENT, BANK_RECEIPT};
use crate::model::ops::{Direction, Op};
use crate::rules::notices::CashNotice;
use crate::statement::output::{ParsedStatement, StatementCheck, line, summary};
use crate::statement::parser::{self, FileRemark, Statement, StatementDoc};
use engine::cash::CashRecord;
use engine::kinds::BankAccount;
use engine::notice::Notice;
use engine::typed::{Currencies, FieldSet, Kind, Ref};

/// Params of `cash.bankStatement.preview` and `cash.bankStatement.import`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementParams {
    pub org: Id,
    pub bank_account: Id,
    /// File content, base64.
    pub content: String,
    #[serde(default = "default_format")]
    pub format: String,
    /// Import only: create draft documents (default `true`).
    #[serde(default = "yes")]
    pub create_drafts: bool,
    /// Import only: post the created documents (default `false`).
    #[serde(default)]
    pub post: bool,
    /// Import only: create counterparties for unknown ЄДРПОУ codes (default `false`).
    #[serde(default)]
    pub create_counterparties: bool,
}

fn default_format() -> String {
    "1c".into()
}

fn yes() -> bool {
    true
}

/// A statement line after analysis.
#[derive(Debug, Clone)]
pub struct AnalyzedLine {
    pub doc: StatementDoc,
    pub direction: Option<Direction>,
    /// Booking date (`ДатаПоступило` / `ДатаСписано`, otherwise `Дата`).
    pub date: Date,
    pub key: String,
    pub duplicate_of: Option<Id>,
    pub skip_reason: Option<String>,
    pub matched: Option<LineMatch>,
}

impl AnalyzedLine {
    pub(in crate::statement) fn other(&self) -> &parser::Party {
        match self.direction {
            Some(Direction::Out) => &self.doc.payee,
            _ => &self.doc.payer,
        }
    }

    pub(in crate::statement) fn is_new(&self) -> bool {
        self.duplicate_of.is_none() && self.skip_reason.is_none() && self.matched.is_some()
    }
}

/// Result of the analysis of a statement.
pub struct Analysis {
    pub statement: Statement,
    pub holder: Holder,
    pub lines: Vec<AnalyzedLine>,
    pub checks: Vec<StatementCheck>,
    pub lookup: Lookup,
}

fn decode_content(content: &str) -> Result<Vec<u8>> {
    let cleaned: String = content.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() {
        return Err(Error::field("content", "Файл виписки порожній"));
    }
    base64::engine::general_purpose::STANDARD
        .decode(cleaned.as_bytes())
        .map_err(|_| Error::field("content", "Вміст файлу має бути закодований у base64"))
}

/// Existing document with the import key.
fn find_imported(ctx: &ReadCtx<'_>, org: &Id, key: &str) -> Result<Option<Id>> {
    let mut filter = DocFilter {
        org: Some(*org),
        types: Some(vec![
            BANK_RECEIPT.code.into(),
            BANK_PAYMENT.code.into(),
            CurrencyPurchase::CODE.into(),
        ]),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    };
    filter
        .where_
        .push(BankRequisites::K.import_key.eq(&key.to_string()));
    Ok(ctx.first_document(&filter)?.map(|d| d.id))
}

/// Finds an existing own transfer of an amount from `source` to `target` on a date.
fn find_transfer(
    ctx: &ReadCtx<'_>,
    org: &Id,
    source: Ref<BankAccount>,
    target: Ref<BankAccount>,
    date: Date,
    amount: Amount,
) -> Result<Option<Id>> {
    let mut filter = DocFilter {
        org: Some(*org),
        types: Some(vec![BANK_PAYMENT.code.into()]),
        from: Some(date),
        to: Some(date),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    };
    filter
        .where_
        .push(BankPaymentHeader::K.bank_account.is(source.id()));
    filter
        .where_
        .push(MoneyShared::K.target_bank_account.is(target.id()));
    for d in ctx.all_documents(&filter)? {
        if matches!(
            BANK_PAYMENT.op_of(&d)?,
            Some(Op::OwnTransfer | Op::VatAccountTopup)
        ) && BankAmount::read_draft_in(&d.header, &Currencies::of(ctx))
            .strict()?
            .amount
            .map(|a| a.amount())
            == Some(amount)
        {
            return Ok(Some(d.id));
        }
    }
    Ok(None)
}

fn direction(doc: &StatementDoc, iban: &str) -> Option<Direction> {
    let payer = normalize_iban(&doc.payer.iban);
    let payee = normalize_iban(&doc.payee.iban);
    match (payee == iban, payer == iban) {
        (true, false) => Some(Direction::In),
        (false, true) => Some(Direction::Out),
        _ => match (doc.credited.is_some(), doc.debited.is_some()) {
            (true, false) if payer != iban && payee.is_empty() => Some(Direction::In),
            (false, true) if payee != iban && payer.is_empty() => Some(Direction::Out),
            _ => None,
        },
    }
}

/// Parses and recognizes a statement without writing anything.
pub fn analyze(ctx: &ReadCtx<'_>, p: &StatementParams) -> Result<Analysis> {
    if !matches!(
        p.format.to_lowercase().as_str(),
        "1c" | "1cclientbankexchange"
    ) {
        return Err(Error::field(
            "format",
            format!(
                "Формат виписки «{}» не підтримується; підтримується «1c» (1CClientBankExchange)",
                p.format
            ),
        ));
    }
    let holder = Holder::load(
        ctx,
        HolderKind::Bank,
        &p.org,
        engine::cash::HolderRef::new(p.bank_account),
    )
    .map_err(|e| {
        if matches!(e, Error::NotFound { .. }) {
            Error::field("bankAccount", "Банківський рахунок не знайдено")
        } else {
            e
        }
    })?;
    let bytes = decode_content(&p.content)?;
    let statement = parser::parse(&bytes)?;
    let iban = normalize_iban(&holder.iban);
    let mut listed: Vec<String> = statement.accounts.clone();
    listed.extend(statement.sections.iter().map(|s| s.iban.clone()));
    listed.retain(|s| !s.is_empty());
    if !listed.is_empty() && !listed.contains(&iban) {
        return Err(Error::field(
            "bankAccount",
            format!(
                "Виписку сформовано для рахунку {}, а вибрано рахунок «{}» ({iban})",
                listed.join(", "),
                holder.name
            ),
        ));
    }
    let lookup = Lookup::load(ctx, p.org, holder.clone())?;
    let mut lines = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for doc in &statement.documents {
        let dir = direction(doc, &iban);
        let date = match dir {
            // saturate: a line without the date of the credit is dated by the statement
            Some(Direction::In) => doc.credited.unwrap_or(doc.date),
            // saturate: a line without the date of the debit is dated by the statement
            Some(Direction::Out) => doc.debited.unwrap_or(doc.date),
            None => doc.date,
        };
        let mut line = AnalyzedLine {
            doc: doc.clone(),
            direction: dir,
            date,
            key: String::new(),
            duplicate_of: None,
            skip_reason: None,
            matched: None,
        };
        let Some(dir) = dir else {
            line.skip_reason = Some(format!(
                "Документ не стосується рахунку {iban}: його немає ні серед платників, ні серед отримувачів"
            ));
            lines.push(line);
            continue;
        };
        line.key = format!(
            "{iban}|{}|{date}|{}|{}|{}",
            dir.code(),
            doc.number,
            doc.amount,
            normalize_iban(&line.other().iban)
        );
        if !seen.insert(line.key.clone()) {
            line.skip_reason = Some("Рядок повторюється у файлі виписки".into());
            lines.push(line);
            continue;
        }
        line.duplicate_of = find_imported(ctx, &p.org, &line.key)?;
        let m = lookup.recognize(ctx, doc, dir)?;
        if line.duplicate_of.is_none() && matches!(m.kind, "ownAccount" | "vatTopup") {
            let (source, target) = match dir {
                Direction::Out => (holder.id, m.target),
                // saturate: a line without its own account belongs to the account of the statement
                Direction::In => (m.holder.unwrap_or(holder.id), Some(holder.id)),
            };
            if let Some(target) = target {
                line.duplicate_of = find_transfer(
                    ctx,
                    &p.org,
                    Ref::new(source),
                    Ref::new(target),
                    date,
                    doc.amount,
                )?;
            }
        }
        line.matched = Some(m);
        lines.push(line);
    }
    super::entered::match_entered(ctx, &p.org, &holder, &mut lines)?;
    let checks = balance_checks(ctx, &statement, &holder, &lines)?;
    Ok(Analysis {
        statement,
        holder,
        lines,
        checks,
        lookup,
    })
}

fn balance_checks(
    ctx: &ReadCtx<'_>,
    st: &Statement,
    holder: &Holder,
    lines: &[AnalyzedLine],
) -> Result<Vec<StatementCheck>> {
    let mut out: Vec<StatementCheck> = st
        .warnings
        .iter()
        .map(|w| {
            let code = match w {
                FileRemark::Unfinished => CashNotice::StatementFileUnfinished,
                FileRemark::AfterEnd { .. } => CashNotice::StatementDataAfterEnd,
            };
            Notice::new(code, w.message()).into()
        })
        .collect();
    let iban = normalize_iban(&holder.iban);
    let total_in: Amount = lines
        .iter()
        .filter(|l| l.direction == Some(Direction::In) && l.skip_reason.is_none())
        .map(|l| l.doc.amount)
        .sum();
    let total_out: Amount = lines
        .iter()
        .filter(|l| l.direction == Some(Direction::Out) && l.skip_reason.is_none())
        .map(|l| l.doc.amount)
        .sum();
    let Some(section) = st.sections.iter().find(|s| s.iban == iban) else {
        return Ok(out);
    };
    if let (Some(open), Some(inn), Some(outt), Some(close)) = (
        section.opening,
        section.total_in,
        section.total_out,
        section.closing,
    ) {
        if open + inn - outt != close {
            out.push(StatementCheck::from(Notice::new(
                CashNotice::StatementBalanceMismatch,
                format!(
                    "У виписці залишки не сходяться: {} + {} − {} ≠ {}",
                    format::amount(open),
                    format::amount(inn),
                    format::amount(outt),
                    format::amount(close)
                ),
            )));
        } else {
            out.push(StatementCheck::from(Notice::new(
                CashNotice::StatementBalanceOk,
                format!(
                    "Залишки у виписці сходяться: {} + {} − {} = {}",
                    format::amount(open),
                    format::amount(inn),
                    format::amount(outt),
                    format::amount(close)
                ),
            )));
        }
    }
    if let Some(inn) = section.total_in
        && inn != total_in
    {
        out.push(StatementCheck::from(Notice::new(
            CashNotice::StatementTotalInMismatch,
            format!(
                "Сума надходжень у документах виписки {} не дорівнює підсумку «ВсегоПоступило» {}",
                format::amount(total_in),
                format::amount(inn)
            ),
        )));
    }
    if let Some(outt) = section.total_out
        && outt != total_out
    {
        out.push(StatementCheck::from(Notice::new(
            CashNotice::StatementTotalOutMismatch,
            format!(
                "Сума списань у документах виписки {} не дорівнює підсумку «ВсегоСписано» {}",
                format::amount(total_out),
                format::amount(outt)
            ),
        )));
    }
    let start = section
        .from
        .or(st.from)
        .or_else(|| lines.iter().map(|l| l.date).min());
    if let (Some(start), Some(open)) = (start, section.opening) {
        let ledger = ctx
            .balance_total(
                engine::cash::REGISTER,
                &holder_org(ctx, holder)?,
                MomentBound::start_of_day(start),
                &holder.cash_filter(),
            )?
            .amount(CashRecord::F.cur_amount.name())?;
        if ledger == open {
            out.push(StatementCheck::from(Notice::new(
                CashNotice::StatementOpeningMatchesLedger,
                format!(
                    "Залишок на початок {} за обліком ({}) збігається з випискою",
                    kernel::format_date_ua(start),
                    format::amount(ledger)
                ),
            )));
        } else {
            out.push(StatementCheck::from(Notice::new(
                CashNotice::StatementOpeningDiffersFromLedger,
                format!(
                    "Залишок на початок {} за обліком {}, а за випискою {} (різниця {}); перевірте, чи всі попередні виписки завантажено",
                    kernel::format_date_ua(start),
                    format::amount(ledger),
                    format::amount(open),
                    format::amount(open - ledger)
                ),
            )));
        }
    }
    Ok(out)
}

fn holder_org(ctx: &ReadCtx<'_>, holder: &Holder) -> Result<Id> {
    ctx.catalog_item(&holder.id)?
        .org
        .ok_or_else(|| Error::internal("банківський рахунок без організації"))
}

/// `cash.bankStatement.preview`: recognition report without writing anything.
pub fn parse_statement(ctx: &ReadCtx<'_>, p: &StatementParams) -> Result<ParsedStatement> {
    let a = analyze(ctx, p)?;
    let lines = a
        .lines
        .iter()
        .map(|l| line(ctx, l))
        .collect::<Result<Vec<_>>>()?;
    Ok(ParsedStatement {
        summary: summary(&a),
        checks: a.checks,
        lines,
    })
}
