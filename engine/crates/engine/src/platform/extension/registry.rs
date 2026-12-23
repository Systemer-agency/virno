//! The extension registry of the application ([`App::extensions`](crate::app::App)) and
//! `m.extend::<E>()`.

use std::sync::Arc;

use super::hooks::HookState;
use super::{Anchor, ExtDecl, Extension, Target, TargetSpec};
use crate::app::AppBuilder;
use crate::meta::capabilities::Capability;
use crate::typed::{FieldSet, TableSet};

/// What an extension extends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionTarget {
    /// The core catalog with this code.
    Catalog(&'static str),
    /// Every document type with this capability.
    Capability(Capability),
}

impl std::fmt::Display for ExtensionTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtensionTarget::Catalog(code) => write!(f, "довідник «{code}»"),
            ExtensionTarget::Capability(cap) => write!(f, "документи з можливістю {cap}"),
        }
    }
}

/// A registered extension (`App::extensions`): who extends which object with what.
#[derive(Debug, Clone)]
pub struct ExtensionInfo {
    /// `std::any::type_name` of the extension: its key (D02).
    pub name: &'static str,
    /// The module that registered it.
    pub module: String,
    pub target: ExtensionTarget,
    /// The names of the extension's own fields, in order.
    pub fields: Vec<&'static str>,
    /// The names of the extension's own tables.
    pub tables: Vec<&'static str>,
    pub anchor: Anchor,
    /// The JSON keys of `GUARDS` and `FILLS` and the register codes of `MOVES`.
    pub guards: Vec<&'static str>,
    pub fills: Vec<&'static str>,
    pub moves: Vec<&'static str>,
    /// The module path of the marker of a catalog target (`Kind::OWNER`): its first segment is
    /// the crate that declared it (D06 — an extension of an own type).
    pub(crate) owner: Option<&'static str>,
    /// The view fields of a capability target (the names `GUARDS` and `FILLS` may use).
    pub(crate) view: Option<fn() -> Vec<crate::meta::FieldMeta>>,
}

impl ExtensionInfo {
    /// The name without the module path (`LocalTaxOnBankPayment`).
    pub fn short_name(&self) -> &'static str {
        match self.name.rsplit_once("::") {
            Some((_, short)) => short,
            None => self.name,
        }
    }
}

/// The extensions of the application, in registration order (a slot of the builder and of the
/// application).
#[derive(Debug, Default)]
pub(crate) struct ExtensionBook {
    pub(crate) list: Vec<ExtensionInfo>,
}

/// `m.extend::<E>()`: claims the extension (a second registration is D02), registers the marker of
/// its target, then its fields and hooks through the corresponding internal registrations, then
/// what it declares.
pub(crate) fn register<E: Extension>(app: &mut AppBuilder) {
    let name = std::any::type_name::<E>();
    if !crate::platform::declare::unique(app, "extension", name) {
        return;
    }
    let module = app.current_module().to_string();
    let spec = E::On::spec();
    let (target, owner, view) = match &spec {
        TargetSpec::Catalog { code, owner } => (ExtensionTarget::Catalog(code), Some(*owner), None),
        TargetSpec::Capability { cap, view } => {
            (ExtensionTarget::Capability(cap.clone()), None, Some(*view))
        }
    };
    let mut tables = Vec::new();
    E::Tables::names(&mut tables);
    app.slot_mut::<ExtensionBook>().list.push(ExtensionInfo {
        name,
        module: module.clone(),
        target,
        fields: E::Fields::key_list(),
        tables,
        anchor: E::ANCHOR,
        guards: super::names(E::GUARDS),
        fills: super::names(E::FILLS),
        moves: super::moves::codes(E::MOVES),
        owner,
        view,
    });
    E::On::declare(app);
    E::On::lower::<E>(app, Arc::new(HookState::default()), &module);
    E::declare(&mut ExtDecl::new(app));
}
