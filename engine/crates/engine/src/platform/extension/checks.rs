//! What [`super::Extension::check`], [`super::Extension::states`] and
//! [`super::Extension::values`] report: [`Checks`], [`States`] and [`Values`].

use std::marker::PhantomData;

use serde_json::Value;

use super::{Extension, Of, Phase, Subject, Target, TargetField};
use crate::error::FieldError;
use crate::field_states::FieldState;
use crate::typed::{FieldKey, FieldSet, TableId, TypedCatalog};

/// The path prefix of the target's fields (`data.` for a card).
fn prefix<E: Extension>() -> &'static str {
    <<E::On as Target>::Subject as Subject>::PREFIX
}

/// The messages of a check. An **error** may go only on a field of the extension
/// ([`Checks::error`], [`Checks::error_in`]) or on a field of the target it guards
/// ([`Checks::error_on`], `E::GUARDS`); a **warning** may go on any path.
///
/// The compiler enforces whose field it is: [`Checks::error`] takes only a field of `E::Fields`
/// (`FieldId<T, E::Fields>`, or a [`FieldKey`] of it), [`Checks::error_in`] only a table of
/// `E::Tables` and a field of its rows, [`Checks::error_on`] only a field of the target
/// ([`TargetField`]). Only whether a field of the target is in `E::GUARDS` is checked at run time:
/// any other one is an internal error naming the extension (the engine checks it after the call).
///
/// ```compile_fail,E0277
/// use engine::extension::{Checks, Extension, Of};
/// use engine::kinds::Counterparty;
/// use engine::typed::{CatalogFields, NoTables};
///
/// #[derive(CatalogFields, Debug, Clone, PartialEq)]
/// pub struct Own {
///     #[field(label = "Своє")]
///     pub own: Option<String>,
/// }
///
/// #[derive(CatalogFields, Debug, Clone, PartialEq)]
/// pub struct Other {
///     #[field(label = "Чуже")]
///     pub other: Option<String>,
/// }
///
/// pub struct OnCounterparty;
///
/// impl Extension for OnCounterparty {
///     type On = Of<Counterparty>;
///     type Fields = Own;
///     type Tables = NoTables;
/// }
///
/// fn wrong(out: &mut Checks<OnCounterparty>) {
///     // a field of another structure: not a field of the extension
///     out.error(Other::F.other, "помилка");
/// }
/// ```
///
/// What the messages do depends on the phase: in [`Phase::Edit`] every message is a warning in the
/// response; in [`Phase::Commit`] and [`Phase::Withdraw`] the errors block (1001) and the warnings
/// are left to the response (its [`Phase::Edit`]).
pub struct Checks<E: Extension> {
    phase: Phase,
    /// `(is an error, message)` in the order of the calls.
    pub(super) out: Vec<(bool, FieldError)>,
    pub(super) misuse: Vec<String>,
    _e: PhantomData<fn() -> E>,
}

impl<E: Extension> Checks<E> {
    pub(super) fn new(phase: Phase) -> Self {
        Checks {
            phase,
            out: Vec::new(),
            misuse: Vec::new(),
            _e: PhantomData,
        }
    }

    /// The phase of the check.
    // surface: The phase of the check
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Adds an error on a field of the extension (`E::F.<field>`, or the [`FieldKey`] of a path
    /// that a shared check computed, [`FieldKey::find`]).
    // surface: Adds an error on a field of the extension (`E::F.<field>`, or the [`FieldKey`] of a
    // path that a shared check computed, [`FieldKey::find`])
    pub fn error(
        &mut self,
        field: impl Into<FieldKey<E::Fields>>,
        text: impl Into<String>,
    ) -> &mut Self {
        let path = format!("{}{}", prefix::<E>(), field.into().name());
        self.out.push((true, FieldError::new(path, text)));
        self
    }

    /// An error on a field of a row of a table of the extension (`E::Tables`).
    // surface: An error on a field of a row of a table of the extension (`E::Tables`)
    pub fn error_in<R: FieldSet>(
        &mut self,
        table: TableId<R, E::Tables>,
        row: usize,
        field: impl Into<FieldKey<R>>,
        text: impl Into<String>,
    ) -> &mut Self {
        let path = format!(
            "{}{}[{row}].{}",
            prefix::<E>(),
            table.name(),
            field.into().name()
        );
        self.out.push((true, FieldError::new(path, text)));
        self
    }

    /// Adds an error on a whole table of the extension (`E::Tables`): a table that must have rows,
    /// or at most one row with a flag.
    // surface: an error of a whole table of an extension (the kinds of activity
    // of «Податковий статус» of a single tax payer, an empty table)
    pub fn error_table<R>(
        &mut self,
        table: TableId<R, E::Tables>,
        text: impl Into<String>,
    ) -> &mut Self {
        let path = format!("{}{}", prefix::<E>(), table.name());
        self.out.push((true, FieldError::new(path, text)));
        self
    }

    /// Adds an error on a field of the target named in `E::GUARDS` (a field of the owner,
    /// `OwnerData::F.<field>`, or a [`TargetField`]).
    // surface: Adds an error on a field of the target named in `E::GUARDS` (a field of the owner,
    // `OwnerData::F.<field>`, or a [`TargetField`])
    pub fn error_on(
        &mut self,
        guard: impl Into<TargetField<E::On>>,
        text: impl Into<String>,
    ) -> &mut Self {
        let guard = guard.into();
        if E::GUARDS.contains(&guard) {
            let path = format!("{}{}", prefix::<E>(), guard.name());
            self.out.push((true, FieldError::new(path, text)));
        } else {
            self.misuse.push(format!(
                "помилка на полі власника «{}», якого немає в GUARDS",
                guard.name()
            ));
        }
        self
    }

    /// Adds a catalogue notice on any path of the object. The notice path is the full one
    /// (`data.vin` of a card: `Notice::on(code, err)` or `.at(path)`). The notice kind in the
    /// catalogue decides what it does: an information or a warning is a form warning, while an
    /// error or a notice to confirm rejects the action (as [`crate::DocChecks::notice`]).
    // surface: A notice of a catalogue on a path of the object, its kind deciding whether it warns
    // or refuses
    pub fn notice(&mut self, n: crate::notice::Notice) -> &mut Self {
        let refuses = n.refuses();
        self.out.push((refuses, n.into_field_error()));
        self
    }
}

/// What [`super::Extension::states`] adds to the form of the object: the states of its fields
/// (`fieldStates`, on any path: `out.state("data.account", FieldState::read_only())`).
pub struct States<E: Extension> {
    pub(super) states: Vec<(String, FieldState)>,
    _e: PhantomData<fn() -> E>,
}

impl<E: Extension> States<E> {
    pub(super) fn new() -> Self {
        States {
            states: Vec::new(),
            _e: PhantomData,
        }
    }

    /// The state of a field (`data.<field>` of a card, `<field>` of a document, a row:
    /// `<table>/<i>/<field>`).
    // surface: The state of a field (`data.<field>` of a card, `<field>` of a document, a row
    pub fn state(&mut self, path: impl Into<String>, state: FieldState) -> &mut Self {
        self.states.push((path.into(), state));
        self
    }
}

/// What [`super::Extension::values`] shows for card fields instead of the stored values
/// (`catalog.get`, `catalog.list`): its own fields ([`Values::value`]) and those of `E::FILLS`
/// ([`Values::owner_value`]). The methods exist only for a card ([`Of<K>`]): a document has no
/// computed values, so the `values` of a document extension sets nothing.
pub struct Values<E: Extension> {
    pub(super) values: Vec<(String, Value)>,
    pub(super) misuse: Vec<String>,
    _e: PhantomData<fn() -> E>,
}

impl<E: Extension> Values<E> {
    pub(super) fn new() -> Self {
        Values {
            values: Vec::new(),
            misuse: Vec::new(),
            _e: PhantomData,
        }
    }
}

impl<K: TypedCatalog, E: Extension<On = Of<K>>> Values<E> {
    /// The value the API shows for a field of the extension.
    // surface: The value the API shows for a field of the extension
    pub fn value(&mut self, field: impl Into<FieldKey<E::Fields>>, value: Value) -> &mut Self {
        self.values.push((field.into().name().to_string(), value));
        self
    }

    /// Sets the value the API shows for a card field named in `E::FILLS` (a field outside them is
    /// an internal error naming the extension).
    // surface: Sets the value the API shows for a card field named in `E::FILLS` (a field outside
    // them is an internal error naming the extension)
    pub fn owner_value(&mut self, field: impl Into<TargetField<Of<K>>>, value: Value) -> &mut Self {
        let field = field.into();
        if E::FILLS.contains(&field) {
            self.values.push((field.name().to_string(), value));
        } else {
            self.misuse.push(format!(
                "обчислюване значення поля «{}», яке не є полем розширення і не назване в FILLS",
                field.name()
            ));
        }
        self
    }
}
