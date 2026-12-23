//! Register `retail.stock` «Товари в магазинах (у цінах продажу)», a balance register: goods of a
//! store at sale prices by `warehouse` and `item` (empty for a store without item accounting, НТТ);
//! resources `qty` and `sale` (sale value with VAT). Every document of the module and the purchase
//! hook of mod-trade write it.
//!
//! Its mirror on the ledger ([`mirror`]) is declared as 282 «Товари в торгівлі» per store and item,
//! comparing the sale value. From it follow the rule `retail.stock_matches_ledger` for every
//! document, the month-end rule `engine.register_matches_ledger_month_end` and the side rules of a
//! typed entry: only the retail documents move 282 and 285 «Торгова націнка» (the module keeps 285
//! outside the register, [`Mirror::guards`]), so «Введення залишків», «Ручна операція» and «Інша
//! операція» reject 282 and the opening balance of 285, and warn about 285 in a manual operation
//! ([`RetailSide`]).

use engine::invariants::mirror::From;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::{Kind, Ref, RegisterRecord};
use engine::{
    Allow, Basis, Cost, EntryPolicy, Gate, Level, Measure, Mirror, Outcome, Place, RuleDecl,
    RuleMeta, SideInput, SideProblem, SideRules,
};

/// Code of the register of goods at sale prices.
pub const RETAIL_STOCK: &str = RetailStockRecord::CODE;

/// 282 «Товари в торгівлі»: goods of a store at sale prices (Інструкція № 291, субрах. 282).
const GOODS: &str = engine::stock::RETAIL_GOODS;
/// 285 «Торгова націнка» (Інструкція № 291, субрах. 285).
const MARKUP: &str = engine::stock::MARKUP;

/// A record of `retail.stock`: goods of a store at sale prices, as the quantity and the sale value
/// (with VAT) per store warehouse and item (no item for a store without item accounting, НТТ). The
/// balance is controlled unless the accounting policy allows negative stock. The definition of the
/// register is generated from it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "retail.stock",
    label = "Товари в магазинах (у цінах продажу)",
    balance,
    control_negative(
        &[RetailStockRecord::F.warehouse.name(), RetailStockRecord::F.item.name()],
        &[RetailStockRecord::F.qty.name(), RetailStockRecord::F.sale.name()]
    ),
    unless_policy("allowNegativeStock")
)]
pub struct RetailStockRecord {
    #[dim(label = "Склад магазину")]
    pub warehouse: Option<Ref<Warehouse>>,
    #[dim(label = "Номенклатура")]
    pub item: Option<Ref<Item>>,
    #[resource(label = "Кількість")]
    pub qty: Qty,
    #[resource(label = "Продажна вартість")]
    pub sale: Amount,
}

/// The definition of the register (generated from [`RetailStockRecord`]).
pub fn def() -> RegisterDef {
    RetailStockRecord::register_def()
}

/// `retail.stock_matches_ledger`: the sale value that a document moves in `retail.stock` equals its
/// entries on 282 «Товари в торгівлі» (goods of a store at sale prices, Інструкція № 291; П(С)БО 9
/// п. 21 (unverified)), per store and item. An L2 mirror that blocks a new disagreement before the
/// commit (`Cm·Bug`).
pub const SALE_RULE: RuleDecl = RuleDecl {
    code: "retail.stock_matches_ledger",
    label: "Товари в магазинах (у цінах продажу) відповідають рахунку 282",
    norm: "Закон № 996-XIV ст. 9 ч. 3–4; Інструкція № 291 (рахунок 282 у цінах продажу); НП(С)БО 9 п. 22 (оцінка за цінами продажу)",
    meta: retail_stock_meta,
};

/// The documents of the module that move 282 and 285 (the texts of a refusal name them).
const RETAIL_DOCS: &[&str] = {
    use crate::documents::codes::*;
    &[
        RETAIL_TRANSFER_IN,
        RETAIL_PRICE_SETTING,
        RETAIL_SALES_REPORT,
        RETAIL_WRITEOFF,
        RETAIL_INVENTORY,
        RETAIL_OPENING,
    ]
};

/// The mirror of `retail.stock` on the ledger: 282 (Дт − Кт) per store and item, where the sale
/// value is compared and the quantity is written; the documents keep 285 outside the register. No
/// typed side moves 282, wherever it is entered ([`RetailSide`] gives the texts).
pub fn mirror() -> Mirror {
    let f = RetailStockRecord::F;
    Mirror::on(RETAIL_STOCK, &[GOODS])
        .dim(f.warehouse.name(), From::Subconto(Warehouse::CODE))
        .dim(f.item.name(), From::Subconto(Item::CODE))
        .res(f.sale.name(), Measure::Amount, SALE_RULE)
        .res_value(f.qty.name(), Measure::Qty)
        .guards(&[MARKUP])
        .entry_policy(EntryPolicy {
            opening: Allow::None,
            manual: Allow::None,
            money_doc: Allow::None,
            suggest: RETAIL_DOCS,
            hint: "",
        })
        .side_rules(&RetailSide)
}

/// The metadata of `retail.stock_matches_ledger` (its operations are the documents of «Роздріб у
/// цінах продажу»).
fn retail_stock_meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Закон № 996-XIV",
        "ст. 9 ч. 3 абз. 2",
        2026,
        4,
        1,
    ))
    .also(Basis::verified(
        "Інструкція № 291",
        "субрах. 282, 285",
        2025,
        12,
        23,
    ))
    .also(Basis::verified("НП(С)БО 9 «Запаси»", "п. 22", 2023, 1, 1))
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Bug)
    .since("0.5.0")
    .cost(Cost::PerRecorder)
    .legal_paths({
        use crate::documents::codes::*;
        &[
            RETAIL_OPENING,
            RETAIL_TRANSFER_IN,
            RETAIL_TRANSFER_OUT,
            RETAIL_SALES_REPORT,
            RETAIL_PRICE_SETTING,
            RETAIL_WRITEOFF,
            RETAIL_INVENTORY,
            RETAIL_SURPLUS,
        ]
    })
}

const RETAIL_DOCS_TEXT: &str = "«Передача товарів у магазин», «Встановлення роздрібних цін», «Звіт про роздрібні продажі (Z-звіт)», «Списання товарів у роздробі», «Інвентаризація товарів у магазині», «Введення залишків роздробу»";

/// The side rules of `retail.stock`: a typed side on 282 is rejected everywhere, and one on 285
/// only in the opening balances (a manual operation gets a warning: Інструкція № 291, субрах. 285:
/// «…або способом сторно»).
struct RetailSide;

impl RetailSide {
    fn is_markup(input: &SideInput<'_>) -> bool {
        input.chart.is_under(input.side.account, MARKUP)
    }
}

impl SideRules for RetailSide {
    fn refusal(&self, input: &SideInput<'_>) -> Option<(String, String)> {
        let (code, acc, field) = (
            input.side.account,
            input.account,
            input.fields.account.to_string(),
        );
        if Self::is_markup(input) {
            return (input.place == Place::Opening).then(|| {
                (
                    field,
                    format!(
                        "залишок рахунку {code} «{}» вводиться документом «Введення залишків роздробу» разом із товарами в магазинах (282): середній відсоток націнки рахується із залишку 285 (НП(С)БО 9 п. 22)",
                        acc.name
                    ),
                )
            });
        }
        Some((
            field,
            match input.place {
                Place::Opening => format!(
                    "залишок рахунку {code} «{}» вводиться документом «Введення залишків роздробу»: товари в магазині обліковуються за продажними цінами в регістрі роздробу",
                    acc.name
                ),
                Place::Manual => format!(
                    "рахунок {code} «{}» у ручній операції не проводиться: роздрібний облік за продажними цінами ведуть документи {RETAIL_DOCS_TEXT}",
                    acc.name
                ),
                Place::MoneyDoc => format!(
                    "рахунок {code} «{}» в операції «Інше надходження» чи «Інше списання» не проводиться: роздрібний облік за продажними цінами ведуть документи {RETAIL_DOCS_TEXT}",
                    acc.name
                ),
            },
        ))
    }

    /// Warns when 285 is typed in a manual operation (or as the corresponding account of «Інша
    /// операція»), because the register does not keep the markup.
    fn problems(
        &self,
        _ctx: &ReadCtx<'_>,
        input: &SideInput<'_>,
        out: &mut Vec<SideProblem>,
    ) -> Result<()> {
        if Self::is_markup(input) && input.place != Place::Opening {
            out.push(SideProblem::notice(
                input.fields.account,
                format!(
                    "рахунок {} «{}»: торгову націнку списують документи роздробу; ручне коригування (Інструкція № 291, субрах. 285: «…або способом сторно») перевірте за звітом про торгову націнку — регістр роздробу націнку не веде",
                    input.side.account, input.account.name
                ),
                |m| {
                    engine::notice::Notice::new(
                        crate::rules::notices::RetailNotice::Markup285Manual,
                        m,
                    )
                },
            ));
        }
        Ok(())
    }
}

/// Movement of `retail.stock` (`sign` +1 receipt, −1 expense; amounts are made positive).
pub fn stock_movement(
    warehouse: Ref<Warehouse>,
    item: Option<Ref<Item>>,
    sign: i8,
    qty: Qty,
    sale: Amount,
) -> RegMovement {
    // A negative value flips the direction: the register keeps positive resources.
    let (sign, qty, sale) = if sale.is_negative() || (sale.is_zero() && qty.is_negative()) {
        (-sign, -qty, -sale)
    } else {
        (sign, qty, sale)
    };
    RetailStockRecord {
        warehouse: Some(warehouse),
        item,
        qty,
        sale,
    }
    .movement(sign)
}

/// The attribute of a movement of a Z-report that revalues goods a customer returned after a
/// price change (a receipt / other disposal of «Розрахунок середнього відсотка», not Т_real).
const REVALUATION: &str = "revaluation";
/// The label of [`REVALUATION`] in the error for a damaged mark.
const REVALUATION_LABEL: &str = "Переоцінка повернених товарів";

/// The movement marked as a revaluation of returned goods ([`is_revaluation`]).
pub fn revaluation(mv: RegMovement) -> RegMovement {
    let mut attrs = serde_json::Map::new();
    attrs.insert(REVALUATION.to_string(), Value::Bool(true));
    mv.attrs(Value::Object(attrs))
}

/// Whether the attributes of a stored movement mark a revaluation of returned goods (blank means
/// no; a value that is not a mark gives the error of the mark).
pub fn is_revaluation(attrs: Option<&Value>) -> Result<bool> {
    Ok(engine::fields::value::boolean(
        REVALUATION,
        REVALUATION_LABEL,
        attrs.and_then(|a| a.get(REVALUATION)),
    )? == Some(true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }
    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }

    #[test]
    fn stock_movements_keep_positive_resources() {
        let wh = Ref::new(Id::new());
        let m = stock_movement(wh, None, 1, Qty::ZERO, a("-600"));
        assert_eq!(m.sign, -1);
        let m = stock_movement(wh, None, -1, q("2"), a("216"));
        assert_eq!(m.sign, -1);
    }
}
