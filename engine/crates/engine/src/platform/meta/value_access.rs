//! `enum` values that need a permission ([`EnumValue::requires`]): only someone who may post a
//! «Виплата зарплати» can choose «Виплата заробітної плати» on «Списання з банківського рахунку»,
//! so the treasurer cannot pay salaries around it.
//!
//! - **Form state** (`fieldStates.<field>`): the value is left out of `options` and listed in
//!   `disabledOptions` with the rejection text, so the option is shown disabled with the reason,
//!   like every action the caller sees but may not perform (the same text).
//! - **Write** (`doc.save`, `doc.post`, import drafts): a header holding the value is rejected with
//!   1007 `NO_PERMISSION` for the permission, naming the field and the value. Acting as «Система»
//!   (reposting a range, closing) is not rejected: the system view has every permission.
//!
//! The permission is the action on documents of every type with the capability; the caller needs it
//! on one of them. A build without such a type does not restrict the value.

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::fields::Row;
use crate::meta::{EnumValue, FieldMeta};
use crate::platform::access::PermCode;
use crate::platform::api::access::refusal;

use super::field_states::{FieldState, FieldStates, narrow};

/// The permission for `ev` that the caller of `ctx` lacks. `None` means the caller may choose the
/// value (or it needs no permission, or the build has no type with its capability).
fn missing(ctx: &ReadCtx<'_>, ev: &EnumValue) -> Option<PermCode> {
    let r = ev.requires.as_ref()?;
    let perms: Vec<PermCode> = ctx
        .app()
        .documents_with(r.capability.clone())
        .iter()
        .map(|t| PermCode::document(t, r.action))
        .collect();
    let view = ctx.access();
    if perms.iter().any(|p| view.can_code(p)) {
        return None;
    }
    perms.into_iter().next()
}

/// The header value of the field `f`, as text.
fn value_of(f: &FieldMeta, header: &Row) -> Option<String> {
    header
        .get(&f.name)
        .filter(|v| !crate::validation::blank(Some(v)))
        .and_then(|v| crate::meta::string_form(v).map(|c| c.into_owned()))
}

/// `fieldStates` of the header fields `fields` of an instance for the values the caller may not
/// choose: `options` without them (the current value stays readable) and `disabledOptions` with the
/// reason for each.
pub(crate) fn states(ctx: &ReadCtx<'_>, fields: &[FieldMeta], header: &Row, out: &mut FieldStates) {
    for f in fields.iter().filter(|f| !f.hidden) {
        let Some(values) = &f.enum_values else {
            continue;
        };
        if !values.iter().any(|v| v.requires.is_some()) {
            continue;
        }
        let current = value_of(f, header);
        let mut disabled = indexmap::IndexMap::new();
        let mut offered = Vec::new();
        for v in values {
            match missing(ctx, v) {
                Some(p) => {
                    let reason = refusal::no_permission(ctx.access(), None, Some(&p)).to_string();
                    disabled.insert(v.value.clone(), reason);
                    if current.as_deref() == Some(v.value.as_str()) {
                        offered.push(v.value.clone());
                    }
                }
                None => offered.push(v.value.clone()),
            }
        }
        if disabled.is_empty() {
            continue;
        }
        narrow(
            out,
            f.name.clone(),
            FieldState {
                options: Some(offered),
                disabled_options: Some(disabled),
                ..FieldState::default()
            },
        );
    }
}

/// Rejects a write whose header holds a value of `fields` that the caller may not choose (see the
/// module docs).
pub(crate) fn check_write(ctx: &ReadCtx<'_>, fields: &[FieldMeta], header: &Row) -> Result<()> {
    for f in fields {
        let Some(code) = value_of(f, header) else {
            continue;
        };
        let Some(ev) = f.enum_values.iter().flatten().find(|e| e.value == code) else {
            continue;
        };
        if let Some(p) = missing(ctx, ev) {
            return Err(refusal::no_permission_because(
                ctx.access(),
                None,
                &p,
                &format!(
                    "Поле «{}»: значення «{}» потребує цього права",
                    f.label, ev.label
                ),
            ));
        }
    }
    Ok(())
}
