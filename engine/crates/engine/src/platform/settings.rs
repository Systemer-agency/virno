//! Settings of the program: a number or a choice the program follows in its own behaviour and no
//! law stands behind — how many days after a payment to look for an advance report, how many days
//! ahead to remind of the end of a term. «Convention over configuration»: every setting has a good
//! default the program works with as long as nobody changes it.
//!
//! * **The declaration** ([`SettingDef`]) lives in the code of the owner module: its code
//!   `<space>.<name>` (D03, like the objects of a module), its label and its description («на що
//!   впливає»), its group, its unit, **its default value**, its bounds and its level — the database
//!   or an organization (no personal values). A typed key [`Setting<T, L>`] is a constant of the
//!   owner crate, built by the constructor of its unit ([`Setting::days`], [`Setting::count`],
//!   [`Setting::flag`], [`Setting::choice`], …): the unit, the default and the bounds are its
//!   arguments, so a setting without them does not compile, and `build` refuses an empty label or
//!   description, a default outside the bounds, a choice of fewer than two variants (D14). The
//!   module hands the descriptions to the verb `m.settings(&[KEY.def(), …])`; a code declared twice
//!   is D02.
//! * **The reading** — `KEY.get(r)` (a setting of the database) and `KEY.get_for(r, org)` (of an
//!   organization: its own value, else the value of the database, else the default): the value of
//!   the table or the default of the declaration. No date: a setting has no versions, the journal
//!   of changes keeps its history. `KEY.sourced(r)` / `KEY.sourced_for(r, org)` add the source of a
//!   trace ([`kernel::trace::Source::Setting`]), so a finding or a warning a setting shaped names
//!   its code and value. A check of the input — the `check` of a document type or of an extension,
//!   a check of the accounting policy, the warnings of a form — has only the bounded reads: it
//!   takes `KEY.get_in_check(r)` / `KEY.get_in_check_for(r, org)` (a plausibility bound of an
//!   input, the window of a search a warning of a document makes), which refuses the view of a
//!   posting when it runs.
//! * **The storage** — the table of the core `settings(code, org, value, updated_at, updated_by)`
//!   keeps only the changed values (a table of the base schema,
//!   [`crate::platform::schema::MIGRATIONS`]): a fresh base is empty and works on the defaults.
//!   `org` is `''` for the value of the database (not `NULL`: the key `(code, org)` and the
//!   standard `ON CONFLICT` hold on PostgreSQL as on SQLite). The value is the JSON of the value
//!   (`60`, `true`, `"BY_TERM"`).
//! * **The boundary with the books** is a type, a check and a refusal: a setting is read from a
//!   [`ReadCtx`]; the context of a posting (`PostingCtx`, a helper on [`crate::PostingReads`]) is
//!   not one, so a posting that reads a setting with `get` does not compile (`engine-seal`,
//!   `seal_ui/posting_reads_setting.rs`); the reading of a check (`get_in_check`) takes the bounded
//!   reads and refuses the view of a posting with an error when it runs (a posting that reaches it
//!   through a helper fails in its first case); the check `settings-scope` of
//!   `cargo xtask check-deps` refuses a reading in the folders `posting`, `calc`, `calculators`,
//!   `closing`, `regforms`. A setting changes no entry, no sum of a tax and no report, and is not
//!   part of the fingerprint of a closed month.
//! * **Who changes it** — `settings.set` / `settings.reset` (`api/rpc/usecases/settings/`), every
//!   change a record of the journal of changes (the entity `setting`). The right to write is the
//!   separate right «Налаштування програми» (`settings`) of the brick «Налаштування обліку» (the
//!   chief accountant and the administrator); the methods declare it as their access and the
//!   dispatcher checks it.

use std::marker::PhantomData;

use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde_json::{Value, json};

use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::{Error, FieldError, Result};
use crate::platform::ledger::norms::NormGroup;
use crate::platform::meta::sections::ProcessorMeta;
use crate::posting::PostingReads;
use kernel::Id;
use kernel::trace::Source;

/// The unit of a setting: what its value counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettingUnit {
    // Calendar days, a whole number.
    Days,
    // Months, a whole number.
    Months,
    // A count (documents, lines, attempts), a whole number.
    Count,
    // Kilobytes, a whole number (the size of a file).
    Kilobytes,
    // Percent, a whole number (`80` is 80 % of a limit).
    Percent,
    // A list of day counts in ascending order (the columns of a debt aging report: 30, 60, 90),
    // each within the bounds.
    DaysList,
    // Yes or no.
    Flag,
    // One of the variants the declaration names.
    Choice,
}

impl SettingUnit {
    /// The unit for the accountant.
    pub fn label(self) -> &'static str {
        match self {
            SettingUnit::Days => "днів",
            SettingUnit::Months => "місяців",
            SettingUnit::Count => "кількість",
            SettingUnit::Kilobytes => "КБ",
            SettingUnit::Percent => "%",
            SettingUnit::DaysList => "днів, за зростанням",
            SettingUnit::Flag => "так або ні",
            SettingUnit::Choice => "варіант",
        }
    }

    /// Whether the value is a whole number with bounds.
    pub fn is_number(self) -> bool {
        match self {
            SettingUnit::Days
            | SettingUnit::Months
            | SettingUnit::Count
            | SettingUnit::Kilobytes
            | SettingUnit::Percent => true,
            SettingUnit::DaysList | SettingUnit::Flag | SettingUnit::Choice => false,
        }
    }
}

/// Where a value of a setting applies.
//
//
// the database or an organization, no personal values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettingLevel {
    // One value for the whole database.
    #[default]
    Base,
    // A value per organization that overrides the database value.
    Organization,
}

/// One variant of a choice setting.
//
// A variant of a setting of the unit [`SettingUnit::Choice`]: its code (the value) and its label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
pub struct SettingVariant {
    pub code: &'static str,
    pub label: &'static str,
}

/// A setting's default value, as declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum SettingDefault {
    // A whole number in the unit of the setting.
    Number(i64),
    // Yes or no.
    Flag(bool),
    // The code of a variant.
    Choice(&'static str),
    // The numbers of a list.
    List(&'static [i64]),
}

impl SettingDefault {
    /// The value as JSON (`60`, `true`, `"BY_TERM"`).
    pub fn to_json(self) -> Value {
        match self {
            SettingDefault::Number(n) => json!(n),
            SettingDefault::Flag(b) => json!(b),
            SettingDefault::Choice(c) => json!(c),
            SettingDefault::List(l) => json!(l),
        }
    }
}

/// What a setting is about: its code, its label and its description ([`about`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingAbout {
    pub code: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

/// What a setting is about: its code `<space>.<name>`, its label and its description, which says in
/// Ukrainian what the setting affects («Скільки днів після платежу шукати авансовий звіт, у якому
/// він є»).
pub const fn about(
    code: &'static str,
    label: &'static str,
    description: &'static str,
) -> SettingAbout {
    SettingAbout {
        code,
        label,
        description,
    }
}

/// The bounds of a number setting, both included: with them the program cannot be broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub min: i64,
    pub max: i64,
}

/// The bounds `min..=max` of a number setting.
pub const fn bounds(min: i64, max: i64) -> Bounds {
    Bounds { min, max }
}

/// The declaration of a program setting.
//
//
// The declaration of a program setting: its code, label, description, group, unit, default value,
// bounds and level. The constructor of its typed key ([`Setting`]) builds it; it cannot be written
// as a literal (`#[non_exhaustive]`), so the unit, default and bounds are always given. The
// registry keeps the declaring module ([`crate::App::setting_owner`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct SettingDef {
    pub code: &'static str,
    pub label: &'static str,
    // What the setting affects.
    pub description: &'static str,
    // The accounting area in the list of settings.
    pub group: NormGroup,
    pub unit: SettingUnit,
    pub default: SettingDefault,
    // The least value of a number setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    // The greatest value of a number setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    // The variants of a choice.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub choices: &'static [SettingVariant],
    pub level: SettingLevel,
}

impl SettingDef {
    const fn new(about: SettingAbout, unit: SettingUnit, default: SettingDefault) -> Self {
        SettingDef {
            code: about.code,
            label: about.label,
            description: about.description,
            group: NormGroup::General,
            unit,
            default,
            min: None,
            max: None,
            choices: &[],
            level: SettingLevel::Base,
        }
    }

    const fn number(about: SettingAbout, unit: SettingUnit, default: i64, within: Bounds) -> Self {
        let mut d = SettingDef::new(about, unit, SettingDefault::Number(default));
        d.min = Some(within.min);
        d.max = Some(within.max);
        d
    }

    /// The default value as JSON.
    pub fn default_json(&self) -> Value {
        self.default.to_json()
    }

    /// What is wrong with a value for this setting (`None` if it is valid). A valid value is a
    /// whole number within the bounds, `true` / `false` for a flag, or a variant code for a choice.
    /// This is the only value check, used by `settings.set` and for values read from the database.
    pub fn value_problem(&self, value: &Value) -> Option<String> {
        match self.unit {
            SettingUnit::Days
            | SettingUnit::Months
            | SettingUnit::Count
            | SettingUnit::Kilobytes
            | SettingUnit::Percent => {
                let (min, max) = (self.min, self.max);
                let range = self.range_text();
                let whole = || {
                    format!("значення — ціле число ({}) {range}", self.unit.label())
                        .trim_end()
                        .to_string()
                };
                let Some(n) = value.as_i64() else {
                    return Some(whole());
                };
                let below = min.is_some_and(|lo| n < lo);
                let above = max.is_some_and(|hi| n > hi);
                (below || above).then(|| format!("значення {n} поза межами: {range}"))
            }
            SettingUnit::DaysList => {
                let list = || {
                    format!(
                        "значення — перелік цілих чисел днів за зростанням, кожне {}: [30, 60, 90]",
                        self.range_text()
                    )
                };
                let Some(items) = value.as_array() else {
                    return Some(list());
                };
                let numbers: Option<Vec<i64>> = items.iter().map(Value::as_i64).collect();
                match numbers {
                    None => Some(list()),
                    Some(n) if n.is_empty() => Some(list()),
                    Some(n) => self.list_problem(&n),
                }
            }
            SettingUnit::Flag => {
                (!value.is_boolean()).then(|| "значення — так (true) або ні (false)".to_string())
            }
            SettingUnit::Choice => {
                let known = value
                    .as_str()
                    .is_some_and(|v| self.choices.iter().any(|c| c.code == v));
                (!known).then(|| {
                    let list: Vec<String> = self
                        .choices
                        .iter()
                        .map(|c| format!("{} ({})", c.code, c.label))
                        .collect();
                    format!(
                        "{value} не є варіантом налаштування; допустимі варіанти: {}",
                        list.join(", ")
                    )
                })
            }
        }
    }

    /// The bounds as a text: «від 0 до 90».
    fn range_text(&self) -> String {
        match (self.min, self.max) {
            (Some(lo), Some(hi)) => format!("від {lo} до {hi}"),
            (Some(lo), None) => format!("не менше {lo}"),
            (None, Some(hi)) => format!("не більше {hi}"),
            (None, None) => String::new(),
        }
    }

    /// What is wrong with the numbers of a list: they must be in ascending order without repeats,
    /// each within the bounds.
    fn list_problem(&self, numbers: &[i64]) -> Option<String> {
        let outside: Vec<String> = numbers
            .iter()
            .filter(|n| self.min.is_some_and(|lo| **n < lo) || self.max.is_some_and(|hi| **n > hi))
            .map(i64::to_string)
            .collect();
        if !outside.is_empty() {
            return Some(format!(
                "{} поза межами: {}",
                outside.join(", "),
                self.range_text()
            ));
        }
        let ascending = numbers.windows(2).all(|w| matches!(w, [a, b] if a < b));
        (!ascending).then(|| "числа переліку — за зростанням, без повторів".to_string())
    }

    /// The problems of the declaration itself (D14 of `build`). It requires a code `<space>.<name>`
    /// of lowercase Latin letters, digits and `_`; a label and a description that says more than
    /// the label; for a number, bounds and default with `0 ≤ min ≤ default ≤ max`; for a choice,
    /// two or more variants with distinct codes and labels, the default among them.
    pub fn declaration_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let part_ok = |p: &str| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        };
        let code_ok = self
            .code
            .split_once('.')
            .is_some_and(|(space, name)| part_ok(space) && part_ok(name));
        if !code_ok {
            out.push(format!(
                "код «{}» — «<простір>.<назва>» малими латинськими літерами, цифрами й «_»",
                self.code
            ));
        }
        if self.label.trim().is_empty() {
            out.push("немає назви".to_string());
        }
        if self.description.trim().is_empty() {
            out.push("немає опису — на що впливає налаштування".to_string());
        } else if self.description.trim() == self.label.trim() {
            out.push("опис повторює назву — скажіть, на що впливає налаштування".to_string());
        }
        match (self.unit.is_number(), self.default, self.min, self.max) {
            (true, SettingDefault::Number(d), Some(lo), Some(hi)) => {
                if lo < 0 || lo > hi {
                    out.push(format!("межі {lo}…{hi}: потрібно 0 ≤ найменше ≤ найбільше"));
                } else if d < lo || d > hi {
                    out.push(format!("типове значення {d} поза межами {lo}…{hi}"));
                }
            }
            (true, _, _, _) => {
                out.push("числовому налаштуванню бракує типового значення чи меж".to_string())
            }
            (false, _, _, _) => {}
        }
        if self.unit == SettingUnit::DaysList {
            match (self.default, self.min, self.max) {
                (SettingDefault::List(l), Some(lo), Some(hi)) => {
                    if lo < 0 || lo > hi {
                        out.push(format!("межі {lo}…{hi}: потрібно 0 ≤ найменше ≤ найбільше"));
                    } else if l.is_empty() {
                        out.push("типовий перелік порожній".to_string());
                    } else if let Some(p) = self.list_problem(l) {
                        out.push(format!("типовий перелік: {p}"));
                    }
                }
                _ => out.push("переліку бракує типового значення чи меж".to_string()),
            }
        }
        if self.unit == SettingUnit::Choice {
            if self.choices.len() < 2 {
                out.push("варіантів менше двох".to_string());
            }
            for (i, c) in self.choices.iter().enumerate() {
                if c.label.trim().is_empty() {
                    out.push(format!("варіант «{}» без назви", c.code));
                }
                if self.choices.iter().skip(i + 1).any(|o| o.code == c.code) {
                    out.push(format!("варіант «{}» оголошено двічі", c.code));
                }
            }
            if let SettingDefault::Choice(d) = self.default
                && !self.choices.iter().any(|c| c.code == d)
            {
                out.push(format!("типове значення «{d}» не є варіантом"));
            }
        }
        out
    }
}

/// A database-level setting, the same for every organization ([`Setting::get`]).
pub enum Base {}

/// A value per organization that overrides the database value ([`Setting::get_for`]).
pub enum PerOrg {}

/// The type of a setting's value: what its JSON deserializes into.
pub trait SettingType: Sized {
    /// The value of JSON already checked against the declaration ([`SettingDef::value_problem`]);
    /// `None` if it is not of this type.
    fn of_json(value: &Value) -> Option<Self>;
}

impl SettingType for kernel::Days {
    fn of_json(value: &Value) -> Option<Self> {
        value.as_i64().map(kernel::Days::new)
    }
}

impl SettingType for kernel::Months {
    fn of_json(value: &Value) -> Option<Self> {
        u32::of_json(value).map(kernel::Months::new)
    }
}

impl SettingType for u32 {
    fn of_json(value: &Value) -> Option<Self> {
        // saturate: a number above u32::MAX is not a value of the type (the bounds of the
        // declaration keep the stored ones far below it)
        u32::try_from(value.as_u64()?).ok()
    }
}

impl SettingType for kernel::Percent {
    fn of_json(value: &Value) -> Option<Self> {
        value.as_i64().map(kernel::Percent::from_int)
    }
}

impl SettingType for Vec<kernel::Days> {
    fn of_json(value: &Value) -> Option<Self> {
        value
            .as_array()?
            .iter()
            .map(|v| v.as_i64().map(kernel::Days::new))
            .collect()
    }
}

impl SettingType for bool {
    fn of_json(value: &Value) -> Option<Self> {
        // saturate(reported): a damaged value (not a JSON boolean) is not a value of the type:
        // `None` makes the setting's reader fail with an error naming the setting, it does not mean
        // «ні»
        value.as_bool()
    }
}

/// The variants of a setting with unit [`SettingUnit::Choice`] as a Rust enum: the code reads the
/// value with a `match` over every variant, without `_ =>`.
pub trait SettingVariants: Sized + Copy {
    /// Every variant with its code and label, in list order.
    const VARIANTS: &'static [SettingVariant];
    /// The variant with this code, `None` if no variant has it.
    fn of_code(code: &str) -> Option<Self>;
}

/// The value of a setting of the unit [`SettingUnit::Choice`]: one variant of `E`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice<E>(pub E);

impl<E: SettingVariants> SettingType for Choice<E> {
    fn of_json(value: &Value) -> Option<Self> {
        E::of_code(value.as_str()?).map(Choice)
    }
}

/// A program setting with the type of its value: its declaration ([`SettingDef`]) and the way to
/// read it. `L` is its level: [`Base`] (the default, read with [`Setting::get`]) or [`PerOrg`]
/// (read with [`Setting::get_for`]). Reading it at the other level does not compile.
///
/// ```
/// use engine::norms::NormGroup;
/// use engine::settings::{PerOrg, Setting, about, bounds};
///
/// /// За скільки днів до кінця строку зберігання нагадувати.
/// const TERM_REMINDER_DAYS: Setting<kernel::Days, PerOrg> = Setting::days(
///     about(
///         "custody.term_reminder_days",
///         "Нагадувати про кінець строку зберігання, днів наперед",
///         "За скільки днів до кінця строку зберігання цінності з'являються в нагадуваннях",
///     ),
///     7,
///     bounds(0, 90),
/// )
/// .group(NormGroup::Inventory)
/// .per_org();
/// # fn f(ctx: &engine::ReadCtx<'_>, org: &kernel::Id) -> engine::Result<kernel::Days> {
/// TERM_REMINDER_DAYS.get_for(ctx, org)
/// # }
/// ```
///
/// ```compile_fail
/// use engine::settings::{PerOrg, Setting, about, bounds};
///
/// const DAYS: Setting<kernel::Days, PerOrg> =
///     Setting::days(about("x.days", "Дні", "На що впливає"), 7, bounds(0, 9)).per_org();
/// // a setting of an organization is read for an organization
/// fn f(ctx: &engine::ReadCtx<'_>) -> engine::Result<kernel::Days> {
///     DAYS.get(ctx)
/// }
/// # fn main() {}
/// ```
pub struct Setting<T, L = Base> {
    def: SettingDef,
    kind: PhantomData<fn() -> (T, L)>,
}

impl<T, L> Clone for Setting<T, L> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T, L> Copy for Setting<T, L> {}
impl<T, L> std::fmt::Debug for Setting<T, L> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Setting({})", self.def.code)
    }
}

impl<T> Setting<T, Base> {
    const fn of(def: SettingDef) -> Self {
        Setting {
            def,
            kind: PhantomData,
        }
    }

    /// The setting with a value per organization that overrides the database value.
    pub const fn per_org(self) -> Setting<T, PerOrg> {
        let mut def = self.def;
        def.level = SettingLevel::Organization;
        Setting {
            def,
            kind: PhantomData,
        }
    }
}

impl<T, L> Setting<T, L> {
    /// The code of the setting.
    pub const fn code(&self) -> &'static str {
        self.def.code
    }

    /// The declaration of the setting (`m.settings(&[KEY.def()])`).
    pub const fn def(&self) -> SettingDef {
        self.def
    }

    /// The setting in the group `group` (the accounting area of the list; default «Загальні»).
    pub const fn group(mut self, group: NormGroup) -> Self {
        self.def.group = group;
        self
    }
}

impl Setting<kernel::Days> {
    /// A number of calendar days, `default` within `within`.
    pub const fn days(about: SettingAbout, default: i64, within: Bounds) -> Self {
        Setting::of(SettingDef::number(
            about,
            SettingUnit::Days,
            default,
            within,
        ))
    }
}

impl Setting<kernel::Months> {
    /// A number of months, `default` within `within`.
    pub const fn months(about: SettingAbout, default: i64, within: Bounds) -> Self {
        Setting::of(SettingDef::number(
            about,
            SettingUnit::Months,
            default,
            within,
        ))
    }
}

impl Setting<u32> {
    /// A count, `default` within `within`.
    pub const fn count(about: SettingAbout, default: i64, within: Bounds) -> Self {
        Setting::of(SettingDef::number(
            about,
            SettingUnit::Count,
            default,
            within,
        ))
    }

    /// A size in kilobytes, `default` within `within`.
    pub const fn kilobytes(about: SettingAbout, default: i64, within: Bounds) -> Self {
        Setting::of(SettingDef::number(
            about,
            SettingUnit::Kilobytes,
            default,
            within,
        ))
    }
}

impl Setting<kernel::Percent> {
    /// A whole percent, `default` within `within` (`80` is 80 %).
    pub const fn percent(about: SettingAbout, default: i64, within: Bounds) -> Self {
        Setting::of(SettingDef::number(
            about,
            SettingUnit::Percent,
            default,
            within,
        ))
    }
}

impl Setting<Vec<kernel::Days>> {
    /// A list of numbers of days in ascending order, each within `within` (`&[30, 60, 90]`).
    pub const fn days_list(about: SettingAbout, default: &'static [i64], within: Bounds) -> Self {
        let mut d = SettingDef::new(about, SettingUnit::DaysList, SettingDefault::List(default));
        d.min = Some(within.min);
        d.max = Some(within.max);
        Setting::of(d)
    }
}

impl Setting<bool> {
    /// Yes or no, `default`.
    pub const fn flag(about: SettingAbout, default: bool) -> Self {
        Setting::of(SettingDef::new(
            about,
            SettingUnit::Flag,
            SettingDefault::Flag(default),
        ))
    }
}

impl<E: SettingVariants> Setting<Choice<E>> {
    /// One of the variants of `E`; the default is the variant with code `default` (D14 checks that
    /// it exists).
    pub const fn choice(about: SettingAbout, default: &'static str) -> Self {
        let mut def = SettingDef::new(about, SettingUnit::Choice, SettingDefault::Choice(default));
        def.choices = E::VARIANTS;
        Setting::of(def)
    }
}

impl<T: SettingType> Setting<T, Base> {
    /// The value of the setting: the database value, otherwise the default.
    pub fn get(&self, r: &ReadCtx<'_>) -> Result<T> {
        Ok(self.sourced(r)?.0)
    }

    /// The value with the source of a trace that names the setting and the value.
    pub fn sourced(&self, r: &ReadCtx<'_>) -> Result<(T, Source)> {
        typed(&self.def, &r.setting_value(&self.def, None)?)
    }

    /// The value in an input check that reads through `&dyn PostingReads` (the `check` of a
    /// document type or of an extension, a policy check, the warnings of a form). Same as
    /// [`Setting::get`], but the view of a posting is rejected with an internal error, because a
    /// setting changes no entry.
    pub fn get_in_check(&self, r: &dyn crate::posting::BoundedReads) -> Result<T> {
        Ok(self.sourced_in_check(r)?.0)
    }

    /// [`Setting::get_in_check`] with the source of a trace.
    pub fn sourced_in_check(&self, r: &dyn crate::posting::BoundedReads) -> Result<(T, Source)> {
        self.sourced(checking(r, &self.def)?)
    }
}

impl<T: SettingType> Setting<T, PerOrg> {
    /// The value of the setting for `org`: the organization's value, otherwise the database value,
    /// otherwise the default.
    pub fn get_for(&self, r: &ReadCtx<'_>, org: &Id) -> Result<T> {
        Ok(self.sourced_for(r, org)?.0)
    }

    /// The value for `org` with the source of a trace that names the setting and the value.
    pub fn sourced_for(&self, r: &ReadCtx<'_>, org: &Id) -> Result<(T, Source)> {
        typed(&self.def, &r.setting_value(&self.def, Some(org))?)
    }

    /// The value for `org` in a check of the input ([`Setting::get_in_check`]).
    pub fn get_in_check_for(&self, r: &dyn PostingReads, org: &Id) -> Result<T> {
        Ok(self.sourced_in_check_for(r, org)?.0)
    }

    /// [`Setting::get_in_check_for`] with the source of a trace.
    pub fn sourced_in_check_for(
        &self,
        r: &dyn crate::posting::BoundedReads,
        org: &Id,
    ) -> Result<(T, Source)> {
        self.sourced_for(checking(r, &self.def)?, org)
    }
}

/// The read context of a check; rejects the view of a posting ([`crate::posting::check_read_ctx`]).
fn checking<'r>(
    r: &'r (dyn crate::posting::BoundedReads + 'r),
    def: &SettingDef,
) -> Result<&'r ReadCtx<'r>> {
    crate::posting::check_read_ctx(r).ok_or_else(|| {
        Error::internal(format!(
            "налаштування програми «{}» прочитано під час проведення документа: проведення не читає налаштувань — значення має прийти з перевірки, пошуку чи звіту",
            def.code
        ))
    })
}

/// The value of a setting as its type, with its source.
fn typed<T: SettingType>(def: &SettingDef, current: &SettingCurrent) -> Result<(T, Source)> {
    let value = T::of_json(&current.value).ok_or_else(|| {
        Error::internal(format!(
            "налаштування «{}» має значення {} не того типу",
            def.code, current.value
        ))
    })?;
    Ok((value, Source::setting(def.code, wire(&current.value))))
}

/// The value as the trace writes it: a number, a flag or a list as its JSON, a code without
/// quotes.
pub fn wire(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            value.to_string()
        }
    }
}

/// The client route of the «Налаштування програми» screen: all settings, or with `module` only
/// those of that module.
pub fn screen_route(module: Option<&str>) -> String {
    match module {
        Some(m) => format!("/settings?tab=program&module={m}"),
        None => "/settings?tab=program".to_string(),
    }
}

/// The «Налаштування програми розділу» menu item for the settings of `module` in its section
/// `section`: the same screen as «Адміністрування → Налаштування програми», filtered by the module.
/// The module adds it to its menu itself, next to its documents
/// (`m.menu(Menu::processor(engine::settings::screen(m.id(), "cash", 900)))`), in each section
/// whose users its settings concern. The code is `<section>.programSettings`, one per section (D02
/// rejects a second module in the same section). Everyone may read the settings, so the item opens
/// with the section; changing one needs the right «Налаштування програми» (`special:settings`).
pub fn screen(module: crate::ModuleId, section: &str, order: u32) -> ProcessorMeta {
    // «розділу»: the name says the item holds the settings of this section, so that Ctrl+K
    // «налаштування програми» ⏎ opens the whole list of «Адміністрування» (its name is the query),
    // not the filtered one of the first section
    ProcessorMeta::new(
        &format!("{section}.programSettings"),
        "Налаштування програми розділу",
        section,
        order,
    )
    .route(&screen_route(Some(module.as_str())))
    .hint("Звички програми цього розділу: типові значення, межі, повернення типового")
}

/// Where the current value of a setting comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SettingOrigin {
    // The declaration's default: nothing is stored.
    Default,
    // The database value.
    Base,
    // The organization's value.
    Organization,
}

/// The current value of a setting and where it comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingCurrent {
    pub value: Value,
    pub origin: SettingOrigin,
    /// When the stored value was written (`None` for the default).
    pub updated_at: Option<String>,
    /// Who wrote it.
    pub updated_by: Option<Id>,
}

/// The `org` column of a database-level value.
const BASE_ORG: &str = "";

impl crate::app::App {
    /// The declared settings of the program ([`crate::ModuleBuilder::settings`]), in
    /// declaration order (`settings.list`).
    pub fn setting_defs(&self) -> &[SettingDef] {
        &self.hooks.setting_defs
    }

    /// The declaration of the setting `code`.
    pub fn setting_def(&self, code: &str) -> Option<SettingDef> {
        self.hooks
            .setting_defs
            .iter()
            .find(|d| d.code == code)
            .copied()
    }

    /// The module that declared the setting `code`.
    pub fn setting_owner(&self, code: &str) -> Option<&str> {
        let i = self
            .hooks
            .setting_defs
            .iter()
            .position(|d| d.code == code)?;
        self.hooks.setting_owners.get(i).map(String::as_str)
    }
}

impl ReadCtx<'_> {
    /// The stored value of `code` at level `org` (`''` is the database): the value, and when and by
    /// whom it was written.
    fn setting_row(&self, code: &str, org: &str) -> Result<Option<(String, String, String)>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT value, updated_at, updated_by FROM pri_core_settings WHERE code = ?1 AND org = ?2",
            )?
            .query_row(params![code, org], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?)
    }

    /// The current value of the setting `def` (for `org` if it is a per-organization one): the
    /// organization's value, otherwise the database value, otherwise the default. A stored value
    /// that is no longer valid (a release narrowed the bounds) is an error that names the setting
    /// and the way out, `settings.reset`; there is no silent fallback to the default.
    pub(crate) fn setting_value(
        &self,
        def: &SettingDef,
        org: Option<&Id>,
    ) -> Result<SettingCurrent> {
        // The read class for a judgement (`platform::verdict::capture`): the organization and
        // database settings.
        let _class = crate::platform::verdict::capture::settings(self.capture_key(), org);
        let mut levels: Vec<(String, SettingOrigin)> = Vec::new();
        if let (SettingLevel::Organization, Some(org)) = (def.level, org) {
            levels.push((org.to_string(), SettingOrigin::Organization));
        }
        levels.push((BASE_ORG.to_string(), SettingOrigin::Base));
        for (level, origin) in levels {
            let Some((text, at, by)) = self.setting_row(def.code, &level)? else {
                continue;
            };
            let value: Value = serde_json::from_str(&text).map_err(|e| {
                Error::internal(format!(
                    "налаштування «{}»: значення {text} не JSON: {e}",
                    def.code
                ))
            })?;
            if let Some(problem) = def.value_problem(&value) {
                return Err(Error::business(format!(
                    "Налаштування «{}» має в базі недопустиме значення {value}: {problem}. Поверніть типове значення (settings.reset) або задайте інше (settings.set)",
                    def.label
                )));
            }
            let updated_by = Id::parse(&by).map_err(|e| {
                Error::internal(format!(
                    "налаштування «{}»: автор {by} — не id: {e}",
                    def.code
                ))
            })?;
            return Ok(SettingCurrent {
                value,
                origin,
                updated_at: Some(at),
                updated_by: Some(updated_by),
            });
        }
        Ok(SettingCurrent {
            value: def.default_json(),
            origin: SettingOrigin::Default,
            updated_at: None,
            updated_by: None,
        })
    }

    /// The declaration of `code` and the field errors of writing it at level `org`: an unknown
    /// code, an organization given for a database-level setting, an organization that does not
    /// belong to this database.
    fn setting_target(
        &self,
        code: &str,
        org: Option<&Id>,
    ) -> Result<(Option<SettingDef>, Vec<FieldError>)> {
        let mut errors = Vec::new();
        let def = self.app().setting_def(code.trim());
        match def {
            None if code.trim().is_empty() => {
                errors.push(FieldError::new("code", "Не заповнено код налаштування"));
            }
            None => errors.push(FieldError::new(
                "code",
                format!(
                    "Налаштування «{}» не оголошено: перелік — settings.list",
                    code.trim()
                ),
            )),
            Some(_) => {}
        }
        if let (Some(d), Some(org)) = (def, org) {
            match d.level {
                SettingLevel::Base => errors.push(FieldError::new(
                    "org",
                    format!(
                        "Налаштування «{}» діє для всієї бази: організацію не вказують",
                        d.label
                    ),
                )),
                SettingLevel::Organization => {
                    let is_org = match self.catalog_item_opt(org)? {
                        Some(item) => item.catalog_type == ORGANIZATION,
                        None => false,
                    };
                    if !is_org {
                        errors.push(FieldError::new("org", "Організацію не знайдено в цій базі"));
                    }
                }
            }
        }
        Ok((def, errors))
    }
}

/// The catalog of the organizations (the platform names it as a string: `prefs.rs` too).
const ORGANIZATION: &str = "organization";

impl WriteCtx<'_> {
    /// Writes the value of the setting `code` (for `org` or for the database). It requires a
    /// declared code and a value valid for the declaration ([`SettingDef::value_problem`]), and
    /// reports all field errors at once, 1001. The change log records the value before and after.
    pub(crate) fn set_setting(
        &mut self,
        code: &str,
        org: Option<&Id>,
        value: &Value,
    ) -> Result<()> {
        let (def, mut errors) = self.setting_target(code, org)?;
        if let Some(d) = def
            && let Some(problem) = d.value_problem(value)
        {
            errors.push(FieldError::new(
                "value",
                format!("Налаштування «{}»: {problem}", d.label),
            ));
        }
        Error::check(errors)?;
        let def = def.ok_or_else(|| Error::internal("налаштування без опису"))?;
        let level = level_of(org);
        let before = self.setting_row(def.code, &level)?.map(|(v, _, _)| v);
        let text = value.to_string();
        let user = self.actor().user_id;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "INSERT INTO pri_core_settings(code, org, value, updated_at, updated_by)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(code, org) DO UPDATE SET value = excluded.value,
                   updated_at = excluded.updated_at, updated_by = excluded.updated_by",
                params![def.code, level, text, now_ts(), user],
            )
        })?;
        self.note_setting(org);
        self.journal_setting(&def, org, "SET", before, Some(text))
    }

    /// Notes a `Settings` change for the organization (`None` for the database) from the beginning,
    /// so a memoized read that read a setting is computed again.
    fn note_setting(&mut self, org: Option<&Id>) {
        self.tx_changes_mut().note(
            crate::platform::ledger::writer::Scope::of(org),
            crate::platform::ledger::writer::InputClass::Settings,
            crate::platform::ledger::writer::ChangeFrom::Start,
        );
    }

    /// Resets the setting `code` (for `org` or for the database) to its default by deleting the
    /// stored value.
    pub(crate) fn reset_setting(&mut self, code: &str, org: Option<&Id>) -> Result<()> {
        let (def, errors) = self.setting_target(code, org)?;
        Error::check(errors)?;
        let def = def.ok_or_else(|| Error::internal("налаштування без опису"))?;
        let level = level_of(org);
        let before = self.setting_row(def.code, &level)?.map(|(v, _, _)| v);
        if before.is_none() {
            return Ok(());
        }
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "DELETE FROM pri_core_settings WHERE code = ?1 AND org = ?2",
                params![def.code, level],
            )
        })?;
        self.note_setting(org);
        self.journal_setting(&def, org, "RESET", before, None)
    }

    fn journal_setting(
        &mut self,
        def: &SettingDef,
        org: Option<&Id>,
        action: &str,
        before: Option<String>,
        after: Option<String>,
    ) -> Result<()> {
        let parse = |t: Option<String>| -> Value {
            match t.map(|t| serde_json::from_str::<Value>(&t)) {
                Some(Ok(v)) => v,
                Some(Err(_)) | None => Value::Null,
            }
        };
        self.audit_entry(crate::audit::AuditEntry {
            action,
            entity: crate::audit::AuditEntity::Setting.into(),
            entity_id: def.code.to_string(),
            object_type: def.code.to_string(),
            label: def.label.to_string(),
            org: org.copied(),
            version: None,
            details: json!({"code": def.code, "org": org, "default": def.default_json(),
                            "before": parse(before), "after": parse(after)}),
        })?;
        self.notify(crate::audit::AuditEntity::Settings, def.code, "CHANGED");
        Ok(())
    }
}

/// The `org` column of a value: the organization, or `''` for the database.
fn level_of(org: Option<&Id>) -> String {
    match org {
        Some(org) => org.to_string(),
        None => BASE_ORG.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAYS: Setting<kernel::Days> = Setting::days(
        about(
            "t.window_days",
            "Вікно пошуку, днів",
            "Скільки днів після платежу шукати звіт",
        ),
        60,
        bounds(1, 365),
    );

    #[test]
    fn a_number_is_whole_and_within_its_bounds() {
        let d = DAYS.def();
        assert_eq!(d.value_problem(&json!(60)), None);
        assert_eq!(
            d.value_problem(&json!(400)).as_deref(),
            Some("значення 400 поза межами: від 1 до 365")
        );
        assert_eq!(
            d.value_problem(&json!("60")).as_deref(),
            Some("значення — ціле число (днів) від 1 до 365")
        );
        assert_eq!(
            d.value_problem(&json!(1.5)).as_deref(),
            Some("значення — ціле число (днів) від 1 до 365")
        );
        assert!(d.declaration_problems().is_empty());
    }

    #[test]
    fn a_declaration_without_a_description_or_outside_its_bounds_is_refused() {
        let bad = Setting::days(about("nodot", "Дні", " "), 10, bounds(1, 5)).def();
        assert_eq!(
            bad.declaration_problems(),
            vec![
                "код «nodot» — «<простір>.<назва>» малими латинськими літерами, цифрами й «_»",
                "немає опису — на що впливає налаштування",
                "типове значення 10 поза межами 1…5",
            ]
        );
    }

    #[test]
    fn a_list_of_days_ascends_within_its_bounds() {
        const AGING: Setting<Vec<kernel::Days>> = Setting::days_list(
            about(
                "t.aging_days",
                "Інтервали",
                "Колонки звіту про старіння боргу",
            ),
            &[30, 60, 90],
            bounds(1, 3650),
        );
        let d = AGING.def();
        assert!(d.declaration_problems().is_empty());
        assert_eq!(d.value_problem(&json!([15, 45])), None);
        assert_eq!(
            d.value_problem(&json!([60, 30])).as_deref(),
            Some("числа переліку — за зростанням, без повторів")
        );
        assert_eq!(
            d.value_problem(&json!([0, 30])).as_deref(),
            Some("0 поза межами: від 1 до 3650")
        );
        assert_eq!(
            d.value_problem(&json!([])).as_deref(),
            Some(
                "значення — перелік цілих чисел днів за зростанням, кожне від 1 до 3650: [30, 60, 90]"
            )
        );
        let days = <Vec<kernel::Days>>::of_json(&json!([30, 60])).unwrap();
        assert_eq!(days, vec![kernel::Days::new(30), kernel::Days::new(60)]);
        let bad = Setting::days_list(about("t.x", "Х", "На що"), &[9, 3], bounds(1, 5)).def();
        assert_eq!(
            bad.declaration_problems(),
            vec!["типовий перелік: 9 поза межами: від 1 до 5"]
        );
    }

    #[test]
    fn the_trace_writes_a_code_without_quotes() {
        assert_eq!(wire(&json!("BY_TERM")), "BY_TERM");
        assert_eq!(wire(&json!(60)), "60");
        assert_eq!(wire(&json!(true)), "true");
    }
}
