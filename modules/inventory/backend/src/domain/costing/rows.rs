//! The calculator's derived rows in canonical form. What a costing request writes (the movements of
//! the valued registers, GL entries) is compared with what is stored, so only the requests whose
//! rows differ are rewritten. The row types, the subconto of an account of a key and the attributes
//! of a transfer receipt come from the core's valuation storage (`engine::stock`, its store), which
//! reads the stored rows into them.

use engine::prelude::*;
use engine::stock::ValuedLayout;
pub use engine::stock::{EntryRow, MovRow, lot_attrs, stock_subs};

use super::state::Portion;

/// Adjacent portions of the same batch merged into one.
pub(crate) fn merge_by_batch(portions: &[Portion]) -> Vec<Portion> {
    let mut out: Vec<Portion> = Vec::with_capacity(portions.len());
    for p in portions {
        match out.last_mut() {
            Some(last) if last.batch == p.batch => {
                last.qty += p.qty;
                last.amount += p.amount;
                last.writedown += p.writedown;
                last.since = last.since.min(p.since);
            }
            _ => out.push(p.clone()),
        }
    }
    out
}

/// The canonical form of a movement about to be written to a valued register. `def` is the
/// definition of the register: the dimensions are taken by position, the quantity and amount by the
/// layout.
pub(crate) fn canonical_movement(
    m: &RegMovement,
    default_moment: Moment,
    def: &RegisterDef,
    layout: &ValuedLayout,
) -> Result<MovRow> {
    let dims: Vec<Option<String>> = def
        .dims
        .iter()
        .map(|d| {
            m.dims
                .iter()
                .find(|(n, _)| *n == d.name)
                .map(|(_, v)| v.clone())
                .filter(|v| !v.is_empty())
        })
        .collect();
    let mut qty = Qty::ZERO;
    let mut amount = Amount::ZERO;
    for (name, v) in &m.values {
        match v {
            engine::ResValue::Qty(q) if name == layout.qty_name => qty = *q,
            engine::ResValue::Amount(a) if name == layout.amount_name => amount = *a,
            // A resource with another name or kind is not the valued quantity or amount.
            engine::ResValue::Qty(_) | engine::ResValue::Amount(_) | engine::ResValue::Int(_) => {}
        }
    }
    let (arrived, writedown) = lot_attrs(m.attrs.as_ref())?;
    Ok(MovRow {
        register: m.register.clone(),
        sign: i64::from(m.sign),
        dims,
        qty,
        amount,
        // saturate: a movement stored without its own moment sorts at the moment of its document
        moment: m.moment.unwrap_or(default_moment),
        arrived,
        writedown,
        cover_of: m
            .attrs
            .as_ref()
            .is_some_and(|a| a.get(engine::stock::COVER_OF).is_some()),
        chain: engine::stock::chain_attrs(m.attrs.as_ref()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use engine::accounts::AccountKind;
    use engine::stock::{STOCK_VALUED, ValuedRegister};
    use pretty_assertions::assert_eq;

    use crate::domain::costing::{STOCK, StockKey};

    fn account(subconto: &[&str]) -> Account {
        Account {
            code: "x".into(),
            name: "x".into(),
            kind: AccountKind::Active,
            parent_code: None,
            quantitative: true,
            currency: false,
            off_balance: false,
            subconto: subconto.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn stock_def() -> RegisterDef {
        <engine::stock::register::StockRecord as engine::typed::RegisterRecord>::register_def()
    }

    fn stock_layout() -> ValuedLayout {
        ValuedLayout::of_def(&STOCK_VALUED, &stock_def()).unwrap()
    }

    #[test]
    fn stock_subconto_follows_the_account_order() {
        let layout = stock_layout();
        let key = StockKey::new(
            engine::typed::Ref::new(Id::new()),
            engine::typed::Ref::new(Id::new()),
        );
        let (w, i) = (
            Some(key.warehouse().unwrap().unwrap().to_string()),
            Some(key.item.to_string()),
        );
        // 281: item, warehouse
        assert_eq!(
            stock_subs(&layout, Some(&account(&["item", "warehouse"])), &key),
            [i.clone(), w.clone(), None]
        );
        // 285: warehouse, item
        assert_eq!(
            stock_subs(&layout, Some(&account(&["warehouse", "item"])), &key),
            [w, i.clone(), None]
        );
        // 212: item only; unknown kinds stay empty
        assert_eq!(
            stock_subs(
                &layout,
                Some(&account(&["item", engine::assets::FIXED_ASSET])),
                &key
            ),
            [i, None, None]
        );
        assert_eq!(stock_subs(&layout, None, &key), [None, None, None]);
    }

    #[test]
    fn the_subconto_of_a_location_of_several_dimensions_come_by_their_kinds() {
        const AGENTS: ValuedRegister = ValuedRegister {
            register: "consignment.stock_at_agents",
            location: &["counterparty", "contract", "kind"],
            item: "item",
            batch: "batch",
            qty: "qty",
            amount: "amount",
            zero_rule: None,
        };
        // Has the shape of `consignment.stock_at_agents` (mod-consignment `AgentStockRecord`; a
        // code dimension `kind` beside the references).
        #[derive(engine::typed::RegisterRecord, Debug, Clone, PartialEq)]
        #[register(
            code = "consignment.stock_at_agents",
            label = "Запаси в комісіонерів",
            balance
        )]
        struct AgentsRecord {
            #[dim(label = "Контрагент")]
            counterparty: Option<engine::typed::Ref<engine::kinds::Counterparty>>,
            #[dim(label = "Договір")]
            contract: Option<engine::typed::Ref<engine::kinds::Contract>>,
            #[dim(label = "Вид")]
            kind: Option<String>,
            #[dim(label = "Номенклатура")]
            item: Option<engine::typed::Ref<engine::kinds::Item>>,
            #[dim(label = "Партія")]
            batch: Option<engine::typed::AnyDocRef>,
            #[resource(label = "Кількість")]
            qty: Qty,
            #[resource(label = "Сума")]
            amount: Amount,
        }
        use engine::typed::RegisterRecord as _;
        let def = AgentsRecord::register_def();
        let layout = ValuedLayout::of_def(&AGENTS, &def).unwrap();
        let (cp, contract, item) = (Id::new(), Id::new(), Id::new());
        let key = StockKey::at(
            "consignment.stock_at_agents",
            engine::stock::Loc::of([cp.to_string(), contract.to_string(), "COMMISSION".into()]),
            item,
        );
        // 283: item, counterparty, contract
        assert_eq!(
            stock_subs(
                &layout,
                Some(&account(&["item", "counterparty", "contract"])),
                &key
            ),
            [
                Some(item.to_string()),
                Some(cp.to_string()),
                Some(contract.to_string())
            ]
        );
        let m = AgentsRecord {
            counterparty: Some(engine::typed::Ref::new(cp)),
            contract: Some(engine::typed::Ref::new(contract)),
            kind: Some("COMMISSION".into()),
            item: Some(engine::typed::Ref::new(item)),
            batch: None,
            qty: Qty::from_int(1),
            amount: Amount::from_int(5),
        }
        .receipt();
        let moment = Moment::new(NaiveDate::from_ymd_opt(2026, 2, 3).unwrap(), 9);
        let row = canonical_movement(&m, moment, &def, &layout).unwrap();
        assert_eq!(row.key(&layout).unwrap(), Some(key));
        assert_eq!(row.dims[4], None);
    }

    #[test]
    fn canonical_form_of_a_movement() {
        let moment = Moment::new(NaiveDate::from_ymd_opt(2026, 2, 3).unwrap(), 9);
        let f = engine::stock::register::StockRecord::F;
        let m = RegMovement::expense(STOCK)
            .dim(f.warehouse.name(), "w")
            .dim(f.item.name(), "i")
            .dim(f.batch.name(), "")
            .qty(f.qty.name(), Qty::from_int(2))
            .amount(f.amount.name(), Amount::from_int(7));
        let row = canonical_movement(&m, moment, &stock_def(), &stock_layout()).unwrap();
        assert_eq!(row.sign, -1);
        assert_eq!(row.dims[2], None, "an empty batch is stored as NULL");
        assert_eq!(
            (row.qty, row.amount),
            (Qty::from_int(2), Amount::from_int(7))
        );
        assert_eq!(row.moment, moment);
    }
}
