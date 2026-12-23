//! The marker `{cmd:<id>}` of a command in a text the accountant reads: a hint or a help page. Such
//! a text names a command by its marker, which becomes the label of the command in «…». So a hint
//! cannot promise a command that the screen does not have (such as «Створіть бак командою «Створити
//! бак»» when no screen has it), and renaming a command renames it in the texts.
//!
//! `<id>` is how the interface knows a command: the method of a command (`fuel.tank.create`,
//! `production.plannedCost.fill`), the id of a command of a type (`post`, `markDeletion`), either
//! of them after the code of its type (`trade.sales_return/trade.basis.fill`: one method, with the
//! label of the form of that type), or the code of a processor (`closing.month`). [`CommandLabels`]
//! holds every such key with the label of its command; a key with two different labels is ambiguous
//! and is not resolved.
//!
//! `App::build` expands the markers in the metadata hints ([`expand_hints`]); a marker that names
//! no command is a build error. The server expands the ones in help pages with the same
//! [`CommandLabels`] of the built application.

use std::collections::{BTreeMap, BTreeSet};

use crate::meta::{CommandMeta, FieldMeta};

/// The opening of a marker.
pub const OPEN: &str = "{cmd:";

/// A piece of a text: plain text, or the key of a marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'t> {
    Text(&'t str),
    Mark(&'t str),
}

/// `text` cut into its plain pieces and its markers, in their order. An opening without its `}`
/// is text.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(OPEN) {
        let Some((key, tail)) = after.split_once('}') else {
            break;
        };
        if !before.is_empty() {
            out.push(Piece::Text(before));
        }
        out.push(Piece::Mark(key.trim()));
        rest = tail;
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    out
}

/// The keys of the markers in `text`, in order.
pub fn marks(text: &str) -> Vec<&str> {
    pieces(text)
        .into_iter()
        .filter_map(|p| match p {
            Piece::Mark(key) => Some(key),
            Piece::Text(_) => None,
        })
        .collect()
}

/// The commands of the interface, keyed the way markers name them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandLabels {
    by_key: BTreeMap<String, BTreeSet<String>>,
}

impl CommandLabels {
    /// Adds the commands of the type or the processor `owner`.
    pub fn commands<'a>(
        &mut self,
        owner: &str,
        commands: impl IntoIterator<Item = &'a CommandMeta>,
    ) {
        for c in commands {
            self.add(&c.id, &c.label);
            self.add(&c.method, &c.label);
            self.add(&format!("{owner}/{}", c.id), &c.label);
            self.add(&format!("{owner}/{}", c.method), &c.label);
        }
    }

    /// Adds a processor: its code.
    pub fn processor(&mut self, code: &str, label: &str) {
        self.add(code, label);
    }

    fn add(&mut self, key: &str, label: &str) {
        if key.is_empty() || label.is_empty() {
            return;
        }
        self.by_key
            .entry(key.to_string())
            .or_default()
            .insert(label.to_string());
    }

    /// The label of the command `key`; the problem in Ukrainian when there is none or more
    /// than one.
    pub fn label(&self, key: &str) -> Result<&str, String> {
        match self.by_key.get(key) {
            None => Err(format!(
                "маркер {{cmd:{key}}}: такої команди в інтерфейсі немає (метод команди, id команди типу чи код обробки)"
            )),
            Some(labels) if labels.len() == 1 => {
                // saturate: one label, checked above
                Ok(labels.iter().next().map_or("", String::as_str))
            }
            Some(labels) => Err(format!(
                "маркер {{cmd:{key}}}: неоднозначний, команди з цим ключем мають різні назви {labels:?} — назвіть тип: {{cmd:<код типу>/{key}}}"
            )),
        }
    }

    /// `text` with every marker replaced by «<label>», or the problems of all the markers that name
    /// no command.
    pub fn expand(&self, text: &str) -> Result<String, Vec<String>> {
        let mut out = String::with_capacity(text.len());
        let mut problems = Vec::new();
        for piece in pieces(text) {
            match piece {
                Piece::Text(t) => out.push_str(t),
                Piece::Mark(key) => match self.label(key) {
                    Ok(label) => {
                        out.push('«');
                        out.push_str(label);
                        out.push('»');
                    }
                    Err(p) => problems.push(p),
                },
            }
        }
        if problems.is_empty() {
            Ok(out)
        } else {
            Err(problems)
        }
    }

    /// Whether a key names a command.
    pub fn knows(&self, key: &str) -> bool {
        self.by_key.contains_key(key)
    }
}

/// The command labels of a built application; the server expands the markers in help pages with
/// them.
pub fn labels(app: &crate::app::App) -> CommandLabels {
    let mut labels = CommandLabels::default();
    for d in app.document_metas() {
        labels.commands(&d.code, &d.actions);
    }
    for c in app.catalog_metas() {
        labels.commands(&c.code, &c.actions);
    }
    for p in app.processors() {
        labels.processor(&p.code, &p.label);
        labels.commands(&p.code, &p.actions);
    }
    labels
}

/// Expands the markers of one hint in place; the problems go to `errors` with `place`.
fn expand_one(
    labels: &CommandLabels,
    hint: &mut Option<String>,
    place: &str,
    errors: &mut Vec<String>,
) {
    let Some(text) = hint.as_mut() else {
        return;
    };
    match labels.expand(text) {
        Ok(done) => *text = done,
        Err(problems) => errors.extend(problems.into_iter().map(|p| format!("{place}: {p}"))),
    }
}

fn expand_fields(
    labels: &CommandLabels,
    fields: &mut [FieldMeta],
    place: &str,
    errors: &mut Vec<String>,
) {
    for f in fields {
        let at = format!("{place}, поле {}", f.name);
        expand_one(labels, &mut f.hint, &at, errors);
        expand_one(labels, &mut f.read_only_when_hint, &at, errors);
    }
}

fn expand_commands(
    labels: &CommandLabels,
    commands: &mut [CommandMeta],
    place: &str,
    errors: &mut Vec<String>,
) {
    for c in commands {
        let at = format!("{place}, команда {}", c.id);
        expand_one(labels, &mut c.hint, &at, errors);
        expand_fields(labels, &mut c.params, &at, errors);
    }
}

/// The command labels of a built set of types and processors.
pub(crate) fn labels_of(app: &crate::app::AppBuilder) -> CommandLabels {
    let mut labels = CommandLabels::default();
    for (code, e) in &app.documents {
        labels.commands(code, &e.meta.actions);
    }
    for (code, e) in &app.catalogs {
        labels.commands(code, &e.meta.actions);
    }
    for p in app.processors.values() {
        labels.processor(&p.code, &p.label);
        labels.commands(&p.code, &p.actions);
    }
    labels
}

/// Expands the markers in the metadata hints (`App::build` calls it after the commands are
/// resolved): hints of the fields and tables of document and catalog types, of their commands, of
/// processors and of report params. A marker that names no command is a build error.
pub(crate) fn expand_hints(app: &mut crate::app::AppBuilder, errors: &mut Vec<String>) {
    let labels = labels_of(app);
    for (code, e) in app.documents.iter_mut() {
        let place = format!("документ `{code}`");
        let m = &mut e.meta;
        expand_fields(&labels, &mut m.fields, &place, errors);
        for t in &mut m.tables {
            expand_fields(&labels, &mut t.fields, &place, errors);
        }
        for c in &mut m.commands {
            expand_one(&labels, &mut c.hint, &place, errors);
            expand_fields(&labels, &mut c.params, &place, errors);
        }
        expand_commands(&labels, &mut m.actions, &place, errors);
    }
    for (code, e) in app.catalogs.iter_mut() {
        let place = format!("довідник `{code}`");
        let m = &mut e.meta;
        expand_fields(&labels, &mut m.fields, &place, errors);
        for t in &mut m.tables {
            expand_fields(&labels, &mut t.fields, &place, errors);
        }
        expand_commands(&labels, &mut m.actions, &place, errors);
    }
    for (code, p) in app.processors.iter_mut() {
        let place = format!("обробка `{code}`");
        expand_one(&labels, &mut p.hint, &place, errors);
        expand_commands(&labels, &mut p.actions, &place, errors);
    }
    for (code, e) in app.reports.iter_mut() {
        let place = format!("звіт `{code}`");
        expand_fields(&labels, &mut e.meta.params, &place, errors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::CommandScope;

    fn command(id: &str, method: &str, label: &str) -> CommandMeta {
        CommandMeta {
            id: id.into(),
            label: label.into(),
            scope: CommandScope::Item,
            method: method.into(),
            needs: Vec::new(),
            destructive: false,
            irreversible: false,
            confirm: None,
            standard: None,
            permission: None,
            hint: None,
            params: Vec::new(),
        }
    }

    #[test]
    fn a_marker_becomes_the_label_of_its_command() {
        let mut labels = CommandLabels::default();
        labels.commands(
            "vehicle",
            &[command(
                "fuel.tank.create",
                "fuel.tank.create",
                "Створити бак",
            )],
        );
        labels.processor("closing.month", "Закриття місяця");
        assert_eq!(
            labels.expand("Без бака лист не проводиться: {cmd:fuel.tank.create} у картці; потім {cmd: closing.month}."),
            Ok("Без бака лист не проводиться: «Створити бак» у картці; потім «Закриття місяця».".to_string())
        );
        assert_eq!(
            labels.expand("без маркерів"),
            Ok("без маркерів".to_string())
        );
        // An opening without its end is text.
        assert_eq!(labels.expand("{cmd:open"), Ok("{cmd:open".to_string()));
        assert_eq!(
            pieces("а {cmd:x} б {cmd:y"),
            vec![
                Piece::Text("а "),
                Piece::Mark("x"),
                Piece::Text(" б {cmd:y")
            ]
        );
        assert_eq!(marks("{cmd: x }{cmd:y}"), vec!["x", "y"]);
    }

    #[test]
    fn a_marker_of_no_command_or_of_two_labels_is_a_problem() {
        let mut labels = CommandLabels::default();
        labels.commands(
            "a",
            &[
                command("post", "doc.post", "Провести"),
                command("x.fill", "x.fill", "Заповнити"),
            ],
        );
        labels.commands("b", &[command("y.fill", "x.fill", "Заповнити за нормами")]);
        let problems = labels
            .expand("{cmd:nope} і {cmd:x.fill}, {cmd:post}")
            .unwrap_err();
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("{cmd:nope}"), "{problems:?}");
        assert!(problems[1].contains("неоднозначний"), "{problems:?}");
        assert_eq!(labels.label("post"), Ok("Провести"));
        // The type prefix picks one of the two.
        assert_eq!(labels.label("b/x.fill"), Ok("Заповнити за нормами"));
        assert_eq!(labels.label("a/x.fill"), Ok("Заповнити"));
    }
}
