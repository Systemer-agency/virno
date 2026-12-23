//! `ui.target.resolve {targets}` — resolves interface targets. For each screen named as data it
//! says whether it exists, whether the caller may open it (the menu rule), its label and its link
//! `/#/open?t=…`; for an unavailable one, the reason and the roles that give the right, as
//! `api.method` does. It only reads, so a «Лише читання» token can call it.

use serde::Serialize;
use serde_json::Value;

use crate::error::{Error, FieldError, PointerForm, Result};
use crate::platform::api::target::resolve::{Resolved, Resolver};
use crate::platform::api::target::{MAX_TARGETS, Target};
use crate::usecase::{InputCtx, Query, Validate, result_schema_of};

crate::input! {
    #[derive(Debug)]
    pub struct UiTargetResolveInput {
        targets: ["required", "not_empty_list"],
        org: "uuid",
    }
}

/// The params of `ui.target.resolve`: the targets, each checked against its kind with every problem
/// reported at once (`targets[1].type`), and the organization whose menu decides `shown`.
#[derive(Debug)]
pub struct UiTargetResolveParams {
    pub targets: Vec<Target>,
    pub org: Option<kernel::Id>,
    /// The target problems, reported in one 1001 together with any `org` problem, which only the
    /// database can detect (an organization that does not exist).
    pending: Vec<FieldError>,
}

impl Validate for UiTargetResolveParams {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        // Collects all problems at once: of the params, of the count and of each target.
        let mut errors: Vec<FieldError> = Vec::new();
        let mut shape = true;
        match <UiTargetResolveInput as Validate>::validate(data.clone(), ctx) {
            Ok(_) => {}
            Err(Error::Validation { messages }) => {
                shape = false;
                errors.extend(messages);
            }
            Err(e) => return Err(e),
        }
        let list: &[Value] = match data.get("targets").and_then(Value::as_array) {
            Some(list) => list,
            None => &[],
        };
        if list.len() > MAX_TARGETS {
            shape = false;
            errors.push(FieldError::new(
                "targets",
                format!(
                    "Не більше {MAX_TARGETS} цілей за виклик, передано {}",
                    list.len()
                ),
            ));
        }
        let mut targets = Vec::with_capacity(list.len().min(MAX_TARGETS));
        for (i, v) in list.iter().take(MAX_TARGETS).enumerate() {
            match Target::parse(v, ctx.app()) {
                Ok(t) => targets.push(t),
                Err(found) => errors.extend(found.into_iter().map(|e| of_item(e, i))),
            }
        }
        // The shape of the params is wrong, so there is nothing to look up in the database.
        if !shape {
            return Err(Error::Validation { messages: errors });
        }
        let org = match data.get("org").and_then(Value::as_str) {
            Some(text) => Some(
                kernel::Id::parse(text)
                    .map_err(|_| Error::field("org", "Поле «Організація»: некоректний id"))?,
            ),
            None => None,
        };
        Ok(UiTargetResolveParams {
            targets,
            org,
            pending: errors,
        })
    }

    fn schema() -> Value {
        <UiTargetResolveInput as Validate>::schema()
    }
}

/// A problem of the target `i` with its path in the params and its number in the message.
fn of_item(e: FieldError, i: usize) -> FieldError {
    let field = if e.field.is_empty() {
        format!("targets[{i}]")
    } else {
        format!("targets[{i}].{}", e.field)
    };
    let message = format!("Ціль {}: {}", i + 1, lowercase_first(&e.message));
    FieldError {
        pointer: Some(PointerForm::Params.pointer(&field)),
        field,
        message,
        ..e
    }
}

fn lowercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// `ui.target.resolve`.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct TargetResolution {
    /// One per target, in the order asked.
    pub items: Vec<Resolved>,
    /// The organization whose menu `shown` follows; absent if none was given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub org: Option<String>,
    /// What the answer leaves to the caller: the server address to put before `link` and, without
    /// `org`, the unchecked menu of the organization.
    pub notes: Vec<String>,
}

/// `notes`: `link` is a path of the server.
const LINK_NOTE: &str = "link — шлях від адреси сервера (тієї, де /rpc чи канал агентів): адресу сервера додає викликач; без адреси (агент говорить з програмою через процес, а не за адресою) назвіть людині екран за label";

/// `notes` without `org`.
const NO_ORG_NOTE: &str = "Організацію не задано (org): чи є екран у меню організації (профіль ФОП, без виробництва…), не перевірено — shown немає";

pub struct UiTargetResolve;

impl Query for UiTargetResolve {
    const NAME: &'static str = "ui.target.resolve";
    /// Anyone who has logged in to the database; the answer says what each target is for that
    /// caller.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Посилання на екрани";
    const DETAILS: &'static str = "Ціль — екран як дані {kind, …} (схема Target), до 50. Для кожної: exists, available (права, як у меню), label, link (/#/open?t=…, адресу сервера додає викликач); недоступна — reason і need {permission, grantedBy}, як api.method. З org — shown і hiddenHint: чи є екран у меню цієї організації (прихований профілем — не відмова). Посилань не складайте самі.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("targets", "Цілі"), ("org", "Організація")];
    const SINCE: &'static str = crate::usecase::API_NEXT;
    type Speed = crate::usecase::Fast;
    type Input = UiTargetResolveParams;
    type Output = TargetResolution;

    fn result_schema() -> Option<Value> {
        result_schema_of::<TargetResolution>()
    }

    fn execute(
        &self,
        input: UiTargetResolveParams,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<TargetResolution> {
        // Collects all field problems at once: of the targets and of the organization.
        let mut errors = input.pending;
        let resolver = match Resolver::new(ctx, input.org.as_ref()) {
            Ok(r) => Some(r),
            Err(Error::Validation { messages }) => {
                errors.extend(messages);
                None
            }
            Err(e) => return Err(e),
        };
        Error::check(errors)?;
        let Some(mut resolver) = resolver else {
            return Err(Error::field("org", "Організацію не знайдено"));
        };
        let items = input
            .targets
            .iter()
            .map(|t| resolver.resolve(t))
            .collect::<Result<Vec<_>>>()?;
        let mut notes = vec![LINK_NOTE.to_string()];
        if input.org.is_none() {
            notes.push(NO_ORG_NOTE.to_string());
        }
        Ok(TargetResolution {
            items,
            org: input.org.map(|o| o.to_string()),
            notes,
        })
    }
}
