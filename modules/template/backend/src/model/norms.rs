//! The module's norms from legislation, one of each form: a value that is «не задано» on a date
//! without a version, a value that did not exist before some law («не діє»), a switch, a choice and
//! a list. The module declares only the norm: its code in the module's namespace, its label, group,
//! form and unit. The versions, with their dates and bases, are data (`norms.versions.set`;
//! built-in versions come from the module's data files). The numbers of the template are examples,
//! not norms of the law.
//!
//! ```
//! # fn f(ctx: &engine::ReadCtx<'_>, date: kernel::Date) -> engine::Result<()> {
//! use mod_template::model::norms::{self, ReturnOrder};
//! let days: kernel::Days = norms::NOTICE_DAYS.on(ctx, date)?;
//! // the norm did not exist before its law: both branches are the code's
//! let cap: Option<kernel::Amount> = norms::FEE_CAP.on(ctx, date)?;
//! let moves: bool = norms::TERM_MOVES.in_force(ctx, date)?;
//! let order = match norms::RETURN_ORDER.on(ctx, date)? {
//!     ReturnOrder::OnDemand => "на першу вимогу",
//!     ReturnOrder::ByTerm => "після строку",
//! };
//! let classes: Vec<norms::ValueClass> = norms::VALUE_CLASSES.on(ctx, date)?;
//! # let _ = (days, cap, moves, order, classes); Ok(()) }
//! ```

use engine::norms::keys::def;
use engine::norms::{Norm, NormChoice, NormList, NormRow, NormSwitch, NotInForce};
use engine::norms::{
    NormColumn, NormDef, NormGroup, NormKind, NormUnit, NormVariant, NormVariants, in_group,
};
use kernel::{Amount, Days};

/// How many days the custodian has to notify the owner of damage to the thing (an example of a
/// value: on a date without a version it is «не задано», and reading it is an error).
pub const NOTICE_DAYS: Norm<Days> = Norm::days(def(
    "template.notice_days",
    "Строк повідомлення поклажодавця про пошкодження речі, днів (приклад шаблону)",
    NormKind::Integer,
    None,
));

/// The largest fee of the storage per day, грн (an example of a value that did not exist before
/// its law: the reading is `None` before the first version).
pub const FEE_CAP: Norm<Amount, NotInForce> = Norm::amount(def(
    "template.fee_cap",
    "Гранична плата за зберігання на добу, грн (приклад шаблону)",
    NormKind::Amount,
    Some(2),
))
.or_not_in_force();

/// Whether a term that ends on a day off moves to the next working day (ЦКУ ст. 254 ч. 5; an
/// example of a switch: with no version it is off).
pub const TERM_MOVES: NormSwitch = NormSwitch::new(def(
    "template.term_moves_to_working_day",
    "Строк, що закінчується у вихідний, переноситься на наступний робочий день (приклад шаблону)",
    NormKind::Integer,
    None,
));

/// When the custodian returns the thing (an example of a choice).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnOrder {
    /// On the first demand of the owner, also before the term (ЦКУ ст. 953).
    OnDemand,
    /// After the term of the storage.
    ByTerm,
}

impl NormVariants for ReturnOrder {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "ON_DEMAND",
            label: "на першу вимогу поклажодавця",
        },
        NormVariant {
            code: "BY_TERM",
            label: "після закінчення строку зберігання",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "ON_DEMAND" => Some(ReturnOrder::OnDemand),
            "BY_TERM" => Some(ReturnOrder::ByTerm),
            _ => None,
        }
    }
}

/// How a thing is returned (an example of a choice over [`ReturnOrder`]).
pub const RETURN_ORDER: NormChoice<ReturnOrder> = NormChoice::new(def(
    "template.return_order",
    "Порядок повернення речі поклажодавцю (приклад шаблону)",
    NormKind::Code,
    None,
));

/// A row of [`VALUE_CLASSES`]: a class of values and its longest term of storage.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValueClass {
    pub code: String,
    pub max_days: u32,
}

impl NormRow for ValueClass {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "code",
            label: "Клас цінностей",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "maxDays",
            label: "Граничний строк зберігання, днів",
            unit: NormUnit::Days,
        },
    ];
}

/// The classes of values and their longest terms (an example of a list: a version is the whole
/// redaction of the list).
pub const VALUE_CLASSES: NormList<ValueClass> = NormList::new(def(
    "template.value_classes",
    "Класи цінностей і граничні строки зберігання (приклад шаблону)",
    NormKind::List,
    None,
));

/// The declarations of the module's norms, in the group «Запаси і паливо» of its section
/// (`m.norms(..)`: `norms.list`, the checks of `norms.versions.set`).
pub const DEFS: &[NormDef] = &in_group(
    NormGroup::Inventory,
    [
        NOTICE_DAYS.def(),
        FEE_CAP.def(),
        TERM_MOVES.def(),
        RETURN_ORDER.def(),
        VALUE_CLASSES.def(),
    ],
);

/// Declares the module's norms and supplies their built-in versions from the data file
/// `norms/template.yaml`, compiled into the binary.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.norms(DEFS);
    m.norm_data(engine::norm_data!("norms/template.yaml"));
}
