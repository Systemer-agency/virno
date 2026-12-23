//! Т2 `BalanceSign`: the sign of the balance of a group of accounts at a moment, declared as data:
//! which accounts, which side the balance may have ([`Allowed`]; [`Allowed::Zero`] is Т8
//! `ZeroAfterStep`, where the accounts are closed), how the balance is taken ([`By`]: the group,
//! every leaf account, the values of subconto kinds summed over the leaves), at which moments
//! ([`Moments`]: the declaring owner knows them, such as the end of a closed month or of a closed
//! year) and, optionally, a bound by the opposite balance of another group under the same key (Т4
//! `Bounded` with k = 1: 0 ≤ Кт 285 ≤ Дт 282 of a shop).
//!
//! A balance on the forbidden side (or above the bound) is a finding with the text of the
//! declaration ([`BalanceSign::message`]), its cause and fix (the closing step that calls the
//! registry shows them), the link to the document of the moment (the closing document) and the key
//! `{account, key…, date}` of the differential commit check.
//!
//! The declarations (`engine::closing`, `closing.*`) check the state after the closing: 443 after
//! the year, class 8, 23 after the production steps, 471 on 31 December after the inventory of the
//! reserve, 285 within 282 of a shop.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound};
use serde_json::{Map, Value, json};

use super::super::meta::RuleMeta;
use super::super::{Area, CheckCtx, Finding, Invariant, InvariantKind};
use crate::error::Result;
use crate::platform::closing::Link;
use crate::platform::ledger::gl::{AccBalanceRow, AccountQuery};

/// The side a balance may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowed {
    /// Debit or zero (an active account: 23 «Виробництво» has no credit balance).
    DebitOrZero,
    /// Credit or zero (a passive account: 471, 285).
    CreditOrZero,
    /// Zero: the accounts are closed at the moment (Т8: 443 after the year, class 8).
    Zero,
}

impl Allowed {
    /// Whether a net balance (debit − credit) is allowed.
    pub fn allows(self, net: Amount) -> bool {
        match self {
            Allowed::DebitOrZero => !net.is_negative(),
            Allowed::CreditOrZero => !net.is_positive(),
            Allowed::Zero => net.is_zero(),
        }
    }
}

/// By what the balance is taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// One balance of the whole group (the synthetic accounts of the declaration together).
    Group,
    /// A balance per leaf account.
    Account,
    /// A balance per value of these subconto kinds, summed over the leaf accounts of the group. The
    /// rows without the full key (a leaf lacks a kind, or an entry has no analytics) form one pool
    /// with the empty key.
    Kinds(&'static [&'static str]),
    /// A balance per leaf account and per **every** analytics of the leaf: the value of each of its
    /// subconto kinds and, on a currency account, the currency (Т8 «за всіма субконто»: a closed
    /// account is zero in each analytics, not only in the sum; a credit of 91 with a different
    /// division from its debit is zero in total and not by division). Nothing is summed across the
    /// analytics: a row without the value of a kind (a manual operation without the analytics) has
    /// its own key with that value empty and is not pooled with others. The key names the kinds, so
    /// a bound (`at_most`) is found only on leaves with the same subconto kinds (and currency) as
    /// the leaf judged; the bounding leaves with the same key are summed.
    Analytics,
}

/// The key of a balance: the subconto kinds (and `currency`) with their values, in the order of
/// [`By::Kinds`] or of the subconto of the leaf ([`By::Analytics`]).
type SignKey = Vec<(String, String)>;

/// A moment the rule judges: the end of the day `date`, the document the finding links to
/// (the closing document of the month) and the words of the message («січень 2026»).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignMoment {
    pub date: NaiveDate,
    pub document: Option<Id>,
    pub label: String,
}

/// The moments of an organization within the area of a check ([`BalanceSign::moments`]).
pub type Moments = fn(&CheckCtx<'_>, &Id, &Area) -> Result<Vec<SignMoment>>;

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct SignBreach<'a> {
    pub moment: &'a SignMoment,
    /// The leaf account ([`By::Account`], [`By::Analytics`]) or the accounts of the declaration
    /// (`23`, `80–85`).
    pub account: String,
    /// The name of the leaf account ([`By::Account`]) or of the first account of the declaration.
    pub account_name: String,
    /// The values of the key: (kind, display name), in the order of [`By::Kinds`] or of the
    /// subconto of the leaf ([`By::Analytics`]; `currency` last on a currency account).
    pub key: Vec<(String, String)>,
    /// Net balance, debit − credit.
    pub balance: Amount,
    /// The bound ([`BalanceSign::at_most`]): the opposite balance of the bounding group.
    pub bound: Option<Amount>,
}

/// The declaration of a sign rule. See the module documentation.
pub struct BalanceSign {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    /// Account groups (with their sub-accounts); an account missing from the chart is skipped.
    pub accounts: &'static [&'static str],
    pub allowed: Allowed,
    pub by: By,
    /// Т4 bound: the balance on the allowed side is at most the opposite balance of these accounts
    /// under the same key (285 credit ≤ 282 debit of a shop); empty means no bound.
    pub at_most: &'static [&'static str],
    pub moments: Moments,
    /// The Ukrainian text of a finding.
    pub message: fn(&SignBreach<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    /// What the finding links to (the card of the account for the month); `None` for the document
    /// of the moment.
    pub link: Option<fn(&Id, &SignBreach<'_>) -> Link>,
    /// The metadata (norms, level, gate, outcome, cases); the template fills the kind and the
    /// accounts it reads.
    pub meta: fn(RuleMeta) -> RuleMeta,
}

/// Balances of the leaf accounts under `groups` at `at`, by the key of `by`: key → net amount.
fn balances(
    ctx: &CheckCtx<'_>,
    org: &Id,
    groups: &[&str],
    by: By,
    at: MomentBound,
) -> Result<BTreeMap<(String, SignKey), Amount>> {
    let mut out: BTreeMap<(String, SignKey), Amount> = BTreeMap::new();
    for group in groups {
        if ctx.chart.get(group).is_none() {
            continue;
        }
        let levels = if matches!(by, By::Kinds(_) | By::Analytics) {
            3
        } else {
            0
        };
        let mut query = AccountQuery::new(group).by_subconto(levels);
        if by == By::Analytics {
            query = query.by_currency();
        }
        for row in ctx.account_balance(org, &query, at)? {
            let (account, key) = match by {
                By::Group => (groups.join(", "), Vec::new()),
                By::Account => (row.account.clone(), Vec::new()),
                By::Kinds(kinds) => {
                    let leaf = ctx.chart.get(&row.account);
                    let values: Vec<String> = kinds
                        .iter()
                        .map(|k| {
                            leaf.and_then(|a| a.subconto_index(k))
                                .and_then(|i| row.sub[i].clone())
                                // saturate: a leaf without the subconto kind or with an empty value is the pool key (every value empty)
                                .unwrap_or_default()
                        })
                        .collect();
                    // A row without the full key (a manual operation without the analytics) cannot
                    // be split by it: all such rows are one pool.
                    let pooled = values.iter().any(String::is_empty);
                    let key = kinds
                        .iter()
                        .zip(values)
                        .map(|(k, v)| (k.to_string(), if pooled { String::new() } else { v }))
                        .collect();
                    (groups.join(", "), key)
                }
                By::Analytics => (row.account.clone(), analytics_key(ctx, &row)?),
            };
            *out.entry((account, key)).or_default() += row.net();
        }
    }
    Ok(out)
}

/// The key of a row by every analytics of its leaf ([`By::Analytics`]): each subconto kind of the
/// leaf with its value, plus the currency of a currency row. A blank value is its own part of the
/// key, so a row without the analytics is not pooled with the others.
fn analytics_key(ctx: &CheckCtx<'_>, row: &AccBalanceRow) -> Result<SignKey> {
    let Some(leaf) = ctx.chart.get(&row.account) else {
        return Err(crate::error::Error::internal(format!(
            "сальдо за аналітиками: рахунку {} немає в плані рахунків",
            row.account
        )));
    };
    let mut key = SignKey::new();
    for (i, kind) in leaf.subconto.iter().enumerate() {
        let value = match row.sub.get(i) {
            Some(Some(v)) => v.clone(),
            // The entry has no value of this kind: the blank part of the key, as stored.
            Some(None) => String::new(),
            None => {
                return Err(crate::error::Error::internal(format!(
                    "сальдо за аналітиками: рахунок {} має понад {} видів аналітики",
                    row.account,
                    row.sub.len()
                )));
            }
        };
        key.push((kind.clone(), value));
    }
    if let Some(c) = row.currency.as_ref().filter(|c| !c.is_empty()) {
        key.push(("currency".to_string(), c.clone()));
    }
    Ok(key)
}

impl Invariant for BalanceSign {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn declared_names(&self) -> super::super::DeclaredNames {
        let names = super::super::DeclaredNames::new()
            .accounts(self.accounts)
            .accounts(self.at_most);
        match self.by {
            By::Kinds(kinds) => names.subconto(kinds),
            By::Group | By::Account | By::Analytics => names,
        }
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        let mut accounts: Vec<&str> = self.accounts.to_vec();
        accounts.extend(self.at_most.iter().copied());
        (self.meta)(RuleMeta::of(self)).accounts(&accounts)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for moment in (self.moments)(ctx, org, area)? {
            let at = MomentBound::end_of_day(moment.date);
            let own = balances(ctx, org, self.accounts, self.by, at)?;
            // The bound uses the same key, which does not include the account, so the leaves of the
            // bounding group with the same key are summed.
            let mut bounds: BTreeMap<SignKey, Amount> = BTreeMap::new();
            if !self.at_most.is_empty() {
                for ((_, key), v) in balances(ctx, org, self.at_most, self.by, at)? {
                    *bounds.entry(key).or_default() += v;
                }
            }
            for ((account, key), net) in own {
                let bound = (!self.at_most.is_empty()).then(|| {
                    // saturate: a key the bounding group has no balance for is bounded by 0
                    let b = bounds.get(&key).copied().unwrap_or_default();
                    // The side opposite to the allowed one (`Zero` allows no balance, so its bound
                    // never decides).
                    match self.allowed {
                        Allowed::CreditOrZero => b,
                        Allowed::DebitOrZero | Allowed::Zero => -b,
                    }
                });
                let magnitude = net.abs();
                let within = bound.is_none_or(|b| magnitude <= b.max_of(Amount::ZERO));
                if self.allowed.allows(net) && within {
                    continue;
                }
                let names: Vec<(String, String)> = key
                    .iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            if v.is_empty() {
                                String::new()
                            } else {
                                ctx.name(v)
                            },
                        )
                    })
                    .collect();
                // saturate: `split` always yields a first part; the default is never taken
                let first = account.split(", ").next().unwrap_or_default();
                let breach = SignBreach {
                    moment: &moment,
                    account: account.clone(),
                    account_name: ctx
                        .chart
                        .get(first)
                        .map(|a| a.name.clone())
                        // saturate: an account outside the chart has no name; the finding names it by its code
                        .unwrap_or_default(),
                    key: names,
                    balance: net,
                    bound,
                };
                let mut key_json = Map::new();
                key_json.insert("account".into(), json!(account));
                for (k, v) in &key {
                    key_json.insert(k.clone(), json!(v));
                }
                key_json.insert("date".into(), json!(moment.date));
                let mut details = key_json.clone();
                details.insert("balance".into(), json!(net));
                if let Some(b) = bound {
                    details.insert("bound".into(), json!(b));
                }
                let mut f = Finding::new((self.message)(&breach))
                    .key(Value::Object(key_json))
                    .magnitude(
                        match bound {
                            Some(b) if self.allowed.allows(net) => {
                                magnitude - b.max_of(Amount::ZERO)
                            }
                            _ => magnitude,
                        }
                        .into(),
                    )
                    .details(Value::Object(details))
                    .at(moment.date)
                    .cause(self.cause)
                    .fix(self.fix);
                let link = self.link.map(|l| l(org, &breach));
                if let Some(d) = moment.document {
                    f = f.document(d).link(Link::Document { id: d });
                }
                if let Some(l) = link {
                    f = f.link(l);
                }
                out.push(f);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_allowed_sides() {
        let (dr, cr, zero) = (Amount::from_int(5), Amount::from_int(-5), Amount::ZERO);
        assert!(Allowed::DebitOrZero.allows(dr) && Allowed::DebitOrZero.allows(zero));
        assert!(!Allowed::DebitOrZero.allows(cr));
        assert!(Allowed::CreditOrZero.allows(cr) && !Allowed::CreditOrZero.allows(dr));
        assert!(
            Allowed::Zero.allows(zero) && !Allowed::Zero.allows(dr) && !Allowed::Zero.allows(cr)
        );
    }
}
