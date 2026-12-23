//! `template.place_open_for_receipts` (template Т7 `Lifecycle`): a storage place closed from a date
//! («Закрито з» on its card) accepts no values from that date on; the values already there can
//! still be returned to their owners (ЦКУ ст. 953: the custodian returns the thing
//! **(unverified)**). The accountant corrects the act (1001 at the field «Місце зберігання»).
//!
//! The object is a reference in the header of the act ([`Through::Header`]); the direction comes
//! from the movements of `template.balance` the act writes (a receipt +1, a return −1).

use engine::invariants::{CheckCtx, Lifecycle, Moved, Permit, State, Through};
use engine::prelude::*;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::SINCE;
use crate::documents::template_operation::{OperationHeader, TEMPLATE_OPERATION};
use crate::model::MODULE;
use crate::model::catalogs::{TEMPLATE_ITEM, TemplateItemData};
use crate::registers::TEMPLATE_BALANCE;
use engine::typed::TypedRow;

/// Code of the rule.
pub const CODE: &str = "template.place_open_for_receipts";

/// The header field the place comes from, and where the act's error is reported.
const PLACE: &str = OperationHeader::F.place.name();

/// The state of a place of storage for the rule: closed from «Закрито з» on, open before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
#[code_enum(closed)]
enum PlaceState {
    #[value(code = "OPEN", label = "відкрито")]
    Open,
    #[value(code = "CLOSED", label = "закрито")]
    Closed,
}

/// [`PlaceState::Closed`] from «Закрито з» on, [`PlaceState::Open`] before it.
fn state(ctx: &CheckCtx<'_>, place: &Id, date: Date) -> Result<Option<State>> {
    let Some(item) = ctx.read.catalog_item_opt(place)? else {
        return Ok(None);
    };
    Ok(Some(
        match item.data.read(TemplateItemData::F.closed_from)? {
            Some(closed) if closed <= date => State {
                code: PlaceState::Closed.code(),
                label: format!(
                    "{} з {}",
                    PlaceState::Closed.label(),
                    kernel::format_date_ua(closed)
                ),
            },
            _ => State {
                code: PlaceState::Open.code(),
                label: PlaceState::Open.label().into(),
            },
        },
    ))
}

fn message(m: &Moved<'_>) -> String {
    format!(
        "Місце зберігання «{}» {}: приймати на нього цінності не можна (повертати поклажодавцям — можна)",
        m.name, m.state.label
    )
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("ЦКУ", "ст. 953"))
        .area(MODULE)
        .level(Level::L2)
        .gate(Gate::Commit)
        .outcome(Outcome::Business)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .legal_paths(&[TEMPLATE_OPERATION])
}

/// The rule declaration (see the module documentation).
pub const RULE: Lifecycle = Lifecycle::new(
    CODE,
    "Закрите місце зберігання не приймає цінностей",
    "ЦКУ ст. 953 (зберігач повертає річ поклажодавцеві) (норму ще звіряємо)",
    TEMPLATE_ITEM,
    state,
    Through::Header {
        field: PLACE,
        register: TEMPLATE_BALANCE,
    },
)
.allowed(&[("CLOSED", Permit::Expenses)])
.field(PLACE)
.message(message)
.cause(
    "У картці місця зберігання вказано дату закриття, а акт приймає цінності на це місце після неї",
)
.fix("Виберіть інше місце зберігання або змініть дату закриття в картці місця")
.meta(meta);
