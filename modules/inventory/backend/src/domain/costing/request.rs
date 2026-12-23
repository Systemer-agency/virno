//! What a costing request asks for (the attributes of the core's costing protocol) and how an event
//! changes the state of a key: an issue at cost by the inventory method, an issue of a batch first,
//! a revaluation to net realisable value, or the receipt of a customer return at the cost of its
//! sale (П(С)БО 9 п. 16; Інструкція 291: Дт 281 Кт 902).

use engine::InventoryMethod;
use engine::acc;
use engine::prelude::*;
use engine::typed::{DocFields, FieldSet};

use super::event::{Event, EventKind};
use super::state::{CostState, Cover, IssueRef, Portion, Revaluation};
use super::{RETURN_OF, StockKey};

/// Where the cost of an issue goes besides the expense of its key. The core reads it from the
/// attributes of the costing protocol (`engine::stock::cost_target`, where the place of a valued
/// register is typed).
pub use engine::stock::{CostTarget as Target, LessSpec, ReceiveSpec};

/// The target of a request: a transfer (`attrs.transferTo` — a warehouse of the same register,
/// or `{"register", "location"}`) or a receipt valued by the issue (`attrs.receiveAs`,
/// `attrs.less`); `None` for an issue.
pub fn transfer_target(app: &App, req: &StoredCostingRequest) -> Result<Option<Target>> {
    engine::stock::cost_target(app, &req.request)
}

/// Attribute of a costing request that issues one batch first (a return to the supplier of a
/// receipt): the batch (receipt document id). The costing protocol of the core.
pub use engine::stock::BATCH as BATCH_ATTR;
/// Attribute of a costing request that revalues stock to net realisable value:
/// `{"nrv": "<price per unit>", "batch"?: "<id>", "gainAccount": "719", "gainSub"?: "<id>",
/// "gainContent"?: "…"}`. The request's `dr_account` / `dr_sub` receive the write-down, its
/// `cr_account` is the stock account. The costing protocol of the core.
pub use engine::stock::REVALUE as REVALUE_ATTR;

/// The attributes of a revaluation request ([`REVALUE_ATTR`]) as a structure of fields: the
/// write-down writes them, and [`request_kind`] reads them with the lenient rules of the fields (a
/// number as a string or a number; blank means none).
#[derive(DocFields, Debug, Clone, PartialEq, Default)]
pub struct RevalueAttrs {
    /// The net realisable value per unit.
    #[field(no_meta)]
    pub nrv: Option<Price>,
    /// The batch being revalued (the receipt document); if none, the units are taken in FIFO order
    /// or from the whole average.
    #[field(no_meta)]
    pub batch: Option<String>,
    /// The account of a restoration (719 by default).
    #[field(no_meta)]
    pub gain_account: Option<String>,
    /// The subconto of the restoration (the income item).
    #[field(no_meta)]
    pub gain_sub: Option<String>,
    #[field(no_meta)]
    pub gain_content: Option<String>,
}

impl RevalueAttrs {
    /// The attributes of a costing request: `{"revalue": {…}}`.
    pub fn attrs(&self) -> Value {
        let mut spec = Row::new();
        self.write(&mut spec);
        let mut attrs = Row::new();
        attrs.insert(REVALUE_ATTR.to_string(), Value::Object(spec));
        Value::Object(attrs)
    }
}

/// The currency amount of the debit of an issue (`attrs.drCurrency` of the costing protocol of
/// the core, `engine::stock::DR_CURRENCY`: a return to the supplier under a currency contract):
/// `{"currency": "USD", "amount": "100"}`, read with the lenient rules of the fields.
#[derive(DocFields, Debug, Clone, PartialEq, Default)]
pub struct DrCurrencyAttrs {
    #[field(no_meta)]
    pub currency: Option<String>,
    /// Zero if blank.
    #[field(no_meta)]
    pub amount: Option<Amount>,
}

impl DrCurrencyAttrs {
    /// The currency code and amount, or `None` without a currency. A malformed stored value means a
    /// damaged database: it is an error that names the field, not a debit without currency.
    pub fn of(attrs: &Row) -> Result<Option<(String, Amount)>> {
        let d = Self::read_draft(attrs).strict()?;
        let Some(code) = d.currency.filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        // saturate: a currency debit written without its amount carries zero currency; the UAH
        // amount of the entry still applies
        Ok(Some((code, d.amount.unwrap_or_default())))
    }
}

/// The place of a key: `{"register": …, "location": […]}` (`engine::stock::PlaceAttr`, read
/// back by [`transfer_target`]).
pub fn place_of(key: &StockKey) -> Value {
    engine::stock::PlaceAttr::of_key(key).value()
}

/// Attribute of the derived receipt of a transfer: where the goods came from (the warehouse, or
/// the place of another valued register).
pub const TRANSFER_FROM: &str = "transferFrom";

/// Revaluation parameters of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevalueSpec {
    pub nrv: Price,
    pub batch: Option<String>,
    pub gain_account: String,
    pub gain_sub: Option<String>,
    pub gain_content: String,
}

/// What a costing request asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestKind {
    /// Issue at cost by the inventory method.
    Issue,
    /// Issue of a batch first.
    Batch(String),
    /// Revaluation to net realisable value.
    Revalue(RevalueSpec),
    /// Receipt of goods returned by a customer at the cost of the document they were issued by
    /// (`attrs.returnOf`, the sale).
    ReturnOf(Id),
}

/// The kind of a costing request, from its attributes. A `returnOf` that is not an id means a
/// damaged database and is an error: read as an issue, a customer return would take goods out of
/// stock instead of receiving them.
pub fn request_kind(req: &CostingRequest) -> Result<RequestKind> {
    let Some(attrs) = req.attrs.as_ref() else {
        return Ok(RequestKind::Issue);
    };
    if let Some(r) = attrs.get(REVALUE_ATTR).and_then(Value::as_object) {
        // A malformed attribute means a damaged database: it is an error, never treated as an issue
        // just because there is no NRV.
        let a = RevalueAttrs::read_draft(r).strict()?;
        if let Some(nrv) = a.nrv {
            return Ok(RequestKind::Revalue(RevalueSpec {
                nrv,
                batch: a.batch,
                // МР № 2 п. 5.8 абз. 2: the restoration goes to Ct 719.
                gain_account: a
                    .gain_account
                    .unwrap_or_else(|| acc::OTHER_OPERATING_INCOME_ITEMS.code().into()),
                gain_sub: a.gain_sub,
                // saturate: without its own content it is blank, and the restoration entry then
                // takes the default content (run.rs, restoration)
                gain_content: a.gain_content.unwrap_or_default(),
            }));
        }
    }
    if let Some(of) = attrs.get(RETURN_OF).and_then(Value::as_str) {
        return Ok(RequestKind::ReturnOf(
            engine::stored_id(
                Some(of),
                "продаж, за собівартістю якого оцінюється повернення",
            )?
            .ok_or_else(|| {
                Error::internal("у збережених облікових даних повернення покупця без продажу")
            })?,
        ));
    }
    Ok(match attrs.get(BATCH_ATTR).and_then(Value::as_str) {
        Some(b) if !b.is_empty() => RequestKind::Batch(b.to_string()),
        _ => RequestKind::Issue,
    })
}

/// The result of applying a costing request to the state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Issued(Vec<Portion>),
    Revalued(Vec<Revaluation>),
    /// A customer return, received as a layer of the return document.
    Received(Portion),
}

/// The cost of a customer return of `qty` units when its sale wrote nothing off for the item (the
/// sale was unposted or changed): the current average of the key, or else the reference unit cost.
fn fallback_return_cost(state: &CostState, qty: Qty) -> Amount {
    let (on_hand, amount) = (state.qty(), state.amount());
    if on_hand.is_positive() && !amount.is_negative() {
        return qty.share_of(on_hand, amount);
    }
    state
        .reference
        .map(|r| r.cost_of(qty))
        // saturate: if the sale wrote nothing off and the key has no stock or reference price, the
        // return reverses zero cost, because zero went to expenses
        .unwrap_or(Amount::ZERO)
}

/// What an event did to the state: the outcome of a costing request and the shortages a receipt
/// covered (the calculator corrects the cost of their issues).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Applied {
    pub outcome: Option<Outcome>,
    pub covers: Vec<Cover>,
}

/// The issue a costing request makes: what a later correction of its cost belongs to.
pub fn issue_ref(req: &StoredCostingRequest) -> IssueRef {
    IssueRef {
        recorder: req.recorder_id,
        line: req.request.line_no,
        moment: req.moment,
    }
}

/// Applies an event to the state ([`Applied`]). `return_cost` is the cost of a customer-return
/// request (its share of what the sale has written off by now,
/// [`crate::queries::costing_state::return_cost`]); without it the return is valued by
/// [`fallback_return_cost`].
pub fn apply_event(
    state: &mut CostState,
    method: InventoryMethod,
    ev: &Event,
    return_cost: Option<Amount>,
) -> Result<Applied> {
    // No correction comes after the shortage of a source is covered in full.
    state.prune(ev.moment);
    let kind = match &ev.kind {
        EventKind::Request(req) => Some(request_kind(&req.request)?),
        EventKind::Input { .. } | EventKind::TransferIn { .. } | EventKind::Correction { .. } => {
            None
        }
    };
    Ok(match &ev.kind {
        EventKind::Input { batch, qty, amount } => Applied {
            outcome: None,
            covers: state.apply_delta(method, batch.as_deref(), Some(ev.moment), *qty, *amount),
        },
        // The transferred goods keep their arrival at the enterprise and their write-down
        // (НП(С)БО 9 п. 20, 28).
        EventKind::TransferIn {
            batch,
            since,
            qty,
            amount,
            writedown,
            tags,
        } if qty.is_positive() => Applied {
            outcome: None,
            covers: state.receive(
                method,
                Portion {
                    batch: batch.clone(),
                    since: since.or(Some(ev.moment)),
                    qty: *qty,
                    amount: *amount,
                    writedown: *writedown,
                    tags: tags.clone(),
                },
            ),
        },
        EventKind::Correction { units, amount } => Applied {
            outcome: None,
            covers: state.correct(method, units, *amount),
        },
        EventKind::TransferIn {
            batch, qty, amount, ..
        } => Applied {
            outcome: None,
            covers: state.apply_delta(method, batch.as_deref(), Some(ev.moment), *qty, *amount),
        },
        EventKind::Request(req) if matches!(kind, Some(RequestKind::ReturnOf(_))) => {
            let qty = req.request.qty;
            if !qty.is_positive() {
                return Ok(Applied {
                    outcome: Some(Outcome::Issued(Vec::new())),
                    covers: Vec::new(),
                });
            }
            let amount = return_cost.unwrap_or_else(|| fallback_return_cost(state, qty));
            let p =
                Portion::new(Some(req.recorder_id.to_string()), qty, amount).since(Some(ev.moment));
            let covers = state.receive(method, p.clone());
            Applied {
                outcome: Some(Outcome::Received(p)),
                covers,
            }
        }
        EventKind::Request(req) => {
            let (outcome, covers) =
                apply_request(state, method, &req.request, Some(issue_ref(req)))?;
            Applied {
                outcome: Some(outcome),
                covers,
            }
        }
    })
}

/// Applies a costing request `by` to the state. A customer return without its recorder is received
/// without a batch at the fallback cost; [`apply_event`] gives it its layer and the cost of its
/// sale. For a receipt, returns the shortages it covered.
pub fn apply_request(
    state: &mut CostState,
    method: InventoryMethod,
    r: &CostingRequest,
    by: Option<IssueRef>,
) -> Result<(Outcome, Vec<Cover>)> {
    Ok(match request_kind(r)? {
        RequestKind::Revalue(spec) => (
            Outcome::Revalued(state.revalue(method, r.qty, spec.nrv, spec.batch.as_deref())),
            Vec::new(),
        ),
        _ if !r.qty.is_positive() => (Outcome::Issued(Vec::new()), Vec::new()),
        RequestKind::ReturnOf(_) => {
            let p = Portion::new(None, r.qty, fallback_return_cost(state, r.qty));
            let covers = state.receive(method, p.clone());
            (Outcome::Received(p), covers)
        }
        RequestKind::Batch(b) => {
            let out = state.issue_batch(method, r.qty, &b, by);
            mark_moves(state, r, by);
            (Outcome::Issued(out), Vec::new())
        }
        RequestKind::Issue => {
            let out = state.issue(method, r.qty, by);
            mark_moves(state, r, by);
            (Outcome::Issued(out), Vec::new())
        }
    })
}

/// Marks the shortage of `by` as belonging to an issue that moves the goods to another key (a
/// transfer, a receipt valued by the issue; `Short::moves`).
fn mark_moves(state: &mut CostState, r: &CostingRequest, by: Option<IssueRef>) {
    let moves = r.attrs.as_ref().is_some_and(|a| {
        a.get(engine::stock::TRANSFER_TO).is_some() || a.get(engine::stock::RECEIVE_AS).is_some()
    });
    if moves && by.is_some() {
        for s in state.short.iter_mut().filter(|s| s.issue == by) {
            s.moves = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use pretty_assertions::assert_eq;

    fn request(warehouse: Id, attrs: Option<Value>) -> StoredCostingRequest {
        let moment = Moment::start_of(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
        let mut r = CostingRequest::new(
            engine::typed::Ref::new(warehouse),
            engine::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "902",
        );
        r.attrs = attrs;
        StoredCostingRequest {
            id: 1,
            recorder_id: Id::new(),
            org: Id::new(),
            moment,
            request: r,
        }
    }

    #[test]
    fn transfer_target_parsing() {
        let t = engine::testing::TestApp::new();
        let app: &App = &t.app;
        let (from, to) = (Id::new(), Id::new());
        let target = |attrs| transfer_target(app, &request(from, attrs));
        assert_eq!(target(None).unwrap(), None);
        assert_eq!(target(Some(json!({"transferTo": null}))).unwrap(), None);
        let r = request(from, Some(json!({"transferTo": to})));
        assert_eq!(
            transfer_target(app, &r).unwrap(),
            Some(Target::Transfer(StockKey::new(
                engine::typed::Ref::new(to),
                engine::typed::Ref::new(r.request.item)
            )))
        );
        let err = target(Some(json!({"transferTo": from}))).unwrap_err();
        assert_eq!(err.code(), 1001);
        assert!(err.to_string().contains("збігається"));
        let err = target(Some(json!({"transferTo": 5}))).unwrap_err();
        assert!(err.to_string().contains("Некоректний склад-отримувач"));
        let err = target(Some(
            json!({"transferTo": {"register": "nothing", "location": []}}),
        ))
        .unwrap_err();
        assert!(err.to_string().contains("Некоректне місце"));
    }
}
