//! Declaration checks on the full application. Every check is a `build` error except the part of
//! D05 whose target is under another module's prefix, or is a type this build lacks. In a build
//! without some module, that is a reference into the missing module (a module's tests build it
//! alone), so it is reported by `App::declaration_findings` instead of being an error. Here every
//! module is present, so such a finding is a typo. The full application has none, and there is no
//! list of accepted findings (D03 of a norm is a `build` error).

#[test]
fn the_full_application_has_no_findings_of_the_declarations() {
    let app = crate::app_builder().build().expect("server build");
    let findings: Vec<&str> = app
        .declaration_findings()
        .iter()
        .map(|f| f.text.as_str())
        .collect();
    assert!(
        findings.is_empty(),
        "a reference that resolves nowhere on the full application (D05):\n{}",
        findings.join("\n")
    );
}

/// No module of the application uses the exemption for test registrations (`Manifest::of_tests`)
/// from D03 on object codes and from the D13 obligations.
#[test]
fn no_module_of_the_application_is_the_registrations_of_a_test() {
    let app = crate::app_builder().build().expect("server build");
    let of_tests: Vec<&str> = app
        .manifests()
        .iter()
        .filter(|m| m.is_of_tests())
        .map(|m| m.code)
        .collect();
    assert_eq!(of_tests, Vec::<&str>::new());
}

/// The document types without a print form of their own (`Manifest::unprinted`, D13) are a closed
/// list in the manifests. `build` keeps it exact (listing a type that prints, or that the module
/// does not register, is an error), and this test lets it only shrink. Remove the line when a type
/// gets its form; a new document type must have one. The same applies to modules without an
/// `api.guide` recipe (`Manifest::without_guide`, D13): a new module provides a recipe. No list of
/// codes without a prefix exists: every module code is `<space>.<name>`, and D03 of `build` has no
/// exception.
#[test]
fn the_unprinted_types_and_the_modules_without_a_recipe_only_shrink() {
    // The lists are compared exactly: comparing only totals would let a new entry replace a removed
    // one. The lines are `<module> unprinted <code>` and `<module> without_guide`. `D13_UPDATE=1`
    // rewrites the file when the lists have only shrunk.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/it/d13_exceptions.txt");
    let app = crate::app_builder().build().expect("server build");
    let mut now: Vec<String> = Vec::new();
    for m in app.manifests() {
        for (code, _) in &m.unprinted {
            now.push(format!("{} unprinted {code}", m.code));
        }
        // A module an agent sees without a recipe of api.guide (`Manifest::without_guide`, D13):
        // the agent finds its way by `api.module` alone.
        if m.without_guide.is_some() {
            now.push(format!("{} without_guide", m.code));
        }
    }
    now.sort();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let kept: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    let new: Vec<&String> = now.iter().filter(|l| !kept.contains(l)).collect();
    assert!(
        new.is_empty(),
        "new document types without a print form or modules without a recipe: a new type \
         prints (ст. 9 Закону 996-XIV, D13), a new module gives a recipe of api.guide (D13), the \
         lists only shrink:\n{}",
        new.iter()
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
    let gone: Vec<&String> = kept.iter().filter(|l| !now.contains(l)).collect();
    if !gone.is_empty() && std::env::var_os("D13_UPDATE").is_some() {
        let mut out = String::from(
            "# The exceptions of D13 (server/tests/it/declarations.rs): the document types \
             without a print form of their own (`Manifest::unprinted`) and the modules without \
             a recipe of api.guide (`Manifest::without_guide`). They only shrink.\n",
        );
        for l in &now {
            out.push_str(l);
            out.push('\n');
        }
        std::fs::write(&path, out).expect("write the list");
        return;
    }
    assert!(
        gone.is_empty(),
        "the lists shrank: remove the lines (or D13_UPDATE=1):\n{}",
        gone.iter()
            .map(|l| l.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    );
}
