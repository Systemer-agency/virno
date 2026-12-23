//! The core's `cash` register («Грошові кошти»): its definition and the declaration of its mirror
//! on the ledger ([`mirror`]): `cash` of kind `CASH` (30x, a cash desk) or `BANK` (31x, a bank
//! account), in the holder's currency. From the mirror follow the rules
//! `engine.cash_matches_ledger` («register = ledger», Закон № 996-XIV ст. 9 ч. 3 абз. 2) and
//! `engine.cash_currency_matches_ledger`, the register side of an entry that the accountant types
//! on a money account (with the currency checks of [`CashSide`]) and the month-end rule.

use crate::acc;
use kernel::{Amount, CurAmount, Currency, Id, Valued};

use super::HolderKind;
use crate::accounting::fx::{UAH, holder_currency};
use crate::accounting::invariants::{LEDGER_NORM, LEDGER_REDACTION, SINCE};
use crate::accounts::Account;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::kinds::{BankAccount, CashDesk};
use crate::platform::integrity::mirror::From;
use crate::platform::integrity::{
    Basis, Cost, Gate, Level, Measure, Mirror, MirrorRule, Outcome, ResourceRule, RuleDecl,
    RuleMeta, SideInput, SideRules,
};
use crate::platform::ledger::registers::{ANY_CATALOG, DimDef, RegMovement, RegisterDef, ResValue};
use crate::posting::PostingReads;
use crate::register_side::{Place, Side, SideProblem, error};
use crate::typed::{DimValue, Kind, Ref, RegisterRecord};

/// Code of the register.
pub const REGISTER: &str = CashRecord::CODE;

/// A money holder in the `account` dimension of `cash`: a bank account or a cash desk; the `kind`
/// dimension ([`HolderKind`]) says which.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct HolderRef(Id);

impl HolderRef {
    /// The holder with the id (of a bank account or a cash desk).
    pub fn new(id: Id) -> Self {
        HolderRef(id)
    }

    pub fn id(self) -> Id {
        self.0
    }
}

impl std::convert::From<Ref<BankAccount>> for HolderRef {
    fn from(r: Ref<BankAccount>) -> Self {
        HolderRef(r.id())
    }
}

impl std::convert::From<Ref<CashDesk>> for HolderRef {
    fn from(r: Ref<CashDesk>) -> Self {
        HolderRef(r.id())
    }
}

/// The dimension of a holder: a reference to an item of either catalog ([`ANY_CATALOG`]; the
/// row of `doc.movements.get` names the catalog of its item).
impl DimValue for HolderRef {
    fn dim_def(name: &str, label: &str) -> DimDef {
        DimDef::new(name, label, Some(ANY_CATALOG))
    }
    fn dim_text(&self) -> String {
        self.0.to_string()
    }
    fn from_dim(key: &str, text: Option<&str>) -> Result<Option<Self>> {
        Ok(<Ref<BankAccount> as DimValue>::from_dim(key, text)?.map(HolderRef::from))
    }
}

/// A record of the `cash` register: money in a bank account or a cash desk per holder and currency,
/// as the hryvnias and the amount in the holder's currency (the hryvnias themselves for a hryvnia
/// holder). The register definition is generated from it; the balance in the holder's currency is
/// controlled, with a bank account's overdraft as its floor ([`super::catalogs::overdraft_floor`]).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "cash",
    label = "Грошові кошти",
    balance,
    control_negative(
        &[CashRecord::F.kind.name(), CashRecord::F.account.name(), CashRecord::F.currency.name()],
        &[CashRecord::F.cur_amount.name()]
    )
)]
///
/// The fields are the core's to fill: a module builds a movement of money only with its nature,
/// through [`super::CashMove`] (`engine-seal`, `cash_record_forged.rs`), and reads
/// a record by its accessors.
pub struct CashRecord {
    #[dim(label = "Вид")]
    pub(crate) kind: HolderKind,
    #[dim(label = "Рахунок / каса")]
    pub(crate) account: Option<HolderRef>,
    #[dim(label = "Валюта")]
    pub(crate) currency: Currency,
    #[resource(label = "Сума, грн")]
    pub(crate) amount: Amount,
    #[resource(label = "Сума у валюті рахунку", currency_of = Self::F.currency)]
    pub(crate) cur_amount: CurAmount,
}

impl CashRecord {
    /// A cash desk or a bank account.
    pub fn kind(&self) -> HolderKind {
        self.kind
    }

    /// The holder (none for a balance entered without its subconto).
    pub fn account(&self) -> Option<HolderRef> {
        self.account
    }

    /// The hryvnias.
    pub fn amount(&self) -> Amount {
        self.amount
    }

    /// The amount in the currency of the holder.
    pub fn cur(&self) -> CurAmount {
        self.cur_amount
    }

    /// The amount in the holder's currency with its hryvnias (`None` for a hryvnia holder whose two
    /// amounts differ, which the register never keeps).
    pub fn valued(&self) -> Option<Valued> {
        Valued::new(self.cur(), self.amount)
    }
}

/// Cash desks in `cash` (`kind` = `CASH`).
pub const CASH_DESK_ACCOUNTS: &[&str] = &[crate::acc::CASH.code()];
/// Bank accounts in `cash` (`kind` = `BANK`).
pub const BANK_ACCOUNTS: &[&str] = &[crate::acc::BANK_ACCOUNTS.code()];

/// Exchange difference accounts (Інструкція № 291: 714 — дохід, 945 — втрати від операційної
/// курсової різниці; 744, 974 — від неопераційної).
const FX_DIFFERENCE_ACCOUNTS: &[&str] = &[
    crate::acc::OPERATING_EXCHANGE_GAINS.code(),
    crate::acc::OPERATING_EXCHANGE_LOSSES.code(),
    crate::acc::NON_OPERATING_EXCHANGE_GAINS.code(),
    crate::acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
];

/// The definition of the register (generated from [`CashRecord`]).
pub(crate) fn def() -> RegisterDef {
    CashRecord::register_def()
}

/// The rule of the amount: `engine.cash_matches_ledger`.
pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "engine.cash_matches_ledger",
    label: "Грошові кошти відповідають проводкам",
    norm: LEDGER_NORM,
    meta,
};

/// The rule of the currency amount: `engine.cash_currency_matches_ledger`.
pub const CURRENCY_RULE: RuleDecl = RuleDecl {
    code: "engine.cash_currency_matches_ledger",
    label: "Гроші у валюті відповідають валютній сумі проводок",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 1 (операції в іноземній валюті — також у валюті розрахунків по кожній валюті окремо); Інструкція № 291 рах. 30, 31",
    meta: currency_meta,
};

/// The mirror rules of `cash` under which a document that moves the register is a legal operation,
/// in this order: `m.document(X).legal_paths(RULES)` (the amount, the currency amount).
pub const RULES: &[&str] = &[
    AMOUNT_RULE.code,
    CURRENCY_RULE.code,
    super::nature::CASH_HAS_NATURE,
];

/// The compared amount of `cash` (in hryvnias).
pub const AMOUNT: ResourceRule =
    ResourceRule::new(CashRecord::F.amount.name(), Measure::Amount, AMOUNT_RULE);

/// The compared currency amount of `cash`, in the currency of its dimension `currency`.
pub const CURRENCY: ResourceRule = ResourceRule::new(
    CashRecord::F.cur_amount.name(),
    Measure::Currency,
    CURRENCY_RULE,
)
.currency_dim(CashRecord::F.currency.name(), crate::info::UAH);

/// The currency of the holder that a side names (a cash desk, a bank account), that is, the
/// `currency` dimension of `cash` ([`From::Derived`]); without a holder, the hryvnia.
fn holder_currency_dim(
    ctx: &ReadCtx<'_>,
    by_kind: &dyn Fn(&str) -> Option<String>,
) -> Result<Option<String>> {
    let holder = by_kind(CashDesk::CODE).or_else(|| by_kind(BankAccount::CODE));
    Ok(Some(
        match crate::stored_id(
            holder.as_deref(),
            "вимір «Каса / банківський рахунок» регістра",
        )? {
            Some(h) => holder_currency(ctx, &h)?.0,
            None => UAH.to_string(),
        },
    ))
}

/// The ledger mirror of `cash`: kind `CASH` on 30 (per cash desk), `BANK` on 31 (per bank account),
/// in the holder's currency; the amount ([`AMOUNT_RULE`]) and the currency amount with its currency
/// ([`CURRENCY_RULE`]) are compared. The holder catalogs are required (an application without them
/// has no money register side).
pub fn mirror() -> Mirror {
    let f = CashRecord::F;
    let currency = From::Derived(holder_currency_dim);
    Mirror::on(REGISTER, CASH_DESK_ACCOUNTS)
        .when(f.kind.name(), HolderKind::Cash.code())
        .dim(f.account.name(), From::Subconto(CashDesk::CODE))
        .dim(f.currency.name(), currency)
        .or_on(BANK_ACCOUNTS)
        .when(f.kind.name(), HolderKind::Bank.code())
        .dim(f.account.name(), From::Subconto(BankAccount::CODE))
        .dim(f.currency.name(), currency)
        .compare(AMOUNT)
        .compare(CURRENCY)
        .requires(&[BankAccount::CODE, CashDesk::CODE])
        .side_rules(&CashSide)
}

/// `engine.cash_matches_ledger`: the `cash` register of a document equals its entries on 30 (cash
/// desks) and 31 (bank accounts), per cash desk / bank account (derived from [`mirror`]).
pub fn cash_matches_ledger() -> MirrorRule {
    mirror().rule_of(&AMOUNT)
}

/// The side rules of `cash` (see [`problems`]); the movement's currency amount is in the holder's
/// currency.
struct CashSide;

impl SideRules for CashSide {
    fn problems(
        &self,
        ctx: &ReadCtx<'_>,
        input: &SideInput<'_>,
        out: &mut Vec<SideProblem>,
    ) -> Result<()> {
        let holder = [CashDesk::CODE, BankAccount::CODE]
            .into_iter()
            .find_map(|k| input.field_of(k))
            .ok_or_else(|| {
                Error::internal(format!(
                    "рахунок {} грошового регістру не має аналітики «Каси» чи «Банківські рахунки»",
                    input.account.code
                ))
            })?;
        problems(
            ctx,
            input.chart,
            input.place,
            input.side,
            input.account,
            holder,
            input.currency,
            input.other,
            out,
        )
    }

    /// A hryvnia holder keeps `curAmount` = amount, a currency one the currency amount of the
    /// side (by the currency of the holder, not by the flag of the account).
    fn movement(
        &self,
        _ctx: &ReadCtx<'_>,
        side: Side<'_>,
        _account: &Account,
        mut m: RegMovement,
    ) -> Result<RegMovement> {
        let f = CashRecord::F;
        let national = m
            .dims
            .iter()
            .any(|(d, v)| d == f.currency.name() && v == UAH);
        let amount = side.net.abs();
        let cur = if national {
            amount
        } else {
            // A side without a currency amount moves no currency (`SideCur::moved`).
            side.cur.moved()
        };
        for (name, value) in &mut m.values {
            if name == f.cur_amount.name() {
                *value = ResValue::Amount(cur);
            }
        }
        Ok(m)
    }
}

/// The rules of a money side ([`crate::register_side::side_problems`]): the holder's currency and
/// the account's currency agree, the row's currency is the holder's, and a currency account has a
/// currency amount except for an exchange difference (a warning). `(pos, key)` is the position and
/// field of the holder's subconto.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step; grouping them is a separate refactor"
)]
fn problems(
    ctx: &dyn PostingReads,
    chart: &crate::accounts::Chart,
    place: Place,
    side: Side<'_>,
    acc: &Account,
    (pos, key): (usize, String),
    currency: Option<Id>,
    other: Option<&str>,
    out: &mut Vec<SideProblem>,
) -> Result<()> {
    let code = side.account;
    let what = "аналітика «Каса / банківський рахунок» проводки";
    if let Some(holder) = crate::stored_id(side.subs[pos - 1].as_deref(), what)? {
        let (cur_code, name) = holder_currency(ctx, &holder)?;
        let foreign = cur_code != UAH;
        if acc.currency != foreign {
            out.push(error(
                &key,
                if foreign {
                    format!(
                        "«{name}» веде облік у валюті {cur_code}, а рахунок {code} — гривневий; оберіть валютний субрахунок"
                    )
                } else {
                    format!(
                        "«{name}» веде облік у гривні, а рахунок {code} — валютний; оберіть гривневий субрахунок"
                    )
                },
            ));
        } else if foreign
            && let Some(cur) = currency
            && let Some(item) = ctx.catalog_item_opt(&cur)?
            && item.code != cur_code
        {
            out.push(error(
                "currency",
                format!(
                    "валюта {} {} не збігається з валютою «{name}» ({cur_code})",
                    if place == Place::Opening {
                        "рядка"
                    } else {
                        "проводки"
                    },
                    item.code
                ),
            ));
        }
    }
    // A foreign currency money account moves in that currency and in hryvnia; a hryvnia-only amount
    // is an exchange difference (Закон № 996-XIV ст. 9 ч. 3: operations in a foreign currency are
    // also recorded in the currency of payment).
    let fx = other.is_some_and(|o| {
        FX_DIFFERENCE_ACCOUNTS
            .iter()
            .any(|a| chart.get(o).is_some() && chart.is_under(o, a))
    });
    if acc.currency && !side.cur.has_amount() && !fx {
        out.push(SideProblem::notice(
            "curAmount",
            format!(
                "рахунок {code} — валютний, а суму у валюті не вказано: без неї рядок змінює лише гривневу оцінку, як курсова різниця (кор. рахунок 714, 945, 744 або 974); перевірте суму у валюті (Закон № 996-XIV ст. 9 ч. 3)"
            ),
            |m| {
                crate::notice::Notice::new(
                    crate::accounting::invariants::notices::records::EngineRecordNotice::CurrencyAmountMissing,
                    m,
                )
            },
        ));
    }
    Ok(())
}

/// The metadata of `engine.cash_matches_ledger` (the chapter «Гроші»).
pub(crate) fn meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = LEDGER_REDACTION;
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        y,
        mo,
        d,
    ))
    .also(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 1",
        y,
        mo,
        d,
    ))
    .also(Basis::verified("Наказ Мінфіну № 356", "п. 7", 2023, 11, 6))
    .also(Basis::verified(
        "Інструкція № 291",
        "рах. 30, 31",
        2025,
        12,
        23,
    ))
    .also(Basis::verified("Закон № 996-XIV", "ст. 8 ч. 5", y, mo, d))
    .area("mirror")
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Bug)
    .since(SINCE)
    .cost(Cost::PerRecorder)
    .registers(&["cash"])
    .accounts(&[acc::CASH.code(), acc::BANK_ACCOUNTS.code()])
    // These are the core's documents; the modules declare theirs with `AppBuilder::legal_path`,
    // because the core does not spell out module codes.
    .legal_paths(&["opening_balance", "manual_operation"])
}

/// `engine.cash_currency_matches_ledger`: the currency amount and the currency in a document's
/// `cash` register equal the currency amount of its entries on 302 / 312 / 314 / 316 in that
/// currency, per cash desk / bank account and currency. On a hryvnia holder (301, 311, 313, 315)
/// the register keeps `curAmount` = amount, so it equals the amount of the entries (Закон № 996-XIV
/// ст. 9 ч. 3 абз. 1: операції в іноземній валюті відображаються також у валюті розрахунків та
/// платежів по кожній іноземній валюті окремо). A revaluation of a currency holder (an entry
/// without a currency amount) moves 0 of the currency in both.
pub fn cash_currency_matches_ledger() -> MirrorRule {
    mirror().rule_of(&CURRENCY)
}

/// The metadata of `engine.cash_currency_matches_ledger`.
pub(crate) fn currency_meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = LEDGER_REDACTION;
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 1",
        y,
        mo,
        d,
    ))
    .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", y, mo, d))
    .also(Basis::verified(
        "Інструкція № 291",
        "рах. 30, 31",
        2025,
        12,
        23,
    ))
    .area("mirror")
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Bug)
    .since(SINCE)
    .cost(Cost::PerRecorder)
    .registers(&["cash"])
    .accounts(&[acc::CASH.code(), acc::BANK_ACCOUNTS.code()])
    .legal_paths(&["opening_balance", "manual_operation"])
    .violation_test(
        "engine/crates/engine/tests/it/integrity_core_rules.rs::a_currency_amount_of_the_cash_register_other_than_of_the_entries_is_rolled_back",
    )
}
