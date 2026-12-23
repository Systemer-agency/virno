//! The items of the «Обмеження і спрощення» sections of the «Можливості програми» pages, and the
//! page «Відомі обмеження і спрощення» assembled from those sections. Every item has a check that
//! it is still true.
//!
//! The section of a page is its level-2 heading that starts with «Обмеження». It holds items and
//! nothing else: an item is a line `- …` at the start of a line, with the lines indented under it
//! (sub-items, continuations); items are separated by a blank line. Every item carries one mark
//!
//! ```text
//! {lim:<id> | <probe> ; <probe> …}
//! ```
//!
//! `<id>` is `[a-z0-9-]`, unique in the help; a probe is what proves the limitation is still true
//! (the golden test `help_limitations` runs them):
//!
//! * `absent "<words>"`: the program has no such thing. `api.search` for the words finds no method,
//!   type, report, form, processor, setting or section whose name has every word; the words are
//!   words of the item. `absent <KIND> "<words>"` covers one kind only (`SECTION`, `REPORT`, …).
//!   The search sees only names of methods, types, reports, forms, processors, sections, settings
//!   and policy options (by their labels, as `SETTING`). A field of a card or a document, a value
//!   of an option, a check or a warning, a kind of accrual, a print form and a client action are
//!   not in it, so `absent` stays green for an implementation that is named differently or built as
//!   one of these: it is **no proof alone**. An item with `absent` needs another probe that pins
//!   the behaviour (`case`, `test`, `client-test`, `api-only`), or a `present` control for every
//!   `absent` (of the same kind, when the `absent` names one);
//! * `present "<words>"` / `present <KIND> "<words>"`: the control of an `absent`. The search finds
//!   a neighbouring thing the program has (the words are words of the item, and the name of the hit
//!   has every word), so the search does see this part of the program, and the `absent` beside it
//!   means something. It proves nothing alone and appears only beside an `absent`;
//! * `case`: accounting scenarios pin the behaviour. The page does not say which ones (and which
//!   steps): whoever keeps the cases maps the id of the item to them, and their tests check that
//!   the cases parse, run (no `ignore`) and that the named step has an `expect`;
//! * `test <crate>::<name>`: a Rust test of the crate, exactly `fn <name>`, under `#[test]` or
//!   `#[tokio::test]`;
//! * `client-test <file>::<name>`: a test of the client in `engine/app/test/<file>` named exactly
//!   `<name>`, the string of its `test(…)` / `testWidgets(…)` (the keyboard, a screen); a name with
//!   `;` or `}` goes in quotes: `client-test <file>::"<name>"`;
//! * `api-only <method>`: the method has no screen (`x-apiOnly`);
//! * `unproven "<reason>"`: the item is true according to the code, but nothing pins it and no
//!   short test can (a device, a browser, the feel of a screen). The reason says why (in quotes, so
//!   that `;` and `}` inside it end nothing). It is the only probe in its mark, since an item with
//!   a proof needs no excuse, and the test lists every such item, so the help never passes off an
//!   unpinned item as a pinned one.
//!
//! The mark is for the program, not for the accountant: the served page has none ([`strip_marks`]).
//! The page `limitations` has a line `{limitations}` where its items go ([`assemble`]): the items
//! of every page, in table-of-contents order, under the title of their page.

use std::fmt;

/// The id of the page assembled from the sections.
pub const SUMMARY_PAGE: &str = "limitations";
/// The line of the summary that the items replace.
pub const PLACEHOLDER: &str = "{limitations}";
/// The start of an item's mark.
pub const MARK: &str = "{lim:";

/// A check that a limitation is still true.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// The program has no such thing: the words find nothing (of the kind, when given).
    Absent { kind: Option<String>, words: String },
    /// The control of a [`Probe::Absent`]: the words find something the program has.
    Present { kind: Option<String>, words: String },
    /// Accounting scenarios pin it; the keeper of the cases maps the id of the item to them.
    Case,
    /// A Rust test `fn <name>` (under `#[test]` / `#[tokio::test]`) of a crate.
    Test { krate: String, name: String },
    /// The method has no screen.
    ApiOnly(String),
    /// A test of the client in `engine/app/test/<file>` named exactly `name`.
    ClientTest { file: String, name: String },
    /// Not proven: true according to the code but pinned by nothing; holds the reason.
    Unproven(String),
}

impl fmt::Display for Probe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Probe::Absent { kind: None, words } => write!(f, "absent \"{words}\""),
            Probe::Absent {
                kind: Some(k),
                words,
            } => write!(f, "absent {k} \"{words}\""),
            Probe::Present { kind: None, words } => write!(f, "present \"{words}\""),
            Probe::Present {
                kind: Some(k),
                words,
            } => write!(f, "present {k} \"{words}\""),
            Probe::ClientTest { file, name } => write!(f, "client-test {file}::{name}"),
            Probe::Case => write!(f, "case"),
            Probe::Test { krate, name } => write!(f, "test {krate}::{name}"),
            Probe::ApiOnly(method) => write!(f, "api-only {method}"),
            Probe::Unproven(reason) => write!(f, "unproven \"{reason}\""),
        }
    }
}

impl Probe {
    fn parse(text: &str) -> Result<Probe, String> {
        let text = text.trim();
        // A probe without an argument is its kind alone.
        let (kind, arg) = match text.split_once(' ') {
            Some(parts) => parts,
            None => (text, ""),
        };
        let arg = arg.trim();
        let need = |what: &str| -> Result<String, String> {
            if arg.is_empty() || arg.contains(char::is_whitespace) {
                Err(format!(
                    "перевірка «{text}»: після {kind} — {what} одним словом"
                ))
            } else {
                Ok(arg.to_string())
            }
        };
        match kind {
            "absent" | "present" => {
                let (of, quoted) = match arg.split_once(' ') {
                    Some((k, rest)) if !k.starts_with('"') => (Some(k.to_string()), rest.trim()),
                    _ => (None, arg),
                };
                let words = quoted
                    .strip_prefix('"')
                    .and_then(|a| a.strip_suffix('"'))
                    .filter(|w| !w.trim().is_empty())
                    .ok_or_else(|| {
                        format!("перевірка «{text}»: {kind} [ВИД] \"<слова>\" — слова в лапках")
                    })?
                    .trim()
                    .to_string();
                Ok(if kind == "absent" {
                    Probe::Absent { kind: of, words }
                } else {
                    Probe::Present { kind: of, words }
                })
            }
            "client-test" => {
                let (file, name) = arg
                    .split_once("::")
                    .filter(|(f, n)| !f.is_empty() && !n.trim().is_empty())
                    .ok_or_else(|| {
                        format!("перевірка «{text}»: client-test <файл>::<назва тесту>")
                    })?;
                let name = name.trim();
                // A name with `;` or `}` is written in quotes; otherwise as it is.
                let name = match name.strip_prefix('"').and_then(|n| n.strip_suffix('"')) {
                    Some(quoted) => quoted,
                    None => name,
                };
                Ok(Probe::ClientTest {
                    file: file.to_string(),
                    name: name.to_string(),
                })
            }
            "unproven" => arg
                .strip_prefix('"')
                .and_then(|a| a.strip_suffix('"'))
                .map(str::trim)
                .filter(|r| !r.is_empty())
                .map(|r| Probe::Unproven(r.to_string()))
                .ok_or_else(|| {
                    format!("перевірка «{text}»: unproven \"<причина>\" — причина в лапках")
                }),
            // The cases themselves are not named on the page.
            "case" if arg.is_empty() => Ok(Probe::Case),
            "case" => Err(format!(
                "перевірка «{text}»: лише case — випадки сторінка не називає"
            )),
            // The decision a simplification rests on is a record of the project, not of the public
            // help: it is kept beside the pages, never in them.
            "decision" => Err(format!(
                "перевірка «{text}»: рішення, на якому стоїть спрощення, у довідці не називають — лише перевірка, що його закріплює (case, test, client-test, api-only) або unproven"
            )),
            "api-only" => need("метод").map(Probe::ApiOnly),
            "test" => {
                let full = need("<крейт>::<тест>")?;
                match full.split_once("::") {
                    Some((krate, name)) if !krate.is_empty() && !name.is_empty() => {
                        Ok(Probe::Test {
                            krate: krate.to_string(),
                            name: match name.rsplit_once("::") {
                                Some((_, last)) => last,
                                None => name,
                            }
                            .to_string(),
                        })
                    }
                    _ => Err(format!("перевірка «{text}»: test <крейт>::<тест>")),
                }
            }
            _ => Err(format!(
                "перевірка «{text}»: невідомий вид «{kind}» (absent, present, case, test, client-test, api-only, unproven)"
            )),
        }
    }
}

/// An item of an «Обмеження» section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    /// The Markdown of the item without its mark: the line `- …` and the lines under it.
    pub text: String,
    pub probes: Vec<Probe>,
    /// The 1-based line of the body where the item starts.
    pub line: usize,
}

/// The section «Обмеження» of a page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Section {
    /// The heading as written (without `## ` and the explicit anchor).
    pub heading: String,
    pub items: Vec<Item>,
    /// What is wrong in the section, in Ukrainian, with the line.
    pub problems: Vec<String>,
}

/// Whether a line is a heading of level 2.
fn h2(line: &str) -> Option<&str> {
    line.strip_prefix("## ").map(str::trim)
}

/// The text of a heading without its explicit anchor `{#…}`.
fn heading_text(raw: &str) -> &str {
    match raw.rsplit_once("{#") {
        Some((t, a)) if a.ends_with('}') => t.trim(),
        _ => raw,
    }
}

/// Whether the heading of level 2 `raw` opens a section «Обмеження».
pub fn is_section(raw: &str) -> bool {
    heading_text(raw).starts_with("Обмеження")
}

/// Splits `text` at the first `sep` outside `"…"` (a test name or a reason may contain `;` and
/// `}`); `None` if there is none.
fn split_once_outside_quotes(text: &str, sep: char) -> Option<(&str, &str)> {
    let mut quoted = false;
    for (i, c) in text.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if c == sep && !quoted {
            let (before, from_sep) = text.split_at(i);
            let mut after = from_sep.chars();
            after.next();
            return Some((before, after.as_str()));
        }
    }
    None
}

/// Why the probes of an item prove nothing even though they hold; `None` if they do prove it. An
/// `absent` sees only names, so it needs a probe beside it that pins the behaviour, or a `present`
/// control of its kind; a `present` is a control and appears only beside an `absent`.
fn absent_alone(probes: &[Probe]) -> Option<String> {
    let absent: Vec<&Option<String>> = probes
        .iter()
        .filter_map(|p| {
            if let Probe::Absent { kind, .. } = p {
                Some(kind)
            } else {
                None
            }
        })
        .collect();
    let present: Vec<&Option<String>> = probes
        .iter()
        .filter_map(|p| {
            if let Probe::Present { kind, .. } = p {
                Some(kind)
            } else {
                None
            }
        })
        .collect();
    if absent.is_empty() {
        return (!present.is_empty()).then(|| {
            "present — лише контроль поруч з absent, сам він нічого не доводить".to_string()
        });
    }
    let pins = probes.iter().any(|p| {
        matches!(
            p,
            Probe::Case | Probe::Test { .. } | Probe::ClientTest { .. } | Probe::ApiOnly(_)
        )
    });
    if pins {
        return None;
    }
    let bare: Vec<String> = absent
        .iter()
        .filter(|a| {
            !present
                .iter()
                .any(|p| a.is_none() || p.as_deref() == a.as_deref())
        })
        .map(|a| match a {
            Some(kind) => kind.clone(),
            None => "будь-якого виду".to_string(),
        })
        .collect();
    (!bare.is_empty()).then(|| {
        format!(
            "absent сам не доказ (пошук бачить лише назви) — додайте case / test / client-test, що закріплює поведінку, або контроль present того самого виду ({})",
            bare.join(", ")
        )
    })
}

/// Parses the mark of an item: returns its id and probes, and the item without the mark.
fn mark_of(text: &str) -> Result<(String, Vec<Probe>, String), String> {
    let Some((before, body)) = text.split_once(MARK) else {
        return Err("пункт без позначки {lim:<id> | <перевірка>}".to_string());
    };
    let Some((inner, after)) = split_once_outside_quotes(body, '}') else {
        return Err("позначка {lim: без закривної дужки }".to_string());
    };
    if after.contains(MARK) {
        return Err("у пункті дві позначки {lim:…}".to_string());
    }
    let (id, probes) = inner
        .split_once('|')
        .ok_or_else(|| format!("позначка {{lim:{inner}}}: після id — «|» і перевірка"))?;
    let id = id.trim();
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(format!(
            "позначка {{lim:{inner}}}: id — латинські малі, цифри й «-»"
        ));
    }
    let mut parsed = Vec::new();
    let mut rest = probes;
    while let Some((p, next)) = split_once_outside_quotes(rest, ';') {
        parsed.push(Probe::parse(p)?);
        rest = next;
    }
    parsed.push(Probe::parse(rest)?);
    if parsed.len() > 1 && parsed.iter().any(|p| matches!(p, Probe::Unproven(_))) {
        return Err(format!(
            "позначка {{lim:{inner}}}: unproven — лише сам: пункт з доказом не потребує причини"
        ));
    }
    if let Some(p) = absent_alone(&parsed) {
        return Err(format!("позначка {{lim:{inner}}}: {p}"));
    }
    let mut without = String::with_capacity(text.len());
    without.push_str(before.trim_end());
    without.push_str(after);
    Ok((id.to_string(), parsed, without))
}

/// The «Обмеження» section of a page body; `None` if the page has none.
pub fn section(body: &str) -> Option<Section> {
    let lines: Vec<&str> = body.lines().collect();
    let (start, raw) = lines
        .iter()
        .enumerate()
        .find_map(|(i, l)| h2(l).filter(|h| is_section(h)).map(|h| (i, h)))?;
    let heading = heading_text(raw).to_string();
    let mut s = Section {
        heading,
        ..Section::default()
    };
    let mut fenced = false;
    // The item being read: its first line and its lines.
    let mut current: Option<(usize, Vec<&str>)> = None;
    let finish = |current: &mut Option<(usize, Vec<&str>)>, s: &mut Section| {
        if let Some((line, text)) = current.take() {
            match mark_of(&text.join("\n")) {
                Ok((id, probes, text)) => s.items.push(Item {
                    id,
                    text,
                    probes,
                    line,
                }),
                Err(p) => s.problems.push(format!("рядок {line}: {p}")),
            }
        }
    };
    for (i, line) in lines.iter().enumerate().skip(start + 1) {
        let no = i + 1;
        if !fenced && (h2(line).is_some() || line.starts_with("# ")) {
            break;
        }
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if !fenced && line.starts_with("- ") {
            finish(&mut current, &mut s);
            current = Some((no, vec![line]));
        } else if line.trim().is_empty() {
            finish(&mut current, &mut s);
        } else if fenced || line.starts_with(' ') || line.starts_with('\t') {
            match current.as_mut() {
                Some((_, text)) => text.push(line),
                None => s
                    .problems
                    .push(format!("рядок {no}: рядок з відступом поза пунктом")),
            }
        } else {
            finish(&mut current, &mut s);
            s.problems.push(format!(
                "рядок {no}: у розділі «Обмеження» лише пункти «- …» з позначкою {{lim:…}} — «{}»",
                line.chars().take(60).collect::<String>()
            ));
        }
    }
    finish(&mut current, &mut s);
    Some(s)
}

/// The body without the item marks: what the accountant reads.
pub fn strip_marks(body: &str) -> String {
    if !body.contains(MARK) {
        return body.to_string();
    }
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some((before, after)) = rest.split_once(MARK) {
        out.push_str(before.trim_end_matches(' '));
        match after.split_once('}') {
            Some((_, tail)) => rest = tail,
            None => {
                // An unclosed mark (the test reports it) is shown as written.
                out.push_str(MARK);
                out.push_str(after);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// A page whose section goes to the summary.
#[derive(Debug, Clone)]
pub struct Source<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub file: &'a str,
    pub section: Section,
}

/// The anchor of a section heading (the rule of the server, `super::anchor_of`).
fn anchor_of_heading(heading: &str) -> String {
    super::anchor_of(heading)
}

/// Builds the summary: `body` with the line [`PLACEHOLDER`] replaced by the items of `sources`, the
/// items of each page under `## <title> {#<page id>}` with a link to that page's section.
pub fn assemble(body: &str, sources: &[Source<'_>]) -> String {
    let mut parts = String::new();
    for s in sources.iter().filter(|s| !s.section.items.is_empty()) {
        parts.push_str(&format!("## {} {{#{}}}\n\n", s.title, s.id));
        for item in &s.section.items {
            parts.push_str(&item.text);
            parts.push('\n');
        }
        parts.push_str(&format!(
            "\nПодробиці — [{}]({}#{}).\n\n",
            s.title,
            s.file,
            anchor_of_heading(&s.section.heading)
        ));
    }
    let mut out = String::with_capacity(body.len() + parts.len());
    for line in body.split_inclusive('\n') {
        if line.trim() == PLACEHOLDER {
            out.push_str(&parts);
        } else {
            out.push_str(line);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "## Призначення\n\nТекст.\n\n## Обмеження і спрощення\n\n- **Норм немає**: вводяться руками. {lim:fuel-norms | absent \"базові норми\" ; present \"норми\"}\n  - підпункт\n- Самоскиди — пізніше. {lim:fuel-dump | case}\n\n## Автододаток\n";

    #[test]
    fn the_items_of_the_section_with_their_marks() {
        let s = section(PAGE).unwrap();
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        assert_eq!(s.heading, "Обмеження і спрощення");
        assert_eq!(s.items.len(), 2);
        assert_eq!(s.items[0].id, "fuel-norms");
        assert_eq!(
            s.items[0].text,
            "- **Норм немає**: вводяться руками.\n  - підпункт"
        );
        assert_eq!(
            s.items[0].probes,
            vec![
                Probe::Absent {
                    kind: None,
                    words: "базові норми".into()
                },
                Probe::Present {
                    kind: None,
                    words: "норми".into()
                }
            ]
        );
        assert_eq!(s.items[1].probes, vec![Probe::Case]);
        assert_eq!(s.items[1].line, 9);
    }

    /// The page does not name the cases of an item: `case` takes no argument.
    #[test]
    fn a_case_probe_names_no_case() {
        let s = section("## Обмеження\n\n- Так. {lim:a | case}\n- Ні. {lim:b | case fuel/x}\n")
            .unwrap();
        assert_eq!(s.items[0].probes, vec![Probe::Case]);
        assert_eq!(s.problems.len(), 1, "{:?}", s.problems);
        assert!(s.problems[0].contains("випадки сторінка не називає"));
    }

    #[test]
    fn a_line_that_is_not_an_item_or_an_item_without_a_mark_is_a_problem() {
        let s = section(
            "## Обмеження\n\nВступ.\n\n- Без позначки.\n- Так {lim:x | nope 1}\n- Ні {lim:y | absent SECTION \"Транспорт\" ; client-test shell/x_test.dart::Alt+N}\n",
        )
        .unwrap();
        assert_eq!(s.problems.len(), 3, "{:?}", s.problems);
        assert!(s.problems[0].contains("лише пункти"));
        assert!(s.problems[1].contains("без позначки"));
        assert!(s.problems[2].contains("невідомий вид"));
        assert_eq!(
            s.items[0].probes,
            vec![
                Probe::Absent {
                    kind: Some("SECTION".into()),
                    words: "Транспорт".into()
                },
                Probe::ClientTest {
                    file: "shell/x_test.dart".into(),
                    name: "Alt+N".into()
                }
            ]
        );
        assert!(section("## Призначення\n").is_none());
        let s = section(
            "## Обмеження\n\n- Жест. {lim:q | client-test a_test.dart::\"swipe; «☰» {does}\" ; case}\n",
        )
        .unwrap();
        assert!(s.problems.is_empty(), "{:?}", s.problems);
        assert_eq!(
            s.items[0].probes,
            vec![
                Probe::ClientTest {
                    file: "a_test.dart".into(),
                    name: "swipe; «☰» {does}".into()
                },
                Probe::Case
            ]
        );
        let s = section(
            "## Обмеження\n\n- Жест. {lim:g | unproven \"лише на пристрої\"}\n- Два. {lim:h | case ; unproven \"ні\"}\n- Без причини. {lim:i | unproven}\n",
        )
        .unwrap();
        assert_eq!(
            s.items[0].probes,
            vec![Probe::Unproven("лише на пристрої".into())]
        );
        assert_eq!(s.problems.len(), 2, "{:?}", s.problems);
        assert!(s.problems[0].contains("лише сам"));
        assert!(s.problems[1].contains("причина в лапках"));
    }

    /// `absent` sees only names: alone it proves nothing, and there is no allow-list.
    #[test]
    fn an_absent_needs_a_pinning_probe_or_a_present_control_of_its_kind() {
        let s = section(concat!(
            "## Обмеження\n\n",
            "- Сам. {lim:a | absent \"x\"}\n",
            "- Два absent. {lim:b | absent \"x\" ; absent \"y\"}\n",
            "- Контроль іншого виду. {lim:c | absent REGFORM \"x\" ; present REPORT \"y\"}\n",
            "- Контроль без виду до виду. {lim:d | absent REGFORM \"x\" ; present \"y\"}\n",
            "- Лише контроль. {lim:e | present \"y\"}\n",
            "- Контроль. {lim:f | absent \"x\" ; absent \"z\" ; present \"y\"}\n",
            "- Контроль виду. {lim:g | absent REGFORM \"x\" ; present REGFORM \"y\"}\n",
            "- Вужчий контроль. {lim:h | absent \"x\" ; present REPORT \"y\"}\n",
            "- Випадок. {lim:i | absent \"x\" ; case}\n",
            "- Рішення поза довідкою. {lim:j | absent \"x\" ; decision X-1}\n",
            "- Тест. {lim:k | absent \"x\" ; test server::t}\n",
            "- Клієнт. {lim:l | absent \"x\" ; client-test a_test.dart::n}\n",
            "- Лише API. {lim:m | absent \"x\" ; api-only a.b}\n",
        ))
        .unwrap();
        let ids: Vec<&str> = s.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["f", "g", "h", "i", "k", "l", "m"]);
        assert_eq!(s.problems.len(), 6, "{:?}", s.problems);
        for p in &s.problems[..4] {
            assert!(
                p.contains("absent сам не доказ") || p.contains("лише контроль"),
                "{p}"
            );
        }
        assert!(s.problems[2].contains("REGFORM"), "{}", s.problems[2]);
        assert!(s.problems[4].contains("лише контроль"), "{}", s.problems[4]);
        // The help does not name the decision a simplification rests on.
        assert!(
            s.problems[5].contains("у довідці не називають"),
            "{}",
            s.problems[5]
        );
        assert_eq!(
            s.items[1].probes[1],
            Probe::Present {
                kind: Some("REGFORM".into()),
                words: "y".into()
            }
        );
        assert_eq!(s.items[1].probes[1].to_string(), "present REGFORM \"y\"");
    }

    #[test]
    fn the_served_page_has_no_marks_and_the_summary_takes_the_items() {
        assert_eq!(
            strip_marks("- Так. {lim:a | case}\n- Ні {lim:b | case} кінець\n"),
            "- Так.\n- Ні кінець\n"
        );
        let summary = assemble(
            "## Призначення\n\nВступ.\n\n{limitations}\n",
            &[Source {
                id: "fuel",
                title: "Транспорт і ПММ",
                file: "23-fuel.md",
                section: section(PAGE).unwrap(),
            }],
        );
        assert!(
            summary.contains("## Транспорт і ПММ {#fuel}\n\n- **Норм немає**"),
            "{summary}"
        );
        assert!(
            summary.contains("Подробиці — [Транспорт і ПММ](23-fuel.md#обмеження-і-спрощення)."),
            "{summary}"
        );
        assert!(!summary.contains("{limitations}"));
    }
}
