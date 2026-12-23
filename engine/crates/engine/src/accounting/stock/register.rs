//! `stock`: goods in warehouses at cost, with quantity and amount per warehouse, item and batch.
//! The balance of quantity is controlled unless the accounting policy allows negative stock.
//!
//! [`mirror`] declares its mirror on the ledger: the stock accounts at cost of the chart
//! ([`is_stock_account`]), per warehouse and item, in amount and quantity. From it follow the rules
//! `engine.stock_matches_ledger` and `engine.stock_qty_matches_ledger`, the month-end rule and the
//! register side of a typed entry (`register_side`). Only documents compute the cost of an issue
//! (НП(С)БО 9 п. 16), so a typed side may only receive ([`StockSide`]).

use chrono::NaiveDate;
use kernel::{Amount, Id, Qty};

use crate::accounting::invariants::{LEDGER_NORM, LEDGER_REDACTION, SINCE};
use crate::accounts::Chart;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::kinds::{Item, Warehouse};
use crate::platform::integrity::mirror::From;
use crate::platform::integrity::{
    Allow, Basis, Cost, EntryPolicy, Gate, Level, Measure, Mirror, MirrorGroup, MirrorRule,
    Outcome, Place, ResourceRule, RuleDecl, RuleMeta, Side, SideInput, SideProblem, SideRules,
};
use crate::platform::ledger::accounts::Account;
use crate::platform::ledger::registers::{DimDef, RegMovement, RegisterDef};
use crate::typed::{AnyDocRef, DimValue, Kind, Ref, RegisterRecord};

/// Code of the register of goods at cost.
pub const STOCK: &str = StockRecord::CODE;

/// A batch in the `batch` dimension of `stock`: the receipt document, of any type (the FIFO layer,
/// НП(С)БО 9 п. 16).
///
/// It lives here, not in `engine::typed`, as long as the platform has no dimension that takes any
/// document.
impl DimValue for AnyDocRef {
    fn dim_def(name: &str, label: &str) -> DimDef {
        DimDef::new(name, label, Some("document"))
    }
    fn dim_text(&self) -> String {
        self.0.to_string()
    }
    fn from_dim(key: &str, text: Option<&str>) -> Result<Option<Self>> {
        match text.filter(|t| !t.is_empty()) {
            None => Ok(None),
            Some(t) => Id::parse(t)
                .map(|id| Some(AnyDocRef(id)))
                .map_err(|e| Error::field(key, e.to_string())),
        }
    }
}

/// A record of the `stock` register: goods in warehouses at cost, with the quantity and the amount
/// per warehouse, item and batch. The balance of quantity is controlled unless the accounting
/// policy allows negative stock. The definition of the register is generated from it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "stock",
    label = "Товари на складах",
    balance,
    control_negative(
        &[StockRecord::F.warehouse.name(), StockRecord::F.item.name()],
        &[StockRecord::F.qty.name()]
    ),
    unless_policy("allowNegativeStock")
)]
pub struct StockRecord {
    #[dim(label = "Склад")]
    pub warehouse: Option<Ref<Warehouse>>,
    #[dim(label = "Номенклатура")]
    pub item: Option<Ref<Item>>,
    #[dim(label = "Партія")]
    pub batch: Option<AnyDocRef>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// The definition of the `stock` register (generated from [`StockRecord`]).
pub(crate) fn def() -> RegisterDef {
    StockRecord::register_def()
}

/// Whether an account is a stock account at cost kept in `stock`: a quantitative account of class 2
/// kept per item and warehouse, except 282 «Товари в торгівлі» (a shop at sale prices is kept in
/// `retail.stock`). So 201–205, 207–209, 22, 25, 26, 27, 281, 284 and the sub-accounts an
/// organization adds under them or under 28 (287…) qualify. 206 and 283 (subconto counterparty: the
/// goods are at the processor / the commission agent), 21 (item only), 23, 24, 285 (not
/// quantitative) and 286 (fixed assets) do not.
pub fn is_stock_account(chart: &Chart, code: &str) -> bool {
    chart.get(code).is_some_and(|a| {
        code.starts_with('2')
            && a.quantitative
            && !chart.is_under(code, crate::acc::GOODS_IN_RETAIL.code())
            && a.subconto_index("item").is_some()
            && a.subconto_index("warehouse").is_some()
    })
}

/// The leaf stock accounts of the chart ([`is_stock_account`]).
fn chart_stock_accounts(
    _ctx: &ReadCtx<'_>,
    chart: &Chart,
    _org: &Id,
    _date: NaiveDate,
) -> Result<Vec<Vec<String>>> {
    Ok(vec![
        chart
            .all()
            .filter(|a| chart.is_leaf(&a.code) && is_stock_account(chart, &a.code))
            .map(|a| a.code.clone())
            .collect(),
    ])
}

/// The rule of the amount: `engine.stock_matches_ledger`.
pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "engine.stock_matches_ledger",
    label: "Запаси за собівартістю відповідають проводкам",
    norm: LEDGER_NORM,
    meta,
};

/// The rule of the quantity, `engine.stock_qty_matches_ledger`: the same mirror in the natural
/// measure (МР № 2 п. 5.3: «у грошовому та натуральних вимірниках»). A sum-only entry (transport
/// costs of a received batch, НП(С)БО 9 п. 9) moves no quantity in either.
pub const QTY_RULE: RuleDecl = RuleDecl {
    code: "engine.stock_qty_matches_ledger",
    label: "Кількість запасів відповідає кількості в проводках",
    norm: "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2, п. 5.3 (облік у грошовому та натуральних вимірниках); Закон № 996-XIV ст. 9 ч. 3 абз. 2",
    meta: qty_meta,
};

/// A document type that moves the stock of the core is a legal operation for both rules of its
/// mirror: the amount at cost ([`AMOUNT_RULE`]) and the quantity ([`QTY_RULE`]) (МР № 2 п. 5.3: «у
/// грошовому та натуральних вимірниках»). One method on the handle of the type replaces the pair of
/// `legal_path` calls in every module: `m.document(StockTransfer).print(F).moves_stock()`.
pub trait MovesStock: Sized {
    /// `.legal_path(AMOUNT_RULE.code).legal_path(QTY_RULE.code)`, in that order.
    fn moves_stock(self) -> Self;
}

impl MovesStock for crate::platform::app::DocDecl<'_> {
    fn moves_stock(self) -> Self {
        self.legal_path(AMOUNT_RULE.code).legal_path(QTY_RULE.code)
    }
}

impl<K: crate::typed::TypedDocument> MovesStock for crate::platform::app::TypedDocDecl<'_, K> {
    fn moves_stock(self) -> Self {
        self.legal_path(AMOUNT_RULE.code).legal_path(QTY_RULE.code)
    }
}

/// The compared amount of `stock` (at cost).
pub const AMOUNT: ResourceRule =
    ResourceRule::new(StockRecord::F.amount.name(), Measure::Amount, AMOUNT_RULE);

/// The compared quantity of `stock`.
pub const QTY: ResourceRule = ResourceRule::new(StockRecord::F.qty.name(), Measure::Qty, QTY_RULE);

/// The mirror of `stock` on the ledger: the stock accounts of the chart (Дт − Кт), per warehouse
/// and item; a typed side writes its batch. «Введення залишків» and «Ручна операція» only receive
/// (a debit with a quantity in the opening balances), and «Інша операція» never moves stock
/// ([`StockSide`] gives the texts).
pub fn mirror() -> Mirror {
    Mirror::of(STOCK)
        .group(MirrorGroup::on(&[]))
        .dim(
            StockRecord::F.warehouse.name(),
            From::Subconto(Warehouse::CODE),
        )
        .dim(StockRecord::F.item.name(), From::Subconto(Item::CODE))
        .dim(StockRecord::F.batch.name(), From::Batch)
        .compare(AMOUNT)
        .compare(QTY)
        .extra_accounts(chart_stock_accounts)
        .entry_policy(EntryPolicy {
            opening: Allow::DebitOnly,
            manual: Allow::DebitOnly,
            money_doc: Allow::None,
            suggest: &[],
            hint: "",
        })
        .side_rules(&StockSide)
}

/// `engine.stock_matches_ledger`: the `stock` register (at cost) of a document equals its entries on
/// the stock accounts ([`is_stock_account`]), per warehouse and item (derived from [`mirror`]).
pub fn stock_matches_ledger() -> MirrorRule {
    mirror().rule_of(&AMOUNT)
}

/// `engine.stock_qty_matches_ledger` (derived from [`mirror`], see [`QTY_RULE`]).
pub fn stock_qty_matches_ledger() -> MirrorRule {
    mirror().rule_of(&QTY)
}

const STOCK_ISSUE_DOCS_TEXT: &str = "«Списання товарів», «Переміщення товарів», «Інвентаризація товарів», «Реалізація товарів і послуг»";

/// The side rules of `stock`: rejecting an issue typed by hand and handling the quantity of an
/// opening balance.
struct StockSide;

impl SideRules for StockSide {
    /// Why a typed stock side is not posted, as `(field, text)`; `None` if it is allowed (a debit,
    /// a receipt with a positive quantity).
    fn refusal(&self, input: &SideInput<'_>) -> Option<(String, String)> {
        let (place, fields, side, acc) = (input.place, input.fields, input.side, input.account);
        let code = side.account;
        let credit = side.net.is_negative();
        if place == Place::MoneyDoc {
            return Some((
                fields.account.to_string(),
                format!(
                    "рахунок запасів {code} «{}» в операції «Інше надходження» чи «Інше списання» не проводиться: оприбуткування оформлюється документом надходження, вибуття — документами {STOCK_ISSUE_DOCS_TEXT}",
                    acc.name
                ),
            ));
        }
        if place == Place::Opening && credit {
            return Some((
                "cr".to_string(),
                format!(
                    "кредитовий залишок рахунку запасів {code} неможливий: запаси — актив, вступний залишок фіксує фактичну наявність (Інструкція № 291, рах. 20, 28; НП(С)БО 9 п. 2)"
                ),
            ));
        }
        if place == Place::Manual && fields.label == "Кт" {
            return Some((
                fields.account.to_string(),
                format!(
                    "кредит рахунку {code} «{}» (вибуття запасів) у ручній операції не проводиться: списуйте запаси документами {STOCK_ISSUE_DOCS_TEXT} — вони беруть собівартість партій за методом облікової політики (НП(С)БО 9 п. 16)",
                    acc.name
                ),
            ));
        }
        if credit || side.qty.is_some_and(|q| q.is_negative()) {
            return Some((
                "amount".to_string(),
                format!(
                    "сторно надходження на рахунок {code} у ручній операції не проводиться: зменшення запасів оформлюється документами {STOCK_ISSUE_DOCS_TEXT} або сторно документа надходження"
                ),
            ));
        }
        None
    }

    /// An amount without quantity typed by hand that names no batch (the transport costs of a
    /// delivery) goes to the newest layer of the key. The movement names that batch (the provider
    /// of the costing protocol supplies it, [`super::CostingProvider::newest_batch`]), so the
    /// batches of the register stay the layers of the costing (`engine.batch_nonnegative`). Without
    /// a layer (or under the average method) the movement keeps the document as its batch.
    fn movement(
        &self,
        ctx: &ReadCtx<'_>,
        side: Side<'_>,
        _account: &Account,
        mut m: RegMovement,
    ) -> Result<RegMovement> {
        if side.qty.is_some_and(|q| !q.is_zero()) || !side.net.is_positive() {
            return Ok(m);
        }
        let dim = |m: &RegMovement, name: &str| {
            let text = m
                .dims
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str());
            crate::stored_id(text, &format!("вимір «{name}» руху регістра"))
        };
        let f = StockRecord::F;
        let (Some(batch), Some(wh), Some(item)) = (
            dim(&m, f.batch.name())?,
            dim(&m, f.warehouse.name())?,
            dim(&m, f.item.name())?,
        ) else {
            return Ok(m);
        };
        // A batch named in the row is a receipt document; the typed document itself is no layer.
        let Some(doc) = ctx.document_opt(&batch)? else {
            return Ok(m);
        };
        if doc.doc_type != "manual_operation" {
            return Ok(m);
        }
        // The shared code of the core: without the costing of a module no layer to name.
        let Some(provider) = ctx.app().service_if_any::<dyn super::CostingProvider>() else {
            return Ok(m);
        };
        let key = super::StockKey::new(crate::typed::Ref::new(wh), crate::typed::Ref::new(item));
        if let Some(newest) =
            provider.newest_batch(ctx, &doc.org, &key, doc.moment(), Some(&AnyDocRef(doc.id)))?
        {
            for (n, v) in m.dims.iter_mut() {
                if n == f.batch.name() {
                    *v = newest.clone();
                }
            }
        }
        Ok(m)
    }

    /// The opening balance of a stock account needs a quantity.
    fn problems(
        &self,
        _ctx: &ReadCtx<'_>,
        input: &SideInput<'_>,
        out: &mut Vec<SideProblem>,
    ) -> Result<()> {
        if input.place == Place::Opening && !input.side.qty.is_some_and(|q| q.is_positive()) {
            out.push(SideProblem::error(
                "qty",
                format!(
                    "для рахунку запасів {} вкажіть кількість: метод оцінки вибуття застосовується до одиниць запасів (Інструкція № 291 — аналітика за найменуваннями й місцями зберігання; НП(С)БО 9 п. 16)",
                    input.side.account
                ),
            ));
        }
        Ok(())
    }
}

/// The metadata of `engine.stock_matches_ledger`.
pub(crate) fn meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = LEDGER_REDACTION;
    m.norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", y, mo, d))
        .also(Basis::verified("Наказ Мінфіну № 356", "п. 7", 2023, 11, 6))
        .also(Basis::verified(
            "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
            "п. 5.3",
            2022,
            10,
            18,
        ))
        .also(Basis::verified("НП(С)БО 9 «Запаси»", "п. 7", 2023, 1, 1))
        .area("mirror")
        .level(Level::L2)
        .gate(Gate::Commit)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .registers(&["stock"])
        // [`is_stock_account`]: quantitative accounts of class 2 only
        .accounts(&["2"])
        // These are the documents of the core; modules declare their own with
        // `AppBuilder::legal_path`, because the core does not name the modules' codes.
        .legal_paths(&["opening_balance", "manual_operation"])
        .violation_test(
            "engine/crates/engine/tests/it/integrity_rules.rs::a_document_that_writes_a_register_without_its_entry_is_rolled_back",
        )
}

/// The metadata of `engine.stock_qty_matches_ledger`.
pub(crate) fn qty_meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = LEDGER_REDACTION;
    m.norm(Basis::verified(
        "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
        "п. 5.3",
        2022,
        10,
        18,
    ))
    .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", y, mo, d))
    .also(Basis::verified("НП(С)БО 9 «Запаси»", "п. 7, 9", 2023, 1, 1))
    .area("mirror")
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Bug)
    .since(SINCE)
    .cost(Cost::PerRecorder)
    .registers(&["stock"])
    .accounts(&["2"])
    .legal_paths(&["opening_balance", "manual_operation"])
    .violation_test(
        "engine/crates/engine/tests/it/integrity_core_rules.rs::a_quantity_of_the_register_other_than_of_the_entries_is_rolled_back",
    )
}
