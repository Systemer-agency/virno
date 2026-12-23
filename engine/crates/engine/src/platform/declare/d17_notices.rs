//! D17 and the parts of D02 and D03 about the catalogue of notices ([`crate::notice`]): the code of
//! a notice is declared completely, once, in the namespace of its module, and what it names exists.
//!
//! * **D17**: the name and the condition are in Ukrainian, and the condition does not just repeat
//!   the name; the norm is given (an act and an article, a decision and its variant, or why
//!   chekchek itself needs the notice); only an informational notice has no action, and the action
//!   of any other says how; the action names a registered field of a document or a card, a type of
//!   document or catalog, a report, an RPC method or a policy option («a notice whose action is not
//!   in the interface is forbidden»); a notice to confirm names a parameter of a registered method
//!   or a field of a registered type, the mechanism the action already has. The accounting
//!   scenarios where a code fires and where it is silent are not part of the declaration: the
//!   knowledge base maps the code to them, and its tests check them.
//! * **D02**: a code is declared once.
//! * **D03**: the code is `<space>.<name>`, where the space is the module or its area (the core's
//!   is `engine`).
//!
//! The type of [`crate::notice::NoticeSpec`] has no default, so a code without a condition, a norm
//! or an action does not compile; this check rejects what the type cannot: an empty or
//! non-Ukrainian text, a target that does not exist.
//!
//! Every finding is an error of `build` (the kind is new and has no old declarations, so there is
//! no ratchet). The exception, as in D05, is a target of an action or a confirmation in a namespace
//! that nothing in this build owns: the tests of a module build it without the module of the target
//! (`vat` without `regforms`), and there the surface of the notice is absent too, because the
//! notice of a form of the tax office is issued only by `regforms`. That is a report of
//! `App::declaration_findings`; on the full application `server/tests/it/declarations.rs` accepts
//! none, so a typo in a namespace is still caught.

use std::collections::BTreeMap;

use super::spaces::{Spaces, list, mode_for, prefix_of};
use super::{CORE_MODULES, Check, Finding, Mode, finding};
use crate::app::AppBuilder;
use crate::meta::{FieldMeta, TableMeta};
use crate::platform::notice::{
    Confirmation, Fix, FixTarget, NoticeInfo, NoticeKind, NoticeNorm, NoticeRegistry,
};

/// A finding about the declaration of a notice fails `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// A finding with the text `D17 [m] попередження «code»: …`.
fn of(check: Check, mode: Mode, module: &str, code: &str, what: &str, body: String) -> Finding {
    finding(
        check,
        mode,
        module,
        format!("notice:{code}:{what}"),
        format!("попередження «{code}»: {body}"),
    )
}

/// Whether a text is Ukrainian: not blank, with a Cyrillic letter.
fn ukrainian(text: &str) -> bool {
    text.chars()
        .any(|c| c.to_lowercase().any(|l| ('а'..='я').contains(&l)))
}

fn snake(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The fields of a document or a card: its header and its tables.
fn fields_of<'b>(b: &'b AppBuilder, object: &str) -> Option<(&'b [FieldMeta], &'b [TableMeta])> {
    if let Some(d) = b.documents.get(object) {
        return Some((&d.meta.fields, &d.meta.tables));
    }
    b.catalogs
        .get(object)
        .map(|c| (c.meta.fields.as_slice(), c.meta.tables.as_slice()))
}

/// Where a declaration looks for its targets: the build, its namespaces and the module declaring.
struct Lookup<'b> {
    b: &'b AppBuilder,
    spaces: &'b Spaces,
    module: &'b str,
}

impl Lookup<'_> {
    /// The mode of the finding for a target `name` (a type, a report, an option) that this build
    /// lacks (D05). Without a prefix it is the core's, so an error; under a prefix it follows the
    /// owner of the prefix ([`mode_for`]), so only a report if the build has no such owner.
    fn object_mode(&self, name: &str) -> Mode {
        match prefix_of(name) {
            None => MODE,
            Some(_) => mode_for(self.module, &self.spaces.own_owners(name)),
        }
    }

    /// The mode of a method this build lacks: it follows the owner of its namespace.
    fn method_mode(&self, method: &str) -> Mode {
        mode_for(self.module, &self.spaces.rpc_owners(method))
    }

    /// What is wrong with the field `field` (`name` or `<table>.<name>`) of the type `object`;
    /// `None` if the field exists. A type that exists but lacks the field is always an error.
    fn field_problem(&self, object: &str, field: &str) -> Option<(Mode, String)> {
        let Some((header, tables)) = fields_of(self.b, object) else {
            return Some((
                self.object_mode(object),
                format!("тип «{object}» не зареєстровано"),
            ));
        };
        let found = match field.split_once('.') {
            None => header.iter().any(|f| f.name == field),
            Some((table, name)) => tables
                .iter()
                .find(|t| t.name == table)
                .is_some_and(|t| t.fields.iter().any(|f| f.name == name)),
        };
        (!found).then(|| (MODE, format!("тип «{object}» не має поля «{field}»")))
    }

    /// What is wrong with a target of the documents with the capability `cap`. Either no type of
    /// this build declares it, because the module that owns them is absent (a report, as for an
    /// absent owner of a namespace, D05; the full application accepts none), or a type with it
    /// lacks `field` (always an error).
    fn capability_problem(&self, cap: &str, field: Option<&str>) -> Option<(Mode, String)> {
        let types: Vec<&str> = self
            .b
            .documents
            .iter()
            .filter(|(_, d)| d.meta.capabilities.iter().any(|c| c.code() == cap))
            .map(|(code, _)| code.as_str())
            .collect();
        if types.is_empty() {
            return Some((
                Mode::Report,
                format!("жоден тип документа не має можливості «{cap}»"),
            ));
        }
        let field = field?;
        types
            .into_iter()
            .find_map(|ty| self.field_problem(ty, field))
            .map(|(mode, p)| (mode, format!("можливість «{cap}»: {p}")))
    }

    /// What is wrong with the target of an action; `None` if it exists.
    fn target_problem(&self, target: FixTarget) -> Option<(Mode, String)> {
        let b = self.b;
        match target {
            FixTarget::Field { object, field } => self.field_problem(object, field),
            FixTarget::Document { object } => (!b.documents.contains_key(object)).then(|| {
                (
                    self.object_mode(object),
                    format!("тип документа «{object}» не зареєстровано"),
                )
            }),
            FixTarget::DocumentWith { capability } => self.capability_problem(capability, None),
            FixTarget::FieldWith { capability, field } => {
                self.capability_problem(capability, Some(field))
            }
            FixTarget::Catalog { object } => (!b.catalogs.contains_key(object)).then(|| {
                (
                    self.object_mode(object),
                    format!("довідник «{object}» не зареєстровано"),
                )
            }),
            FixTarget::Report { code } => (!b.reports.contains_key(code)).then(|| {
                (
                    self.object_mode(code),
                    format!("звіт «{code}» не зареєстровано"),
                )
            }),
            FixTarget::Method { method } => (!b.rpc.contains(method)).then(|| {
                (
                    self.method_mode(method),
                    format!("метод «{method}» не зареєстровано"),
                )
            }),
            FixTarget::Policy { option } => {
                let exists = b.policy_options.iter().any(|o| {
                    if o.flat {
                        o.field.name == option
                    } else {
                        option
                            .split_once('.')
                            .is_some_and(|(s, n)| s == o.module && n == o.field.name)
                    }
                });
                (!exists).then(|| {
                    (
                        self.object_mode(option),
                        format!("опції облікової політики «{option}» немає"),
                    )
                })
            }
        }
    }

    /// What is wrong with a confirmation; `None` if the mechanism exists. A method that exists but
    /// lacks the parameter is always an error.
    fn confirmation_problem(&self, c: Confirmation) -> Option<(Mode, String)> {
        match c {
            Confirmation::Param { method, param } => match self.b.rpc.get(method) {
                None => Some((
                    self.method_mode(method),
                    format!("метод підтвердження «{method}» не зареєстровано"),
                )),
                Some(m) if m.info().input.get(param).is_none() => Some((
                    MODE,
                    format!("метод підтвердження «{method}» не має параметра «{param}»"),
                )),
                Some(_) => None,
            },
            Confirmation::Field { object, field } => self
                .field_problem(object, field)
                .map(|(mode, p)| (mode, format!("поле підтвердження: {p}"))),
        }
    }
}

/// The problems with the declaration text of one code (D17), always errors of `build`.
fn declaration_problems(n: &NoticeInfo) -> Vec<(&'static str, String)> {
    let s = &n.spec;
    let mut out = Vec::new();
    if !ukrainian(s.label) {
        out.push(("label", "назва порожня або не українською".to_string()));
    }
    if !ukrainian(s.condition) {
        out.push(("condition", "умова порожня або не українською".to_string()));
    } else if s.condition.trim() == s.label.trim() {
        out.push((
            "condition",
            "умова повторює назву: напишіть, коли попередження спрацьовує".to_string(),
        ));
    }
    match s.norm {
        NoticeNorm::Law { act, article, .. } => {
            if act.trim().is_empty() || article.trim().is_empty() {
                out.push(("norm", "норма без акта чи статті".to_string()));
            }
        }
        // The question of a decision belongs to the knowledge base.
        NoticeNorm::Reading => {}
        NoticeNorm::Program { reason } => {
            if !ukrainian(reason) {
                out.push((
                    "norm",
                    "попередження програми без пояснення, навіщо воно бухгалтерові".to_string(),
                ));
            }
        }
    }
    match (s.kind, s.fix) {
        (NoticeKind::Info, Fix::Informational) => {}
        (_, Fix::Informational) => out.push((
            "fix",
            format!(
                "лише інформаційне попередження може бути без дії, а це — {}",
                s.kind.code()
            ),
        )),
        (_, Fix::Action { how, .. }) => {
            if !ukrainian(how) {
                out.push((
                    "fix",
                    "дія без пояснення українською, що зробити".to_string(),
                ));
            }
        }
    }
    out
}

/// The problems of what the declaration of one code names (D17): the target of its action and
/// its confirmation exist; the mode follows the owner of the target ([`Lookup`]).
fn target_problems(l: &Lookup<'_>, n: &NoticeInfo) -> Vec<(&'static str, Mode, String)> {
    let s = &n.spec;
    let mut out = Vec::new();
    if let Fix::Action { target, .. } = s.fix
        && let Some((mode, p)) = l.target_problem(target)
    {
        out.push(("fix", mode, format!("дії немає в інтерфейсі: {p}")));
    }
    if let Some(c) = s.kind.confirmation()
        && let Some((mode, p)) = l.confirmation_problem(c)
    {
        out.push(("confirmation", mode, p));
    }
    out
}

pub(crate) fn check(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    let Some(registry) = b.slot_ref::<NoticeRegistry>() else {
        return;
    };
    let of_tests = |module: &str| b.manifests.iter().any(|m| m.code == module && m.of_tests);
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for n in &registry.entries {
        let module = n.owner.as_str();
        // D02
        if let Some(first) = seen.insert(n.code, module) {
            out.push(of(
                Check::D02,
                MODE,
                module,
                n.code,
                "twice",
                format!("код уже оголошено в каталозі модуля «{first}»"),
            ));
        }
        // D03
        let name_ok = n
            .code
            .split_once('.')
            .is_some_and(|(space, name)| snake(space) && snake(name));
        if !name_ok {
            out.push(of(
                Check::D03,
                MODE,
                module,
                n.code,
                "namespace",
                "код — «<простір>.<назва>» у snake_case".to_string(),
            ));
        } else if !of_tests(module) {
            let own: Option<std::collections::BTreeSet<String>> =
                if module.is_empty() || CORE_MODULES.contains(&module) {
                    Some([module.to_string()].into_iter().collect())
                } else {
                    spaces.own_of(module).cloned()
                };
            if let Some(own) = own
                && !super::d03_objects::inside(n.code, &own)
            {
                out.push(of(
                    Check::D03,
                    MODE,
                    module,
                    n.code,
                    "namespace",
                    format!(
                        "код поза простором модуля ({}): код — «<простір>.<назва>»",
                        list(Some(&own))
                    ),
                ));
            }
        }
        // D17
        for (what, body) in declaration_problems(n) {
            out.push(of(Check::D17, MODE, module, n.code, what, body));
        }
        let lookup = Lookup { b, spaces, module };
        for (what, mode, body) in target_problems(&lookup, n) {
            out.push(of(Check::D17, mode, module, n.code, what, body));
        }
    }
}
