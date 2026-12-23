//! Register `template.balance` «Цінності на відповідальному зберіганні», a balance register: the
//! values each owner (`counterparty`, поклажодавець) keeps with the organization, by item (`item`),
//! in quantity and at the price of the acts. One file holds everything about the register: its code
//! and definition, the movement it is written with, the declaration of its ledger mirror and the
//! rules derived from it.
//!
//! **The mirror** ([`mirror`]): the register follows the off-balance sub-account 023 of the chart
//! (Інструкція № 291, рах. 02, субрах. 023), whose subconto are `item` and `counterparty`. So the
//! register key comes from the subconto of the entry (`From::Subconto`, matched by kind, never by
//! position), and both the amount and the quantity are compared. All of this derives from this one
//! declaration: the document rules `template.balance_matches_ledger` and
//! `template.balance_qty_matches_ledger` (L2, before the commit) and the core's month-end rule
//! `engine.register_matches_ledger_month_end` (Закон № 996-XIV ст. 9 ч. 3 абз. 2: the analytical
//! data are identical to the synthetic accounts on the last day of every month). The same
//! declaration sets which side «Введення залишків» may use: a custodian that starts its accounting
//! in the program enters the values it already holds as a debit of 023 with the item, the owner and
//! the quantity, and the opening moves the register. A manual operation and the «Інша операція» of
//! a money document cannot post to 023, which is reserved for the module's operations
//! ([`EntryPolicy`]).
//!
//! **Negative balance control**: the owner gets back no more than they left
//! ([`RegisterDef::control_negative`] on the quantity by owner and item, 1003 at stage 7).

use engine::core_docs::OpeningBalance;
use engine::invariants::mirror::From;
use engine::kinds::{Counterparty, Item};
use engine::prelude::*;
use engine::typed::{Kind, Ref, RegisterRecord};
use engine::{
    Allow, Basis, Cost, EntryPolicy, Gate, Level, Measure, Mirror, Outcome, RuleDecl, RuleMeta,
};

use crate::documents::template_operation::TemplateOperation;
use crate::model::accounts::CUSTODY;

/// A record of `template.balance`: the owner and the item (the dimensions, in this order), the
/// quantity and the amount (the resources). The register definition is generated from this
/// structure ([`def`]); a movement is the record with its sign ([`movement`]).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "template.balance",
    label = "Цінності на відповідальному зберіганні",
    balance,
    // ЦКУ ст. 949 ч. 1: the custodian returns the thing it was given — never more
    control_negative(
        &[
            TemplateBalanceRecord::F.counterparty.name(),
            TemplateBalanceRecord::F.item.name(),
        ],
        &[TemplateBalanceRecord::F.qty.name()]
    )
)]
pub struct TemplateBalanceRecord {
    #[dim(label = "Поклажодавець")]
    pub counterparty: Option<Ref<Counterparty>>,
    #[dim(label = "Цінність")]
    pub item: Option<Ref<Item>>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// Code of the register.
pub const TEMPLATE_BALANCE: &str = TemplateBalanceRecord::CODE;

/// The identifiers of the dimensions and the resources (`F.qty.name()` wherever a name is
/// needed: the mirror, a query, a rule).
pub const F: TemplateBalanceRecordFields = TemplateBalanceRecord::F;

/// The definition of the register (generated from [`TemplateBalanceRecord`]).
pub fn def() -> RegisterDef {
    TemplateBalanceRecord::register_def()
}

/// A register movement: `sign` is +1 for accepted values and −1 for returned ones.
pub fn movement(
    sign: i8,
    counterparty: Ref<Counterparty>,
    item: Ref<Item>,
    qty: Qty,
    amount: Amount,
) -> RegMovement {
    TemplateBalanceRecord {
        counterparty: Some(counterparty),
        item: Some(item),
        qty,
        amount,
    }
    .movement(sign)
}

pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "template.balance_matches_ledger",
    label: "Цінності на відповідальному зберіганні відповідають субрахунку 023 (сума)",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 02, субрах. 023",
    meta: amount_meta,
};

pub const QTY_RULE: RuleDecl = RuleDecl {
    code: "template.balance_qty_matches_ledger",
    label: "Цінності на відповідальному зберіганні відповідають субрахунку 023 (кількість)",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2; Інструкція № 291 рах. 02, субрах. 023 (облік у кількісно-вартісних показниках)",
    meta: qty_meta,
};

/// The declaration of the ledger mirror (see the module documentation).
pub fn mirror() -> Mirror {
    Mirror::on(TEMPLATE_BALANCE, &[CUSTODY.code()])
        // Register = Дт − Кт of 023 (the default sign +1); the key from the subconto by kind.
        .dim(F.counterparty.name(), From::Subconto(Counterparty::CODE))
        .dim(F.item.name(), From::Subconto(Item::CODE))
        .res(F.amount.name(), Measure::Amount, AMOUNT_RULE)
        .res(F.qty.name(), Measure::Qty, QTY_RULE)
        .entry_policy(EntryPolicy {
            opening: Allow::DebitOnly,
            manual: Allow::None,
            money_doc: Allow::None,
            suggest: &[TemplateOperation::CODE],
            hint: "— прийняття цінностей на зберігання і їх повернення поклажодавцю оформлюйте актом приймання-передачі",
        })
}

/// What both rules share: the norms, the gate, the documents of the legal operations, the
/// cases.
fn common(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    // The text of the Instruction was compared with a copy, not with zakon.rada.gov.ua: not
    // verified (the catalogue shows «(перевірити)»).
    .also(Basis::new("Інструкція № 291", "рах. 02, субрах. 023"))
    .level(Level::L2)
    .gate(Gate::Commit)
    // A new rule starts as `Outcome::Warn` (findings only) and gets its target outcome once its
    // findings on every accounting scenario are triaged: this one has 0 findings.
    .outcome(Outcome::Bug)
    .since("0.5.0")
    .cost(Cost::PerRecorder)
    // The operations that legally post 023: the document of the module and the opening balances of
    // the core (its side is allowed by the entry policy).
    .legal_paths(&[TemplateOperation::CODE, OpeningBalance::CODE])
}

fn amount_meta(m: RuleMeta) -> RuleMeta {
    common(m).violation_test(
        "modules/template/backend/tests/it/rules.rs::an_entry_on_023_without_its_movement_is_rolled_back",
    )
}

fn qty_meta(m: RuleMeta) -> RuleMeta {
    common(m).violation_test(
        "modules/template/backend/tests/it/rules.rs::a_movement_of_another_quantity_is_rolled_back",
    )
}
