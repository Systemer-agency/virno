//! Registration of forms by modules:
//! `m.contribute::<RegForms>(regforms::registry::form(FormPackage, fill_fn))`.
//!
//! A registration is a contribution to this crate's extension point [`RegForms`] (`Many`), so every
//! [`engine::App`] sees exactly the forms of the modules it was built with, and a test application
//! with its own fill function never sees the registrations of another one. The filled values of any
//! form (a preview of the data, no XML) come from the single read-only method
//! `regforms.values.get {form, …}` ([`crate::usecases::values_get`]); `regforms.form.list` names
//! the module of each form.

use std::sync::Arc;

use engine::app::{BuildView, Contribution, Many, Point};
use engine::platform::acting::ModuleScope;
use engine::platform::declare::{Check, Findings, Mode};
use engine::{Error, ReadCtx, Result};

use crate::audience::FormArea;
use crate::package::{FillRequest, Filled, FormPackage};

/// The fill function of a form: computes the values from the books. Must not write.
pub type FillFn = Arc<dyn Fn(&ReadCtx<'_>, &FillRequest) -> Result<Filled> + Send + Sync>;

/// What a module contributes to [`RegForms`]: the package of the form and its fill function.
pub struct FormDecl {
    pub package: FormPackage,
    pub fill: FillFn,
}

/// The extension point for the forms of the DPS and Derzhstat (`Many`), declared by
/// [`crate::RegformsModule`]: problems of a package are D10, a code given twice is D02.
pub struct RegForms;

// surface: the point RegForms: the extension point for the forms of the DPS and Derzhstat (`Many`),
// declared by [`crate::RegformsModule`]
impl Point for RegForms {
    type Item = FormDecl;
    type Arity = Many;
    const NAME: &'static str = "regforms";

    /// The fill function (and the package's rule of periods, [`FormPackage::files_period`]) runs as
    /// the module that contributed the form, whoever fills it (`regforms.values.get`, the XML
    /// build, a module that reads the values), because it reads the tables of that module (the
    /// module table guard).
    fn scoped(item: Arc<FormDecl>, scope: ModuleScope) -> Arc<FormDecl> {
        let fill = Arc::clone(&item.fill);
        let mut package = item.package.clone();
        // The module's rule of periods also runs as the module.
        package.owner = Some(scope);
        Arc::new(FormDecl {
            package,
            fill: Arc::new(move |ctx, request| scope.run(|| fill(ctx, request))),
        })
    }

    fn verify(items: &[Contribution<FormDecl>], _view: &BuildView<'_>, out: &mut Findings) {
        for (i, c) in items.iter().enumerate() {
            let code = &c.item().package.code;
            for p in c.item().package.problems() {
                out.add(
                    Check::D10,
                    c.module(),
                    format!("form:{code}"),
                    format!("форма «{code}»: {p}"),
                );
            }
            // A form filed with this one that the build does not have: the package would lack its
            // file (`service::build` refuses to export it). It is reported as a problem, and the
            // declarations of the full application accept none (`server/tests/it/declarations.rs`).
            for linked in &c.item().package.linked {
                if !items.iter().any(|x| &x.item().package.code == linked) {
                    out.add_in(
                        Check::D10,
                        Mode::Report,
                        c.module(),
                        format!("form:{code}"),
                        format!("форма «{code}»: пов'язану форму «{linked}» не зареєстровано"),
                    );
                }
            }
            if let Some(first) = items[..i].iter().find(|x| &x.item().package.code == code) {
                out.add(
                    Check::D02,
                    c.module(),
                    format!("form:{code}"),
                    format!(
                        "форму «{code}» оголошено двічі: модулями «{}» і «{}»",
                        first.module(),
                        c.module()
                    ),
                );
            }
        }
    }
}

/// The extension point for the tabs of «Регламентована звітність» on which modules place their
/// forms (`m.contribute::<FormAreas>(area)`; `Many`, one per module: a second one is D02).
pub struct FormAreas;

// surface: the point FormAreas: the extension point for the tabs of «Регламентована звітність» on
// which modules place their forms (`m.contribute::<FormAreas>(area)`)
impl Point for FormAreas {
    type Item = FormArea;
    type Arity = Many;
    const NAME: &'static str = "regform_areas";

    fn verify(items: &[Contribution<FormArea>], _view: &BuildView<'_>, out: &mut Findings) {
        for (i, c) in items.iter().enumerate() {
            if items[..i].iter().any(|x| x.module() == c.module()) {
                out.add(
                    Check::D02,
                    c.module(),
                    format!("point:{}", Self::NAME),
                    format!(
                        "вкладку форм звітності модуля «{}» оголошено двічі",
                        c.module()
                    ),
                );
            }
        }
    }
}

/// A form of the application and the module that contributed it.
pub struct RegisteredForm {
    pub form: Arc<FormDecl>,
    /// Code of the module that registered it.
    pub module: String,
}

impl std::ops::Deref for RegisteredForm {
    type Target = FormDecl;

    fn deref(&self) -> &FormDecl {
        &self.form
    }
}

impl std::fmt::Debug for RegisteredForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegisteredForm")
            .field("code", &self.package.code)
            .field("module", &self.module)
            .finish()
    }
}

/// The registered form of a contribution.
fn registered(c: &Contribution<FormDecl>) -> Arc<RegisteredForm> {
    Arc::new(RegisteredForm {
        form: Arc::clone(c.item_arc()),
        module: c.module().as_str().to_string(),
    })
}

/// A contribution to [`RegForms`]: the form `package` with its fill function.
pub fn form<F>(package: FormPackage, fill: F) -> FormDecl
where
    F: Fn(&ReadCtx<'_>, &FillRequest) -> Result<Filled> + Send + Sync + 'static,
{
    FormDecl {
        package,
        fill: Arc::new(fill),
    }
}

/// The registration of form `code` in the application of `ctx`.
pub fn find(ctx: &dyn engine::BoundedReads, code: &str) -> Option<Arc<RegisteredForm>> {
    ctx.contributions::<RegForms>()
        .iter()
        .find(|c| c.item().package.code == code)
        .map(registered)
}

/// The registration of `code` or a «not found» error naming the registered forms.
pub fn require(ctx: &dyn engine::BoundedReads, code: &str) -> Result<Arc<RegisteredForm>> {
    find(ctx, code).ok_or_else(|| {
        let known: Vec<String> = all(ctx).iter().map(|f| f.package.code.clone()).collect();
        let hint = if known.is_empty() {
            "У застосунку не зареєстровано жодної форми звітності".to_string()
        } else {
            format!("Доступні форми: {}", known.join(", "))
        };
        Error::not_found(
            "regform",
            code,
            format!("Форму звітності {code} не зареєстровано. {hint}"),
        )
    })
}

/// The registered version of the form `code` that applies to `period`: forms of one report share
/// `C_DOC` and `C_DOC_SUB` (the first six characters of the code, `J05001`) and differ in
/// `C_DOC_VER` (J0500110 → J0500111). A version applies to the reporting periods between its
/// `valid_from` and `valid_to`. `None` when no registered version of the report applies.
pub fn version_for(
    ctx: &ReadCtx<'_>,
    code: &str,
    period: &crate::ReportPeriod,
) -> Option<Arc<RegisteredForm>> {
    let family = code.get(..6)?;
    all(ctx)
        .into_iter()
        .filter(|f| f.package.code.get(..6) == Some(family))
        .find(|f| f.package.applies_to(period).is_ok())
}

/// The tab the module `module` placed its forms on (its contribution to [`FormAreas`]).
pub fn area_of(ctx: &dyn engine::BoundedReads, module: &str) -> Option<FormArea> {
    ctx.contributions::<FormAreas>()
        .iter()
        .find(|c| c.module().as_str() == module)
        .map(|c| c.item().clone())
}

/// Every registered form, in registration order.
pub fn all(ctx: &dyn engine::BoundedReads) -> Vec<Arc<RegisteredForm>> {
    ctx.contributions::<RegForms>()
        .iter()
        .map(registered)
        .collect()
}
