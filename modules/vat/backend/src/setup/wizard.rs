//! The `vat.setup` step of the «Нове підприємство» wizard (`org.create`). It takes the registration
//! amount ΣНакл of п. 200¹.3 ПКУ at the date of the opening balances, as shown in the electronic
//! cabinet. This is not money on an account and gives no entry: it is the starting value of the
//! limit for registering tax invoices in ЄРПН ([`crate::sea`]). The tab also asks for the date of
//! registration as a VAT payer. The core writes it into the first «Податковий статус»
//! ([`SetupStep::vat_registration`]; the status is the only source of the date), and a payer
//! registered for less than 12 reporting months gets no ΣОвердрафт until the quarter after the 12th
//! month (п. 200¹.3 ПКУ, [`crate::sea::overdraft_from`]).
//!
//! The same tab takes the share of the taxable supplies of the previous year (п. 199.2 ПКУ). A
//! payer that starts in the program has no supplies of that year in the database, so the share
//! under ст. 199 for mixed-use purchases is entered. The step writes it into the VAT section of the
//! accounting policy from the start of accounting (`vat.previousYearShare` for the year before the
//! start, [`crate::model::policy`]), where it can be changed later.
//!
//! # Draft part (`draft.modules.vat`, camelCase JSON)
//!
//! ```jsonc
//! {
//!   "registrationDate": "2020-01-01", // registration as a VAT payer (into «Податковий статус»)
//!   "seaBalance": "50000",            // ΣНакл at the date of the opening balances
//!   "previousYearShare": "30"         // share of the taxable supplies of the previous year, %
//! }
//! ```

use engine::notice::Notice;
use engine::prelude::*;
use engine::setup::DraftDate;
use serde_json::Map;

use crate::rules::VatNotice;

/// Path of the amount in the draft.
const SEA_PATH: &str = "draft.modules.vat.seaBalance";
/// Path of the VAT registration date in the draft.
const REGISTRATION_PATH: &str = "draft.modules.vat.registrationDate";
/// Path of the previous year's share in the draft.
const SHARE_PATH: &str = "draft.modules.vat.previousYearShare";

/// The step `vat.setup` of `org.create`.
pub struct VatSetup;

/// The part `draft.modules.vat` (the header of this file), one source: the schema of
/// `OrgSetupDraft` for it, the check of the draft and what the step reads are this type.
#[derive(serde::Deserialize, schemars::JsonSchema, Default)]
#[schemars(inline, title = "ПДВ: реєстрація і ΣНакл")]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub(crate) struct VatPart {
    /// Дата реєстрації платником ПДВ (у перший «Податковий статус»)
    #[schemars(with = "Option<engine::usecase::refs::Date>")]
    registration_date: Option<Date>,
    /// ΣНакл на дату залишків з електронного кабінету (п. 200¹.3 ПКУ)
    sea_balance: Option<Amount>,
    /// Частка оподатковуваних операцій попереднього року, % (п. 199.2 ПКУ)
    previous_year_share: Option<VatShareValue>,
}

/// The texts of the accountant under the fields of the tab (the client shows them as they are).
impl engine::usecase::ParsedObject for VatPart {
    const TEXTS: &'static [(&'static str, &'static str)] = &[
        (
            "registrationDate",
            "Некоректна дата реєстрації платником ПДВ",
        ),
        ("seaBalance", "Некоректна сума ΣНакл"),
        (
            "previousYearShare",
            "Частка оподатковуваних операцій за попередній рік — число від 0 до 100 %",
        ),
    ];
}

/// A share as the wizard passes it: a string or a number.
#[derive(serde::Deserialize, schemars::JsonSchema, Clone)]
#[schemars(inline)]
#[serde(untagged)]
enum VatShareValue {
    Text(String),
    Number(serde_json::Number),
}

impl VatShareValue {
    /// The value in the form the VAT section of the policy reads (`vat.previousYearShare`); `None`
    /// for blank text.
    fn value(&self) -> Option<Value> {
        match self {
            VatShareValue::Text(s) if s.trim().is_empty() => None,
            VatShareValue::Text(s) => Some(Value::String(s.clone())),
            VatShareValue::Number(n) => Some(Value::Number(n.clone())),
        }
    }
}

impl SetupStep for VatSetup {
    fn code(&self) -> &str {
        "vat.setup"
    }

    /// `draft.modules.vat` (the header of this file): [`VatPart`].
    fn part(&self) -> Option<engine::setup::SetupPart> {
        Some(engine::setup::SetupPart::of::<VatPart>(
            crate::model::MODULE,
        ))
    }

    fn order(&self) -> u32 {
        // After the organization (10) and the opening balances (70), before the lock (90).
        75
    }

    /// The date of the registration as a VAT payer of the part (`modules.vat.registrationDate`):
    /// the core writes it into the first «Податковий статус» (a wrong date is this step's
    /// error).
    fn vat_registration(&self, draft: &Map<String, Value>) -> Option<DraftDate> {
        let part = engine::setup::module_part_as::<VatPart>(draft, crate::model::MODULE)?;
        Some(DraftDate {
            date: part.registration_date?,
            path: REGISTRATION_PATH.to_string(),
        })
    }

    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        // The date itself is the status's (the core step `tax_status`, the step `fop.setup`).
        let Some(m) = draft.module_as::<VatPart>(crate::model::MODULE)? else {
            return Ok(());
        };
        save_share(ctx, draft, state, m.previous_year_share.as_ref())?;
        let Some(amount) = m.sea_balance.filter(|a| !a.is_zero()) else {
            return Ok(());
        };
        if !draft.vat_payer {
            state.notice(
                Notice::new(
                    VatNotice::SetupSeaNotPayer,
                    "ΣНакл не збережено: організація не є платником ПДВ",
                )
                .at(SEA_PATH),
            );
            return Ok(());
        }
        let org = state.org()?;
        crate::sea::save_opening(ctx, &org, draft.opening, amount)
    }
}

/// Writes the previous year's share into the VAT section of the policy from the start of
/// accounting; the year is the one before the start.
fn save_share(
    ctx: &mut WriteCtx<'_>,
    draft: &SetupDraft,
    state: &mut SetupState,
    share: Option<&VatShareValue>,
) -> Result<()> {
    let Some(share) = share.and_then(VatShareValue::value) else {
        return Ok(());
    };
    if !draft.vat_payer {
        state.notice(
            Notice::new(
                VatNotice::SetupShareNotPayer,
                "Частку оподатковуваних операцій не збережено: організація не є платником ПДВ",
            )
            .at(SHARE_PATH),
        );
        return Ok(());
    }
    let org = state.org()?;
    let mut policy = ctx.policy(&org, draft.start)?;
    let mut section = serde_json::Map::new();
    section.insert(crate::model::policy::SHARE_OPTION.into(), share);
    section.insert(
        crate::model::policy::SHARE_YEAR_OPTION.into(),
        json!(chrono::Datelike::year(&draft.start) - 1),
    );
    policy.merge_json(crate::model::MODULE, Value::Object(section));
    // Reads the share as the module does, so that its errors are reported on the wizard's field.
    if let Err(Error::Validation { messages }) =
        crate::model::policy::VatPolicy::from_policy(&policy)
    {
        let errors = messages
            .into_iter()
            .map(|e| FieldError::new(SHARE_PATH, e.message))
            .collect();
        return Error::check(errors);
    }
    let warnings = ctx
        .set_policy_with_warnings(&org, draft.start, &policy)
        .map_err(|e| e.with_field_prefix("draft"))?;
    // Policy warnings keep their catalogue codes (`policy.set`, the module's check); only the path
    // moves under the draft.
    state.forward("draft", warnings);
    Ok(())
}
