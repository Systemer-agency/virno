//! Tests of `cargo xtask modules`: the manifest, the problems of a tree, what the sync writes and
//! the copying of a template, on small trees under the temporary directory of the process.

use std::path::{Path, PathBuf};

use super::generate::{CARGO_BEGIN, CARGO_END, RUST_FILE, relative, with_block};
use super::manifest::{Tier, is_code, parse};
use super::scaffold::{
    add_after, camel, free_order, pascal, replace_code, rewrite, with_module, with_number_prefix,
    with_order,
};
use super::{ApiRow, Tree, parse_api};

/// A fresh folder under the temporary directory of the process (`TMPDIR`), removed when dropped.
struct Scratch(PathBuf);

impl std::ops::Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> Scratch {
    let dir = std::env::temp_dir().join(format!("xtask-modules-{}-{name}", std::process::id()));
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    std::fs::create_dir_all(&dir).unwrap();
    Scratch(dir.canonicalize().unwrap())
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_ledger_manifest_reads() {
    let m = parse(
        "code = \"production\"\nname = \"Виробництво\"\ntier = \"ledger\"\n\
         type = \"ProductionModule\"\norder = 120\nrequires = [\"inventory\"]\n\n\
         [[client]]\nfile = \"../../engine/app/lib/features/production/production_module.dart\"\n\
         name = \"productionModule\"\n",
        Path::new("/ce/modules/production"),
    )
    .unwrap();
    assert_eq!(m.tier, Tier::Ledger);
    assert_eq!(m.order, Some(120));
    assert_eq!(m.requires, ["inventory"]);
    assert_eq!(m.backend(), Path::new("/ce/modules/production/backend"));
    assert_eq!(m.client[0].name, "productionModule");
    assert_eq!(m.sdk, None);
    assert!(!m.example);
}

#[test]
fn an_extension_names_its_contract_and_has_no_order() {
    let m = parse(
        "code = \"cost_plan\"\nname = \"План\"\ntier = \"extension\"\nsdk = \"1.x\"\n\
         type = \"CostPlanModule\"\nexample = true\n",
        Path::new("/ce/modules/cost_plan"),
    )
    .unwrap();
    assert_eq!((m.tier, m.order, m.example), (Tier::Extension, None, true));
    let problems = parse(
        "code = \"cost_plan\"\nname = \"План\"\ntier = \"extension\"\ntype = \"C\"\norder = 1\n",
        Path::new("/ce/modules/cost_plan"),
    )
    .unwrap_err()
    .join("\n");
    assert!(problems.contains("no `sdk`"), "{problems}");
    assert!(problems.contains("`order` in an extension"), "{problems}");
}

#[test]
fn every_problem_of_a_manifest_is_reported_at_once() {
    let problems = parse(
        "code = \"Trade\"\ntier = \"addon\"\nsdk = \"1\"\ntype = \"tradeModule\"\n\
         requires = [\"Inventory\"]\ncolour = 1\n[[client]]\nfile = \"x.dart\"\n",
        Path::new("/ce/modules/trade"),
    )
    .unwrap_err();
    let all = problems.join("\n");
    for expected in [
        "unknown key `colour`",
        "`code = \"Trade\"`",
        "no `name`",
        "`tier = \"addon\"`: known are \"ledger\" and \"extension\"",
        "`sdk = \"1\"`",
        "`type = \"tradeModule\"`",
        "`requires`: String(\"Inventory\") is not a code of a module",
        "`client[0]`: a client module has `file` and `name`",
    ] {
        assert!(all.contains(expected), "{expected} in\n{all}");
    }
    let problems = parse(
        "code = \"trade\"\nname = \"Т\"\ntier = \"ledger\"\ntype = \"T\"\n",
        Path::new("/ce/modules/sales"),
    )
    .unwrap_err()
    .join("\n");
    assert!(problems.contains("in the folder `sales`"), "{problems}");
    assert!(problems.contains("no `order`"), "{problems}");
    assert!(parse("code = ", Path::new("/ce/modules/x")).is_err());
}

#[test]
fn a_code_is_snake_case_and_has_its_other_cases() {
    for good in ["trade", "cost_plan", "a1"] {
        assert!(is_code(good), "{good}");
    }
    for bad in ["", "Trade", "1a", "a__b", "a_", "a-b", &"a".repeat(33)] {
        assert!(!is_code(bad), "{bad}");
    }
    assert_eq!(pascal("cost_plan"), "CostPlan");
    assert_eq!(camel("cost_plan"), "costPlan");
}

#[test]
fn the_table_of_the_reference_of_the_api_is_read() {
    let text = "# API\n\n## Модулі\n\n| Модуль | Що в ньому | Потребує | Методів |\n\
                |---|---|---|---:|\n\
                | [`engine`](engine.md) Ядро | Довідники |  | 152 |\n\
                | [`closing`](closing.md) Закриття періоду | Податок (profitTax.*) | `statements` | 9 |\n\
                | [`fuel`](fuel.md) Транспорт і ПММ | ПММ | `inventory`, `payroll` | 7 |\n\n\
                | Префікс | Що |\n|---|---|\n| [`x`](x.md) Не модуль | | `y` |\n";
    let rows = parse_api(text);
    let row = |code: &str, name: &str, requires: &[&str]| ApiRow {
        code: code.to_string(),
        name: name.to_string(),
        requires: requires.iter().map(|r| (*r).to_string()).collect(),
    };
    assert_eq!(
        rows,
        [
            row("engine", "Ядро", &[]),
            row("closing", "Закриття періоду", &["statements"]),
            row("fuel", "Транспорт і ПММ", &["inventory", "payroll"]),
        ]
    );
}

#[test]
fn a_path_is_written_from_a_folder() {
    let root = scratch("relative");
    for d in ["a/b/c", "a/d"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    assert_eq!(relative(&root.join("a/b/c"), &root.join("a/d")), "../../d");
    assert_eq!(relative(&root.join("a"), &root.join("a/b/c")), "b/c");
    assert_eq!(relative(&root.join("a/d"), &root.join("a/d")), ".");
}

#[test]
fn the_block_of_the_dependencies_is_replaced_and_nothing_else() {
    let manifest = format!(
        "[package]\nname = \"e\"\n\n[dependencies]\nserver = {{ path = \"../server\" }}\n\
         {CARGO_BEGIN} — written by the sync\nold = {{ path = \"x\" }}\n{CARGO_END}\nother = \"1\"\n"
    );
    let got = with_block(&manifest, &["a = { path = \"../a\" }".to_string()]).unwrap();
    assert_eq!(
        got,
        format!(
            "[package]\nname = \"e\"\n\n[dependencies]\nserver = {{ path = \"../server\" }}\n\
             {CARGO_BEGIN} — written by the sync\na = {{ path = \"../a\" }}\n{CARGO_END}\n\
             other = \"1\"\n"
        )
    );
    assert!(with_block("[dependencies]\n", &[]).is_err());
    assert!(with_block(&format!("{CARGO_END}\n{CARGO_BEGIN}\n"), &[]).is_err());
}

/// A crate of the [`program`] workspace: its manifest and crate root.
fn krate(root: &Path, dir: &str, name: &str, metadata: &str, lib: &str) {
    write(
        root,
        &format!("{dir}/Cargo.toml"),
        &format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{metadata}"
        ),
    );
    write(root, &format!("{dir}/src/lib.rs"), lib);
}

/// A small `ce/`: the ledger modules `stock` (10) and `sales` (20, requires stock), an extension,
/// the template of each tier, an edition crate and the table of the API reference. It is a real
/// Cargo workspace, so `cargo metadata` reads it.
fn program(name: &str) -> Scratch {
    let root = scratch(name);
    let ledger = |code: &str, ty: &str, order: u32, extra: &str| {
        krate(
            &root,
            &format!("modules/{code}/backend"),
            &format!("mod-{code}"),
            "",
            &format!("pub struct {ty};\n"),
        );
        write(
            &root,
            &format!("modules/{code}/module.toml"),
            &format!(
                "code = \"{code}\"\nname = \"{ty} name\"\ntier = \"ledger\"\ntype = \"{ty}\"\n\
                 order = {order}\n{extra}"
            ),
        );
    };
    ledger("stock", "StockModule", 10, "");
    ledger(
        "sales",
        "SalesModule",
        20,
        "requires = [\"stock\"]\n\n[[client]]\nfile = \"../../engine/app/lib/sales_module.dart\"\n\
         name = \"salesModule\"\n",
    );
    ledger(
        "template",
        "TemplateModule",
        15,
        "# the template\nexample = true\n",
    );
    write(
        &root,
        "modules/template/backend/src/template_item.rs",
        "pub const TEMPLATE_ITEM: &str = \"template.item\";\npub struct TemplateItem;\n",
    );
    for (code, ty, example) in [
        ("plans", "PlansModule", ""),
        ("sample", "SampleModule", "example = true\n"),
    ] {
        krate(
            &root,
            &format!("modules/{code}/backend"),
            &format!("{code}-module"),
            &format!("\n[package.metadata.oblik]\ntier = \"extension\"\ncode = \"{code}\"\n"),
            &format!("pub struct {ty};\n"),
        );
        write(
            &root,
            &format!("modules/{code}/module.toml"),
            &format!(
                "code = \"{code}\"\nname = \"{ty} name\"\ntier = \"extension\"\nsdk = \"1.x\"\n\
                 type = \"{ty}\"\n{example}"
            ),
        );
    }
    write(
        &root,
        "engine/app/lib/sales_module.dart",
        "final salesModule = ClientModule(\n  'sales',\n);\n",
    );
    write(
        &root,
        "edition/Cargo.toml",
        &format!(
            "[package]\nname = \"edition-x\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
             [package.metadata.oblik.edition]\nmodules = [\"../modules\"]\n\n[dependencies]\n\
             {CARGO_BEGIN}\n{CARGO_END}\n"
        ),
    );
    write(&root, "edition/src/lib.rs", "");
    write(
        &root,
        "engine/docs/api/README.md",
        "| Модуль | Що в ньому | Потребує | Методів |\n|---|---|---|---:|\n\
         | [`stock`](stock.md) StockModule name | Склад |  | 1 |\n\
         | [`sales`](sales.md) SalesModule name | Продаж | `stock` | 1 |\n",
    );
    write(
        &root,
        "Cargo.toml",
        "[workspace]\nresolver = \"3\"\nmembers = [\n    \"modules/stock/backend\",\n    \
         \"modules/sales/backend\",\n    \"modules/template/backend\",\n    \
         \"modules/plans/backend\",\n    \"modules/sample/backend\",\n    \"edition\",\n]\n\n\
         [workspace.dependencies]\nmod-stock = { path = \"modules/stock/backend\" }\n\
         mod-template = { path = \"modules/template/backend\" }\n",
    );
    root
}

fn tree(root: &Path) -> Tree {
    super::load(root).unwrap()
}

fn keys(t: &Tree) -> String {
    t.problems()
        .into_iter()
        .map(|p| p.key)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_sync_writes_the_ledger_modules_of_an_edition_by_order() {
    let root = program("sync");
    let t = tree(&root);
    assert_eq!(keys(&t), "", "a clean tree");
    let files = super::outputs(&t, &t.editions[0]).unwrap();
    let shown: Vec<&str> = files.iter().map(|f| f.shown.as_str()).collect();
    assert_eq!(
        shown,
        [
            format!("edition/{RUST_FILE}").as_str(),
            "edition/Cargo.toml"
        ]
    );
    // The ledger modules by `order`; no extension, no example.
    assert_eq!(
        files[0].text,
        "// @generated by `cargo xtask modules sync` from the module.toml of the modules of this\n\
         // edition: edit those and run it again, not this file. The crate root includes it and\n\
         // brings `Entry` and `Registration` of `module_host::edition` into scope.\n\
         \n\
         /// The ledger modules of the edition after the platform of the engine, in registration\n\
         /// order: the `order` of their module.toml.\n\
         pub const MODULES: &[Entry] = &[\n\
         \x20   Entry {\n\
         \x20       krate: \"mod-stock\",\n\
         \x20       registration: Registration::Module(&mod_stock::StockModule),\n\
         \x20   },\n\
         \x20   Entry {\n\
         \x20       krate: \"mod-sales\",\n\
         \x20       registration: Registration::Module(&mod_sales::SalesModule),\n\
         \x20   },\n\
         ];\n"
    );
    // A crate of [workspace.dependencies] by the workspace, another by its path.
    assert!(
        files[1].text.contains(&format!(
            "{CARGO_BEGIN}\nmod-stock = {{ workspace = true }}\n\
             mod-sales = {{ path = \"../modules/sales/backend\" }}\n{CARGO_END}\n"
        )),
        "{}",
        files[1].text
    );
    assert_eq!(t.stale().len(), 2, "nothing written yet");
    assert_eq!(super::write_editions(&t, false).unwrap(), 2);
    assert_eq!(tree(&root).stale(), Vec::<String>::new(), "in sync");
    // A module moves: the table is stale.
    let stock = root.join("modules/stock/module.toml");
    let text = std::fs::read_to_string(&stock).unwrap();
    std::fs::write(&stock, text.replace("order = 10", "order = 30")).unwrap();
    assert_eq!(
        tree(&root).stale(),
        [
            format!("edition/{RUST_FILE}"),
            "edition/Cargo.toml".to_string()
        ]
    );
}

#[test]
fn a_manifest_that_does_not_match_its_module_is_a_problem() {
    let root = program("problems");
    // The type is not in the crate root, the client value is not declared.
    write(
        &root,
        "modules/sales/backend/src/lib.rs",
        "pub struct SalesModules;\n",
    );
    write(
        &root,
        "engine/app/lib/sales_module.dart",
        "final otherModule = ClientModule('sales');\n",
    );
    // The requirements and the name differ from the build; the order of another module.
    write(
        &root,
        "modules/stock/module.toml",
        "code = \"stock\"\nname = \"Склад\"\ntier = \"ledger\"\ntype = \"StockModule\"\n\
         order = 20\nrequires = [\"plans\", \"stock\", \"nope\"]\n",
    );
    // An extension whose crate does not declare itself one.
    krate(
        &root,
        "modules/plans/backend",
        "plans-module",
        "",
        "pub struct PlansModule;\n",
    );
    let all = keys(&tree(&root));
    for expected in [
        "modules/sales/module.toml: `type = \"SalesModule\"`: the crate root of `mod-sales` has \
         no `pub struct SalesModule`",
        "modules/sales/module.toml: client `salesModule`: ../../engine/app/lib/sales_module.dart \
         declares no `salesModule = ClientModule(`",
        "modules/stock/module.toml: `requires`: `plans` is no ledger module of an edition",
        "modules/stock/module.toml: `requires`: `stock` is the module itself",
        "modules/stock/module.toml: `requires`: no module `nope`",
        "modules/stock/module.toml: `requires = {\"nope\", \"plans\", \"stock\"}`: the build \
         computes {}",
        "modules/stock/module.toml: `name = \"Склад\"`: the module is named «StockModule name»",
        "modules/plans/module.toml: the crate `plans-module` has no `[package.metadata.oblik] \
         tier = \"extension\"`",
        "edition `edition-x`: the modules `sales` and `stock` have the same `order = 20`",
    ] {
        assert!(all.contains(expected), "{expected}\nin\n{all}");
    }
}

#[test]
fn a_module_crate_without_a_manifest_and_a_code_twice_are_problems() {
    let root = program("orphans");
    std::fs::remove_file(root.join("modules/stock/module.toml")).unwrap();
    write(
        &root,
        "modules/plans/module.toml",
        "code = \"plans\"\nname = \"П\"\ntier = \"ledger\"\ntype = \"PlansModule\"\norder = 1\n",
    );
    let all = keys(&tree(&root));
    for expected in [
        "crate `mod-stock`: a module without module.toml",
        "modules/plans/module.toml: the crate `plans-module` of a ledger module is named \
         `mod-plans`",
        "modules/sales/module.toml: `requires`: no module `stock`",
        // The crate declares `extension`, the manifest `ledger`.
        "the crate `plans-module` declares `[package.metadata.oblik] tier = \"extension\"`",
    ] {
        assert!(all.contains(expected), "{expected}\nin\n{all}");
    }
}

#[test]
fn an_edition_without_its_block_or_its_folders_is_a_problem() {
    let root = program("edition");
    write(
        &root,
        "edition/Cargo.toml",
        "[package]\nname = \"edition-x\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [package.metadata.oblik.edition]\nfolders = [\"x\"]\n",
    );
    let all = keys(&tree(&root));
    for expected in [
        "edition `edition-x`: unknown key `folders`",
        "edition `edition-x`: no `modules`",
        "edition `edition-x`: edition/Cargo.toml: no lines `# modules:begin`",
    ] {
        assert!(all.contains(expected), "{expected}\nin\n{all}");
    }
}

#[test]
fn every_form_of_the_code_of_the_template_is_replaced() {
    let text = "mod-template mod_template::TemplateModule TEMPLATE_ITEM template.item \
                \"template\" sampleModule oblik_sample features/sample/sample_module.dart \
                templates integrity_templates subtemplate Template | TEMPLATE: TemplateWith";
    assert_eq!(
        replace_code(
            &replace_code(text, "template", "cost_plan"),
            "sample",
            "cost_plan"
        ),
        "mod-cost_plan mod_cost_plan::CostPlanModule COST_PLAN_ITEM cost_plan.item \
         \"cost_plan\" costPlanModule oblik_cost_plan features/cost_plan/cost_plan_module.dart \
         templates integrity_templates subtemplate Template | TEMPLATE: CostPlanWith"
    );
}

#[test]
fn the_copy_leaves_out_the_line_of_the_example_and_takes_the_name() {
    let manifest = "code = \"sample\"\nname = \"План (приклад)\"\n# the template of an\n\
                    # extension\nexample = true\n\n[[client]]\n";
    assert_eq!(
        rewrite(
            manifest,
            "sample",
            "План (приклад)",
            "cost_plan",
            "План витрат"
        ),
        "code = \"cost_plan\"\nname = \"План витрат\"\n\n[[client]]\n"
    );
    assert_eq!(
        rewrite(
            "label: 'План об\\'єкта (приклад)',\n",
            "sample",
            "План об'єкта (приклад)",
            "x",
            "Інший об'єкт"
        ),
        "label: 'Інший об\\'єкт',\n"
    );
}

#[test]
fn the_new_module_joins_the_workspace_next_to_its_template() {
    let workspace = "members = [\n    \"modules/template/backend\",\n    \"edition\",\n]\n\n\
                     [workspace.dependencies]\nmod-template = { path = \"modules/template/backend\" }\n";
    assert_eq!(
        with_module(workspace, "template", "custody", Tier::Ledger).unwrap(),
        "members = [\n    \"modules/template/backend\",\n    \"modules/custody/backend\",\n    \
         \"edition\",\n]\n\n[workspace.dependencies]\nmod-template = { path = \
         \"modules/template/backend\" }\nmod-custody = { path = \"modules/custody/backend\" }\n"
    );
    assert!(with_module(workspace, "sample", "x", Tier::Extension).is_err());
    assert!(add_after("a\n", "b", "c").is_err());
}

#[test]
fn a_new_module_takes_a_free_order() {
    assert_eq!(free_order(225, &[225, 230].into()), 226);
    assert_eq!(free_order(225, &[225, 226, 227, 230].into()), 228);
    assert_eq!(
        with_order("code = \"a\"\norder = 225\nname = \"b\"\n", 226),
        "code = \"a\"\norder = 226\nname = \"b\"\n"
    );
    assert_eq!(
        with_number_prefix("x\n    .number_prefix(\"ВДЗ-\")\n    .y(\"z\")", 226),
        "x\n    .number_prefix(\"М226-\")\n    .y(\"z\")"
    );
    assert_eq!(with_number_prefix("no document", 226), "no document");
}

#[test]
fn a_new_ledger_module_is_a_module_of_the_edition() {
    let root = program("new-ledger");
    let args: Vec<String> = ["custody", "--tier", "ledger", "--name", "Зберігання"]
        .iter()
        .map(|a| (*a).to_string())
        .collect();
    super::scaffold::run(&root, &args).unwrap();
    let module = root.join("modules/custody");
    assert_eq!(
        std::fs::read_to_string(module.join("module.toml")).unwrap(),
        "code = \"custody\"\nname = \"Зберігання\"\ntier = \"ledger\"\ntype = \"CustodyModule\"\n\
         order = 16\n",
        "the first free order after that of the template"
    );
    assert_eq!(
        std::fs::read_to_string(module.join("backend/src/custody_item.rs")).unwrap(),
        "pub const CUSTODY_ITEM: &str = \"custody.item\";\npub struct CustodyItem;\n"
    );
    let t = tree(&root);
    assert_eq!(keys(&t), "");
    assert_eq!(t.stale(), Vec::<String>::new(), "the edition is written");
    let lock = std::fs::read_to_string(root.join("Cargo.lock")).unwrap();
    assert!(
        lock.contains("name = \"mod-custody\""),
        "the lock has the new member"
    );
    let edition = lock
        .split("[[package]]")
        .find(|p| p.contains("name = \"edition"))
        .unwrap();
    assert!(
        edition.contains("\"mod-custody\""),
        "the lock has it among the dependencies of the edition: {edition}"
    );
    let table = std::fs::read_to_string(root.join(format!("edition/{RUST_FILE}"))).unwrap();
    let at = |krate: &str| table.find(krate).unwrap();
    assert!(at("mod-stock") < at("mod-custody") && at("mod-custody") < at("mod-sales"));
    // The same code again, and a string that is not a code, are rejected and nothing is written.
    assert!(super::scaffold::run(&root, &args).is_err());
    assert!(super::scaffold::run(&root, &["Custody".to_string()]).is_err());
}

#[test]
fn a_new_extension_is_a_member_and_no_module_of_the_edition() {
    let root = program("new-extension");
    super::write_editions(&tree(&root), false).unwrap();
    super::scaffold::run(&root, &["cost_plan".to_string()]).unwrap();
    let t = tree(&root);
    assert_eq!(keys(&t), "");
    let (_, m) = t.module("cost_plan").unwrap();
    assert_eq!(
        (m.tier, m.name.as_str(), m.example),
        (Tier::Extension, "Модуль «cost_plan»", false)
    );
    let workspace = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
    assert!(workspace.contains("\"modules/cost_plan/backend\","));
    assert!(!workspace.contains("cost_plan-module ="));
    assert_eq!(t.stale(), Vec::<String>::new(), "the edition is the same");
}

/// The templates of the tree copy into a separate module: no file name keeps the code of the
/// template, and the manifest names the new module and is not an example.
#[test]
fn the_templates_of_the_tree_copy_into_a_module() {
    let root = crate::workspace::backend_root();
    for tier in [Tier::Ledger, Tier::Extension] {
        let template = super::scaffold::template_of(tier);
        let dir = root.join("modules").join(template);
        let m = parse(
            &std::fs::read_to_string(dir.join("module.toml")).unwrap(),
            &dir,
        )
        .unwrap();
        assert_eq!((m.tier, m.example), (tier, true), "{template}");
        let copy = rewrite(
            &std::fs::read_to_string(dir.join("module.toml")).unwrap(),
            template,
            &m.name,
            "probe_plan",
            "Пробний",
        );
        let probe = parse(&copy, Path::new("/ce/modules/probe_plan")).unwrap();
        assert_eq!(
            (probe.code.as_str(), probe.name.as_str(), probe.example),
            ("probe_plan", "Пробний", false)
        );
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let path = e.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                if ["target", "build", ".dart_tool"].contains(&name.as_str()) {
                    continue;
                }
                let renamed = replace_code(&name, template, "probe_plan");
                assert!(
                    !renamed.contains(&format!("{template}_"))
                        && !renamed.starts_with(&format!("{template}.")),
                    "{} keeps the code of the template: {renamed}",
                    path.display()
                );
                if path.is_dir() {
                    stack.push(path);
                }
            }
        }
    }
}
