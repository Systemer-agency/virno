//! The declaration of the ledger mirror of a register (template Т1 `Mirror`): a register states
//! once which accounts it mirrors, how its key dimensions come from the subconto of a side of an
//! entry, which resources are compared and how an accountant may type a side of such an account.
//! Everything else is derived from it:
//!
//! * a document rule per compared resource ([`MirrorRule`], level L2: «the resource of the register
//!   moved by a document equals the net of its entries on the accounts», the comparison of
//!   [`super::LedgerMatch`]);
//! * the accounting core's month-end state rule `engine.register_matches_ledger_month_end` (Закон
//!   № 996-XIV ст. 9 ч. 3 абз. 2: analytical data are identical to the synthetic accounts at the
//!   end of the last day of every month), which reads the declarations of the application
//!   ([`crate::App::mirrors`]);
//! * the register side of an entry typed by the accountant (a row of «Залишки по рахунках», an
//!   entry of «Ручна операція», the corresponding account of «Інша операція» of a money document;
//!   `accounting::docs::register_side`): the movement ([`Mirror::side_movement`]), the required
//!   subconto (the [`From::Subconto`] dimensions), what the [`EntryPolicy`] allows at each place
//!   and the error text «цей рахунок веде модуль X, використайте документ Y»;
//! * the registers that the documents with typed sides move (`AppBuilder::typed_side_document`);
//! * the rows of the catalogue `meta.invariants` (the derived rules with their metadata).
//!
//! `AppBuilder::build` checks the declarations ([`declaration_errors`]): the accounts of two
//! mirrors do not overlap unless the later one names the earlier register in [`Mirror::refines`]
//! (the mirrors of the core come first, so a module cannot silently take over the manual entries of
//! 361); every leaf account of a group in the standard chart carries each key dimension that comes
//! from a subconto kind; the `suggest` documents are registered; the dimensions and resources exist
//! in the register. A third-party module declares its mirror the same way
//! (`app.mirror(Mirror::on(...)...)`).

use std::collections::BTreeSet;

use kernel::{Amount, Id, Qty};

use super::ledger_match::{ExtraAccounts, ForeignKey, LedgerGroup, LedgerMatch, Measure};
use super::meta::{ANY_ACCOUNT, RuleMeta};
use super::{CheckCtx, Finding, Invariant, InvariantKind, RecorderData};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::ledger::accounts::{Account, Chart};
use crate::platform::ledger::registers::{RegMovement, RegisterDef, ResourceKind};

/// Where a dimension of the register comes from on a side of an entry.
#[derive(Clone, Copy)]
pub enum From {
    /// The subconto of this kind on the account of the side (found by kind, never by position):
    /// a key dimension, compared by the rules and required on a typed side.
    Subconto(&'static str),
    /// A constant written by a typed side (not a selector of the group: see
    /// [`MirrorGroup::when`]).
    Const(&'static str),
    /// The batch of the side: the recorder, or the receipt a manual cost belongs to (`stock`).
    Batch,
    /// Computed by the owner from the subconto of the side (the currency of a money holder).
    Derived(DeriveDim),
    /// Not known from an entry: a typed side leaves it blank.
    Blank,
    /// A field in the row of a typed side that is not a subconto of the account (the territorial
    /// community of a local tax on 641: the budget, the payment details and the calendar of the
    /// debt). The core adds the column to the tables of «Введення залишків» and «Ручна операція»
    /// (`AppBuilder::typed_side_document`), and the side writes its value. A kept key without it is
    /// an error of the field, because the object of the settlement must be known wherever a balance
    /// arises.
    RowField {
        field: &'static str,
        label: &'static str,
        /// The catalog the value comes from.
        reference: &'static str,
    },
}

/// See [`From::Derived`]: `(ctx, subconto of the side by kind)` → the value.
pub type DeriveDim = fn(&ReadCtx<'_>, &dyn Fn(&str) -> Option<String>) -> Result<Option<String>>;

/// A group of a mirror: movements whose dimensions match `when` correspond to the entries on
/// `accounts` (with sub-accounts).
#[derive(Clone)]
pub struct MirrorGroup {
    /// Account codes (their sub-accounts included).
    pub accounts: Vec<&'static str>,
    /// Register dimension values that select the movements of the group and that a typed side
    /// of the group writes (`side` = `CUSTOMER`, `part` = `principal`).
    pub when: Vec<(&'static str, &'static str)>,
    /// `+1`: register = Дт − Кт of the accounts; `-1`: register = Кт − Дт.
    pub sign: i64,
    /// The dimensions of the register that a side of the group fills.
    pub dims: Vec<(&'static str, From)>,
}

impl MirrorGroup {
    /// A group of accounts (sign `+1`, no selector, no dimensions yet).
    pub fn on(accounts: &[&'static str]) -> Self {
        MirrorGroup {
            accounts: accounts.to_vec(),
            when: Vec::new(),
            sign: 1,
            dims: Vec::new(),
        }
    }

    /// The subconto kinds of the key dimensions, in their order.
    pub fn key_kinds(&self) -> Vec<&'static str> {
        self.dims
            .iter()
            .filter_map(|(_, f)| match f {
                From::Subconto(k) => Some(*k),
                From::Const(_)
                | From::Batch
                | From::Derived(_)
                | From::Blank
                | From::RowField { .. } => None,
            })
            .collect()
    }

    /// The key dimensions (from a subconto), in their order.
    pub fn key_dims(&self) -> Vec<&'static str> {
        self.dims
            .iter()
            .filter(|(_, f)| matches!(f, From::Subconto(_)))
            .map(|(d, _)| *d)
            .collect()
    }
}

/// The derived rule of a resource: its code (`<module>.<rule>`, or a code of stage 1), name,
/// norm as the user sees it and the metadata (gate, outcome, norms, cases, `legal_paths`).
#[derive(Clone, Copy)]
pub struct RuleDecl {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub meta: fn(RuleMeta) -> RuleMeta,
}

/// The descriptor of the rule of a compared resource: the resource, which value of the entry it is,
/// and its rule. A register keeps it as a constant and declares it on its mirror
/// ([`Mirror::compare`]). A register that registers the rule itself in its own order
/// ([`crate::AppBuilder::mirror_declared`]) derives the rule from the same constant
/// ([`Mirror::rule_of`]), so there is nothing to look up by code and nothing that can fail:
/// `AppBuilder::build` checks that every compared resource of a mirror has its rule registered.
#[derive(Clone, Copy)]
pub struct ResourceRule {
    pub resource: &'static str,
    pub measure: Measure,
    pub rule: RuleDecl,
    /// For [`Measure::Currency`]: the register dimension compared with the currency of the side,
    /// and the code of the national currency.
    pub currency_dim: Option<(&'static str, &'static str)>,
    /// [`Measure::Currency`]: see [`ForeignKey`].
    pub foreign_key: Option<ForeignKey>,
}

impl ResourceRule {
    /// The resource `resource` of the register compared by `rule`.
    pub const fn new(resource: &'static str, measure: Measure, rule: RuleDecl) -> Self {
        ResourceRule {
            resource,
            measure,
            rule,
            currency_dim: None,
            foreign_key: None,
        }
    }

    /// The register dimension compared with the currency of the side, and the code of the
    /// national currency (`cash.currency`, `UAH`).
    pub const fn currency_dim(mut self, dim: &'static str, national: &'static str) -> Self {
        self.currency_dim = Some((dim, national));
        self
    }

    /// See [`ForeignKey`].
    pub const fn foreign_key(mut self, f: ForeignKey) -> Self {
        self.foreign_key = Some(f);
        self
    }
}

/// A resource of the register a typed side writes, and its rule when it is compared.
#[derive(Clone)]
pub struct MirrorResource {
    pub resource: &'static str,
    /// What of the entry it is: the amount, the quantity, the currency amount.
    pub measure: Measure,
    /// The rule that compares it (`None` if the side writes it but no rule compares it).
    pub rule: Option<RuleDecl>,
    /// For [`Measure::Currency`]: the register dimension compared with the currency of the side,
    /// and the code of the national currency.
    pub currency_dim: Option<(&'static str, &'static str)>,
    /// [`Measure::Currency`]: see [`ForeignKey`].
    pub foreign_key: Option<ForeignKey>,
}

impl MirrorResource {
    /// The descriptor of its rule; `None` if no rule compares it ([`Mirror::res_value`]).
    pub fn compared(&self) -> Option<ResourceRule> {
        let rule = self.rule?;
        Some(ResourceRule {
            resource: self.resource,
            measure: self.measure,
            rule,
            currency_dim: self.currency_dim,
            foreign_key: self.foreign_key,
        })
    }
}

/// What an accountant may type on a mirrored account at a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allow {
    /// Debit and credit.
    Any,
    /// Only a debit (a receipt of stock).
    DebitOnly,
    /// Only a credit.
    CreditOnly,
    /// Not at all: the documents of the owner keep the account.
    None,
}

/// Where a side is typed: the rules differ in the texts and in what a credit means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A row of «Залишки по рахунках» (`opening_balance`).
    Opening,
    /// An entry of «Ручна операція».
    Manual,
    /// The corresponding account of «Інша операція» of a bank or cash document.
    MoneyDoc,
}

/// How the accountant may type a side of a mirrored account, and what to use instead.
#[derive(Debug, Clone, Copy)]
pub struct EntryPolicy {
    /// «Введення залишків», table «Залишки по рахунках».
    pub opening: Allow,
    /// «Ручна операція».
    pub manual: Allow,
    /// «Інша операція» of a money document (its direction is not known when it is checked:
    /// only [`Allow::Any`] or [`Allow::None`]).
    pub money_doc: Allow,
    /// The documents that keep the account: the text of a refusal names them.
    pub suggest: &'static [&'static str],
    /// What else the text of a rejection says (an operation of a document, a field), in Ukrainian.
    pub hint: &'static str,
}

impl EntryPolicy {
    /// Every place, both directions.
    pub const ANY: EntryPolicy = EntryPolicy {
        opening: Allow::Any,
        manual: Allow::Any,
        money_doc: Allow::Any,
        suggest: &[],
        hint: "",
    };

    /// What the policy allows at `place`.
    pub fn at(&self, place: Place) -> Allow {
        match place {
            Place::Opening => self.opening,
            Place::Manual => self.manual,
            Place::MoneyDoc => self.money_doc,
        }
    }
}

/// One side of an entry: the account, its subconto (three positions), Дт − Кт and the extras.
#[derive(Debug, Clone, Copy)]
pub struct Side<'a> {
    pub account: &'a str,
    pub subs: &'a [Option<String>; 3],
    /// The row of the document the side is typed in (its fields of [`From::RowField`]); `None`
    /// for a side that has no row (a revaluation).
    pub row: Option<&'a crate::fields::Row>,
    /// Дт − Кт of the side (a red storno makes a debit negative).
    pub net: Amount,
    pub qty: Option<Qty>,
    /// The amount in the currency of the entry ([`SideCur`]).
    pub cur: SideCur,
}

/// The currency amount of a [`Side`]: it is typed with its currency, so hryvnias and currency are
/// not added together (`cur-amount-fields`), and a pure hryvnia difference is stated as such, not
/// as a zero without a currency.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SideCur {
    /// None is given: a side on a hryvnia account, or a typed row without a currency amount (the
    /// owner derives one where it must, or warns).
    Unknown,
    /// The amount in the currency of the entry, with its currency (the currency accounts, a side
    /// under a contract in a currency).
    Given(kernel::CurAmount),
    /// A pure hryvnia difference (a revaluation, an exchange difference): moves no currency and
    /// derives none.
    Difference,
}

impl SideCur {
    /// The amount typed in a row (`None` if not given).
    pub fn of(cur: Option<kernel::CurAmount>) -> SideCur {
        match cur {
            Some(c) => SideCur::Given(c),
            None => SideCur::Unknown,
        }
    }

    /// The unsigned currency amount the side moves: zero for a side that gives none and for a
    /// hryvnia difference.
    pub fn moved(self) -> Amount {
        match self {
            SideCur::Given(c) => c.amount().abs(),
            SideCur::Unknown | SideCur::Difference => Amount::ZERO,
        }
    }

    /// Whether a non-zero currency amount is given.
    pub fn has_amount(self) -> bool {
        matches!(self, SideCur::Given(c) if !c.is_zero())
    }
}

/// How the fields of a typed side are named in the row.
#[derive(Debug, Clone, Copy)]
pub struct SideFields<'a> {
    /// The account field (`dr`, `cr`, `account`, `corrAccount`).
    pub account: &'a str,
    /// The prefix of the subconto fields (`drSub`, `sub`, `corrSub`).
    pub prefix: &'a str,
    /// «Дт» / «Кт» of a manual entry, empty for a single account.
    pub label: &'a str,
}

/// A problem of a typed side: the key of the row field it concerns (`drSub2`, `sub1`, `amount`…),
/// the text and whether it is only a warning. A warning is always a notice of a catalogue
/// ([`SideProblem::notice`]); an error without a notice rejects posting.
#[derive(Debug, Clone)]
pub struct SideProblem {
    pub field: String,
    pub message: String,
    pub warning: bool,
    /// The code of a catalogue of notices ([`SideProblem::notice`]): makes the notice from the
    /// message the row gives it (`Проводки, рядок 2: …`); its kind decides `warning`.
    pub notice: Option<SideNotice>,
}

/// Makes the notice of a [`SideProblem`]: a code of a catalogue applied to the final message
/// (`|m| Notice::new(EngineRecordNotice::CurrencyAmountMissing, m)`).
pub type SideNotice = fn(String) -> crate::notice::Notice;

impl SideProblem {
    /// An error of the rules of posting (not a warning and without a code of a catalogue of
    /// notices: the rejection by the invariants of the document, previewed on its draft).
    pub fn error(field: &str, message: String) -> Self {
        SideProblem {
            field: field.to_string(),
            message,
            warning: false,
            notice: None,
        }
    }

    /// A notice of a catalogue: `make` builds the notice from the message the row derives from
    /// `message`, and the kind in the catalogue decides whether it is a warning or a rejection of
    /// posting.
    pub fn notice(field: &str, message: String, make: SideNotice) -> Self {
        let warning = !make(String::new()).refuses();
        SideProblem {
            field: field.to_string(),
            message,
            warning,
            notice: Some(make),
        }
    }
}

/// A typed side as the hooks of the owner see it.
pub struct SideInput<'a> {
    pub place: Place,
    pub fields: SideFields<'a>,
    pub side: Side<'a>,
    pub account: &'a Account,
    pub chart: &'a Chart,
    /// The currency chosen in the row (a manual entry, an opening row).
    pub currency: Option<Id>,
    /// The account of the other side (a manual entry; `00` for an opening row).
    pub other: Option<&'a str>,
}

impl SideInput<'_> {
    /// The side's subconto of a given kind (`None` if blank).
    pub fn value(&self, kind: &str) -> Option<&str> {
        self.account
            .subconto_index(kind)
            .and_then(|i| self.side.subs[i].as_deref())
            .filter(|s| !s.is_empty())
    }

    /// The position (1-based) and the row field of the subconto of a given kind.
    pub fn field_of(&self, kind: &str) -> Option<(usize, String)> {
        self.account
            .subconto_index(kind)
            .map(|i| (i + 1, format!("{}{}", self.fields.prefix, i + 1)))
    }
}

/// What the owner of a mirror adds to the derived side: its own rejections and checks, the reason a
/// subconto is required and the shape of the movement. Every method has a neutral default.
pub trait SideRules: Send + Sync {
    /// Why a typed side is not posted at all, with the owner's text: `(field, text)`; checked
    /// before the [`EntryPolicy`].
    fn refusal(&self, _side: &SideInput<'_>) -> Option<(String, String)> {
        None
    }

    /// The reason appended to «вкажіть …» of a required subconto kind (` (Інструкція № 291 …)`).
    fn why(&self, _kind: &str) -> &'static str {
        ""
    }

    /// More problems of the side after the required subconto.
    fn problems(
        &self,
        _ctx: &ReadCtx<'_>,
        _side: &SideInput<'_>,
        _out: &mut Vec<SideProblem>,
    ) -> Result<()> {
        Ok(())
    }

    /// The movement of a side as the declaration built it, adjusted by the owner.
    fn movement(
        &self,
        _ctx: &ReadCtx<'_>,
        _side: Side<'_>,
        _account: &Account,
        m: RegMovement,
    ) -> Result<RegMovement> {
        Ok(m)
    }
}

/// Filters the keys of a mirror by the value of one dimension: movements, entries and typed sides
/// whose value it rejects are not mirrored (`finance.debt` mirrors only the contracts of
/// liabilities; `localtax.settlements` mirrors only the local taxes on 641).
#[derive(Clone, Copy)]
pub struct KeyFilter {
    /// The register dimension (a key dimension of every group).
    pub dim: &'static str,
    /// Whether a value (`None` if blank) is mirrored.
    pub keep: fn(&ReadCtx<'_>, Option<&str>) -> Result<bool>,
}

/// The declaration of the ledger mirror of a register (see the module documentation).
#[derive(Clone)]
pub struct Mirror {
    pub register: &'static str,
    pub groups: Vec<MirrorGroup>,
    pub resources: Vec<MirrorResource>,
    /// Extra accounts of every group for an organization on a date (from the accounting policy, or
    /// the accounts of the chart with a property).
    pub extra_accounts: Option<ExtraAccounts>,
    /// The catalogs that the key dimensions refer to: if one of them is not registered, no side
    /// names the key, the accounts are not mirrored and the rules do not apply.
    pub requires: &'static [&'static str],
    pub filter: Option<KeyFilter>,
    pub policy: EntryPolicy,
    pub rules: Option<&'static dyn SideRules>,
    /// Registers declared earlier whose accounts this mirror may overlap (it refines them).
    pub refines: &'static [&'static str],
    /// Only the entries of this part of a posting (`primary`, the code of a calculator) are
    /// mirrored ([`Mirror::part`]); `None` means every entry.
    pub part: Option<&'static str>,
    /// Accounts outside the register the owner's documents keep ([`Mirror::guards`]).
    pub guards: &'static [&'static str],
    /// The module that declared it (filled by `AppBuilder::mirror`).
    pub module: String,
}

impl Mirror {
    /// A mirror of `register` without groups yet.
    pub fn of(register: &'static str) -> Self {
        Mirror {
            register,
            groups: Vec::new(),
            resources: Vec::new(),
            extra_accounts: None,
            requires: &[],
            filter: None,
            policy: EntryPolicy::ANY,
            rules: None,
            refines: &[],
            part: None,
            guards: &[],
            module: String::new(),
        }
    }

    /// A mirror of `register` with one group of `pri_core_accounts`: `Mirror::on("accountable", &["372"])
    /// .dim("employee", From::Subconto("employee")).res("amount", Measure::Amount, rule)`.
    pub fn on(register: &'static str, accounts: &[&'static str]) -> Self {
        Self::of(register).group(MirrorGroup::on(accounts))
    }

    /// Adds a group; [`Mirror::when`], [`Mirror::sign`] and [`Mirror::dim`] change the last one.
    pub fn group(mut self, group: MirrorGroup) -> Self {
        self.groups.push(group);
        self
    }

    /// Another group of accounts (`.or_on(&["31"]).when("kind", "BANK")…`).
    pub fn or_on(self, accounts: &[&'static str]) -> Self {
        self.group(MirrorGroup::on(accounts))
    }

    fn last(&mut self) -> &mut MirrorGroup {
        let Some(last) = self.groups.len().checked_sub(1) else {
            return self.groups.push_mut(MirrorGroup::on(&[]));
        };
        &mut self.groups[last]
    }

    /// A register dimension value that selects the movements of the last group (and that its
    /// typed side writes).
    pub fn when(mut self, dim: &'static str, value: &'static str) -> Self {
        self.last().when.push((dim, value));
        self
    }

    /// Sets the sign of the last group: with `-1`, register = Кт − Дт.
    pub fn sign(mut self, sign: i64) -> Self {
        self.last().sign = sign;
        self
    }

    /// Adds a dimension to the last group.
    pub fn dim(mut self, dim: &'static str, from: From) -> Self {
        self.last().dims.push((dim, from));
        self
    }

    /// A resource compared by its rule.
    pub fn res(self, resource: &'static str, measure: Measure, rule: RuleDecl) -> Self {
        self.compare(ResourceRule::new(resource, measure, rule))
    }

    /// Adds a resource compared by the rule of its descriptor (with its currency dimension and
    /// foreign key); [`Mirror::rule_of`] derives the rule from the same descriptor.
    pub fn compare(mut self, r: ResourceRule) -> Self {
        self.resources.push(MirrorResource {
            resource: r.resource,
            measure: r.measure,
            rule: Some(r.rule),
            currency_dim: r.currency_dim,
            foreign_key: r.foreign_key,
        });
        self
    }

    /// A resource a typed side writes that no rule compares.
    pub fn res_value(mut self, resource: &'static str, measure: Measure) -> Self {
        self.resources.push(MirrorResource {
            resource,
            measure,
            rule: None,
            currency_dim: None,
            foreign_key: None,
        });
        self
    }

    pub fn extra_accounts(mut self, f: ExtraAccounts) -> Self {
        self.extra_accounts = Some(f);
        self
    }

    pub fn requires(mut self, catalogs: &'static [&'static str]) -> Self {
        self.requires = catalogs;
        self
    }

    pub fn filter(
        mut self,
        dim: &'static str,
        keep: fn(&ReadCtx<'_>, Option<&str>) -> Result<bool>,
    ) -> Self {
        self.filter = Some(KeyFilter { dim, keep });
        self
    }

    pub fn entry_policy(mut self, policy: EntryPolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn side_rules(mut self, rules: &'static dyn SideRules) -> Self {
        self.rules = Some(rules);
        self
    }

    pub fn refines(mut self, registers: &'static [&'static str]) -> Self {
        self.refines = registers;
        self
    }

    /// Only the entries of `source` are mirrored (template Т1.1, a filter by the source of the
    /// entry), where `source` is that of the owner's own writes: a closing step, a calculator, or a
    /// document writing a separate source. The other entries on the same accounts (payments, manual
    /// operations, the entries of other registers) are not compared. An accountant's entry never
    /// has such a source, so the mirror has no typed side: it takes no part in «Ручна операція»,
    /// «Введення залишків» and «Інша операція», adds no register to their `related`, and its
    /// accounts may overlap the accounts of other mirrors (the source partitions the entries):
    /// `Mirror::on("closing.capital_withdrawal_tax",
    /// &["641"]).source("closing.capital_withdrawal_tax")`.
    pub fn source(mut self, source: &'static str) -> Self {
        self.part = Some(source);
        self
    }

    /// Accounts outside the register that the owner's documents maintain: 285 «Торгова націнка» of
    /// a shop at sale prices is moved only by the retail documents, but no register keeps it. A
    /// side typed on such an account gets only the [`SideRules`] of the owner
    /// ([`SideRules::refusal`], [`SideRules::problems`]): no movement, no required subconto of the
    /// key, and no rule compares it.
    pub fn guards(mut self, accounts: &'static [&'static str]) -> Self {
        self.guards = accounts;
        self
    }

    /// Whether an accountant may type a side of the mirror at all: a mirror of one source
    /// ([`Mirror::source`]) has no typed side.
    pub fn has_typed_side(&self) -> bool {
        self.part.is_none()
    }

    /// The row fields of the dimensions ([`From::RowField`]) of every group, each once:
    /// `(field, label, reference)`.
    pub fn row_fields(&self) -> Vec<(&'static str, &'static str, &'static str)> {
        let mut out: Vec<(&'static str, &'static str, &'static str)> = Vec::new();
        for g in &self.groups {
            for (_, from) in &g.dims {
                if let From::RowField {
                    field,
                    label,
                    reference,
                } = from
                    && !out.iter().any(|(f, _, _)| f == field)
                {
                    out.push((field, label, reference));
                }
            }
        }
        out
    }

    /// The key dimensions (from a subconto) of the mirror: those of its first group.
    pub fn key(&self) -> Vec<&'static str> {
        self.groups
            .first()
            .map(MirrorGroup::key_dims)
            // saturate: a mirror without groups has no key dimensions
            .unwrap_or_default()
    }

    /// The mirror's comparison for the resource of `rule` (or the first compared one), which is the
    /// declarative core of [`MirrorRule`] and of the month-end rule.
    pub fn ledger_match(&self, rule: &RuleDecl, resource: &'static str) -> LedgerMatch {
        LedgerMatch {
            code: rule.code,
            label: rule.label,
            norm: rule.norm,
            register: self.register,
            resource,
            groups: self
                .groups
                .iter()
                .map(|g| LedgerGroup {
                    when: g.when.clone(),
                    accounts: g.accounts.clone(),
                    sign: g.sign,
                    subconto: g.key_kinds(),
                })
                .collect(),
            key: self.key(),
            extra_accounts: self.extra_accounts,
            requires: self.requires,
            part: self.part,
        }
    }

    /// The rules derived from the declaration, one per compared resource, in its order.
    pub fn rules(&self) -> Vec<MirrorRule> {
        self.resources
            .iter()
            .filter_map(MirrorResource::compared)
            .map(|r| self.rule_of(&r))
            .collect()
    }

    /// The derived rule of a compared resource of this mirror ([`Mirror::compare`]), for an owner
    /// that registers the rules itself in its own order ([`crate::AppBuilder::mirror_declared`]).
    pub fn rule_of(&self, r: &ResourceRule) -> MirrorRule {
        MirrorRule {
            base: self.ledger_match(&r.rule, r.resource),
            measure: r.measure,
            currency_dim: r.currency_dim,
            foreign_key: r.foreign_key,
            filter: self.filter,
            declare: r.rule.meta,
        }
    }

    /// The account codes of every group: the defaults and the extra ones of the organization on
    /// the date.
    pub fn accounts_of(
        &self,
        read: &dyn crate::posting::BoundedReads,
        chart: &Chart,
        org: &Id,
        date: chrono::NaiveDate,
    ) -> Result<Vec<Vec<String>>> {
        let mut out: Vec<Vec<String>> = self
            .groups
            .iter()
            .map(|g| g.accounts.iter().map(|a| (*a).to_string()).collect())
            .collect();
        if let Some(extra) = self.extra_accounts {
            for (i, list) in extra(crate::posting::bounded_read_ctx(read), chart, org, date)?
                .into_iter()
                .enumerate()
            {
                if let Some(group) = out.get_mut(i) {
                    for a in list {
                        if chart.get(&a).is_some() && !group.iter().any(|g| chart.is_under(&a, g)) {
                            group.push(a);
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// Whether the catalogs the key refers to are registered (else the mirror does not apply).
    pub fn applies(&self, app: &crate::App) -> bool {
        app.register_def(self.register).is_ok()
            && self.requires.iter().all(|c| app.catalog_meta(c).is_some())
    }

    /// Whether the filter keeps a value of its dimension.
    pub fn keeps(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        value: Option<&str>,
    ) -> Result<bool> {
        match self.filter {
            None => Ok(true),
            Some(f) => (f.keep)(crate::posting::bounded_read_ctx(ctx), value),
        }
    }

    /// The value of the filtered dimension on a side of `group` (from its subconto).
    pub fn filtered_value<'s>(
        &self,
        group: usize,
        account: &Account,
        subs: &'s [Option<String>; 3],
    ) -> Option<Option<&'s str>> {
        let f = self.filter?;
        let (_, from) = self.groups[group].dims.iter().find(|(d, _)| *d == f.dim)?;
        let From::Subconto(kind) = from else {
            return Some(None);
        };
        Some(
            account
                .subconto_index(kind)
                .and_then(|i| subs[i].as_deref())
                .filter(|s| !s.is_empty()),
        )
    }

    /// The movement of a typed side of `group` (the account carries the key kinds): the selector
    /// values and the dimensions of the group, the sign of Дт − Кт times the sign of the group, and
    /// the resources as their measure takes them from the side (the unsigned amount and quantity;
    /// on a currency account the currency amount, or zero without one, as for the pure hryvnia
    /// difference that the revaluation writes; on a hryvnia account the amount). The owner's
    /// adjustments ([`SideRules::movement`]) come last. `None` for a zero side.
    pub fn side_movement(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        group: usize,
        account: &Account,
        side: Side<'_>,
        batch: Id,
    ) -> Result<Option<RegMovement>> {
        if side.net.is_zero() && side.qty.is_none_or(|q| q.is_zero()) {
            return Ok(None);
        }
        let g = &self.groups[group];
        let by_kind = |kind: &str| -> Option<String> {
            account
                .subconto_index(kind)
                .and_then(|i| side.subs[i].clone())
                .filter(|v| !v.is_empty())
        };
        let sign = if side.net.is_negative() { -1 } else { 1 } * g.sign;
        let mut m = RegMovement::new(self.register, if sign < 0 { -1 } else { 1 });
        for (d, v) in &g.when {
            m = m.dim(d, v);
        }
        for (d, from) in &g.dims {
            let value = match from {
                From::Subconto(kind) => by_kind(kind),
                From::Const(v) => Some((*v).to_string()),
                From::Batch => Some(batch.to_string()),
                From::Derived(f) => f(crate::posting::bounded_read_ctx(ctx), &by_kind)?,
                From::Blank => None,
                From::RowField { field, .. } => side
                    .row
                    .and_then(|r| r.get(*field))
                    .and_then(serde_json::Value::as_str)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string),
            };
            m = m.dim_opt(d, value);
        }
        let amount = side.net.abs();
        for r in &self.resources {
            m = match r.measure {
                Measure::Amount => m.amount(r.resource, amount),
                // saturate: an entry side without a quantity mirrors a zero quantity
                Measure::Qty => m.qty(r.resource, side.qty.map_or(Qty::ZERO, |q| q.abs())),
                // A side of a currency account without a currency amount (an exchange difference)
                // moves no currency (`SideCur::moved`).
                Measure::Currency if account.currency => m.amount(r.resource, side.cur.moved()),
                Measure::Currency => m.amount(r.resource, amount),
            };
        }
        match self.rules {
            Some(rules) => Ok(Some(rules.movement(
                crate::posting::bounded_read_ctx(ctx),
                side,
                account,
                m,
            )?)),
            None => Ok(Some(m)),
        }
    }
}

impl Mirror {
    /// Compares the balances of the register with the balances of its accounts by key at the end of
    /// every month of `ends` (ascending), for every compared resource. This is the state form of
    /// the declaration rules (Закон № 996-XIV ст. 9 ч. 3 абз. 2: «на кінець останнього дня кожного
    /// місяця»). `entries` is every entry of the organization up to the last end, sorted by moment.
    /// An entry is classified by the accounts the policy set for its month (a change of
    /// `settlement_accounts` in the middle of a year keeps the earlier months). `skipped` are the
    /// recorders the rules do not check (stubs of the tests).
    pub fn month_end_findings(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        ends: &[chrono::NaiveDate],
        entries: &[crate::gl::StoredGlEntry],
        skipped: &std::collections::HashSet<Id>,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let Some(last) = ends.last() else {
            return Ok(());
        };
        if !self.applies(ctx.read.app()) {
            return Ok(());
        }
        // The register side by month and key comes from the monthly totals, which hold every row
        // the connection sees (`ledger::folds`; the sums by key are what the comparison takes from
        // the movements, `tally`), or from the movements themselves when some recorders are not
        // checked.
        let mut movements = if skipped.is_empty() {
            ctx.read.monthly_net_movements(self.register, org, *last)?
        } else {
            let mut all = ctx.read.movements(
                &crate::platform::ledger::registers::MovementQuery::new(self.register, *org)
                    .through(kernel::MomentBound::end_of_day(*last)),
            )?;
            all.retain(|m| !skipped.contains(&m.recorder_id));
            all
        };
        movements.sort_by_key(|m| m.moment);
        for rule in self.rules() {
            let spec = rule.spec();
            let mut sums = super::ledger_match::Sums::new();
            let (mut ei, mut mi) = (0usize, 0usize);
            for end in ends {
                let accounts = rule.base.accounts(ctx, org, *end)?;
                let compared = rule.base.compared_dims(ctx, &accounts);
                let e_from = ei;
                while ei < entries.len() && entries[ei].moment.date <= *end {
                    ei += 1;
                }
                let m_from = mi;
                while mi < movements.len() && movements[mi].moment.date <= *end {
                    mi += 1;
                }
                rule.base.tally(
                    ctx,
                    &accounts,
                    &compared,
                    &entries[e_from..ei],
                    &movements[m_from..mi],
                    spec,
                    &mut sums,
                )?;
                rule.base
                    .report(ctx, &accounts, &compared, &sums, spec, Some(*end), out)?;
            }
        }
        Ok(())
    }
}

/// One compared value of a key of a mirror at a date: the balance of a register resource against
/// the balance of its accounts ([`Mirror::reconcile`], the report «Звірка регістрів з рахунками»).
#[derive(Debug, Clone, PartialEq)]
pub struct Reconciled {
    pub register: &'static str,
    pub resource: &'static str,
    pub measure: Measure,
    /// The accounts of the key's group.
    pub accounts: Vec<String>,
    /// The key as the user reads it (`Контрагент: …; Договір: …`), empty for a mirror without a
    /// key.
    pub key: String,
    /// The values of the compared key dimensions (and of the selector of the group).
    pub key_values: serde_json::Map<String, serde_json::Value>,
    /// The sum of the register and of the accounts in the measure of the comparison (an amount, a
    /// quantity or a currency amount: [`Measure`]).
    pub register_value: kernel::Exact,
    pub ledger_value: kernel::Exact,
}

impl Reconciled {
    /// The register less the accounts.
    pub fn difference(&self) -> kernel::Exact {
        self.register_value - self.ledger_value
    }
}

impl Mirror {
    /// The balances of the register by key against the balances of its accounts at the end of `on`,
    /// for every compared resource (in its order), for the keys where either side is not zero. The
    /// rows are tallied as in [`Mirror::month_end_findings`]: `entries` is every entry of the
    /// organization through `on`, sorted by moment, each classified by the accounts the policy set
    /// for its month; `skipped` are the recorders the rules do not check. A key of a foreign
    /// currency with a side on a hryvnia account (an advance) is neither compared nor shown.
    pub fn reconcile(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        on: chrono::NaiveDate,
        entries: &[crate::gl::StoredGlEntry],
        skipped: &std::collections::HashSet<Id>,
    ) -> Result<Vec<Reconciled>> {
        let mut out = Vec::new();
        if !self.applies(ctx.read.app()) {
            return Ok(out);
        }
        let mut movements = ctx.read.movements(
            &crate::platform::ledger::registers::MovementQuery::new(self.register, *org)
                .through(kernel::MomentBound::end_of_day(on)),
        )?;
        movements.retain(|m| !skipped.contains(&m.recorder_id));
        movements.sort_by_key(|m| m.moment);
        // The ends of the months before `on`, then `on`, to take the accounts of each month.
        let first = [
            entries.first().map(|e| e.moment.date),
            movements.first().map(|m| m.moment.date),
        ]
        .into_iter()
        .flatten()
        .min();
        let mut ends = Vec::new();
        if let Some(first) = first {
            let mut end = month_end(first);
            while end < on {
                ends.push(end);
                end = month_end(end + chrono::Duration::days(1));
            }
        }
        ends.push(on);
        for rule in self.rules() {
            let spec = rule.spec();
            let mut sums = super::ledger_match::Sums::new();
            let (mut ei, mut mi) = (0usize, 0usize);
            let mut accounts = Vec::new();
            let mut compared = Vec::new();
            for end in &ends {
                accounts = rule.base.accounts(ctx, org, *end)?;
                compared = rule.base.compared_dims(ctx, &accounts);
                let e_from = ei;
                while ei < entries.len() && entries[ei].moment.date <= *end {
                    ei += 1;
                }
                let m_from = mi;
                while mi < movements.len() && movements[mi].moment.date <= *end {
                    mi += 1;
                }
                rule.base.tally(
                    ctx,
                    &accounts,
                    &compared,
                    &entries[e_from..ei],
                    &movements[m_from..mi],
                    spec,
                    &mut sums,
                )?;
            }
            for (key, (register, ledger, hryvnia_side)) in &sums {
                if register.is_zero() && ledger.is_zero() {
                    continue;
                }
                if *hryvnia_side
                    && let Some(foreign) = spec.foreign_key
                    && foreign(ctx, &rule.base.named_key(&compared, key))?
                {
                    continue;
                }
                let (text, map) =
                    rule.base
                        .describe(ctx, &compared, key, spec.currency_dim.map(|(d, _)| d))?;
                out.push(Reconciled {
                    register: self.register,
                    resource: rule.base.resource,
                    measure: rule.measure,
                    accounts: accounts[key.0].clone(),
                    key: text,
                    key_values: map,
                    register_value: kernel::Exact::new(*register),
                    ledger_value: kernel::Exact::new(*ledger),
                });
            }
        }
        Ok(out)
    }
}

/// The last day of the month of `date`.
fn month_end(date: chrono::NaiveDate) -> chrono::NaiveDate {
    kernel::dates::last_day_of_month(date)
}

/// The recorders of an organization that the rules of the books do not check: stubs of the tests
/// (`DocumentType::skips_invariants`). The document rules skip them, so the balances of the mirrors
/// do too.
pub fn skipped_recorders(read: &ReadCtx<'_>, org: &Id) -> Result<std::collections::HashSet<Id>> {
    let app = read.app();
    let mut out = std::collections::HashSet::new();
    let mut stmt = read
        .conn()
        .prepare_cached("SELECT id, type FROM pri_core_documents WHERE org_id = ?1")?;
    let rows = stmt.query_map([org], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (id, ty) = row?;
        if app
            .document_type(&ty)
            .is_ok_and(crate::platform::document::skips_rules)
        {
            out.insert(id);
        }
    }
    Ok(out)
}

/// A rule of a document derived from a [`Mirror`] for one resource: the comparison of
/// [`LedgerMatch`] with the filter of the declaration and the metadata of its [`RuleDecl`].
#[derive(Clone)]
pub struct MirrorRule {
    /// The comparison (its code, name and norm are those of the rule).
    pub base: LedgerMatch,
    pub measure: Measure,
    pub currency_dim: Option<(&'static str, &'static str)>,
    pub foreign_key: Option<ForeignKey>,
    pub filter: Option<KeyFilter>,
    declare: fn(RuleMeta) -> RuleMeta,
}

impl MirrorRule {
    fn spec(&self) -> super::ledger_match::Spec<'_> {
        super::ledger_match::Spec {
            resource: self.base.resource,
            measure: self.measure,
            currency_dim: self.currency_dim,
            foreign_key: self.foreign_key,
            filter: self.filter,
        }
    }
}

impl Invariant for MirrorRule {
    fn code(&self) -> &str {
        self.base.code
    }

    fn label(&self) -> &str {
        self.base.label
    }

    fn norm(&self) -> &str {
        self.base.norm
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    /// The metadata of a mirror (area `mirror`, its register and accounts) as its declaration
    /// says.
    fn meta(&self) -> RuleMeta {
        (self.declare)(
            RuleMeta::of(self)
                .area("mirror")
                .registers(&[self.base.register])
                .accounts(&self.base.read_accounts()),
        )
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

/// The problems of the declarations of an application (`AppBuilder::build`): see the module
/// documentation. `chart` is the standard chart the core seeds (`None` means the key is not
/// checked).
pub fn declaration_errors(
    mirrors: &[Mirror],
    registers: &dyn Fn(&str) -> Option<RegisterDef>,
    document_exists: &dyn Fn(&str) -> bool,
    rule_registered: &dyn Fn(&str) -> bool,
    chart: Option<&Chart>,
) -> Vec<String> {
    let mut errors = Vec::new();
    for (i, m) in mirrors.iter().enumerate() {
        let who = format!("mirror of `{}` (module `{}`)", m.register, m.module);
        let Some(def) = registers(m.register) else {
            errors.push(format!("{who}: the register is not registered"));
            continue;
        };
        if m.groups.is_empty() {
            errors.push(format!("{who}: no group of accounts"));
        }
        let key = m.key();
        for g in &m.groups {
            if g.key_dims() != key {
                errors.push(format!(
                    "{who}: every group has the same key dimensions {key:?}, not {:?}",
                    g.key_dims()
                ));
            }
            for (d, _) in g.when.iter() {
                if def.dim_index(d).is_err() {
                    errors.push(format!("{who}: unknown dimension `{d}` of a selector"));
                }
            }
            for (d, _) in &g.dims {
                if def.dim_index(d).is_err() {
                    errors.push(format!("{who}: unknown dimension `{d}`"));
                }
            }
            if g.sign != 1 && g.sign != -1 {
                errors.push(format!("{who}: the sign of a group is +1 or −1"));
            }
            // The key matches the chart: every leaf account of the group carries the subconto kinds
            // of the key (otherwise the comparison would silently be coarser).
            if let Some(chart) = chart {
                for a in &g.accounts {
                    if chart.get(a).is_none() {
                        errors.push(format!("{who}: account {a} is not in the standard chart"));
                        continue;
                    }
                    for leaf in chart.leaves(a) {
                        for kind in g.key_kinds() {
                            if leaf.subconto_index(kind).is_none() {
                                errors.push(format!(
                                    "{who}: account {} has no subconto `{kind}` of the key",
                                    leaf.code
                                ));
                            }
                        }
                    }
                }
            }
        }
        for r in &m.resources {
            match def.resource_index(r.resource) {
                Err(_) => errors.push(format!("{who}: unknown resource `{}`", r.resource)),
                Ok(ri) => {
                    let kind = def.resources[ri].kind;
                    let fits = match r.measure {
                        Measure::Qty => kind == ResourceKind::Qty,
                        Measure::Amount | Measure::Currency => kind == ResourceKind::Amount,
                    };
                    if !fits {
                        errors.push(format!(
                            "{who}: resource `{}` has another kind than its measure",
                            r.resource
                        ));
                    }
                }
            }
            if let Some(rule) = r.rule
                && !rule_registered(rule.code)
            {
                errors.push(format!(
                    "{who}: the rule `{}` of resource `{}` is not registered",
                    rule.code, r.resource
                ));
            }
        }
        if let Some(f) = m.filter
            && def.dim_index(f.dim).is_err()
        {
            errors.push(format!(
                "{who}: unknown dimension `{}` of the filter",
                f.dim
            ));
        }
        for d in m.policy.suggest {
            if !document_exists(d) {
                errors.push(format!("{who}: suggested document `{d}` is not registered"));
            }
        }
        if matches!(m.policy.money_doc, Allow::DebitOnly | Allow::CreditOnly) {
            errors.push(format!(
                "{who}: «Інша операція» is checked before its direction is known: Any or None"
            ));
        }
        // No two mirrors keep the same account unless the later one refines the earlier. A mirror
        // of one source may share its accounts (the source partitions the entries and the mirror
        // has no typed side).
        for earlier in &mirrors[..i] {
            if m.refines.contains(&earlier.register)
                || earlier.register == m.register
                || !m.has_typed_side()
                || !earlier.has_typed_side()
            {
                continue;
            }
            let overlap: BTreeSet<String> = m
                .groups
                .iter()
                .flat_map(|g| g.accounts.iter())
                .filter(|a| {
                    earlier
                        .groups
                        .iter()
                        .flat_map(|g| g.accounts.iter())
                        .any(|b| {
                            let under = |x: &str, y: &str| match chart {
                                Some(c) if c.get(x).is_some() => c.is_under(x, y),
                                _ => x.starts_with(y),
                            };
                            under(a, b) || under(b, a)
                        })
                })
                .map(|a| (*a).to_string())
                .collect();
            if !overlap.is_empty() {
                errors.push(format!(
                    "{who}: accounts {overlap:?} are kept by the mirror of `{}`; a mirror that overlaps names it in `refines`",
                    earlier.register
                ));
            }
        }
        if m.register == ANY_ACCOUNT {
            errors.push(format!("{who}: invalid register code"));
        }
        // A guarded account is kept by no mirror (else its typed side would be ambiguous).
        if !m.guards.is_empty() && !m.has_typed_side() {
            errors.push(format!(
                "{who}: a mirror of one source has no typed side and guards no account"
            ));
        }
        for g in m.guards {
            if let Some(chart) = chart
                && chart.get(g).is_none()
            {
                errors.push(format!(
                    "{who}: guarded account {g} is not in the standard chart"
                ));
            }
            for other in mirrors.iter().filter(|o| o.has_typed_side()) {
                if other
                    .groups
                    .iter()
                    .flat_map(|gr| gr.accounts.iter())
                    .any(|a| g.starts_with(a) || a.starts_with(g))
                {
                    errors.push(format!(
                        "{who}: guarded account {g} is kept by the mirror of `{}`",
                        other.register
                    ));
                }
            }
        }
    }
    errors
}

#[cfg(test)]
mod side_cur_tests {
    use kernel::{CurAmount, Currency};

    use super::*;

    /// A side gives its amount in a currency together with the currency, or says that it gives
    /// none, or that it is a pure hryvnia difference: it is never a zero without a currency.
    #[test]
    fn the_amount_in_a_currency_of_a_side() {
        let usd = |n: i64| CurAmount::new(Amount::from_int(n), Currency::USD);
        assert_eq!(SideCur::of(Some(usd(-5))), SideCur::Given(usd(-5)));
        assert_eq!(SideCur::of(None), SideCur::Unknown);
        assert_eq!(SideCur::Given(usd(-5)).moved(), Amount::from_int(5));
        assert_eq!(SideCur::Unknown.moved(), Amount::ZERO);
        assert_eq!(SideCur::Difference.moved(), Amount::ZERO);
        assert!(SideCur::Given(usd(1)).has_amount());
        assert!(!SideCur::Given(usd(0)).has_amount());
        assert!(!SideCur::Difference.has_amount());
        assert!(!SideCur::Unknown.has_amount());
    }
}
