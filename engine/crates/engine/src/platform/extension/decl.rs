//! Defines [`ExtDecl`]: what an extension declares about its target while the application is built.

use std::marker::PhantomData;

use super::{Extension, Target, TargetSpec};
use crate::app::AppBuilder;
use crate::meta::{CatalogCommand, ChoiceParam, Placement, RelatedMeta};

/// What [`Extension::declare`] declares about the target: its place in the module menu, a choice
/// condition on one of its fields, a related object. They are registered in the order of the calls
/// (`related`: after the registers of `E::MOVES`).
pub struct ExtDecl<'b, E: Extension> {
    pub(super) app: &'b mut AppBuilder,
    _e: PhantomData<fn() -> E>,
}

impl<'b, E: Extension> ExtDecl<'b, E> {
    pub(super) fn new(app: &'b mut AppBuilder) -> Self {
        ExtDecl {
            app,
            _e: PhantomData,
        }
    }

    /// Also places the target in a section of the module (a core card: «Легкові автомобілі» in
    /// «Місцеві податки» next to the core's «Транспортні засоби»; employees in both «Кадри» and
    /// «Зарплата»). The placement is added to those of the type, whatever the type declares itself
    /// (`AppBuilder::catalog_placement`), in the order of the calls; a default placement of the
    /// type (`AppBuilder::default_placement` by its module) is then not added. Only for a card: the
    /// documents of a capability are placed by their owners (otherwise an error of `build`).
    // surface: The target placed in a section of the module too (a card of the core
    pub fn place(&mut self, placement: Placement) -> &mut Self {
        match E::On::spec() {
            TargetSpec::Catalog { code, .. } => {
                self.app.catalog_placement(code, placement);
            }
            TargetSpec::Capability { cap, .. } => {
                let name = std::any::type_name::<E>();
                self.app.errors.push(format!(
                    "розширення «{name}»: розміщення в меню мають лише картки, а документи \
                     можливості «{cap}» розміщує їхній власник"
                ));
            }
        }
        self
    }

    /// A choice condition on the field `field` of the target (the owner's or the extension's), the
    /// same as `field_choice` on a card, or on every document type with the capability.
    // surface: A choice condition of the field `field` of the target (of the owner or of the
    // extension)
    pub fn choice(&mut self, field: &str, param: ChoiceParam) -> &mut Self {
        match E::On::spec() {
            TargetSpec::Catalog { code, .. } => {
                self.app
                    .field_choice(&format!("catalog:{code}"), field, param);
            }
            TargetSpec::Capability { cap, .. } => {
                self.app.field_choice_with(cap, field, param);
            }
        }
        self
    }

    /// Adds a command to the card of the target («Створити бак» on the shared vehicle card,
    /// `fuel.tank.create`). It is called with `{org, id}`, and the card is read again afterwards
    /// ([`CatalogCommand`]). Only for a card: a document gets its form commands
    /// ([`crate::meta::DocumentCommand`]) from its owner (otherwise an error of `build`).
    // surface: a command an extension adds to the card of the target (fuel.tank.create on the
    // vehicle card), called with {org, id}; a hint refers to it by the marker {cmd:…}
    pub fn command(&mut self, command: CatalogCommand) -> &mut Self {
        match E::On::spec() {
            TargetSpec::Catalog { code, .. } => {
                self.app
                    .catalog_commands
                    .push((code.to_string(), crate::actions::card_command(&command)));
            }
            TargetSpec::Capability { cap, .. } => {
                let name = std::any::type_name::<E>();
                self.app.errors.push(format!(
                    "розширення «{name}»: команди картки мають лише довідники, а команди форм \
                     документів можливості «{cap}» дає їхній власник"
                ));
            }
        }
        self
    }

    /// A related object of the target (`related` of `meta`: «Земельні ділянки» in the card of a
    /// fixed asset), after the registers of `E::MOVES`.
    // surface: A related object of the target (`related` of `meta`
    pub fn related(&mut self, related: RelatedMeta) -> &mut Self {
        match E::On::spec() {
            TargetSpec::Catalog { code, .. } => {
                self.app.catalog_related(code, related);
            }
            TargetSpec::Capability { cap, .. } => {
                self.app.document_related_with(cap, related);
            }
        }
        self
    }
}
