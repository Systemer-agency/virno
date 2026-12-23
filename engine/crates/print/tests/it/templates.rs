//! Every template of this crate (`typ/`) renders on sample data, and every key it reads is in
//! the data its form gives (`print::templates`).
//! The templates of the modules are checked the same way on the demo year by the server test
//! `print::every_print_form_prints_on_the_demo_year`.

use engine::prelude::*;
use print::templates;
use print::testing::{render_document, render_report};
use typst::syntax::{SyntaxKind, SyntaxNode};

use crate::{generic_forms, policy_order, registers};

#[test]
fn every_template_of_the_crate_renders_and_finds_its_keys() {
    templates::start();
    // generic_document (a posted document and a draft), accounting_note (a manual operation)
    let mut t = generic_forms::app();
    let f = generic_forms::fx(&mut t);
    for post in [true, false] {
        let id = generic_forms::delivery(&mut t, &f, 3, post);
        render_document(&t, id, Some("generic_document"));
    }
    // split_appendix: a row split 1 : 2
    let act = generic_forms::split_act(&mut t, &f);
    render_document(&t, act, Some("split_appendix"));
    let manual = t.manual(f.org, "2026-03-10", &[("281", "631", "1200.50")]);
    render_document(&t, manual, None);
    render_document(&t, manual, Some("generic_document"));
    // generic_report: a hierarchy with totals, a register with a two-tier header on A3
    let params = json!({"org": f.org, "from": "2026-01-01", "to": "2026-03-31"});
    render_report(&t, "trial_balance", params, None);
    render_report(&t, "test_register_18", json!({"org": f.org}), None);
    // register356.typ: a journal, Журнал 1 with its statements, the general ledger book
    let (t, org) = registers::app();
    for form in ["ZH3_1", "ZH1"] {
        let p = json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "form": form});
        render_report(&t, "register_356", p, None);
    }
    let p = json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"});
    render_report(&t, "general_ledger", p, Some("general_ledger_book"));
    // policy_order.typ: the typical policy as a draft
    let mut t = policy_order::app();
    let org = policy_order::org(&mut t, true);
    render_report(
        &t,
        "accounting_policy",
        policy_order::params(org, "2026-01-31"),
        None,
    );
    let recorded = templates::finish();

    let ce = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let files: Vec<_> = templates::workspace_files(&ce)
        .into_iter()
        .filter(|f| f.path.starts_with("engine/crates/print/"))
        .collect();
    assert_eq!(files.len(), 7, "the templates of the crate: {files:?}");
    let audit = recorded.audit(&files);
    assert!(audit.is_clean(), "{audit}");
    assert!(audit.reads > 100, "{audit}");
}

/// The functions of Typst that read a citation style (CSL, an XML file) or run a text as code.
const CITATIONS: [&str; 3] = ["bibliography", "cite", "eval"];

/// No template cites anything: typst's CSL style reader (`citationberg`) depends on quick-xml 0.38,
/// which has RUSTSEC-2026-0194 and -0195, and `deny.toml` excuses it because no form reaches it.
#[test]
fn no_template_reads_a_citation_style() {
    fn names(node: &SyntaxNode, out: &mut Vec<String>) {
        if matches!(node.kind(), SyntaxKind::Ident | SyntaxKind::MathIdent) {
            out.push(node.leaf_text().to_string());
        }
        for child in node.children() {
            names(child, out);
        }
    }
    let used = |text: &str| -> Vec<String> {
        let mut out = Vec::new();
        names(&typst::syntax::parse(text), &mut out);
        out.retain(|n| CITATIONS.contains(&n.as_str()));
        out
    };
    // The check itself sees a call, also through the module `std`.
    assert_eq!(
        used("#std.bibliography(\"a.yml\", style: \"b.csl\")"),
        ["bibliography"]
    );

    let ce = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let files = templates::workspace_files(&ce);
    assert!(
        files.len() > 7,
        "the templates of the modules too: {files:?}"
    );
    for f in &files {
        assert_eq!(used(&f.text), Vec::<String>::new(), "{}", f.path);
    }
}
