//! `modules`: the module manifests (`ce/modules/<code>/module.toml`) match their modules, and every
//! edition crate lists the modules that `cargo xtask modules sync` writes from them.
//!
//! The problems are those of `cargo xtask modules` itself ([`crate::modules::Tree::problems`],
//! [`crate::modules::Tree::stale`]). The allowlist stays empty (the test
//! `the_allowlist_of_modules_is_empty`): a wrong manifest or a stale edition is fixed, never
//! accepted.

use crate::ratchet::{Findings, flag};
use crate::workspace::Input;

pub fn run(input: &Input) -> Result<Findings, String> {
    let tree = input.modules.as_ref().map_err(Clone::clone)?;
    let mut out = Findings::new();
    for p in tree.problems() {
        flag(&mut out, p.key, p.at);
    }
    for file in tree.stale() {
        flag(
            &mut out,
            format!("{file}: stale — cargo xtask modules sync"),
            file,
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_allowlist_of_modules_is_empty() {
        let path = crate::workspace::backend_root().join("engine/xtask/allow/modules.txt");
        let text = std::fs::read_to_string(&path).expect("allow/modules.txt");
        let entries = crate::ratchet::parse(&text).expect("an allowlist");
        assert!(
            entries.is_empty(),
            "the check `modules` accepts no problem: fix the manifest or run `cargo xtask modules \
             sync`, not the list: {entries:?}"
        );
    }
}
