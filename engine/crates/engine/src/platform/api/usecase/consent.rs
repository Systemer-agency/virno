//! What the user is asked before a call (`x-confirmText`, `x-irreversible`). The two facts share
//! one type, so «irreversible» never comes without its question:
//!
//! * the question ([`Consent::Ask`]) is a hint for the interface: an agent asks the user before the
//!   call, and the client shows the question. The action itself can be undone the ordinary way
//!   (unposting, reopening a month, unmarking for deletion, enabling a user again);
//! * irreversibility ([`Consent::Irreversible`]) means the action cannot be undone the ordinary way
//!   at all, only with a backup copy made before it. The reason is a code from a closed set
//!   ([`Irreversibility`]): a new kind of irreversible action is a new variant, visible in review,
//!   never a flag set on a reversible method. The test of the method model
//!   (`server/tests/ api_docs.rs`) checks that such a method changes the database or the server as
//!   a whole, the access, or the world outside (`x-effect` `ADMIN`, `ACCESS`, `EXTERNAL`).

/// What the user is asked before calling a method that writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    /// Nothing is asked.
    None,
    /// The question the user confirms before the call (`x-confirmText`); the action can be undone
    /// the ordinary way.
    Ask(&'static str),
    /// The question and why the action cannot be undone the ordinary way (`x-confirmText`,
    /// `x-irreversible`).
    Irreversible(&'static str, Irreversibility),
}

impl Consent {
    /// The question the user confirms (`x-confirmText`).
    pub const fn question(self) -> Option<&'static str> {
        match self {
            Consent::None => None,
            Consent::Ask(q) | Consent::Irreversible(q, _) => Some(q),
        }
    }

    /// Why the action cannot be undone (`x-irreversible`).
    pub const fn irreversibility(self) -> Option<Irreversibility> {
        match self {
            Consent::None | Consent::Ask(_) => None,
            Consent::Irreversible(_, why) => Some(why),
        }
    }
}

/// Why an action cannot be undone the ordinary way (`x-irreversible`): a closed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Irreversibility {
    /// The database is deleted with all its data.
    DeletesBase,
    /// The database's data is replaced with that of a backup copy.
    ReplacesBase,
    /// The database's data is wiped.
    WipesBase,
    /// Another user's unsaved changes are lost (their session ends).
    LosesUnsavedWork,
}

impl Irreversibility {
    /// Every reason, for the extension registry.
    pub const ALL: [Irreversibility; 4] = [
        Irreversibility::DeletesBase,
        Irreversibility::ReplacesBase,
        Irreversibility::WipesBase,
        Irreversibility::LosesUnsavedWork,
    ];

    /// The code (`x-irreversible`).
    pub const fn code(self) -> &'static str {
        match self {
            Irreversibility::DeletesBase => "DELETES_BASE",
            Irreversibility::ReplacesBase => "REPLACES_BASE",
            Irreversibility::WipesBase => "WIPES_BASE",
            Irreversibility::LosesUnsavedWork => "LOSES_UNSAVED_WORK",
        }
    }

    /// A short Ukrainian explanation of the code.
    pub const fn explain(self) -> &'static str {
        match self {
            Irreversibility::DeletesBase => "Базу видалено з усіма даними",
            Irreversibility::ReplacesBase => "Дані бази замінено даними резервної копії",
            Irreversibility::WipesBase => "Усі дані бази стерто",
            Irreversibility::LosesUnsavedWork => "Незбережені зміни іншої людини втрачено",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_irreversible_call_always_has_its_question() {
        let c = Consent::Irreversible("Видалити базу?", Irreversibility::DeletesBase);
        assert_eq!(c.question(), Some("Видалити базу?"));
        assert_eq!(c.irreversibility(), Some(Irreversibility::DeletesBase));
        assert_eq!(Consent::Ask("Відмінити?").irreversibility(), None);
    }

    #[test]
    fn the_codes_are_distinct() {
        let codes: std::collections::BTreeSet<_> =
            Irreversibility::ALL.iter().map(|i| i.code()).collect();
        assert_eq!(codes.len(), Irreversibility::ALL.len());
    }
}
