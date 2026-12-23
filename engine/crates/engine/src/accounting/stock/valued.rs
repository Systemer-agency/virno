//! Valued registers: registers of our inventories at cost, wherever they are: at a warehouse
//! (`stock`), at a commission agent or a processor (`consignment.stock_at_agents` of the commission
//! trade module) or at any place a module declares. The provider of the costing protocol (port
//! [`super::CostingProvider`], today the FIFO / average of `mod-inventory`) values the issues of
//! every valued register by the method of the accounting policy (НП(С)БО 9 п. 16), so a module
//! never copies FIFO.
//!
//! ```ignore
//! app.valued_register(ValuedRegister { register: "stock_at_agents",
//!     location: &["counterparty", "contract", "kind"], item: "item", batch: "batch",
//!     qty: "qty", amount: "amount" });
//! ```
//!
//! * The dimensions of a valued register are its location, its item and its batch, in this order
//!   (the key that a costing request marks dirty is `[location…, item, —]`,
//!   `platform::document::Loc::key_dims`); the resources are the quantity and the amount.
//! * A location dimension fills the subconto of the same kind on the accounts of the register
//!   (`warehouse` of 281, `counterparty` and `contract` of 283), and the entries the provider
//!   writes carry them ([`ValuedLayout::subs`]).
//! * The core declares `stock`. A module that declares its own valued register requires a provider,
//!   and `build` fails without one ([`build_errors`]).
//! * The automatic rules of a valued register are derived from its mirror (amount and quantity, the
//!   month end) and from this declaration: «quantity 0 ⇒ amount 0» ([`ValuedRegister::zero_rule`],
//!   [`crate::invariants::ValuedZeroQtyZeroAmount`]). The balance of quantity is controlled
//!   (`RegisterDef::control_negative`), and the full recalculation of the provider reproduces what
//!   is written (`Recompute`, the verification of the provider).

use super::register::STOCK;
use crate::error::{Error, Result};
use crate::platform::app::{App, AppBuilder, CoreBuilder};
use crate::platform::document::Loc;
use crate::platform::integrity::RuleDecl;
use crate::platform::ledger::accounts::Account;
use crate::platform::ledger::calc::CostingRegisters;
use crate::platform::ledger::registers::{RegisterDef, ResourceKind};

/// The declaration of a valued register: the register, its location dimensions, the item, the
/// batch and the resources of quantity and amount.
#[derive(Clone, Copy)]
pub struct ValuedRegister {
    pub register: &'static str,
    /// The dimensions of the place the goods are kept in, in the order of the register.
    pub location: &'static [&'static str],
    pub item: &'static str,
    pub batch: &'static str,
    pub qty: &'static str,
    pub amount: &'static str,
    /// The register's rule «quantity 0 ⇒ amount 0» (code
    /// `<module>.<register>_zero_qty_zero_amount`, its metadata and cases): `valued_register`
    /// registers it ([`crate::invariants::ValuedZeroQtyZeroAmount`]); `None` for `stock`, whose
    /// rule `engine.stock_zero_qty_zero_amount` the core registers itself.
    pub zero_rule: Option<RuleDecl>,
}

/// The declaration of `stock`: warehouse × item × batch.
pub const STOCK_VALUED: ValuedRegister = ValuedRegister {
    register: STOCK,
    location: &["warehouse"],
    item: "item",
    batch: "batch",
    qty: "qty",
    amount: "amount",
    zero_rule: None,
};

impl std::fmt::Debug for ValuedRegister {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ValuedRegister")
            .field("register", &self.register)
            .field("location", &self.location)
            .finish_non_exhaustive()
    }
}

/// The extension point of the valued registers (`Many`): the core contributes `stock`, and a module
/// contributes its own register (`m.contribute::<ValuedRegisters>(v)` with the rule
/// `ValuedZeroQtyZeroAmount` next to it). Each register belongs to the module that contributes it.
pub struct ValuedRegisters;

// surface: the ValuedRegisters extension point (`Many`)
impl crate::platform::app::Point for ValuedRegisters {
    type Item = ValuedRegister;
    type Arity = crate::platform::app::Many;
    const NAME: &'static str = "valued_registers";
}

/// The valued registers of an application, in declaration order (`stock` first; without the core,
/// `stock` alone).
pub fn valued_registers(app: &App) -> Vec<&ValuedRegister> {
    let list = app.contributions::<ValuedRegisters>();
    if list.is_empty() {
        return vec![&STOCK_VALUED];
    }
    list.iter().map(|c| c.item()).collect()
}

/// The declaration of a valued register by its code (`stock` is always valued).
pub fn valued_register<'a>(app: &'a App, register: &str) -> Option<&'a ValuedRegister> {
    let list = app.contributions::<ValuedRegisters>();
    if register == STOCK && !list.iter().any(|c| c.item().register == STOCK) {
        return Some(&STOCK_VALUED);
    }
    list.iter()
        .map(|c| c.item())
        .find(|v| v.register == register)
}

/// Where the parts of a valued register are: the column numbers of `led_core_reg_movements` (`d1..d6`,
/// `r1..r4`, 1-based) and the names of the dimensions, taken from the register definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValuedLayout {
    pub register: &'static str,
    /// `(name, column)` of the location dimensions, in their order.
    pub location: Vec<(&'static str, usize)>,
    pub item: usize,
    pub item_name: &'static str,
    pub batch: usize,
    pub batch_name: &'static str,
    pub qty: usize,
    pub qty_name: &'static str,
    pub amount: usize,
    pub amount_name: &'static str,
}

impl ValuedLayout {
    /// The layout of a valued register of the application.
    pub fn of(app: &App, register: &str) -> Result<ValuedLayout> {
        let v = valued_register(app, register)
            .ok_or_else(|| Error::internal(format!("регістр «{register}» не є оцінюваним")))?;
        Self::of_def(v, app.register_def(v.register)?)
    }

    /// The layout of a declaration, built over the definition of its register.
    pub fn of_def(v: &ValuedRegister, def: &RegisterDef) -> Result<ValuedLayout> {
        let mut location = Vec::with_capacity(v.location.len());
        for d in v.location {
            location.push((*d, def.dim_index(d)? + 1));
        }
        Ok(ValuedLayout {
            register: v.register,
            location,
            item: def.dim_index(v.item)? + 1,
            item_name: v.item,
            batch: def.dim_index(v.batch)? + 1,
            batch_name: v.batch,
            qty: def.resource_index(v.qty)? + 1,
            qty_name: v.qty,
            amount: def.resource_index(v.amount)? + 1,
            amount_name: v.amount,
        })
    }

    /// The key from the dimensions `d1..dN` of a movement (or a dirty entry) of the register. An
    /// incomplete key (a blank dimension) is `None`; an item that is not an id means a damaged
    /// database and is an error naming the dimension ([`crate::stored_id`]), never «no key».
    pub fn key_of_dims(&self, dims: &[Option<String>]) -> Result<Option<super::StockKey>> {
        let mut values = Vec::with_capacity(self.location.len());
        for (_, col) in &self.location {
            let value = dims.get(col - 1).cloned().flatten();
            let Some(value) = value.filter(|v| !v.is_empty()) else {
                return Ok(None);
            };
            values.push(value);
        }
        let item = dims.get(self.item - 1).and_then(|d| d.as_deref());
        let Some(item) = crate::stored_id(item, "вимір «Номенклатура» регістра")?
        else {
            return Ok(None);
        };
        Ok(Some(super::StockKey::at(self.register, Loc(values), item)))
    }

    /// The subconto of an account of the register for a key, in the order of the account: the item,
    /// and every location dimension in the subconto of the same kind. Kinds that the key does not
    /// provide stay empty.
    pub fn subs(&self, account: Option<&Account>, key: &super::StockKey) -> [Option<String>; 3] {
        let mut out: [Option<String>; 3] = Default::default();
        if let Some(acc) = account {
            for (slot, kind) in out.iter_mut().zip(acc.subconto.iter()) {
                *slot = if kind == "item" {
                    Some(key.item.to_string())
                } else {
                    self.location
                        .iter()
                        .position(|(name, _)| name == kind)
                        .and_then(|i| key.location.values().get(i).cloned())
                };
            }
        }
        out
    }

    /// The named dimensions of a movement of the register at a key with a batch.
    pub fn dims(&self, key: &super::StockKey, batch: Option<&str>) -> Vec<(&'static str, String)> {
        let mut out: Vec<(&'static str, String)> = self
            .location
            .iter()
            .zip(key.location.values())
            .map(|((name, _), v)| (*name, v.clone()))
            .collect();
        out.push((self.item_name, key.item.to_string()));
        if let Some(b) = batch.filter(|b| !b.is_empty()) {
            out.push((self.batch_name, b.to_string()));
        }
        out
    }
}

/// Checks the valued registers once every module has registered (a step of `build`): the register
/// exists, its dimensions are the location, the item and the batch, in this order, and its
/// resources are a quantity and an amount. A register declared by a module (not the core's `stock`)
/// has a provider of the costing protocol.
pub(crate) fn build_errors(app: &mut AppBuilder, errors: &mut Vec<String>) {
    // The registers the provider of the valuation watches (`CostingRegisters`), in order.
    let registers: Vec<&'static str> = app
        .contributed::<ValuedRegisters>()
        .iter()
        .map(|c| c.item().register)
        .collect();
    // The movements of a valued register are keyed by the correction of the cost of an issue
    // ([`super::COVER_OF`]), because the queries of the costing filter the column `attr_key`, not
    // the JSON of the attributes (`store::cover_recorders`). A register keyed by another attribute
    // is a declaration error.
    for r in &registers {
        let Some(def) = app.registers.get_mut(*r) else {
            continue;
        };
        match def.keyed_attr.as_deref() {
            None => def.keyed_attr = Some(super::COVER_OF.to_string()),
            Some(a) if a == super::COVER_OF => {}
            Some(other) => errors.push(format!(
                "valued register `{r}`: its movements are keyed by `{other}`, a valued register keys them by `{}`",
                super::COVER_OF
            )),
        }
    }
    if !registers.is_empty() {
        app.slot_mut::<CostingRegisters>().0 = registers;
    }
    let list = app.contributed::<ValuedRegisters>();
    let provided = app.provides::<dyn super::CostingProvider>();
    let mut seen: Vec<(&str, crate::platform::manifest::ModuleId)> = Vec::new();
    // A register declared twice is a D02 error, and the first declaration stays.
    let mut twice: Vec<(crate::platform::manifest::ModuleId, String, String)> = Vec::new();
    for c in list {
        let (v, module) = (c.item(), c.module());
        if let Some((_, first)) = seen.iter().find(|(r, _)| *r == v.register) {
            twice.push((
                module,
                format!("valued_register:{}", v.register),
                format!(
                    "оцінюваний регістр «{}» оголошено двічі: модулями «{first}» і «{module}»",
                    v.register
                ),
            ));
            continue;
        }
        seen.push((v.register, module));
        let who = format!("valued register `{}` (module `{module}`)", v.register);
        let Some(def) = app.registers.get(v.register) else {
            errors.push(format!("{who}: the register is not registered"));
            continue;
        };
        let expected: Vec<&str> = v
            .location
            .iter()
            .copied()
            .chain([v.item, v.batch])
            .collect();
        let actual: Vec<&str> = def.dims.iter().map(|d| d.name.as_str()).collect();
        if actual != expected {
            errors.push(format!(
                "{who}: its dimensions must be the location, the item and the batch in this order ({}), the register has ({})",
                expected.join(", "),
                actual.join(", ")
            ));
        }
        for (res, kind) in [(v.qty, ResourceKind::Qty), (v.amount, ResourceKind::Amount)] {
            if !def
                .resources
                .iter()
                .any(|r| r.name == res && r.kind == kind)
            {
                errors.push(format!(
                    "{who}: resource `{res}` of kind {kind:?} is not a resource of the register"
                ));
            }
        }
        if v.register != STOCK && !provided {
            errors.push(format!(
                "{who}: no module provides the costing protocol (port CostingProvider) that values its issues"
            ));
        }
        // A module that contributes to the point itself (`m.contribute::<ValuedRegisters>`)
        // registers the rule of the declaration next to it
        // (`m.rule(ValuedZeroQtyZeroAmount { .. })`); without it the rule would be lost quietly.
        if let Some(decl) = v.zero_rule
            && !app.invariants.iter().any(|(r, _)| r.code() == decl.code)
        {
            errors.push(format!(
                "{who}: its rule `{}` «quantity 0 ⇒ amount 0» is not registered: register `ValuedZeroQtyZeroAmount` next to the contribution",
                decl.code
            ));
        }
    }
    for (module, subject, body) in twice {
        crate::platform::declare::push_as(
            app,
            crate::platform::declare::Check::D02,
            crate::platform::declare::Mode::Error,
            module.as_str(),
            subject,
            body,
        );
    }
}

/// Registers `stock` as the valued register of the core and the checks of `build` (the rules of
/// every valued register, [`super::rules`], come with the rules of the core).
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    // The contribution and the register's rule «quantity 0 ⇒ amount 0» stand next to each other, so
    // that the order of the rules stays the order of the registrations.
    app.contribute::<ValuedRegisters>(STOCK_VALUED);
    if let Some(decl) = STOCK_VALUED.zero_rule {
        app.rule(crate::accounting::invariants::ValuedZeroQtyZeroAmount {
            valued: STOCK_VALUED,
            decl,
        });
    }
    app.build_step(build_errors);
    // The month closing milestone that the costing provider's step completes.
    app.closing_milestone(super::costing::COSTING_CLOSED);
}

#[cfg(test)]
mod tests {

    use super::*;
    use crate::app::{Module, ModuleBuilder};

    const ZERO: RuleDecl = RuleDecl {
        code: "pt.goods_zero_qty_zero_amount",
        label: "Нульова кількість — нульова сума",
        norm: "тест",
        meta: |m| m,
    };

    /// A module with its own valued register, which it contributes to the extension point itself,
    /// with or without the rule of its declaration next to it.
    #[repr(transparent)]
    struct Goods(bool);

    impl Module for Goods {
        fn manifest(&self) -> crate::Manifest {
            crate::Manifest::new("pt", "pt")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut ModuleBuilder<'_>) {
            let mut def = super::super::register::def();
            def.code = "pt_goods".into();
            m.register(def);
            let v = ValuedRegister {
                register: "pt_goods",
                zero_rule: Some(ZERO),
                ..STOCK_VALUED
            };
            m.contribute::<ValuedRegisters>(v);
            if self.0 {
                m.rule(crate::accounting::invariants::ValuedZeroQtyZeroAmount {
                    valued: v,
                    decl: ZERO,
                });
            }
        }
    }

    fn errors(with_rule: bool) -> String {
        match AppBuilder::new()
            .platform(crate::EngineModule)
            .module(Goods(with_rule))
            .build()
        {
            Ok(_) => String::new(),
            Err(e) => e.to_string(),
        }
    }

    #[test]
    fn a_valued_register_with_a_zero_rule_has_the_rule_registered() {
        let text = "valued register `pt_goods` (module `pt`): its rule `pt.goods_zero_qty_zero_amount` «quantity 0 ⇒ amount 0» is not registered";
        let without = errors(false);
        assert!(without.contains(text), "{without}");
        let with = errors(true);
        assert!(!with.contains(text), "{with}");
    }
}
