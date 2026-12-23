//! An inventory of an application's calculation rules (modelled on the one for the rules of the
//! books). It covers what `AppBuilder::build` does not judge: the names and the norms.
//!
//! * every rule has a Ukrainian name and at least one norm with an act and an article; the act of
//!   every norm has its address in the register of acts (`integrity::ACTS`, `norms[].url` of the
//!   explanation);
//! * **ratchet**: a rule with a norm not checked against the primary source
//!   ([`Basis::verified`](crate::platform::integrity::Basis) is `false`, «перевірити») is listed in
//!   the allow file, one code per line. The file may only shrink: a listed code that is not a rule,
//!   or whose norms are all checked, is an error too, so the line is removed once the norm is
//!   checked.
//!
//! The test of the whole application calls [`problems`] with its allow file. The accounting
//! scenarios that prove a rule are not part of the code: the knowledge base maps the code of the
//! rule to them.

use std::collections::BTreeSet;

use crate::app::App;
use crate::platform::integrity::ActUrl;

/// The codes of an allow file: one per line, `#` starts a comment.
pub fn allowlist(text: &str) -> BTreeSet<String> {
    text.lines()
        // saturate: a line of the list without a comment is the line itself
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

fn ukrainian(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'і' | 'ї' | 'є' | 'ґ'))
}

/// The problems of the calculation rules of `app`, empty when there are none. `allow` is the text
/// of the allow file that lists the rules with unverified norms.
pub fn problems(app: &App, allow: &str) -> Vec<String> {
    let allowed = allowlist(allow);
    let mut out = Vec::new();
    let mut unverified = BTreeSet::new();
    for rule in app.calc_rules() {
        let who = format!("правило розрахунку `{}`", rule.code);
        if !ukrainian(&rule.label) {
            out.push(format!("{who}: назва не українською: «{}»", rule.label));
        }
        if !rule.norms.iter().any(|n| n.norm.is_given()) {
            out.push(format!("{who}: немає норми (акт і стаття)"));
        }
        // The explanation opens the act of every norm (`norms[].url`), so the act's address is in
        // the register of acts (`integrity::ACTS`).
        let acts: BTreeSet<&str> = rule
            .norms
            .iter()
            .map(|n| &n.norm)
            .chain(rule.reasons.iter().filter_map(|r| r.norm.as_ref()))
            .filter(|n| n.url().is_none())
            .map(|n| n.act.as_str())
            .collect();
        for act in acts {
            out.push(format!(
                "{who}: акта «{act}» немає в реєстрі актів (engine::integrity::ACTS) — допишіть адресу його тексту на zakon.rada.gov.ua, перевірену запитом"
            ));
        }
        for d in &rule.operands {
            if !ukrainian(&d.label) {
                out.push(format!("{who}: назва операнда `{}` не українською", d.code));
            }
        }
        for d in &rule.reasons {
            if !ukrainian(&d.label) {
                out.push(format!("{who}: текст причини `{}` не українською", d.code));
            }
        }
        if rule.has_unverified_norm() {
            unverified.insert(rule.code.clone());
        }
    }
    for code in unverified.difference(&allowed) {
        out.push(format!(
            "правило розрахунку `{code}` має незвірену норму («перевірити»): звірте її з першоджерелом (`Basis::verified`) або допишіть код у файл дозволів"
        ));
    }
    for code in allowed.difference(&unverified) {
        out.push(format!(
            "файл дозволів називає `{code}`, але такого правила немає або всі його норми звірено: приберіть рядок (файл лише скорочується)"
        ));
    }
    out
}
