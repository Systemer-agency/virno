//! `policy.set {org, validFrom, policy}` sets the accounting policy from the first day of a month
//! and recalculates the derived movements (cost of goods) from that date. The options and checks of
//! the module sections (`policy_checks`) run before the write.

use serde_json::Value;

use super::{PolicyOutput, policy_json};
use crate::accounting::policy::{AccountingPolicy, PolicyWriteExt};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::{Command, InputCtx, Validate};

crate::input! {
    #[derive(Debug)]
    pub struct PolicySetParams {
        org: ["required", "uuid"],
        validFrom: ["required", "date"],
        policy: ["required", "object"],
    }
    objects { policy: PolicyParam }
}

/// The `policy` of `policy.set` (single source): read by the type [`AccountingPolicy`], whose
/// schema is the component `Policy` (the type and the sections the modules declare,
/// `super::policy_schema`). The input check covers the type and the keys the build declares, every
/// error together; what needs the database (the editions written, the checks of the modules) is
/// left to `check_policy`, in the handler.
#[derive(Debug, serde::Deserialize)]
#[serde(transparent)]
pub struct PolicyParam(pub AccountingPolicy);

impl schemars::JsonSchema for PolicyParam {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Policy".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"$ref": "#/components/schemas/Policy"})
    }
}

impl crate::usecase::ParsedObject for PolicyParam {
    /// The structure and the core options by the type.
    fn errors(value: &Value, path: &str) -> Vec<crate::error::FieldError> {
        super::policy_input_errors(None, value, path)
    }

    /// With the build: the options of the core named by their words, the keys it does not
    /// declare too ([`super::policy_input_errors`]).
    fn errors_in(
        value: &Value,
        path: &str,
        ctx: &rpc_kit::InputCtx<'_>,
    ) -> Vec<crate::error::FieldError> {
        super::policy_input_errors(ctx.host::<crate::app::App>(), value, path)
    }
}

/// `{org, validFrom, policy}`; the engine's own type reads the policy object (module settings are
/// kept in it), and every invalid key is reported together.
#[derive(Debug)]
pub struct PolicySetInput {
    pub org: kernel::Id,
    pub valid_from: chrono::NaiveDate,
    pub policy: AccountingPolicy,
}

/// The keys that `policy.get` adds to the policy (`PolicyRecord`: the date of the record in force,
/// the organization, the warnings of the save); they are not keys of the record. `policy.set` drops
/// them from `policy`, so the policy that was read can be changed and sent back (the client and the
/// API tests do this) instead of being rejected for unknown keys, and they are not written into the
/// record.
pub(crate) const RECORD_KEYS: [&str; 3] = ["validFrom", "org", "warnings"];

impl Validate for PolicySetInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let mut p = <PolicySetParams as Validate>::validate(data, ctx)?;
        for key in RECORD_KEYS {
            p.policy.remove(key);
        }
        let PolicyParam(policy) =
            crate::usecase::read_object::<PolicyParam>(&Value::Object(p.policy), "policy")?;
        Ok(PolicySetInput {
            org: *p.org,
            valid_from: *p.valid_from,
            policy,
        })
    }

    fn schema() -> Value {
        <PolicySetParams as Validate>::schema()
    }

    fn objects() -> &'static [crate::usecase::ObjectParam] {
        <PolicySetParams as Validate>::objects()
    }
}

crate::receipt! {
    /// What `policy.set` wrote: the record of the organization from the date, and the
    /// warnings of the save that read other objects.
    pub struct PolicyWritten {
        pub org: kernel::Id,
        pub valid_from: chrono::NaiveDate,
        pub warnings: crate::usecase::Notices,
    }
}

pub struct PolicySet;

impl Command for PolicySet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "policy.set";
    /// The accounting policy (`setup`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::accounting::access::SETUP);
    const DESCRIPTION: &'static str = "Встановлення облікової політики з дати";
    /// The policy takes effect in a locked period.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
    ];
    type Input = PolicySetInput;
    type Output = PolicyWritten;

    fn result_schema() -> Option<serde_json::Value> {
        PolicyOutput::schema()
    }

    /// The saved policy as `policy.get` returns it; with `warnings: [{field, message}]` when
    /// a module check warned (the policy is saved anyway).
    fn respond(&self, done: &PolicyWritten, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        let mut v = policy_json(ctx, &done.org, done.valid_from)?;
        v.record.warnings = done.warnings.notices().clone();
        Ok(serde_json::to_value(v)?)
    }

    fn execute(&self, input: PolicySetInput, ctx: &mut WriteCtx<'_>) -> Result<PolicyWritten> {
        let warnings = ctx.set_policy_with_warnings(&input.org, input.valid_from, &input.policy)?;
        Ok(PolicyWritten {
            org: input.org,
            valid_from: input.valid_from,
            warnings: warnings.into(),
        })
    }
}
