//! [`Moves`]: what [`super::Extension::contribute`] adds to the posting of a document of its
//! target.

use std::marker::PhantomData;

use super::Extension;
use crate::document::InfoWrite;
use crate::error::Result;
use crate::platform::ledger::registers::RegMovement;
use crate::typed::{InfoRecordValue, RegisterRecord};

/// A register of the module that an extension writes movements to ([`super::Extension::MOVES`]). It
/// is named by the type of its record, so a register without one does not compile:
/// `RegisterKey::of::<R>()` for an accumulation register (`#[derive(RegisterRecord)]`),
/// `RegisterKey::info::<V>()` for an information register (`#[derive(RegisterRecord)]` with
/// `info`). `build` checks that it is a register of the module and is registered (D06, D05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct RegisterKey(&'static str);

impl RegisterKey {
    /// The accumulation register of the record `R`.
    pub const fn of<R: RegisterRecord>() -> Self {
        RegisterKey(R::CODE)
    }

    /// The information register of the value `V`.
    pub const fn info<V: InfoRecordValue>() -> Self {
        RegisterKey(V::CODE)
    }

    /// Register code.
    pub const fn code(self) -> &'static str {
        self.0
    }
}

/// The codes of a list of registers (for the registry and the checks of `build`).
pub(crate) fn codes(keys: &[RegisterKey]) -> Vec<&'static str> {
    keys.iter().map(|k| k.0).collect()
}

/// The movements an extension adds to the posting of a document (stage 3, after the owner's `post`,
/// in the same set of the source `primary`): only movements of accumulation registers and records
/// of information registers of `E::MOVES`. **There is no method for a ledger entry**: an extension
/// never posts to the accounts of a document of another module. A register outside `E::MOVES` is an
/// internal error naming the extension.
pub struct Moves<E: Extension> {
    pub(super) regs: Vec<RegMovement>,
    pub(super) info: Vec<InfoWrite>,
    pub(super) misuse: Vec<String>,
    _e: PhantomData<fn() -> E>,
}

impl<E: Extension> Moves<E> {
    pub(super) fn new() -> Self {
        Moves {
            regs: Vec::new(),
            info: Vec::new(),
            misuse: Vec::new(),
            _e: PhantomData,
        }
    }

    fn refuse(&mut self, register: &str) -> crate::error::Error {
        let problem = format!("рух регістру «{register}», якого немає в MOVES");
        let e = super::hooks::misuse(std::any::type_name::<E>(), std::slice::from_ref(&problem));
        self.misuse.push(problem);
        e
    }

    /// Adds a movement of an accumulation register of `E::MOVES`.
    // surface: A movement of an accumulation register of `E::MOVES`
    pub fn movement(&mut self, m: RegMovement) -> Result<&mut Self> {
        if !E::MOVES.iter().any(|k| k.0 == m.register) {
            return Err(self.refuse(&m.register));
        }
        self.regs.push(m);
        Ok(self)
    }

    /// Adds a record of an information register of `E::MOVES`.
    // surface: A record of an information register of `E::MOVES`
    pub fn info(&mut self, w: InfoWrite) -> Result<&mut Self> {
        if !E::MOVES.iter().any(|k| k.0 == w.register) {
            return Err(self.refuse(&w.register));
        }
        self.info.push(w);
        Ok(self)
    }
}
