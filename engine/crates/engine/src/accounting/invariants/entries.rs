//! Rules on the form of entries:
//!
//! * `engine.entry_subconto_active`: a new entry or register movement of a document does not name a
//!   catalog item or a document marked for deletion. A mark for deletion says that the object is no
//!   longer used (Положення № 88 п. 1.3: записи — на підставі первинних документів про господарську
//!   операцію, a removed object is no party to a new one, **(unverified** застосовність**)**). It
//!   is a warning: the accounting does not lose the operation, the document posts, the document
//!   field warns and the full check shows the finding while the object stays marked. Only the rows
//!   of the document's own posting (`primary`) are judged: a calculator or a closing step that
//!   recounts an old document does not stop on an object marked later, and the commit check is
//!   differential (a reposted document with the same object is not blocked);
//! * `engine.entry_currency_on_currency_account`: a currency amount appears only on a currency
//!   account (the write API rejects it on any other, `check_entry`), and a side on a currency money
//!   account (30, 31 with the currency flag: 302, 309, 312, 314, 316, the cash desks and bank
//!   accounts) names its currency (Закон № 996-XIV ст. 9 ч. 3 абз. 1: операції в іноземній валюті
//!   відображаються також у валюті розрахунків і платежів; Інструкція № 291 субрах. 302, 312, 314).
//!   An exchange difference has no currency amount, but it does have the currency of the money (the
//!   money register keeps the hryvnia amount of each currency of a holder separately);
//! * `engine.opening_account_only_opening_docs`: only the opening documents move the auxiliary
//!   account 00 (not in Інструкція № 291: the technical account of the opening balances, as in
//!   BAS): the core's «Введення залишків» and the module documents that declare themselves a legal
//!   operation of the rule (`app.legal_path`: «Введення залишків роздрібу», «Введення залишків
//!   необоротних активів»). It is `Cm·Bus`: once the two openings are declared, neither the
//!   accounting scenarios nor the 5 demo databases have a finding.

use crate::acc;
use serde::Serialize;

use super::links::value as value_of;
use kernel::{Amount, CurAmount, Id};
use serde_json::Value;

use super::{REDACTION_996, SINCE_WAVE8};
use crate::error::Result;
use crate::platform::integrity::{
    ANY_ACCOUNT, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome,
    RecorderData, RuleMeta,
};

/// The code of `engine.entry_subconto_active`.
pub const ENTRY_SUBCONTO_ACTIVE: &str = "engine.entry_subconto_active";
/// The code of `engine.entry_currency_on_currency_account`.
pub const ENTRY_CURRENCY_ON_CURRENCY_ACCOUNT: &str = "engine.entry_currency_on_currency_account";
/// The code of `engine.opening_account_only_opening_docs`.
pub const OPENING_ACCOUNT_ONLY_OPENING_DOCS: &str = "engine.opening_account_only_opening_docs";

/// The source of the rows that a document's own posting writes.
const PRIMARY: &str = "primary";

/// Whether `id` names a catalog item or a document marked for deletion, once per check.
fn marked_for_deletion(ctx: &CheckCtx<'_>, id: &str) -> Result<bool> {
    let Ok(parsed) = Id::parse(id) else {
        return Ok(false);
    };
    let v = ctx.shared(&format!("deletion_mark:{id}"), || {
        let conn = ctx.read.conn();
        let item: Option<bool> = rusqlite::OptionalExtension::optional(
            conn.prepare_cached("SELECT deletion_mark FROM pri_core_catalog_items WHERE id = ?1")?
                .query_row([parsed], |r| r.get(0)),
        )?;
        let marked = match item {
            Some(m) => m,
            None => rusqlite::OptionalExtension::optional(
                conn.prepare_cached("SELECT deletion_mark FROM pri_core_documents WHERE id = ?1")?
                    .query_row([parsed], |r| r.get::<_, bool>(0)),
            )?
            // saturate: an id that belongs to neither an item nor a document carries no mark
            .unwrap_or(false),
        };
        Ok(Value::Bool(marked))
    })?;
    // saturate(own_value): never damaged, since the shared value is the `Value::Bool` written just
    // above
    Ok(v.as_bool().unwrap_or(false))
}

/// The path of the first place in a document body that holds `value` (`counterparty`,
/// `rows[2].item`): the field the accountant corrects.
fn field_of(body: &Value, value: &str, path: &str) -> Option<String> {
    match body {
        Value::String(s) if s == value => Some(path.to_string()),
        Value::Object(map) => map.iter().find_map(|(k, v)| {
            let p = if path.is_empty() {
                k.clone()
            } else {
                format!("{path}.{k}")
            };
            field_of(v, value, &p)
        }),
        Value::Array(list) => list
            .iter()
            .enumerate()
            .find_map(|(i, v)| field_of(v, value, &format!("{path}[{i}]"))),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    }
}

/// The field of the document that names `value`: the header field, the row of a table; the
/// body of a document keeps the header and the tables side by side.
fn document_field(ctx: &CheckCtx<'_>, doc: &Id, value: &str) -> Result<Option<String>> {
    let Some(d) = ctx.read.document_opt(doc)? else {
        return Ok(None);
    };
    if let Some(f) = field_of(&serde_json::to_value(&d.header)?, value, "") {
        return Ok(Some(f));
    }
    for (table, rows) in &d.tables {
        for (i, row) in rows.iter().enumerate() {
            if let Some(f) = field_of(&serde_json::to_value(row)?, value, "") {
                return Ok(Some(format!("{table}[{i}].{f}")));
            }
        }
    }
    Ok(None)
}

/// `engine.entry_subconto_active`.
pub struct EntrySubcontoActive;

impl Invariant for EntrySubcontoActive {
    fn code(&self) -> &str {
        ENTRY_SUBCONTO_ACTIVE
    }

    fn label(&self) -> &str {
        "Нові записи обліку не посилаються на об'єкти, позначені на вилучення"
    }

    fn norm(&self) -> &str {
        "Положення № 88 п. 1.3 (записи — на підставі первинних документів про господарську операцію) (застосовність норми ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Положення № 88", "п. 1.3"))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            // A warning: the document posts, because the accounting does not lose the operation
            // (scenario `engine-data/catalog-deletion-mark`); the field warns, and the full check
            // shows the finding while the object is marked. The catalog of rules targets a 1001
            // error, which is option (б).
            .outcome(Outcome::Warn)
            .since(SINCE_WAVE8)
            .cost(Cost::PerRecorder)
            .accounts(&[ANY_ACCOUNT])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut seen: Vec<String> = Vec::new();
        let mut values: Vec<(String, String)> = Vec::new();
        for e in doc.entries.iter().filter(|e| e.source == PRIMARY) {
            for (account, subs) in [
                (&e.entry.dr, &e.entry.dr_sub),
                (&e.entry.cr, &e.entry.cr_sub),
            ] {
                for v in subs.iter().flatten() {
                    values.push((format!("рахунку {account}"), v.clone()));
                }
            }
        }
        for m in doc.movements.iter().filter(|m| m.source == PRIMARY) {
            let label = ctx
                .read
                .app()
                .register_def(&m.register)
                .map_or_else(|_| m.register.clone(), |d| d.label.clone());
            for (_, v) in &m.row.dims {
                if let Some(v) = v {
                    values.push((format!("регістру «{label}»"), v.clone()));
                }
            }
        }
        for (place, value) in values {
            // The recorder itself (a document of settlements, a batch) and the organization.
            if value.is_empty()
                || value == doc.id.to_string()
                || value == doc.org.to_string()
                || seen.contains(&value)
                || !marked_for_deletion(ctx, &value)?
            {
                continue;
            }
            seen.push(value.clone());
            let name = ctx.name(&value);
            let mut f = Finding::new(format!(
                "«{name}» позначено на вилучення, а документ записує його в аналітику {place}: перевірте, чи обрано правильний об'єкт, або зніміть позначку"
            ))
            .key(value_of(&ValueKey { value: &value }))
            .details(value_of(&ValueFigures {
                value: &value,
                place: &place,
            }))
            .cause("Об'єкт, позначений на вилучення, більше не мав би використовуватися в нових операціях")
            .fix("Перевірте, чи обрано правильний об'єкт; якщо він і далі потрібен — зніміть позначку на вилучення");
            if let Some(field) = document_field(ctx, &doc.id, &value)? {
                f = f.field(field);
            }
            out.push(f);
        }
        Ok(())
    }
}

/// The money accounts whose currency sub-accounts name the currency of a side: cash desks and bank
/// accounts (their holder has a currency, so every writer knows it). Other money (33: money
/// documents, money in transit) has no holder, so a currency side there is the accountant's data,
/// not a defect of the program.
const MONEY: &[&str] = &[acc::CASH.code(), acc::BANK_ACCOUNTS.code()];

/// `engine.entry_currency_on_currency_account`.
pub struct EntryCurrencyOnCurrencyAccount;

impl Invariant for EntryCurrencyOnCurrencyAccount {
    fn code(&self) -> &str {
        ENTRY_CURRENCY_ON_CURRENCY_ACCOUNT
    }

    fn label(&self) -> &str {
        "Валютна сума — лише на валютному рахунку, на валютному рахунку грошей вказано валюту"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 1 (операції в іноземній валюті відображаються також у валюті розрахунків і платежів); Інструкція № 291 субрах. 302, 312, 314"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 1", y, m, d))
            .also(Basis::verified(
                "Інструкція № 291",
                "субрах. 302, 312, 314",
                2025,
                12,
                23,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            .outcome(Outcome::Bug)
            .since(SINCE_WAVE8)
            .cost(Cost::PerRecorder)
            .accounts(&[ANY_ACCOUNT])
            .legal_paths(&["manual_operation", "opening_balance"])
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_currency_money_side_without_its_currency_is_rolled_back")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for e in &doc.entries {
            let sides = [
                (
                    "Дт",
                    &e.entry.dr,
                    &e.entry.dr_currency_code(),
                    e.entry.dr_cur,
                ),
                (
                    "Кт",
                    &e.entry.cr,
                    &e.entry.cr_currency_code(),
                    e.entry.cr_cur,
                ),
            ];
            for (side, account, currency, cur) in sides {
                let Some(acc) = ctx.chart.get(account) else {
                    continue;
                };
                let currency = currency.as_deref().filter(|c| !c.is_empty());
                let has_cur = cur.is_some_and(|c| !c.is_zero());
                let text = if !acc.currency && has_cur {
                    format!(
                        "сума у валюті {} на гривневому рахунку",
                        // saturate: an entry without a currency shows «—»
                        currency.unwrap_or("—")
                    )
                } else if acc.currency
                    && currency.is_none()
                    && MONEY.iter().any(|m| ctx.chart.is_under(account, m))
                {
                    "валюту на валютному рахунку грошей не вказано".to_string()
                } else {
                    continue;
                };
                out.push(
                    Finding::new(format!(
                        "Проводка Дт {} Кт {}: {side} {account} — {text}",
                        dash(&e.entry.dr),
                        dash(&e.entry.cr)
                    ))
                    .key(value_of(&LineKey {
                        account: &account,
                        side: &side,
                        line: e.line_no,
                    }))
                    .details(value_of(&CurrencyFigures {
                        account: &account,
                        side: &side,
                        currency: &currency,
                        // An entry without a currency amount moves none, so the number is 0 (the
                        // finding details name the currency separately, `currency`).
                        // saturate: no currency amount, so zero
                        cur_amount: cur.unwrap_or(CurAmount::zero(kernel::Currency::UAH)),
                        amount: e.entry.amount,
                    })),
                );
            }
        }
        Ok(())
    }
}

fn dash(s: &str) -> &str {
    if s.is_empty() { "—" } else { s }
}

/// Whether the document type may move 00: «Введення залишків» of the core or a module document
/// declared a legal operation of the rule.
pub(crate) fn opening_document(ctx: &CheckCtx<'_>, doc_type: &str) -> bool {
    let registry = ctx.read.app().rule_registry();
    registry
        .position(OPENING_ACCOUNT_ONLY_OPENING_DOCS)
        .is_some_and(|i| registry.meta(i).legal_paths.iter().any(|d| d == doc_type))
}

/// `engine.opening_account_only_opening_docs`.
pub struct OpeningAccountOnlyOpeningDocs;

impl Invariant for OpeningAccountOnlyOpeningDocs {
    fn code(&self) -> &str {
        OPENING_ACCOUNT_ONLY_OPENING_DOCS
    }

    fn label(&self) -> &str {
        "Допоміжний рахунок 00 рухають лише документи введення залишків"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 1 (подвійний запис вступного балансу); рахунку 00 в Інструкції № 291 немає — технічний рахунок введення залишків"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        let (y, m, d) = REDACTION_996;
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Закон № 996-XIV",
                "ст. 9 ч. 3 абз. 1",
                y,
                m,
                d,
            ))
            .area("entry")
            .level(Level::L1)
            .gate(Gate::Commit)
            // The catalog of rules targets this: a module document that moves 00 without being an
            // opening stops the posting. Neither the accounting scenarios nor the demo databases
            // have a finding once «Введення залишків роздрібу» and «ОЗ» are declared.
            .outcome(Outcome::Business)
            .since(SINCE_WAVE8)
            .cost(Cost::PerRecorder)
            .accounts(&[super::OPENING_ACCOUNT])
            .legal_paths(&["opening_balance"])
            .violation_test("engine/crates/engine/tests/it/integrity_core_rules.rs::a_module_document_that_moves_00_is_refused")
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let open = super::OPENING_ACCOUNT;
        let on_00 = |a: &str| !a.is_empty() && (a == open || ctx.chart.is_under(a, open));
        let hits = doc
            .entries
            .iter()
            .filter(|e| on_00(&e.entry.dr) || on_00(&e.entry.cr))
            .count();
        if hits == 0 || opening_document(ctx, &doc.doc_type) {
            return Ok(());
        }
        let label = ctx
            .read
            .app()
            .document_meta(&doc.doc_type)
            .map_or_else(|| doc.doc_type.clone(), |m| m.label.clone());
        out.push(
            Finding::new(format!(
                "Документ «{label}» записує проводки на допоміжний рахунок 00 ({hits}): цей рахунок — лише для введення залишків"
            ))
            .key(value_of(&OpenKey { account: open }))
            .magnitude(kernel::count::len_i64(hits).into())
            .details(value_of(&OpenFigures {
                account: open,
                doc_type: &doc.doc_type,
                entries: hits,
            }))
            .cause("Рахунок 00 тримає вступні залишки до збалансування капіталом; операції періоду через нього не проводяться")
            .fix("Відобразіть операцію з кореспондуючим рахунком за її змістом, а вступні залишки — документом «Введення залишків»"),
        );
        Ok(())
    }
}

/// The key of an entry that names an object marked for deletion.
#[derive(Serialize)]
struct ValueKey<'a, V: Serialize + ?Sized> {
    value: &'a V,
}

/// The details of a finding about an entry that names an object marked for deletion.
#[derive(Serialize)]
struct ValueFigures<'a, V: Serialize + ?Sized, P: Serialize + ?Sized> {
    value: &'a V,
    place: &'a P,
}

/// The key of a side of an entry on a currency account.
#[derive(Serialize)]
struct LineKey<'a, A: Serialize + ?Sized, S: Serialize + ?Sized, L: Serialize> {
    account: &'a A,
    side: &'a S,
    line: L,
}

/// The details of an `engine.entry_currency_on_currency_account` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CurrencyFigures<'a, A: Serialize + ?Sized, S: Serialize + ?Sized, C: Serialize + ?Sized> {
    account: &'a A,
    side: &'a S,
    currency: &'a C,
    /// Serialized as its number.
    cur_amount: CurAmount,
    amount: Amount,
}

/// The key of `engine.opening_account_only_opening_docs`.
#[derive(Serialize)]
struct OpenKey<A: Serialize> {
    account: A,
}

/// The details of an `engine.opening_account_only_opening_docs` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OpenFigures<'a, A: Serialize, H: Serialize> {
    account: A,
    doc_type: &'a str,
    entries: H,
}
