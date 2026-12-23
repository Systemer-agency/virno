//! The `regform` object kind of the permission catalog: every form a module contributes to
//! [`RegForms`] is an object `regform:<код>` with the actions `VIEW`, `EXPORT`, `SET_STATUS`. This
//! crate declares the kind (`CoreBuilder::access_kind` in `register_core`): a module's type gives
//! it no `CoreBuilder`, so a module cannot add a kind.
//!
//! **A form's section** is the one where the forms screen of its module is ([`crate::screen`]: VAT
//! `vat`, payroll `payroll`, local taxes `localtax`, closing `closing`): its `VIEW` goes to
//! `<S>_view`, and `EXPORT` and `SET_STATUS` to `<S>_work`. The forms of a module without its own
//! screen (the financial statements, the forms of an entrepreneur, 9-ЗЕЗ of trade) go to the
//! section of the all-forms screen, «Звітність».

use engine::access::{KindAction, KindObject, Level, ObjectKind, PermCode};
use engine::app::BuildView;
use engine::usecase::ObjectRef;
use engine::{ReadCtx, Result};

use crate::registry::RegForms;

/// The method of the forms screens (`ProcessorMeta::method`): a processor with this method is a
/// screen of [`crate::screen`] in the section of its module.
const SCREEN_METHOD: &str = "regforms.form.list";

/// The action «Перегляд»: the list, the preview and the values of a form, its submissions.
pub const VIEW: &str = "VIEW";
/// The action «Вивантаження»: the XML of a form written into the journal of submissions.
pub const EXPORT: &str = "EXPORT";
/// The action «Зміна стану»: a submission accepted or rejected by the DPS.
pub const SET_STATUS: &str = "SET_STATUS";

/// The kind «Форма звітності» (`regform:<код форми>:<ДІЯ>`).
pub static REGFORM: ObjectKind = ObjectKind::new(
    "regform",
    "Форма звітності",
    &[
        KindAction {
            code: VIEW,
            label: "Перегляд",
            level: Level::View,
        },
        KindAction {
            code: EXPORT,
            label: "Вивантаження",
            level: Level::Work,
        },
        KindAction {
            code: SET_STATUS,
            label: "Зміна стану",
            level: Level::Work,
        },
    ],
    &[(EXPORT, VIEW), (SET_STATUS, VIEW)],
    forms_by_area,
);

/// The forms of the build, each with the module that contributed it and the sections of that
/// module's forms screens (if it has none, the section of the all-forms screen).
fn forms_by_area(view: &BuildView<'_>) -> Vec<KindObject> {
    let screens: Vec<(&str, &str)> = view
        .processors()
        .filter(|p| p.method.as_deref() == Some(SCREEN_METHOD))
        .map(|p| (p.module(), p.section.as_str()))
        .collect();
    let sections_of = |module: &str| -> Vec<String> {
        let mut out: Vec<String> = screens
            .iter()
            .filter(|(m, _)| *m == module)
            .map(|(_, s)| s.to_string())
            .collect();
        out.sort();
        out.dedup();
        out
    };
    let common = sections_of(crate::MODULE);
    view.contributions::<RegForms>()
        .iter()
        .map(|c| {
            let module = c.module();
            let own = sections_of(module.as_str());
            KindObject {
                code: c.item().package.code.clone(),
                label: c.item().package.title.clone(),
                module,
                sections: if own.is_empty() { common.clone() } else { own },
            }
        })
        .collect()
}

/// The permission `action` on the form `code`.
pub fn perm(code: &str, action: &str) -> PermCode {
    PermCode::object(&REGFORM, code, action)
}

/// Whether the caller of `ctx` may do `action` with the form `code` (the filters of the methods
/// that list forms without naming one: `regforms.form.list`, `regforms.submission.list`,
/// `regforms.documents.export`).
pub fn can(ctx: &dyn engine::InteractiveReads, code: &str, action: &str) -> bool {
    ctx.access().can_code(&perm(code, action))
}

/// The form of a submission (`Target::Via` of `regforms.submission.download` and
/// `regforms.submission.setStatus`): the main form of its package, since these methods act on the
/// whole package. `None` if there is no such submission (the method returns 1004).
pub fn submission_form(ctx: &ReadCtx<'_>, id: &str) -> Result<Option<ObjectRef>> {
    let Ok(id) = kernel::Id::parse(id) else {
        return Ok(None);
    };
    Ok(crate::journal::get(ctx, &id)?.map(|s| ObjectRef::Object(s.package_form)))
}
