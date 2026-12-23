//! The registry of a service's methods: in the order of registration, each name once, every name
//! well formed.

use indexmap::IndexMap;

use crate::method::{Host, Method};

/// What is wrong with a method a service registers.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Finding {
    /// A second method of the same name: the first one stays.
    #[error("метод «{name}» зареєстровано двічі")]
    Twice { name: String },
    /// The name is not `<prefix>[.<entity>].<verb>` ([`name_problem`]).
    #[error("назва методу «{name}» некоректна: {problem}")]
    BadName { name: String, problem: &'static str },
}

/// What is wrong with a method name; `None` if it is well formed: two or more dot-separated
/// segments (`<prefix>[.<entity>].<verb>`), each starting with a lower-case Latin letter followed
/// by Latin letters, digits and `_` (`order.line.add`, `rpc.discover`). It is a constant function,
/// so a static list of names can be checked at compile time.
pub const fn name_problem(name: &str) -> Option<&'static str> {
    let bytes = name.as_bytes();
    if bytes.is_empty() {
        return Some("порожня назва");
    }
    let mut segments = 1;
    let mut at_start = true;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'.' {
            if at_start {
                return Some("порожня частина між крапками");
            }
            segments += 1;
            at_start = true;
        } else if at_start {
            if !b.is_ascii_lowercase() {
                return Some("частина назви починається не з малої латинської літери");
            }
            at_start = false;
        } else if !(b.is_ascii_alphanumeric() || b == b'_') {
            return Some("у назві лише латинські літери, цифри, «_» і крапки");
        }
        i += 1;
    }
    if at_start {
        return Some("порожня частина між крапками");
    }
    if segments < 2 {
        return Some("назва має щонайменше дві частини через крапку");
    }
    None
}

/// The first name of `names` that is taken twice or not well formed: a constant function for a
/// static list of names (`const _: () = assert!(rpc_kit::first_bad_name(NAMES).is_none());`).
pub const fn first_bad_name(names: &[&str]) -> Option<usize> {
    let mut i = 0;
    while i < names.len() {
        if name_problem(names[i]).is_some() {
            return Some(i);
        }
        let mut j = 0;
        while j < i {
            if same(names[i], names[j]) {
                return Some(i);
            }
            j += 1;
        }
        i += 1;
    }
    None
}

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// A service's methods in the order of registration, each name once.
pub struct Registry<H: Host> {
    methods: IndexMap<String, Method<H>>,
}

impl<H: Host> Default for Registry<H> {
    fn default() -> Self {
        Registry {
            methods: IndexMap::new(),
        }
    }
}

impl<H: Host> Registry<H> {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds the registry of `methods`, or returns all findings at once.
    pub fn build(methods: impl IntoIterator<Item = Method<H>>) -> Result<Self, Vec<Finding>> {
        let mut registry = Registry::new();
        let mut findings = Vec::new();
        for method in methods {
            if let Err(rejected) = registry.insert(method) {
                findings.push(rejected.finding);
            }
        }
        if findings.is_empty() {
            Ok(registry)
        } else {
            Err(findings)
        }
    }

    /// Adds a method. A name that is already taken or not well formed returns a [`Rejected`] with
    /// the method handed back (the first method with that name stays).
    pub fn insert(&mut self, method: Method<H>) -> Result<(), Box<Rejected<H>>> {
        let name = method.name();
        let finding = if let Some(problem) = name_problem(name) {
            Some(Finding::BadName {
                name: name.to_string(),
                problem,
            })
        } else if self.methods.contains_key(name) {
            Some(Finding::Twice {
                name: name.to_string(),
            })
        } else {
            None
        };
        match finding {
            Some(finding) => Err(Box::new(Rejected { finding, method })),
            None => {
                self.methods.insert(method.name().to_string(), method);
                Ok(())
            }
        }
    }

    /// The method `name`.
    pub fn get(&self, name: &str) -> Option<&Method<H>> {
        self.methods.get(name)
    }

    /// Applies `change` to what the service adds to the description of method `name`: what the
    /// service derives from its whole build once every method is registered. The name and the
    /// handler stay. Returns `false` if there is no such method.
    pub fn change_ext(&mut self, name: &str, change: impl FnOnce(&mut H::Ext)) -> bool {
        match self.methods.get_mut(name) {
            Some(m) => {
                change(m.ext_mut());
                true
            }
            None => false,
        }
    }

    /// Whether there is a method `name`.
    pub fn contains(&self, name: &str) -> bool {
        self.methods.contains_key(name)
    }

    /// The methods in the order of registration.
    pub fn iter(&self) -> impl Iterator<Item = &Method<H>> {
        self.methods.values()
    }

    /// The number of methods.
    pub fn len(&self) -> usize {
        self.methods.len()
    }

    /// Whether there are no methods.
    pub fn is_empty(&self) -> bool {
        self.methods.is_empty()
    }
}

impl<H: Host> Clone for Registry<H>
where
    Method<H>: Clone,
{
    fn clone(&self) -> Self {
        Registry {
            methods: self.methods.clone(),
        }
    }
}

/// A method the registry did not take, with why.
pub struct Rejected<H: Host> {
    /// Why.
    pub finding: Finding,
    /// The rejected method, handed back.
    pub method: Method<H>,
}

impl<H: Host> std::fmt::Debug for Rejected<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rejected")
            .field("finding", &self.finding)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::method::info;
    use crate::testing::service::{ECHO, Echo, Service};

    fn method(name: &str) -> Method<Service> {
        let mut info = info::<Echo>();
        info.name = name.to_string();
        Method::new(info, ECHO)
    }

    #[test]
    fn the_names_are_well_formed() {
        for good in [
            "rpc.discover",
            "order.line.add",
            "a.b2",
            "repost_fixture.renameType",
        ] {
            assert_eq!(name_problem(good), None, "{good}");
        }
        for bad in [
            "", "ping", ".a", "a.", "a..b", "A.b", "a.B", "a.b-c", "a.1b", "а.б",
        ] {
            assert!(name_problem(bad).is_some(), "{bad}");
        }
        assert_eq!(first_bad_name(&["a.b", "c.d"]), None);
        assert_eq!(first_bad_name(&["a.b", "c.d", "a.b"]), Some(2));
        assert_eq!(first_bad_name(&["a.b", "ping"]), Some(1));
    }

    #[test]
    fn the_registry_keeps_the_order_and_reports_every_finding_at_once() {
        let r = Registry::build([method("b.one"), method("a.two")]).unwrap();
        let names: Vec<&str> = r.iter().map(Method::name).collect();
        assert_eq!(names, ["b.one", "a.two"]);
        assert!(r.contains("a.two") && r.get("b.one").is_some() && r.get("c.x").is_none());
        assert_eq!(r.len(), 2);
        let findings = Registry::build([
            method("b.one"),
            method("b.one"),
            method("ping"),
            method("a.two"),
        ])
        .err()
        .unwrap();
        assert_eq!(
            findings,
            vec![
                Finding::Twice {
                    name: "b.one".into()
                },
                Finding::BadName {
                    name: "ping".into(),
                    problem: "назва має щонайменше дві частини через крапку"
                },
            ]
        );
        assert_eq!(findings[0].to_string(), "метод «b.one» зареєстровано двічі");
        let mut r = Registry::new();
        r.insert(method("b.one")).unwrap();
        let rejected = r.insert(method("b.one")).unwrap_err();
        assert_eq!(rejected.method.name(), "b.one");
        assert_eq!(r.len(), 1);
    }

    /// What the service derives after all methods are registered changes the description of only
    /// one method; an unknown name changes nothing.
    #[test]
    fn the_ext_of_a_registered_method_changes_in_place() {
        let mut r = Registry::build([method("b.one"), method("a.two")]).unwrap();
        let before = r.get("a.two").unwrap().ext().public;
        assert!(r.change_ext("b.one", |e| e.public = !before));
        assert_eq!(r.get("b.one").unwrap().ext().public, !before);
        assert_eq!(r.get("a.two").unwrap().ext().public, before);
        assert!(!r.change_ext("c.x", |_| unreachable!("no such method")));
        let names: Vec<&str> = r.iter().map(Method::name).collect();
        assert_eq!(names, ["b.one", "a.two"]);
    }
}
