//! The `template` section of the accounting policy (`policy.template.*`, owned by the module's
//! manifest): the options the module adds to an organization's dated policy. The client draws them
//! on the policy form from `meta.policyOptions`; `policy.set` checks every value against its
//! metadata (1001, all fields together) and then runs the checks that modules contribute.
//!
//! * `requirePlace`, «Вимагати місце зберігання в операціях»: an operation without a storage place
//!   is not posted (default `false`: the place is optional). It is an option of the custodian's
//!   internal order, not of the law: it changes no entry.
//!
//! Everything about the option is here: its declaration and typed reading (one structure,
//! [`TemplatePolicy`], is both the metadata of the form and what the module reads) and its check.

use engine::app::Policy;
use engine::notice::Notice;
use engine::policy::PolicySection;
use engine::policy_checks::{PolicyCheckRequest, PolicyChecks, PolicyIssues};
use engine::prelude::*;
use engine::typed::DocFields;

use crate::model::MODULE;
use crate::model::catalogs::TEMPLATE_ITEM;
use crate::rules::notices::TemplateNotice;

/// The option «Вимагати місце зберігання в операціях».
pub const REQUIRE_PLACE: &str = TemplatePolicy::F.require_place.name();

/// The `template` section of the accounting policy: every field is an option on the policy form,
/// and there is a single reader for them ([`TemplatePolicy::from_policy`]).
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "template")]
pub struct TemplatePolicy {
    /// An option of the internal order of the custodian, not a method of accounting: a setting of
    /// the organization without a clause of the order.
    #[field(
        label = "Вимагати місце зберігання в операціях",
        default_value(json!(false)),
        hint = "Операція відповідального зберігання без місця зберігання не проводиться"
    )]
    #[option(org_setting, no_amounts)]
    pub require_place: bool,
}

impl TemplatePolicy {
    /// The options of `org` on `date` (the defaults when the section is not set).
    pub fn of(ctx: &dyn PostingReads, org: &Id, date: Date) -> Result<Self> {
        Self::from_policy(&ctx.policy(org, date)?)
    }

    /// The options of a policy (also of one `policy.set` is about to write).
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<TemplatePolicy>()
    }
}

/// Checks the section before `policy.set` writes it. Requiring a place from an organization that
/// has none would block all of its operations, so the accountant is warned; the policy is still
/// saved, since the places may be added later. A policy check reads through `&dyn PostingReads` and
/// cannot write.
fn check(
    ctx: &dyn PostingReads,
    req: &PolicyCheckRequest<'_>,
    issues: &mut PolicyIssues,
) -> Result<()> {
    // The errors of the section are refused by its reader; no warning from options not saved.
    let Ok(options) = TemplatePolicy::from_policy(req.policy) else {
        return Ok(());
    };
    if options.require_place && ctx.catalog_items(TEMPLATE_ITEM, Some(&req.org))?.is_empty() {
        issues.notice(
            Notice::new(
                TemplateNotice::RequirePlaceWithoutPlaces,
                "В організації ще немає місць зберігання: операції відповідального зберігання не проведуться, доки ви не створите місце в довіднику «Місця зберігання»",
            )
            .at(format!("policy.{MODULE}.{REQUIRE_PLACE}")),
        );
    }
    Ok(())
}

/// Declares the option and contributes its check.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The option is not a clause of the order: no number.
    m.policy(Policy::typed::<TemplatePolicy>(|_, f| f.into()));
    // A contribution to an extension point of the core: `PolicyChecks` is `Many`, the core owns it,
    // and `policy.set` runs every contribution in module order. The module does not call the core,
    // and the core does not know the module.
    m.contribute::<PolicyChecks>(check);
}
