//! The register movement of one side of an entry on an account whose analytics a register keeps,
//! derived from the ledger mirrors that the registers declare
//! ([`crate::platform::integrity::Mirror`]). The core declares `settlements` (361/362/681 for
//! customers, 631/632/371 for suppliers, plus the accounts of the policy section
//! `settlement_accounts`), `cash` (30x cash desks, 31x bank accounts), `stock` at cost (the stock
//! accounts of [`crate::invariants::is_stock_account`]) and `accountable` (372, per employee);
//! modules declare theirs the same way (`mod-localtax`: 641/642 of a local tax; `mod-finance`: the
//! loan accounts 50, 53, 60, 61 and 684).
//!
//! One function serves every place where an accountant types an account and its subconto instead of
//! choosing a document: a row of «Залишки по рахунках» of «Введення залишків», an entry of «Ручна
//! операція» and the corresponding account of a bank or cash document with the operation «Інша
//! операція». The register follows the subconto of the side, found by kind, so the register stays
//! equal to its account: Закон № 996-XIV ст. 9 ч. 3 абз. 2, data of analytical accounts are
//! identical to the synthetic accounts.
//!
//! [`side_problems`] gives the rules of such a side (the same strict rules in the three places):
//! the subconto for the mirror's key dimensions are required (a contract with the counterparty:
//! Інструкція № 291, аналітика рах. 36, 37, 63, 68; [`fill_contract`] puts the «Основний договір»
//! of the counterparty), the [`crate::platform::integrity::EntryPolicy`] of the mirror says where a
//! side may be typed (else «цей рахунок веде модуль X, використайте документ Y»), and the owner
//! adds its own checks ([`crate::platform::integrity::SideRules`]): the currency of money comes
//! from the cash desk or bank account, a stock account is never credited (its cost follows the
//! method of НП(С)БО 9 п. 16, and only documents compute it). The accounts that a module keeps
//! outside its register get only its side rules ([`crate::platform::integrity::Mirror::guards`]:
//! 285 «Торгова націнка» of the retail module, whose mirror keeps 282). A mirror with a single
//! source of entries ([`crate::platform::integrity::Mirror::source`]) has no typed side.
//!
//! The side rules of each mirror live with its register: settlements in
//! [`crate::accounting::settlements::register`], money in [`crate::accounting::cash::register`],
//! stock in [`crate::accounting::stock::register`], accountable persons in
//! [`crate::accounting::accountable::register`]; the mirrors of the modules are in their
//! `registers/` (282 / 285 in `mod-retail`).

use std::sync::Arc;

pub use crate::accounting::fx::holder_currency;
pub use crate::accounting::settlements::{default_contract, fill_contract, fill_only_contract};
pub use crate::platform::integrity::{Place, Side, SideCur, SideFields, SideProblem};

use kernel::Id;

use crate::accounting::invariants::notices::records::EngineRecordNotice;
use crate::accounts::{Account, Chart};
use crate::ctx::ReadCtx;
use crate::error::{FieldError, Result};
use crate::fields::Fields;
use crate::notice::Notice;
use crate::platform::integrity::{Allow, Mirror, SideInput};
use crate::registers::RegMovement;

/// The mirror that a side of an entry on an account moves: the declaration and its group, with the
/// positions of the account's subconto for its key kinds (found once, when the mirror is chosen; an
/// account lacking one of the kinds has no mirror).
#[derive(Clone)]
pub struct MirrorSide {
    pub mirror: Arc<Mirror>,
    pub group: usize,
    /// The key kinds of the group with their 0-based subconto positions on the account.
    positions: Vec<(&'static str, usize)>,
}

impl std::fmt::Debug for MirrorSide {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MirrorSide")
            .field("register", &self.mirror.register)
            .field("group", &self.group)
            .finish()
    }
}

impl MirrorSide {
    /// Register code.
    pub fn register(&self) -> &'static str {
        self.mirror.register
    }

    /// Subconto kinds the register movement needs (its key dimensions).
    pub fn kinds(&self) -> Vec<&'static str> {
        self.positions.iter().map(|(k, _)| *k).collect()
    }

    /// The key kinds with their 0-based subconto positions on the account of the side.
    pub fn positions(&self) -> &[(&'static str, usize)] {
        &self.positions
    }

    /// The value of one of the group's selectors (`side` → `CUSTOMER`).
    pub fn when(&self, dim: &str) -> Option<&'static str> {
        self.mirror.groups[self.group]
            .when
            .iter()
            .find(|(d, _)| *d == dim)
            .map(|(_, v)| *v)
    }
}

/// The accounts whose analytics the registers keep, for an organization on a date (the mirrors that
/// apply in the application, with the accounts of every group).
pub struct RegisterAccounts {
    pub chart: Chart,
    mirrors: Vec<(Arc<Mirror>, Vec<Vec<String>>)>,
    /// The mirrors that guard accounts outside their registers ([`Mirror::guards`]).
    guards: Vec<Arc<Mirror>>,
    /// Whether the money holder catalogs (`bank_account`, `cash_desk`) are registered. These are
    /// core catalogs (service «Гроші»), so every application has them; the flag is for an
    /// application assembled without the core catalogs.
    money_holders: bool,
}

impl RegisterAccounts {
    pub fn load(
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        date: chrono::NaiveDate,
    ) -> Result<Self> {
        Self::of(ctx, org, date)
    }

    /// The accounts of the chart only, without those of an accounting policy (for the test helpers
    /// that fill the subconto of an entry before the policy of an organization matters): the extra
    /// accounts of a mirror are those of an organization without a policy.
    pub fn of_chart(ctx: &ReadCtx<'_>) -> Result<Self> {
        // now: the organization has no policy, so the date chooses no edition of the policy
        Self::of(ctx, &Id::new(), ctx.today())
    }

    fn of(
        ctx: &dyn crate::posting::BoundedReads,
        org: &Id,
        date: chrono::NaiveDate,
    ) -> Result<Self> {
        let app = ctx.app();
        let chart = ctx.chart()?;
        let mut mirrors = Vec::new();
        let mut guards = Vec::new();
        for m in app.mirrors() {
            // A mirror with a single source of entries has no typed side (`Mirror::source`).
            if m.applies(app) && m.has_typed_side() {
                let accounts = m.accounts_of(ctx, &chart, org, date)?;
                mirrors.push((m.clone(), accounts));
                if !m.guards.is_empty() {
                    guards.push(m.clone());
                }
            }
        }
        Ok(RegisterAccounts {
            money_holders: app.catalog_meta("bank_account").is_some()
                && app.catalog_meta("cash_desk").is_some(),
            chart,
            mirrors,
            guards,
        })
    }

    /// The mirror that a side of an entry on `code` moves, by its account; `None` means no
    /// register, including an account that lacks a subconto kind the register needs. The first
    /// declaration that keeps the account wins (the core declares first; an overlap is a
    /// `refines`).
    pub fn mirror(&self, code: &str) -> Option<MirrorSide> {
        self.mirror_of(code).map(|(ms, _)| ms)
    }

    /// [`RegisterAccounts::mirror`] with the account of `code`.
    pub fn mirror_of(&self, code: &str) -> Option<(MirrorSide, &Account)> {
        let chart = &self.chart;
        let acc = chart.get(code)?;
        for (m, groups) in &self.mirrors {
            for (group, list) in groups.iter().enumerate() {
                if list.iter().any(|a| chart.is_under(code, a)) {
                    // `None` if the account lacks a kind the register needs.
                    let positions = m.groups[group]
                        .key_kinds()
                        .into_iter()
                        .map(|k| acc.subconto_index(k).map(|i| (k, i)))
                        .collect::<Option<Vec<_>>>()?;
                    let ms = MirrorSide {
                        mirror: m.clone(),
                        group,
                        positions,
                    };
                    return Some((ms, acc));
                }
            }
        }
        None
    }

    /// [`RegisterAccounts::mirror`] of a side with its subconto: also `None` when the filter of the
    /// declaration excludes the side (a contract that is not a loan, a tax that is not local).
    pub fn side_mirror(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        code: &str,
        subs: &[Option<String>; 3],
    ) -> Result<Option<MirrorSide>> {
        Ok(self.side_mirror_of(ctx, code, subs)?.map(|(ms, _)| ms))
    }

    /// [`RegisterAccounts::side_mirror`] with the account of `code`.
    fn side_mirror_of(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        code: &str,
        subs: &[Option<String>; 3],
    ) -> Result<Option<(MirrorSide, &Account)>> {
        let Some((ms, acc)) = self.mirror_of(code) else {
            return Ok(None);
        };
        if let Some(value) = ms.mirror.filtered_value(ms.group, acc, subs)
            && !ms.mirror.keeps(ctx, value)?
        {
            return Ok(None);
        }
        Ok(Some((ms, acc)))
    }

    /// Whether the catalogs of the money holders are registered (see the field).
    pub fn keeps_money_holders(&self) -> bool {
        self.money_holders
    }

    /// The mirror whose owner keeps `code` outside its register ([`Mirror::guards`]).
    fn guard(&self, code: &str) -> Option<&Arc<Mirror>> {
        self.chart.get(code)?;
        self.guards
            .iter()
            .find(|m| m.guards.iter().any(|g| self.chart.is_under(code, g)))
    }
}

/// The other side of an entry whose one side moves a register: its account and subconto. A side on
/// a money account records the nature of the money by the role of this account
/// ([`crate::accounting::cash::MoneyNature::of_counter_account`]), with the counterparty of its
/// subconto.
#[derive(Debug, Clone, Copy)]
pub struct OtherSide<'a> {
    pub account: &'a str,
    pub subs: &'a [Option<String>; 3],
}

impl<'a> OtherSide<'a> {
    /// The other side `account` with the subconto `subs`.
    pub fn new(account: &'a str, subs: &'a [Option<String>; 3]) -> Self {
        OtherSide { account, subs }
    }

    /// An account without subconto (`00` of an opening row, the exchange differences of a
    /// revaluation).
    pub fn account(account: &'a str) -> Self {
        const NONE: [Option<String>; 3] = [None, None, None];
        OtherSide {
            account,
            subs: &NONE,
        }
    }
}

/// The movements of the register that the side moves (see the module documentation): none for an
/// account without a register or for a zero side ([`Mirror::side_movement`]). A side on a money
/// account moves `cash` and writes the nature of money record ([`crate::accounting::cash::nature`])
/// by the role of the other side `other`. The signs are those of the documents: a debit raises the
/// `CUSTOMER` settlements, the money, the stock and the debt of an accountable person; a credit
/// raises the `SUPPLIER` settlements, a local tax and a loan. Money keeps the currency of its cash
/// desk or bank account; a hryvnia settlement account keeps `curAmount` = amount, a currency one
/// the currency amount of the entry (zero if there is none: a pure hryvnia difference, as the
/// revaluation writes). A stock side takes the batch `batch`.
pub fn register_movement(
    ctx: &dyn crate::posting::BoundedReads,
    accounts: &RegisterAccounts,
    side: Side<'_>,
    other: OtherSide<'_>,
    batch: Id,
) -> Result<Vec<RegMovement>> {
    let Some((ms, acc)) = accounts.side_mirror_of(ctx, side.account, side.subs)? else {
        return Ok(Vec::new());
    };
    let Some(m) = ms.mirror.side_movement(ctx, ms.group, acc, side, batch)? else {
        return Ok(Vec::new());
    };
    let nature = (m.register == crate::accounting::cash::REGISTER)
        .then(|| crate::accounting::cash::nature::of_side(&accounts.chart, &m, other))
        .transpose()?;
    Ok(std::iter::once(m).chain(nature).collect())
}

/// An error (not a warning) of a side.
pub(crate) fn error(field: &str, message: String) -> SideProblem {
    SideProblem::error(field, message)
}

/// A problem of a typed side at its row ([`side_problems`] with the path and the message of a row):
/// «Введення залишків» and «Ручна операція» show it on the form and reject it on posting.
#[derive(Debug, Clone)]
pub(crate) enum RowProblem {
    /// A posting rejection without a code in a notice catalogue: a document invariant error, which
    /// a draft's form shows before posting.
    Refusal(FieldError),
    /// A notice from a catalogue: its kind decides whether posting is rejected.
    Notice(Notice),
}

impl RowProblem {
    /// The problem `p` of a side at the field `path` of its row, with the message of the row.
    pub(crate) fn at(
        p: SideProblem,
        path: String,
        row_message: impl FnOnce(&str) -> String,
    ) -> Self {
        let message = row_message(&p.message);
        match p.notice {
            Some(make) => RowProblem::Notice(make(message).at(path)),
            None => RowProblem::Refusal(FieldError::new(path, message)),
        }
    }

    /// Whether posting is refused with it.
    pub(crate) fn refuses(&self) -> bool {
        match self {
            RowProblem::Refusal(_) => true,
            RowProblem::Notice(n) => n.refuses(),
        }
    }

    /// The posting error for the document invariants; `None` if it is not a rejection.
    pub(crate) fn into_refusal(self) -> Option<FieldError> {
        match self {
            RowProblem::Refusal(e) => Some(e),
            RowProblem::Notice(n) if n.refuses() => Some(n.into_field_error()),
            RowProblem::Notice(_) => None,
        }
    }

    /// Adds it to the checks of a form ([`Phase::Edit`](crate::document::Phase::Edit), where every
    /// message is a warning of the response): a rejection as the error it is on posting, a notice
    /// by its kind.
    pub(crate) fn report(self, out: &mut crate::document::DocChecks) {
        match self {
            RowProblem::Refusal(e) => {
                out.error(e);
            }
            RowProblem::Notice(n) => {
                out.notice(n);
            }
        }
    }
}

/// A subconto kind of a register dimension as the object of «вкажіть …».
fn kind_accusative(ctx: &dyn crate::posting::BoundedReads, kind: &str) -> String {
    match kind {
        "counterparty" => "контрагента".into(),
        "contract" => "договір".into(),
        "cash_desk" => "касу".into(),
        "bank_account" => "банківський рахунок".into(),
        "warehouse" => "склад".into(),
        "item" => "номенклатуру".into(),
        "employee" => "працівника".into(),
        "tax" => "податок".into(),
        other => ctx
            .app()
            .subconto_kind(other)
            // saturate: a kind of analytics the application has not is named by its code
            .map_or(other.to_string(), |k| k.label.to_lowercase()),
    }
}

/// A subconto kind after «за кожним …» (the analytics the law names).
fn kind_instrumental(kind: &str) -> &'static str {
    match kind {
        "counterparty" => "контрагентом",
        "employee" => "працівником",
        "item" => "видом запасів",
        "warehouse" => "місцем зберігання",
        _ => "об'єктом аналітики",
    }
}

/// The words that name a side's place in a message («у ручній операції»).
fn place_text(place: Place) -> &'static str {
    match place {
        Place::Opening => "у «Введенні залишків»",
        Place::Manual => "у ручній операції",
        Place::MoneyDoc => "в операції «Інше надходження» чи «Інше списання»",
    }
}

/// The refusal of the [`crate::platform::integrity::EntryPolicy`] of a mirror at the place of
/// a side, with the text «рахунок … веде модуль «…»: … використайте документ «…»».
fn policy_refusal(
    ctx: &dyn crate::posting::BoundedReads,
    m: &Mirror,
    input: &SideInput<'_>,
) -> Option<SideProblem> {
    let credit = match input.place {
        Place::Manual => input.fields.label == "Кт",
        // A row of the opening balances and the corresponding account of a money document carry the
        // side in the sign of the amount.
        Place::Opening | Place::MoneyDoc => input.side.net.is_negative(),
    };
    let what = match (m.policy.at(input.place), credit) {
        (Allow::Any, _) | (Allow::DebitOnly, false) | (Allow::CreditOnly, true) => return None,
        (Allow::None, _) => "запис",
        (Allow::DebitOnly, true) => "кредит",
        (Allow::CreditOnly, false) => "дебет",
    };
    let app = ctx.app();
    let module = app
        .modules()
        .iter()
        .find(|i| i.code == m.module)
        // saturate: a module without an info is named by its code
        .map_or(m.module.clone(), |i| i.label.clone());
    let register = app
        .register_def(m.register)
        .map(|r| r.label.clone())
        .unwrap_or_else(|_| m.register.to_string());
    let docs: Vec<String> = m
        .policy
        .suggest
        .iter()
        .filter_map(|d| app.document_meta(d))
        .map(|d| format!("«{}»", d.label))
        .collect();
    let mut instead = match docs.as_slice() {
        [] => String::new(),
        [one] => format!(" — використайте документ {one}"),
        many => format!(" — використайте документи {}", many.join(", ")),
    };
    if !m.policy.hint.is_empty() {
        instead.push(' ');
        instead.push_str(m.policy.hint);
    }
    let code = input.side.account;
    Some(SideProblem::error(
        input.fields.account,
        format!(
            "рахунок {code} «{}» веде модуль «{module}» (регістр «{register}»): {what} {} не проводиться{instead}",
            input.account.name,
            place_text(input.place)
        ),
    ))
}

/// The rules of a side typed by the accountant (see the module documentation): errors and the
/// warnings of the owners (285 in a manual operation; a currency money account without a currency
/// amount, unless the entry is an exchange difference; `other` is the account of the other side).
pub fn side_problems(
    ctx: &dyn crate::posting::BoundedReads,
    accounts: &RegisterAccounts,
    place: Place,
    fields: SideFields<'_>,
    side: Side<'_>,
    currency: Option<Id>,
    other: Option<&str>,
) -> Result<Vec<SideProblem>> {
    let mut out = Vec::new();
    let code = side.account;
    let Some(acc) = accounts.chart.get(code) else {
        return Ok(out);
    };
    if let Some(m) = accounts.guard(code) {
        // An account the owner keeps outside its register: only the owner's rules.
        let input = SideInput {
            place,
            fields,
            side,
            account: acc,
            chart: &accounts.chart,
            currency,
            other,
        };
        if let Some(rules) = m.rules {
            if let Some((field, msg)) = rules.refusal(&input) {
                out.push(error(&field, msg));
                return Ok(out);
            }
            rules.problems(crate::posting::bounded_read_ctx(ctx), &input, &mut out)?;
        }
        return Ok(out);
    }
    let Some(ms) = accounts.side_mirror(ctx, code, side.subs)? else {
        required_subconto(ctx, accounts, fields, side, &mut out);
        return Ok(out);
    };
    let m = &ms.mirror;
    let input = SideInput {
        place,
        fields,
        side,
        account: acc,
        chart: &accounts.chart,
        currency,
        other,
    };
    if let Some((field, msg)) = m.rules.and_then(|r| r.refusal(&input)) {
        out.push(error(&field, msg));
        return Ok(out);
    }
    if let Some(p) = policy_refusal(ctx, m, &input) {
        out.push(p);
        return Ok(out);
    }
    let register = ctx
        .app()
        .register_def(m.register)
        .map(|r| r.label.clone())
        // saturate: a side without fields names none
        .unwrap_or_default();
    let label = if fields.label.is_empty() {
        String::new()
    } else {
        format!("{} ", fields.label)
    };
    for &(kind, index) in ms.positions() {
        // The field of the subconto, as named by `SideInput::field_of`.
        let pos = index + 1;
        let key = format!("{}{pos}", input.fields.prefix);
        if input.value(kind).is_some() {
            continue;
        }
        // saturate: a mirror without rules gives no reason
        let why = m.rules.map_or("", |r| r.why(kind));
        out.push(error(
            &key,
            format!(
                "для рахунку {code} вкажіть {} (аналітика {label}{pos}): проводка пише регістр «{register}»{why}",
                kind_accusative(ctx, kind)
            ),
        ));
    }
    // A dimension of the row, not of the account (the community of a local tax): the object of the
    // settlement must be known wherever a balance arises.
    for (_, from) in &m.groups[ms.group].dims {
        let crate::platform::integrity::mirror::From::RowField { field, label, .. } = from else {
            continue;
        };
        let filled = side
            .row
            .and_then(|r| r.get(*field))
            .and_then(serde_json::Value::as_str)
            .is_some_and(|v| !v.is_empty());
        if !filled {
            // saturate: a mirror without rules gives no reason
            let why = m.rules.map_or("", |r| r.why(field));
            out.push(error(
                field,
                format!(
                    "для рахунку {code} вкажіть «{label}»: проводка пише регістр «{register}»{why}"
                ),
            ));
        }
    }
    if let Some(rules) = m.rules {
        rules.problems(crate::posting::bounded_read_ctx(ctx), &input, &mut out)?;
    }
    Ok(out)
}

/// The analytics that the law requires of an account without a mirror
/// (`engine.entry_required_subconto`, 36 / 37 / 63 / 68: контрагент, 66: працівник; Інструкція
/// № 291). A blank one is the field error `engine.required_subconto_missing` while the rule blocks
/// (its outcome in the registry is `Bug`). A rule that only warned would report the entry itself on
/// posting, so the side then says nothing, to avoid a second warning about the same question.
fn required_subconto(
    ctx: &dyn crate::posting::BoundedReads,
    accounts: &RegisterAccounts,
    fields: SideFields<'_>,
    side: Side<'_>,
    out: &mut Vec<SideProblem>,
) {
    let code = side.account;
    let missing = crate::accounting::invariants::missing_kinds(&accounts.chart, code, side.subs);
    if missing.is_empty() {
        return;
    }
    let registry = ctx.app().rule_registry();
    let Some(rule) = registry.position(crate::accounting::invariants::ENTRY_REQUIRED_SUBCONTO)
    else {
        return;
    };
    if !registry.meta(rule).outcome.blocks() {
        return;
    }
    let label = if fields.label.is_empty() {
        String::new()
    } else {
        format!("{} ", fields.label)
    };
    for (kind, index) in missing {
        let pos = index + 1;
        let field = format!("{}{pos}", fields.prefix);
        let message = if accounts
            .chart
            .is_under(code, crate::acc::VACATION_PROVISION.code())
        {
            // For a part of the vacation provision, the analytics is the expense item.
            format!(
                "для рахунку {code} вкажіть частину забезпечення (аналітика {label}{pos}): оплата відпусток — стаття «Заробітна плата», ЄСВ на неї — стаття «Єдиний соціальний внесок»; інвентаризація 31.12 коригує кожну частину за її залишком"
            )
        } else {
            format!(
                "для рахунку {code} вкажіть {} (аналітика {label}{pos}): аналітичний облік рахунку ведеться за кожним {} (Інструкція № 291)",
                kind_accusative(ctx, kind),
                kind_instrumental(kind)
            )
        };
        out.push(SideProblem::notice(&field, message, |m| {
            Notice::new(EngineRecordNotice::RequiredSubcontoMissing, m)
        }));
    }
}

/// The subconto of a row by a prefix: `[prefix1, prefix2, prefix3]`.
pub fn row_subs(row: &crate::fields::Row, prefix: &str) -> Result<[Option<String>; 3]> {
    let sub = |i: usize| row.text_of(&format!("{prefix}{i}"), &format!("Аналітика {i}"));
    // not-a-norm: technical: the numbers of an account's three subconto, part of the structure of a
    // program register
    let [a, b, c] = [1, 2, 3].map(|i| sub(i).map(|s| Some(s).filter(|s| !s.trim().is_empty())));
    Ok([a?, b?, c?])
}
