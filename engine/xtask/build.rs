//! The cfg `monorepo`: `ce/` sits inside the private repository (with the YAML cases in `spec/`,
//! the knowledge base, the runner `qa/crates/golden-tests` and `ee/`) rather than alone, as in the
//! export, a clone of the public repository (`make ce-isolated-check`). The xtask tests that check
//! that repository (the table of reads outside a crate over its git index, with `ee/` and `qa/`)
//! are `#[cfg_attr(not(monorepo), ignore = "…")]`: standalone, they are reported as ignored with
//! the reason rather than passed; in the repository they run in its gate.
use std::path::PathBuf;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(monorepo)");
    println!("cargo::rerun-if-changed=build.rs");
    let Some(manifest) = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        return;
    };
    // ce/engine/xtask → the folder that holds ce/. The YAML case runner is what identifies the
    // private repository (no folder of the program has that name).
    let runner = manifest.ancestors().nth(3).map(|r| {
        r.join("qa")
            .join("crates")
            .join("golden-tests")
            .join("Cargo.toml")
    });
    if let Some(runner) = runner.filter(|m| m.is_file()) {
        println!("cargo::rustc-cfg=monorepo");
        // A repository that loses the runner runs the script again (a path that is gone does).
        println!("cargo::rerun-if-changed={}", runner.display());
    }
}
