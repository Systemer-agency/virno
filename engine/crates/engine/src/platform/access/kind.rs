//! A kind of object that a platform crate adds to the permission catalog, such as the forms of
//! reporting (`regform`) of `regforms`. A module's type gives it no [`CoreBuilder`], so it cannot
//! add a kind. The actions of a kind are strings, which `build` checks against its [`KindAction`]s
//! (D05).

use crate::app::CoreBuilder;
use crate::platform::app::BuildView;
use crate::platform::manifest::ModuleId;

use super::perm::Level;

/// An action of an object kind: its code, label and the brick level it goes to.
#[derive(Debug, Clone, Copy)]
pub struct KindAction {
    pub code: &'static str,
    pub label: &'static str,
    pub level: Level,
}

/// An object of a kind: its code, label, owning module and the sections whose section bricks
/// include it (where its screen is).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KindObject {
    pub code: String,
    pub label: String,
    pub module: ModuleId,
    pub sections: Vec<String>,
}

/// A kind of object in the permission catalog.
pub struct ObjectKind {
    code: &'static str,
    label: &'static str,
    actions: &'static [KindAction],
    implies: &'static [(&'static str, &'static str)],
    objects: fn(&BuildView<'_>) -> Vec<KindObject>,
}

impl std::fmt::Debug for ObjectKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ObjectKind")
            .field("code", &self.code)
            .finish_non_exhaustive()
    }
}

impl ObjectKind {
    /// The kind `code` (`regform`), its actions, the implications between them (`EXPORT` →
    /// `VIEW`) and its objects, read from the registrations once every module has registered.
    pub const fn new(
        code: &'static str,
        label: &'static str,
        actions: &'static [KindAction],
        implies: &'static [(&'static str, &'static str)],
        objects: fn(&BuildView<'_>) -> Vec<KindObject>,
    ) -> ObjectKind {
        ObjectKind {
            code,
            label,
            actions,
            implies,
            objects,
        }
    }

    /// The code of the kind (the first part of a permission code).
    pub const fn code(&self) -> &'static str {
        self.code
    }

    pub const fn label(&self) -> &'static str {
        self.label
    }

    /// The actions.
    pub const fn actions(&self) -> &'static [KindAction] {
        self.actions
    }

    /// The action `code` of the kind.
    pub fn action(&self, code: &str) -> Option<&'static KindAction> {
        self.actions.iter().find(|a| a.code == code)
    }

    /// `(action, implied action)` pairs.
    pub const fn implications(&self) -> &'static [(&'static str, &'static str)] {
        self.implies
    }

    /// The objects of the kind in the build.
    pub(crate) fn objects(&self, view: &BuildView<'_>) -> Vec<KindObject> {
        (self.objects)(view)
    }
}

/// The kinds of the platform, in the order of their declaration, with the crate that declared
/// each (a slot of the builder).
#[derive(Default)]
pub(crate) struct AccessKinds(pub Vec<(&'static ObjectKind, ModuleId)>);

impl CoreBuilder<'_> {
    /// Adds the object kind `k` to the permission catalog; the platform crate that owns the objects
    /// of the kind declares it. A kind declared twice (by its code) is finding D02, and the first
    /// declaration stays.
    pub fn access_kind(&mut self, k: &'static ObjectKind) -> &mut Self {
        let app = self.app();
        if !crate::platform::declare::unique(app, "access_kind", k.code) {
            return self;
        }
        let owner = app.current_id();
        app.slot_mut::<AccessKinds>().0.push((k, owner));
        self
    }
}
