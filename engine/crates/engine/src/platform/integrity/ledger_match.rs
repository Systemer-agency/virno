//! The declarative rule «the resource of a register moved by a document equals the net of its
//! entries on the accounts» ([`LedgerMatch`], template Т1 `Mirror`). The rules
//! `engine.settlements_match_ledger`, `engine.stock_matches_ledger`, `engine.cash_matches_ledger`
//! (`accounting::invariants`) and `retail.stock_matches_ledger` (`mod-retail`) compare the amount.
//! [`MeasuredMatch`] (template Т1.3, several resources) compares another resource of the same
//! mirror: the quantity with the quantity of the entries (`engine.stock_qty_matches_ledger`), and
//! the currency amount with the currency amount of the entries on currency accounts
//! (`engine.cash_currency_matches_ledger`, `engine.settlements_currency_matches_ledger`; Закон
//! № 996-XIV ст. 9 ч. 3 абз. 1: «операції в іноземній валюті відображаються також у валюті
//! розрахунків та платежів по кожній іноземній валюті окремо»).

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use kernel::{Amount, Decimal, Id, Qty};
use serde_json::{Map, Value, json};

use super::meta::{ANY_ACCOUNT, RuleMeta};
use super::{CheckCtx, Finding, Invariant, InvariantKind, RecorderData};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::registers::StoredMovement;

/// One group of a [`LedgerMatch`] rule: movements whose dimensions match `when` correspond to
/// entries on `accounts` (with sub-accounts).
#[derive(Debug, Clone)]
pub struct LedgerGroup {
    /// Register dimension values that select the movements of the group (`side` = `CUSTOMER`).
    pub when: Vec<(&'static str, &'static str)>,
    /// Account codes (their sub-accounts included).
    pub accounts: Vec<&'static str>,
    /// `+1`: register = Дт − Кт of the accounts; `-1`: register = Кт − Дт.
    pub sign: i64,
    /// Subconto kinds of the accounts that correspond to the key dimensions of the rule
    /// ([`LedgerMatch::key`], same order).
    pub subconto: Vec<&'static str>,
}

/// «The resource of a register moved by a document equals the net of its entries on the
/// accounts», per key: the register dimensions of `key` correspond to the subconto kinds of the
/// group (the position of a kind on an account is taken from the chart, never assumed). A key
/// dimension is compared only when every leaf account of the group carries that subconto kind;
/// otherwise the rule compares the coarser key.
#[derive(Debug, Clone)]
pub struct LedgerMatch {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub register: &'static str,
    pub resource: &'static str,
    pub groups: Vec<LedgerGroup>,
    /// Register dimensions of the key.
    pub key: Vec<&'static str>,
    /// Extra accounts of each group for an organization on a date (an account chosen by the
    /// accounting policy, or the accounts of the chart with some property). `None` means only
    /// [`LedgerGroup::accounts`].
    pub extra_accounts: Option<ExtraAccounts>,
    /// The catalogs that the dimensions of the key refer to. If one of them is not registered, no
    /// document can name the key, so the accounts are not mirrored
    /// (`register_side::RegisterAccounts`) and the rule does not apply (an engine-only application
    /// without `mod-cash` in tests).
    pub requires: &'static [&'static str],
    /// Only the entries of this source are compared (template Т1.1, `Mirror::source`); `None` means
    /// every entry on the accounts.
    pub part: Option<&'static str>,
}

/// See [`LedgerMatch::extra_accounts`]: `(ctx, chart, org, date)` → accounts per group.
pub type ExtraAccounts = fn(&ReadCtx<'_>, &Chart, &Id, NaiveDate) -> Result<Vec<Vec<String>>>;

/// A key of a comparison: the group and the values of its compared key dimensions.
pub(super) type LedgerKey = (usize, Vec<Option<String>>);

/// The sums of a comparison by key: (register, ledger, a side on a hryvnia account).
pub(super) type Sums = BTreeMap<LedgerKey, (Decimal, Decimal, bool)>;

/// What a mirror compares: the register resource with a value of the entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// The amount of the entry (the resource in hryvnias).
    Amount,
    /// The quantity on the side of the entry (`dr_qty`, `cr_qty`; 0 if absent). An amount-only
    /// entry (transport costs of a received batch, НП(С)БО 9 п. 9) moves the amount in both the
    /// register and the ledger, but no quantity in either.
    Qty,
    /// The currency amount of the side on a currency account; on a hryvnia account, the amount (a
    /// register that keeps both stores `curAmount` = amount for a hryvnia holder or contract). An
    /// entry on a currency account without a currency amount (a revaluation, an exchange
    /// difference) moves 0 in both.
    Currency,
}

/// For [`Measure::Currency`]: whether a key (the values of the compared key dimensions) is in a
/// foreign currency, which for a settlement is the currency of the contract. Its sides on hryvnia
/// accounts (advances on 371 / 681: non-monetary items kept at the rate of the advance, НП(С)БО 21
/// п. 6, 7 б)) carry no currency amount in the ledger, while the register keeps the advance in the
/// currency of the contract. So such a key is compared only when it has no side on a hryvnia
/// account.
pub type ForeignKey = fn(&CheckCtx<'_>, &[(&str, Option<String>)]) -> Result<bool>;

/// How one comparison of a mirror is made.
#[derive(Clone, Copy)]
pub(super) struct Spec<'s> {
    pub resource: &'s str,
    pub measure: Measure,
    pub currency_dim: Option<(&'s str, &'s str)>,
    pub foreign_key: Option<ForeignKey>,
    /// The keys a declaration mirrors ([`super::mirror::KeyFilter`]).
    pub filter: Option<super::mirror::KeyFilter>,
}

/// One value of a comparison: a sum of amounts or of quantities.
fn shown(measure: Measure, v: Decimal) -> String {
    match measure {
        Measure::Qty => kernel::format_qty_ua(Qty::new(v)),
        Measure::Amount | Measure::Currency => kernel::format_amount_ua(Amount::new(v)),
    }
}

/// [`LedgerMatch`] for another resource of the same register and accounts: the quantity
/// ([`Measure::Qty`]) or the currency amount ([`Measure::Currency`]), with its own code, name
/// and norm (`engine.stock_matches_ledger().measured(…)`).
#[derive(Debug, Clone)]
pub struct MeasuredMatch {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    /// The mirror: the register, its groups of accounts, the key, the extra accounts.
    pub base: LedgerMatch,
    /// The register resource being compared.
    pub resource: &'static str,
    pub measure: Measure,
    /// A register dimension compared with the currency of the entry side (its currency code, or the
    /// national currency on a hryvnia account), and the code of the national currency:
    /// `cash.currency`, `UAH`.
    pub currency_dim: Option<(&'static str, &'static str)>,
    /// See [`ForeignKey`].
    pub foreign_key: Option<ForeignKey>,
}

impl MeasuredMatch {
    /// Sets the register dimension compared with the currency of the entry side. `national` is the
    /// code of the currency of a hryvnia account (the accounting core provides it).
    pub fn currency_dim(mut self, dim: &'static str, national: &'static str) -> Self {
        self.currency_dim = Some((dim, national));
        self
    }

    /// See [`ForeignKey`].
    pub fn foreign_key(mut self, f: ForeignKey) -> Self {
        self.foreign_key = Some(f);
        self
    }

    fn spec(&self) -> Spec<'_> {
        Spec {
            resource: self.resource,
            measure: self.measure,
            currency_dim: self.currency_dim,
            foreign_key: self.foreign_key,
            filter: None,
        }
    }
}

impl LedgerMatch {
    /// The same mirror for another resource of the register ([`MeasuredMatch`]).
    pub fn measured(
        self,
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        resource: &'static str,
        measure: Measure,
    ) -> MeasuredMatch {
        MeasuredMatch {
            code,
            label,
            norm,
            base: self,
            resource,
            measure,
            currency_dim: None,
            foreign_key: None,
        }
    }

    fn spec(&self) -> Spec<'_> {
        Spec {
            resource: self.resource,
            measure: Measure::Amount,
            currency_dim: None,
            foreign_key: None,
            filter: None,
        }
    }

    /// The accounts of every group for a document: the default ones and those of the policy. A
    /// check computes them once per organization and month, because the accounting policy is set
    /// from the first day of a month (`PolicyWriteExt::set_policy`), and the chart is loaded once
    /// per check.
    pub(super) fn accounts(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        date: NaiveDate,
    ) -> Result<Vec<Vec<String>>> {
        if self.extra_accounts.is_none() {
            return Ok(self.default_accounts());
        }
        let memo_key = format!(
            "{}|accounts|{org}|{:04}-{:02}",
            self.code,
            date.year(),
            date.month()
        );
        if let Some(Value::Array(groups)) = ctx.memo.borrow().get(&memo_key) {
            return Ok(groups
                .iter()
                .map(|g| {
                    g.as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|s| s.as_str().map(str::to_string))
                                .collect()
                        })
                        // saturate: the memo entry is written below by this function as an array of arrays; no other shape is stored under its key
                        .unwrap_or_default()
                })
                .collect());
        }
        let out = self.resolve_accounts(ctx, org, date)?;
        ctx.memo.borrow_mut().insert(memo_key, json!(out));
        Ok(out)
    }

    fn default_accounts(&self) -> Vec<Vec<String>> {
        self.groups
            .iter()
            .map(|g| g.accounts.iter().map(|a| (*a).to_string()).collect())
            .collect()
    }

    fn resolve_accounts(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        date: NaiveDate,
    ) -> Result<Vec<Vec<String>>> {
        let mut out: Vec<Vec<String>> = self
            .groups
            .iter()
            .map(|g| g.accounts.iter().map(|a| (*a).to_string()).collect())
            .collect();
        if let Some(extra) = self.extra_accounts {
            for (i, list) in extra(&ctx.read, &ctx.chart, org, date)?
                .into_iter()
                .enumerate()
            {
                if let Some(group) = out.get_mut(i) {
                    for a in list {
                        // An account already covered by a default one adds nothing.
                        if ctx.chart.get(&a).is_some()
                            && !group.iter().any(|g| ctx.chart.is_under(&a, g))
                        {
                            group.push(a);
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// For every group: which key dimensions every leaf account carries.
    pub(super) fn compared_dims(
        &self,
        ctx: &CheckCtx<'_>,
        accounts: &[Vec<String>],
    ) -> Vec<Vec<bool>> {
        let memo_key = format!("{}|{accounts:?}", self.code);
        if let Some(Value::Array(groups)) = ctx.memo.borrow().get(&memo_key) {
            return groups
                .iter()
                .map(|g| {
                    g.as_array()
                        // saturate(own_value): never damaged, because this function writes the memo
                        // entry below as arrays of JSON booleans and no other value is stored under
                        // its key
                        .map(|a| a.iter().map(|b| b.as_bool() == Some(true)).collect())
                        // saturate: the memo entry is written below by this function as an array of arrays; no other shape is stored under its key
                        .unwrap_or_default()
                })
                .collect();
        }
        let resolved: Vec<Vec<bool>> = self
            .groups
            .iter()
            .zip(accounts)
            .map(|(g, list)| {
                let leaves: Vec<_> = list.iter().flat_map(|a| ctx.chart.leaves(a)).collect();
                (0..self.key.len())
                    .map(|i| {
                        g.subconto.get(i).is_some_and(|kind| {
                            !leaves.is_empty()
                                && leaves.iter().all(|a| a.subconto_index(kind).is_some())
                        })
                    })
                    .collect()
            })
            .collect();
        ctx.memo.borrow_mut().insert(memo_key, json!(resolved));
        resolved
    }

    fn group_of_account(chart: &Chart, accounts: &[Vec<String>], account: &str) -> Option<usize> {
        if account.is_empty() {
            return None;
        }
        accounts
            .iter()
            .position(|g| g.iter().any(|a| chart.is_under(account, a)))
    }

    fn group_of_movement(&self, m: &StoredMovement) -> Option<usize> {
        self.groups
            .iter()
            .position(|g| g.when.iter().all(|(d, v)| m.row.dim(d) == Some(*v)))
    }

    pub(super) fn describe(
        &self,
        ctx: &CheckCtx<'_>,
        compared: &[Vec<bool>],
        key: &LedgerKey,
        currency_dim: Option<&str>,
    ) -> Result<(String, Map<String, Value>)> {
        // The comparison runs only when its register is registered (`applies`).
        let def = ctx.read.app().register_def(self.register)?;
        let label_of = |dim: &str| {
            def.dims
                .iter()
                .find(|x| x.name == dim)
                // saturate: a dimension of the declaration without a label in the register is shown by its code (text of the finding only)
                .map_or(dim.to_string(), |x| x.label.clone())
        };
        let value_label = |dim: &str, value: &str| {
            def.dims
                .iter()
                .find(|x| x.name == dim)
                .and_then(|x| x.values.as_ref())
                .and_then(|vs| vs.iter().find(|v| v.value == value))
                // saturate: a dimension value outside an enumeration (a reference, a code) has no label; the value itself is shown
                .map_or(value.to_string(), |v| v.label.clone())
        };
        let mut parts = Vec::new();
        let mut map = Map::new();
        let group = &self.groups[key.0];
        for (d, v) in &group.when {
            parts.push(format!("{}: {}", label_of(d), value_label(d, v)));
            map.insert((*d).to_string(), json!(v));
        }
        let mut values = key.1.iter();
        for (i, d) in self.key.iter().enumerate() {
            if !compared[key.0][i] {
                continue;
            }
            let v = values.next().cloned().flatten();
            // saturate: an empty key dimension is shown as a dash in the text of the finding
            let shown = v.as_deref().map_or("—".to_string(), |v| ctx.name(v));
            parts.push(format!("{}: {shown}", label_of(d)));
            map.insert((*d).to_string(), json!(v));
        }
        if let Some(d) = currency_dim {
            let v = values.next().cloned().flatten();
            // saturate: an empty currency dimension is shown as a dash in the text of the finding
            parts.push(format!("{}: {}", label_of(d), v.as_deref().unwrap_or("—")));
            map.insert(d.to_string(), json!(v));
        }
        Ok((parts.join("; "), map))
    }

    /// Whether the filter of a declaration keeps the value of its dimension (memoized per
    /// check).
    fn kept(&self, ctx: &CheckCtx<'_>, spec: &Spec<'_>, value: Option<&str>) -> Result<bool> {
        let Some(f) = spec.filter else {
            return Ok(true);
        };
        // One register may have several declarations, each with its own filter (`finance.debt`: the
        // borrower and the lender), so the memo is per filter, not per register: a value the first
        // declaration rejected is not necessarily rejected by the second.
        let memo_key = format!(
            "{}|filter|{}|{:p}|{}",
            self.register,
            f.dim,
            f.keep,
            // saturate: the memo key of an absent value; the filter is asked once for it, as for
            // any value
            value.unwrap_or("")
        );
        if let Some(Value::Bool(b)) = ctx.memo.borrow().get(&memo_key) {
            return Ok(*b);
        }
        let keep = (f.keep)(&ctx.read, value)?;
        ctx.memo.borrow_mut().insert(memo_key, Value::Bool(keep));
        Ok(keep)
    }

    /// Whether the comparison applies in the application (its register and the catalogs of
    /// the key are registered).
    pub(super) fn applies(&self, ctx: &CheckCtx<'_>) -> bool {
        let app = ctx.read.app();
        app.register_def(self.register).is_ok()
            && self.requires.iter().all(|c| app.catalog_meta(c).is_some())
    }

    /// The compared key dimensions of a key with their values.
    pub(super) fn named_key(
        &self,
        compared: &[Vec<bool>],
        key: &LedgerKey,
    ) -> Vec<(&'static str, Option<String>)> {
        self.key
            .iter()
            .zip(&compared[key.0])
            .filter(|(_, c)| **c)
            .map(|(d, _)| *d)
            .zip(key.1.iter().cloned())
            .collect()
    }

    /// Adds the movements and the entries to the sums of the comparison, per key: the register
    /// resource with the sign of the movement, and the value of the entry side by `spec.measure`
    /// with the sign of the group. `accounts` and `compared` are those of the organization and date
    /// the rows belong to.
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step; grouping them is a separate refactor"
    )]
    pub(super) fn tally(
        &self,
        ctx: &CheckCtx<'_>,
        accounts: &[Vec<String>],
        compared: &[Vec<bool>],
        entries: &[crate::gl::StoredGlEntry],
        movements: &[StoredMovement],
        spec: Spec<'_>,
        sums: &mut Sums,
    ) -> Result<()> {
        let filter_pos = spec
            .filter
            .and_then(|f| self.key.iter().position(|d| *d == f.dim));
        for m in movements.iter().filter(|m| m.register == self.register) {
            let Some(g) = self.group_of_movement(m) else {
                continue;
            };
            if let Some(f) = spec.filter
                && !self.kept(ctx, &spec, m.row.dim(f.dim))?
            {
                continue;
            }
            let mut dims: Vec<Option<String>> = self
                .key
                .iter()
                .zip(&compared[g])
                .filter(|(_, c)| **c)
                .map(|(d, _)| m.row.dim(d).map(str::to_string))
                .collect();
            if let Some((d, _)) = spec.currency_dim {
                dims.push(m.row.dim(d).map(str::to_string));
            }
            let value = match spec.measure {
                Measure::Qty => m.row.qty(spec.resource)?.decimal(),
                Measure::Amount | Measure::Currency => m.row.amount(spec.resource)?.decimal(),
            };
            let value = if m.sign < 0 { -value } else { value };
            sums.entry((g, dims)).or_default().0 += value;
        }
        for e in entries {
            if self.part.is_some_and(|s| e.source != s) {
                continue;
            }
            let sides = [
                (
                    &e.entry.dr,
                    &e.entry.dr_sub,
                    e.entry.dr_qty,
                    e.entry.dr_cur,
                    1i64,
                ),
                (
                    &e.entry.cr,
                    &e.entry.cr_sub,
                    e.entry.cr_qty,
                    e.entry.cr_cur,
                    -1i64,
                ),
            ];
            for (account, subs, qty, cur, side_sign) in sides {
                let Some(g) = Self::group_of_account(&ctx.chart, accounts, account) else {
                    continue;
                };
                let acc = ctx.chart.get(account);
                let kinds = &self.groups[g].subconto;
                let by_kind = |kind: &str| {
                    acc.and_then(|a| a.subconto_index(kind))
                        .and_then(|i| subs[i].clone())
                        .filter(|s| !s.is_empty())
                };
                if let Some(i) = filter_pos
                    && !self.kept(ctx, &spec, kinds.get(i).and_then(|k| by_kind(k)).as_deref())?
                {
                    continue;
                }
                let mut dims: Vec<Option<String>> = kinds
                    .iter()
                    .zip(&compared[g])
                    .filter(|(_, c)| **c)
                    .map(|(kind, _)| by_kind(kind))
                    .collect();
                let currency_account = acc.is_some_and(|a| a.currency);
                // A side of a currency account in hryvnia (with no currency or with the national
                // one, such as a nonresident under a hryvnia contract on 362 / 632) is measured as
                // on a hryvnia account: its currency amount is the amount. It is not a «hryvnia
                // side» of a currency key (an advance), so a currency contract that books such a
                // side is still compared and reported.
                let foreign = cur.filter(|c| c.currency().is_foreign());
                let in_currency = currency_account && foreign.is_some();
                if let Some((_, national)) = spec.currency_dim {
                    dims.push(match foreign {
                        Some(c) if in_currency => Some(c.currency().to_string()),
                        _ => Some(national.to_string()),
                    });
                }
                let value = match spec.measure {
                    Measure::Amount => e.entry.amount.decimal(),
                    // saturate: an entry side without a quantity moves no quantity on a quantity-measured account
                    Measure::Qty => qty.map(Qty::decimal).unwrap_or_default(),
                    // `in_currency` means a foreign currency amount (`foreign`) is there
                    Measure::Currency => match foreign {
                        Some(c) if in_currency => c.amount().decimal(),
                        _ => e.entry.amount.decimal(),
                    },
                };
                let value = if side_sign * self.groups[g].sign > 0 {
                    value
                } else {
                    -value
                };
                let slot = sums.entry((g, dims)).or_default();
                slot.1 += value;
                slot.2 |= spec.measure == Measure::Currency && !currency_account;
            }
        }
        Ok(())
    }

    /// Compares the register with the entries of a document as `spec` says.
    pub(super) fn compare(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
        spec: Spec<'_>,
    ) -> Result<()> {
        if !self.applies(ctx) {
            return Ok(());
        }
        let accounts = self.accounts(ctx, &doc.org, doc.date)?;
        let compared = self.compared_dims(ctx, &accounts);
        let mut sums = Sums::new();
        self.tally(
            ctx,
            &accounts,
            &compared,
            &doc.entries,
            &doc.movements,
            spec,
            &mut sums,
        )?;
        self.report(ctx, &accounts, &compared, &sums, spec, None, out)
    }

    /// The findings for the keys whose register and ledger differ. `month_end` is the end of a
    /// month of a balance comparison (`engine.register_matches_ledger_month_end`); `None` means the
    /// movements and entries of one document.
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step; grouping them is a separate refactor"
    )]
    pub(super) fn report(
        &self,
        ctx: &CheckCtx<'_>,
        accounts: &[Vec<String>],
        compared: &[Vec<bool>],
        sums: &Sums,
        spec: Spec<'_>,
        month_end: Option<NaiveDate>,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for (key, (register, ledger, hryvnia_side)) in sums {
            let (register, ledger) = (*register, *ledger);
            if register == ledger {
                continue;
            }
            if *hryvnia_side
                && let Some(foreign) = spec.foreign_key
                && foreign(ctx, &self.named_key(compared, key))?
            {
                continue;
            }
            let (text, map) =
                self.describe(ctx, compared, key, spec.currency_dim.map(|(d, _)| d))?;
            let group_accounts = &accounts[key.0];
            // A mirror of one source names it; a mirror without a key compares the document.
            let accounts_text = match self.part {
                Some(source) => format!("{} (джерело «{source}»)", group_accounts.join(", ")),
                None => group_accounts.join(", "),
            };
            let key_text = if text.is_empty() {
                String::new()
            } else {
                format!(" ({text})")
            };
            // The comparison runs only when its register is registered (`applies`).
            let def = ctx.read.app().register_def(self.register)?;
            let reg_label = def.label.clone();
            let difference = register - ledger;
            let res_label = def
                .resources
                .iter()
                .find(|r| r.name == spec.resource)
                // saturate: a resource of the declaration without a label in the register is shown by its code (text of the finding only)
                .map_or(spec.resource.to_string(), |r| r.label.clone());
            let resource_message = |what: &str| {
                format!(
                    "Ресурс «{res_label}» регістру «{reg_label}» не відповідає {what} проводок за рахунками {accounts_text}{key_text}: регістр {}, проводки {}, різниця {}",
                    shown(spec.measure, register),
                    shown(spec.measure, ledger),
                    shown(spec.measure, difference),
                )
            };
            let message = match (month_end, spec.measure) {
                (Some(date), _) => format!(
                    "На кінець {} залишок «{res_label}» регістру «{reg_label}» не дорівнює сальдо рахунків {accounts_text}{key_text}: регістр {}, рахунки {}, різниця {}",
                    kernel::format_date_ua(date),
                    shown(spec.measure, register),
                    shown(spec.measure, ledger),
                    shown(spec.measure, difference),
                ),
                (None, Measure::Amount) => format!(
                    "Рухи регістру «{reg_label}» не відповідають проводкам за рахунками {accounts_text}{key_text}: регістр {}, проводки {}, різниця {}",
                    shown(spec.measure, register),
                    shown(spec.measure, ledger),
                    shown(spec.measure, difference),
                ),
                (None, Measure::Qty) => resource_message("кількістю"),
                (None, Measure::Currency) => resource_message("валютною сумою"),
            };
            let (register_v, ledger_v, difference_v) = match spec.measure {
                Measure::Qty => (
                    json!(Qty::new(register)),
                    json!(Qty::new(ledger)),
                    json!(Qty::new(difference)),
                ),
                Measure::Amount | Measure::Currency => (
                    json!(Amount::new(register)),
                    json!(Amount::new(ledger)),
                    json!(Amount::new(difference)),
                ),
            };
            let mut details = json!({
                "register": self.register,
                "resource": spec.resource,
                "accounts": group_accounts,
                "key": Value::Object(map),
                "key$": text,
                "registerAmount": register_v,
                "ledgerAmount": ledger_v,
                "difference": difference_v,
            });
            let mut f = Finding::new(message).magnitude(difference.abs());
            if let Some(date) = month_end {
                details["date"] = json!(date);
                // One finding per register, resource, key and month.
                let mut k = details["key"].clone();
                k["register"] = json!(self.register);
                k["resource"] = json!(spec.resource);
                k["month"] = json!(date);
                f = f.key(k).at(date);
            }
            out.push(f.details(details));
        }
        Ok(())
    }
}

impl Invariant for LedgerMatch {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// An L2 mirror (area `mirror`, template Т1) that blocks a new mismatch before the commit with
    /// 1008. It reads its register and the accounts of its groups. Accounts from the policy or the
    /// chart (`extra_accounts`) make it read any account until the owner narrows them
    /// ([`RuleMeta::accounts`]).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .area("mirror")
            .registers(&[self.register])
            .accounts(&self.read_accounts())
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        self.compare(ctx, doc, out, self.spec())
    }
}

impl LedgerMatch {
    /// The account groups the mirror reads ([`RuleMeta::accounts`]).
    pub(super) fn read_accounts(&self) -> Vec<&'static str> {
        if self.extra_accounts.is_some() {
            return vec![ANY_ACCOUNT];
        }
        let mut accounts: Vec<&'static str> = Vec::new();
        for g in &self.groups {
            for a in &g.accounts {
                if !accounts.contains(a) {
                    accounts.push(a);
                }
            }
        }
        accounts
    }
}

impl Invariant for MeasuredMatch {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// As [`LedgerMatch::meta`]: a mirror of L2 reading the register and the accounts.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .area("mirror")
            .registers(&[self.base.register])
            .accounts(&self.base.read_accounts())
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        self.base.compare(ctx, doc, out, self.spec())
    }
}
