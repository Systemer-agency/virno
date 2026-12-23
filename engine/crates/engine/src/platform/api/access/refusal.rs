//! The 1007 `FORBIDDEN` rejection for a user without a permission: `reason: NO_PERMISSION` with the
//! permission, its object and action, the caller's roles and the database roles that grant it, plus
//! the Ukrainian text that the interface and agents show as is («Немає права «Проведення» для
//! документів «Списання з рахунку». Ваші ролі: …»).
//!
//! The rejection names the kind of the object and the roles (the schema), never the number, sum or
//! counterparty of a document.

use serde_json::{Value, json};

use crate::error::{AuthErrorKind, Error};
use crate::platform::access::{AccessView, PermCode, RoleRef};

/// The kind of a permission in the genitive case, for «для {kind} «{object}»».
fn kind_genitive(kind: &str) -> Option<&'static str> {
    match kind {
        "document" => Some("документів"),
        "catalog" => Some("довідника"),
        "report" => Some("звіту"),
        "processor" => Some("обробки"),
        "regform" => Some("форми звітності"),
        _ => None,
    }
}

fn quoted(roles: &[RoleRef]) -> String {
    roles
        .iter()
        .map(|r| format!("«{}»", r.label))
        .collect::<Vec<_>>()
        .join(", ")
}

fn plain(roles: &[RoleRef]) -> String {
    roles
        .iter()
        .map(|r| r.label.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

fn refs(roles: &[RoleRef]) -> Value {
    Value::Array(
        roles
            .iter()
            .map(|r| json!({"code": r.code, "label": r.label}))
            .collect(),
    )
}

/// The ending of every message: who the caller is and who grants the permission.
fn tail(view: &AccessView, granted: &[RoleRef]) -> String {
    let mine = view.roles();
    let gives = match granted {
        [] => "Жодна роль бази цього права не дає".to_string(),
        [one] => format!("Право дає роль {}", quoted(std::slice::from_ref(one))),
        many => format!("Право дають ролі {}", quoted(many)),
    };
    format!(
        "Ваші ролі: {}. {gives}. Зверніться до адміністратора бази.",
        plain(mine)
    )
}

/// The text without the permission: a user without roles sees only that.
const NO_ROLES: &str = "Вам ще не надано прав у цій базі. Зверніться до адміністратора бази.";

/// «для жодного {виду}»: the kind of a permission with a place (`document:{id}:POST`) the caller
/// has for no object at all.
fn kind_none(kind: &str) -> String {
    match kind {
        "document" => "жодного типу документів".into(),
        "catalog" => "жодного довідника".into(),
        "report" => "жодного звіту".into(),
        "processor" => "жодної обробки".into(),
        "regform" => "жодної форми звітності".into(),
        "owner" => "жодного документа чи довідника".into(),
        other => format!("жодного об'єкта виду «{other}»"),
    }
}

/// The message for a permission with a placeholder (`document:{id}:POST`) that the caller has for
/// no object of its kind (the API description for its caller): «Немає права «Проведення» для
/// жодного типу документів. Ваші ролі: …. Право дають ролі …. Зверніться до адміністратора бази.»
/// `granted` holds the database roles that grant it for at least one object.
pub fn no_permission_on_any(
    view: &AccessView,
    kind: &str,
    action_label: &str,
    granted: &[RoleRef],
) -> String {
    if view.roles().is_empty() {
        return NO_ROLES.to_string();
    }
    format!(
        "Немає права «{action_label}» для {}. {}",
        kind_none(kind),
        tail(view, granted)
    )
}

/// The 1007 `NO_PERMISSION` rejection of `view` for permission `p`. `None` means no permission of
/// this access covers the call (a dependent row whose owner is of another kind than the access
/// names), so only a role with every permission may make it.
pub fn no_permission(view: &AccessView, method: Option<&str>, p: Option<&PermCode>) -> Error {
    refusal(view, method, p, None)
}

/// [`no_permission`] for a permission that only the data of the call require, with a sentence
/// explaining why after the permission name: «Немає права «Версія норми в закритому періоді».
/// Версія зачіпає закриті місяці …. Ваші ролі: …» (the closed months that a version of a norm
/// touches).
pub fn no_permission_because(
    view: &AccessView,
    method: Option<&str>,
    p: &PermCode,
    because: &str,
) -> Error {
    refusal(view, method, Some(p), Some(because))
}

fn refusal(
    view: &AccessView,
    method: Option<&str>,
    p: Option<&PermCode>,
    because: Option<&str>,
) -> Error {
    let granted = view.granted_by(p);
    let info = p.and_then(|p| view.catalog().index(p).and_then(|i| view.catalog().perm(i)));
    let (what, permission, object, action) = match (p, info) {
        (Some(_), Some(i)) => {
            let what = match (kind_genitive(&i.kind), i.action.is_some()) {
                (_, false) => format!("Немає права «{}»", i.action_label),
                (Some(kind), true) => format!(
                    "Немає права «{}» для {kind} «{}»",
                    i.action_label, i.object_label
                ),
                (None, true) => {
                    format!("Немає права «{}» для «{}»", i.action_label, i.object_label)
                }
            };
            (
                what,
                json!(i.code.as_str()),
                json!({"kind": i.kind, "code": i.object, "label": i.object_label}),
                json!({"code": i.action, "label": i.action_label}),
            )
        }
        // A code outside the catalog (a type the build lacks): only `*` has it.
        (Some(p), None) => (
            format!("Немає права «{}»", p.as_str()),
            json!(p.as_str()),
            Value::Null,
            Value::Null,
        ),
        (None, _) => (
            match method {
                Some(m) => format!(
                    "Метод «{m}» ще не має власного права: поки його виконує лише роль з усіма правами"
                ),
                None => "Дію поки виконує лише роль з усіма правами".to_string(),
            },
            json!("*"),
            Value::Null,
            Value::Null,
        ),
    };
    let what = match because {
        Some(b) => format!("{what}. {b}"),
        None => what,
    };
    let message = if view.roles().is_empty() {
        match because {
            Some(b) => format!("{b}. {NO_ROLES}"),
            None => NO_ROLES.to_string(),
        }
    } else {
        format!("{what}. {}", tail(view, &granted))
    };
    let mut data = json!({
        "reason": "NO_PERMISSION",
        "permission": permission,
        "roles": refs(view.roles()),
        "grantedBy": refs(&granted),
    });
    if let Some(m) = method {
        data["method"] = json!(m);
    }
    if !object.is_null() {
        data["object"] = object;
        data["action"] = action;
    }
    Error::Auth {
        kind: AuthErrorKind::Forbidden,
        message,
        data: Some(data),
    }
}
