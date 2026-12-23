//! `norms.effective.get {code, date}` — the version of a legal norm in force on a date. A thin use
//! case over the shared function for the version in force ([`in_force_on`]): it returns the value
//! and its text for the accountant, «діє з» and «діє по», the layer, the kind and the fields of the
//! basis, or, for a date without a version, that state («не задано» / «не діє»). It also gives one
//! line «звідки значення» for the norm's card: «8 647,00 — вбудована версія з 01.01.2026, Закон
//! № 4695-IX, ст. 8»; an accountant's version over a built-in one with the same start date names
//! the built-in value too. This is how an accounting scenario shows a version that starts before
//! the program's accounting begins (a document on such a date is not posted).

use chrono::NaiveDate;
use serde::Serialize;

use crate::error::{Error, Result};
use crate::platform::ledger::norms::{
    NormDef, NormForm, NormVersion, Origin, WithoutVersion, in_force_on, undeclared_norm_text,
};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct NormsEffectiveGetInput {
        code: ["trim", "required", "string"],
        date: ["required", "date"],
    }
}

/// What a date means for a norm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NormDateState {
    /// A version is in force on the date.
    InForce,
    /// No version of a norm that always exists: a reading is the error «… не задано».
    Unset,
    /// No version: the right or duty did not exist on the date («не діє»; «ні» for a switch).
    NotInForce,
}

/// The norm on a date: its state and the version in force with its basis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NormEffective {
    pub code: String,
    pub date: NaiveDate,
    pub state: NormDateState,
    /// One line for the accountant: «8 647,00 — вбудована версія з 01.01.2026, …».
    pub label: String,
    /// The value of the version in force, formatted for the accountant (`8 647,00`, `22 %`, `так`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub value_label: String,
    /// The built-in version with the same start date that an accountant's version overrides.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overrides: Option<String>,
    /// The version in force: the value, the dates, the layer (`origin`), the kind (`status`) and
    /// the fields of the basis (`legalRef` for the article, `act`, `actDate`, `redaction`, `note`).
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub version: Option<NormVersion>,
}

/// The norm `def` on `date`, from its `stored` versions (both layers, withdrawn ones included). The
/// shared computation behind `norms.effective.get` and the rows of `norms.list`.
pub(crate) fn effective_of(
    def: &NormDef,
    stored: &[NormVersion],
    date: NaiveDate,
) -> NormEffective {
    let code = def.code.to_string();
    let day = kernel::format_date_ua(date);
    let Some(version) = in_force_on(stored, date) else {
        let not_in_force =
            def.without_version == WithoutVersion::NotInForce || def.form == NormForm::Switch;
        let (state, label) = if not_in_force {
            (
                NormDateState::NotInForce,
                format!("Норма «{}» на {day} не діє", def.label),
            )
        } else {
            (
                NormDateState::Unset,
                format!("Норму «{}» на {day} не задано", def.label),
            )
        };
        return NormEffective {
            code,
            date,
            state,
            label,
            value_label: String::new(),
            overrides: None,
            version: None,
        };
    };
    let value_label = def.format_value(&version.value);
    let layer = match version.origin {
        Origin::Builtin => "вбудована версія",
        Origin::User => "ваша версія",
    };
    let basis = [version.act.as_str(), version.legal_ref.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let from = kernel::format_date_ua(version.valid_from);
    let mut label = if basis.is_empty() {
        format!("{value_label} — {layer} з {from}")
    } else {
        format!("{value_label} — {layer} з {from}, {basis}")
    };
    // «діє ваша; вбудована — 8 647,00»: the built-in version with the same start date and kind
    let overrides = match version.origin {
        Origin::User => stored
            .iter()
            .find(|v| {
                v.origin == Origin::Builtin
                    && v.valid_from == version.valid_from
                    && v.status == version.status
            })
            .map(|v| def.format_value(&v.value)),
        Origin::Builtin => None,
    };
    if let Some(builtin) = &overrides {
        label.push_str(&format!("; вбудована — {builtin}"));
    }
    NormEffective {
        code,
        date,
        state: NormDateState::InForce,
        label,
        value_label,
        overrides,
        version: Some(version),
    }
}

pub struct NormsEffectiveGet;

impl Query for NormsEffectiveGet {
    const NAME: &'static str = "norms.effective.get";
    /// Anyone who has logged in can read the norms.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Чинна версія норми на дату";
    const DETAILS: &'static str = "Версія бухгалтера перекриває вбудовану тієї самої дати; вилучених і проєктів актів розрахунки не беруть; без версії — state UNSET чи NOT_IN_FORCE.";
    const LABELS: &'static [(&'static str, &'static str)] = &[("code", "Код норми")];
    type Speed = crate::usecase::Fast;
    type Input = NormsEffectiveGetInput;
    type Output = NormEffective;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: NormsEffectiveGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<NormEffective> {
        let def = ctx
            .app()
            .norm_def(&input.code)
            .ok_or_else(|| Error::field("code", undeclared_norm_text(&input.code)))?;
        let stored = ctx.norm_version_rows(Some(&input.code))?;
        let mut out = effective_of(&def, &stored, *input.date);
        // A code of a family is described by the shared description: the answer keeps the code.
        out.code = input.code;
        Ok(out)
    }
}
