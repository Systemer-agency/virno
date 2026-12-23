//! The permission catalog: a step of `build` over the frozen registries (the same ones `meta.*` is
//! built from) that produces the immutable [`AccessCatalog`] (`App::access_catalog`):
//!
//! 1. **The exact catalog.** A document type has
//!    `READ CREATE EDIT POST UNPOST MARK_DELETION PRINT`, without `POST`/`UNPOST` when it does not
//!    post, only `READ PRINT` when it is a system type, without `PRINT` when it has no print form;
//!    a catalog type has `CHOOSE READ CREATE EDIT MARK_DELETION PRINT` (`PRINT` with a form of the
//!    type); a report has `RUN`, or nothing when it opens only by a drill-down; a processor has
//!    `VIEW`, and `RUN` (implying `VIEW`) when a method declares `Access::Processor(<code>, Run)`;
//!    a kind of the platform has its actions; and the special permissions contributed to
//!    [`Specials`].
//! 2. **The dependencies**: the chains of the actions of a kind, `document:X:READ` →
//!    `catalog:Y:CHOOSE` for every catalog reference in the **assembled** form of X (the fields of
//!    the extensions included), the same for the cards and the parameters of the reports, and the
//!    `implies` of the special permissions and of the kinds. A reference to a document implies
//!    nothing.
//! 3. **The section bricks** from the placements: `<S>_view` has the «перегляд» level actions of
//!    every object placed in S, `<S>_work` every action; a restricted object and a placement
//!    `without_grant` give nothing, and a `Grant::into_section` contribution adds; a brick without
//!    permissions is not made.
//! 4. **The special bricks and the seed roles**: the contributions of the core and the modules to
//!    [`Bricks`](super::Bricks) and [`RoleSeeds`](super::RoleSeeds), with the parts that
//!    [`Grants`](super::Grants) add; the result is ordered by code, so it does not depend on the
//!    order of the modules (D12).
//! 5. **The seed version**: a hash of the seed roles in the form the seed writes them (codes,
//!    labels, descriptions, start sections, the codes of the bricks they include, the explicit
//!    permissions). The bricks are not expanded, so a new object of a section reaches a role
//!    through its brick without a new version.
//!
//! Whatever does not resolve becomes a finding of the declaration checks
//! ([`crate::platform::declare::access`]): the step resolves what it can and skips the rest.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::app::{App, AppBuilder};
use crate::meta::{FieldKind, FieldMeta, RefKind};
use crate::platform::app::{BuildView, Contribution};
use crate::platform::declare::{self, Finding};
use crate::platform::meta::sections::{ItemKind, Section};
use crate::platform::print::PrintTarget;

use super::closure::Bits;
use super::kind::{AccessKinds, ObjectKind};
use super::perm::{
    CatAction, DocAction, Level, ObjectCode, ObjectCodeKind, Perm, PermCode, PermRepr, ProcAction,
    Special,
};
use super::points::{Part, Specials};

/// Appends a formatted line to a `String` (writing into a `String` does not fail).
macro_rules! push_line {
    ($out:expr, $($arg:tt)*) => {{
        $out.push_str(&format!($($arg)*));
        $out.push('\n');
    }};
}

/// One permission of the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermInfo {
    pub code: PermCode,
    /// `document`, `catalog`, `report`, `processor`, `special` or the code of a kind of the
    /// platform.
    pub kind: String,
    /// The code of the object, or of the special permission.
    pub object: String,
    /// The code of the action (`None` for a special permission).
    pub action: Option<String>,
    /// The level of the action: «перегляд» for the actions that only read (`READ`, `PRINT`,
    /// `CHOOSE`, `VIEW`, `RUN` of a report), «робота» for the rest and the special permissions.
    pub level: Level,
    pub object_label: String,
    pub action_label: String,
    /// The module that owns the object (that contributed the special permission).
    pub module: String,
}

/// A catalog brick: its permissions after the closure of its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrickInfo {
    pub code: String,
    pub label: String,
    /// The module that declared it; `engine` for the section bricks, which the core generates.
    pub module: String,
    pub(super) perms: Vec<usize>,
}

/// A seed role in the form the seed writes it into a database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeedInfo {
    pub code: String,
    pub label: String,
    pub description: String,
    pub start_section: Option<String>,
    /// The codes of the bricks the role includes, sorted.
    pub includes: Vec<String>,
    /// The explicit permissions, sorted; `["*"]` means every permission of the catalog.
    pub grants: Vec<String>,
    /// The module that declared it.
    pub module: String,
    /// The module whose presence the role depends on in a database (`seed_owner`, the open
    /// version): for an open role, the module that declared it; for the others, the module of the
    /// role set ([`super::RoleSets`]). Empty for a role the build declares and does not seed.
    pub owner: String,
    /// Every build seeds it, the open program included (`RoleSeed::open`).
    pub open: bool,
}

/// The permission catalog of a built application: a pure function of the application, independent
/// of any database.
#[derive(Debug, Clone, Default)]
pub struct AccessCatalog {
    perms: Vec<PermInfo>,
    index: HashMap<PermCode, usize>,
    /// The direct dependencies of each permission (indices, sorted).
    implied: Vec<Vec<usize>>,
    implied_codes: Vec<Vec<PermCode>>,
    bricks: Vec<BrickInfo>,
    brick_index: HashMap<String, usize>,
    /// The roles the build seeds ([`AccessCatalog::seeds`]).
    seeds: Vec<SeedInfo>,
    /// Every seed role the modules declare ([`AccessCatalog::declared_seeds`]).
    declared: Vec<SeedInfo>,
    /// The module of the role set ([`super::RoleSets`]), if the build has one.
    role_set: Option<String>,
    seed_version: String,
    /// The menu sections of each object, by `(kind, code)`: its own placements in the order the
    /// module declared them (the first is its home), then «Довідники» for a catalog type. A special
    /// permission and an object without a placement have none.
    sections: HashMap<(String, String), Vec<String>>,
}

impl AccessCatalog {
    /// The permissions, in the order of the catalog (by kind, object and action).
    pub fn perms(&self) -> impl Iterator<Item = &PermInfo> {
        self.perms.iter()
    }

    /// The bricks, by code.
    pub fn bricks(&self) -> impl Iterator<Item = &BrickInfo> {
        self.bricks.iter()
    }

    /// The seed roles that the build writes into a database, by code: every declared one with the
    /// role set ([`super::RoleSets`]), and only the open ones («Адміністратор», «Бухгалтер», «Лише
    /// перегляд») without it (the open version).
    pub fn seeds(&self) -> impl Iterator<Item = &SeedInfo> {
        self.seeds.iter()
    }

    /// Every seed role the modules declare, by code, seeded or not: the targets of the grants and
    /// the help of the roles.
    pub fn declared_seeds(&self) -> impl Iterator<Item = &SeedInfo> {
        self.declared.iter()
    }

    /// The module of the role set ([`super::RoleSets`]). With `None` the build seeds only the open
    /// roles and gives a user only those.
    pub fn role_set(&self) -> Option<&str> {
        self.role_set.as_deref()
    }

    /// The hash of the seed roles (the computed seed version).
    pub fn seed_version(&self) -> &str {
        &self.seed_version
    }

    /// The direct dependencies of `p`; none for a code outside the catalog.
    pub fn implied(&self, p: &PermCode) -> &[PermCode] {
        match self.index.get(p) {
            Some(&i) => &self.implied_codes[i],
            None => &[],
        }
    }

    /// The index of `p` in the catalog.
    pub fn index(&self, p: &PermCode) -> Option<usize> {
        self.index.get(p).copied()
    }

    /// The number of permissions.
    pub fn len(&self) -> usize {
        self.perms.len()
    }

    /// Whether the catalog has no permission.
    pub fn is_empty(&self) -> bool {
        self.perms.is_empty()
    }

    /// The permission at index `i`.
    pub fn perm(&self, i: usize) -> Option<&PermInfo> {
        self.perms.get(i)
    }

    /// The brick `code`.
    pub fn brick(&self, code: &str) -> Option<&BrickInfo> {
        self.brick_index.get(code).map(|&i| &self.bricks[i])
    }

    /// The menu sections of the object `kind:object` (the first is its home); none for a special
    /// permission and an object without a placement. The role editor groups the catalog by them.
    pub fn sections_of(&self, kind: &str, object: &str) -> &[String] {
        self.sections
            .get(&(kind.to_string(), object.to_string()))
            // saturate: a special permission or an object without a placement is in no section
            .map_or(&[], Vec::as_slice)
    }

    /// The brick's permissions (indices into the catalog, sorted).
    pub fn brick_perms(&self, b: &BrickInfo) -> impl Iterator<Item = &PermInfo> {
        b.perms.iter().map(|&i| &self.perms[i])
    }

    pub(crate) fn brick_indices<'b>(&self, b: &'b BrickInfo) -> &'b [usize] {
        &b.perms
    }

    /// Adds to `set` everything its members imply, until nothing new appears.
    pub(crate) fn close(&self, set: &mut Bits) {
        let mut stack: Vec<usize> = set.ones().collect();
        while let Some(i) = stack.pop() {
            for &j in &self.implied[i] {
                if set.insert(j) {
                    stack.push(j);
                }
            }
        }
    }

    /// The whole catalogue as a text, to see its changes by a diff: the permissions by
    /// object, the dependencies, the special permissions, the bricks and the roles of the seed.
    pub fn render(&self) -> String {
        let mut out = String::new();
        push_line!(
            out,
            "# Каталог прав: {} прав, {} цеглинок, {} системних ролей",
            self.perms.len(),
            self.bricks.len(),
            self.seeds.len()
        );
        push_line!(out, "# версія системних ролей {}", self.seed_version);
        match &self.role_set {
            Some(m) => push_line!(out, "# набір ролей: [{m}]"),
            None => push_line!(out, "# набору ролей немає: у базу йдуть лише відкриті ролі"),
        }
        out.push_str("\n## Об'єкти й дії\n\n");
        let mut objects: BTreeMap<(usize, &str, &str), (Vec<&str>, &PermInfo)> = BTreeMap::new();
        for p in &self.perms {
            let entry = objects
                .entry((kind_rank(&p.kind), p.kind.as_str(), p.object.as_str()))
                .or_insert((Vec::new(), p));
            if let Some(a) = &p.action {
                entry.0.push(a);
            }
        }
        for ((_, kind, object), (actions, p)) in &objects {
            let actions = if actions.is_empty() {
                String::new()
            } else {
                format!(" {}", actions.join(" "))
            };
            push_line!(
                out,
                "{kind}:{object}{actions} «{}» [{}]",
                p.object_label,
                p.module
            );
        }
        out.push_str("\n## Залежності\n\n");
        for (i, p) in self.perms.iter().enumerate() {
            if self.implied_codes[i].is_empty() {
                continue;
            }
            let to: Vec<&str> = self.implied_codes[i].iter().map(PermCode::as_str).collect();
            push_line!(out, "{} -> {}", p.code, to.join(" "));
        }
        out.push_str("\n## Цеглинки\n\n");
        for b in &self.bricks {
            push_line!(
                out,
                "{} «{}» [{}] ({})",
                b.code,
                b.label,
                b.module,
                b.perms.len()
            );
            for p in self.brick_perms(b) {
                push_line!(out, "  {}", p.code);
            }
        }
        out.push_str("\n## Системні ролі\n\n");
        for s in &self.declared {
            let seeded = if self.seeds.iter().any(|x| x.code == s.code) {
                format!(" кладе в базу [{}]", s.owner)
            } else {
                " не йде в базу".to_string()
            };
            push_line!(out, "{} «{}» [{}]{seeded}", s.code, s.label, s.module);
            if !s.description.is_empty() {
                push_line!(out, "  опис: {}", s.description);
            }
            if let Some(start) = &s.start_section {
                push_line!(out, "  стартовий розділ: {start}");
            }
            if !s.includes.is_empty() {
                push_line!(out, "  цеглинки: {}", s.includes.join(" "));
            }
            if !s.grants.is_empty() {
                push_line!(out, "  права: {}", s.grants.join(" "));
            }
        }
        out
    }
}

/// The rank of a kind in the catalog order.
fn kind_rank(kind: &str) -> usize {
    match kind {
        "document" => 0,
        "catalog" => 1,
        "report" => 2,
        "processor" => 3,
        "special" => 5,
        _ => 4,
    }
}

/// What the verb handles mark on objects (a slot of the builder): the restricted document types,
/// catalogs and reports (`.restricted()`), and the catalogs whose listing in «Довідники» gives no
/// permission.
#[derive(Default)]
pub(crate) struct Marks {
    pub restricted: BTreeSet<(ItemKind, String)>,
    pub unlisted: BTreeSet<String>,
}

/// The module that registered each menu section (a slot of the builder, because `SectionMeta` keeps
/// no owner), for the bricks of a module's own sections ([`Part::OwnSections`]).
#[derive(Default)]
pub(crate) struct SectionOwners(pub HashMap<String, String>);

/// The built catalog, a slot of the builder and of the application.
pub(crate) struct Built(pub Arc<AccessCatalog>);

impl App {
    /// The application's permission catalog.
    pub fn access_catalog(&self) -> Arc<AccessCatalog> {
        match self.slot::<Built>() {
            Some(b) => Arc::clone(&b.0),
            None => Arc::new(AccessCatalog::default()),
        }
    }
}

/// The step of `build`: makes the catalog, keeps it in a slot and records its findings. Called
/// after the metadata are resolved (placements, print forms, the processors of the build) and
/// before the declaration checks report.
pub(crate) fn build(b: &mut AppBuilder) {
    let mut findings = Vec::new();
    let catalog = Builder::new(b, &mut findings).finish();
    let state = b.slot_mut::<declare::State>();
    for f in findings {
        state.findings.push(f);
    }
    b.extensions.insert(
        std::any::TypeId::of::<Built>(),
        Box::new(Built(Arc::new(catalog))),
    );
    // The cache of the users' permission views (`access::store`).
    b.extensions.insert(
        std::any::TypeId::of::<super::store::ViewCache>(),
        Box::new(super::store::ViewCache::default()),
    );
}

/// A catalog object before the permissions are numbered.
#[derive(Clone)]
pub(super) struct Object {
    pub(super) kind: String,
    pub(super) code: String,
    pub(super) label: String,
    pub(super) module: String,
    /// `(action, label, level)`.
    pub(super) actions: Vec<(&'static str, &'static str, Level)>,
    /// `(from action, to permission)` dependencies.
    pub(super) implies: Vec<(&'static str, PermCode)>,
}

/// Where a part is: its module and what it belongs to, for the texts of the findings.
#[derive(Clone)]
pub(super) struct Owner<'s> {
    pub(super) module: &'s str,
    /// «цеглинка «x»», «роль «y»», «внесок у цеглинку «z»».
    pub(super) what: String,
    /// Whether the part may name only the module's own objects (a [`Grant`]).
    pub(super) own_only: bool,
}

pub(super) struct Builder<'a> {
    pub(super) b: &'a AppBuilder,
    pub(super) out: &'a mut Vec<Finding>,
    pub(super) perms: Vec<PermInfo>,
    pub(super) index: HashMap<PermCode, usize>,
    pub(super) implied: Vec<BTreeSet<usize>>,
    /// The objects by `(kind, code)`: their actions and module.
    pub(super) objects: HashMap<(String, String), Object>,
    pub(super) kinds: Vec<(&'static ObjectKind, String)>,
}

impl<'a> Builder<'a> {
    fn new(b: &'a AppBuilder, out: &'a mut Vec<Finding>) -> Self {
        Builder {
            b,
            out,
            perms: Vec::new(),
            index: HashMap::new(),
            implied: Vec::new(),
            objects: HashMap::new(),
            kinds: Vec::new(),
        }
    }

    pub(super) fn marks(&self) -> Option<&'a Marks> {
        self.b.slot_ref::<Marks>()
    }

    pub(super) fn restricted(&self, kind: ItemKind, code: &str) -> bool {
        self.marks()
            .is_some_and(|m| m.restricted.contains(&(kind, code.to_string())))
    }

    fn finish(mut self) -> AccessCatalog {
        for o in self.objects_of_registries() {
            self.objects.insert((o.kind.clone(), o.code.clone()), o);
        }
        let specials = self.special_objects();
        for (o, _, _) in &specials {
            self.objects
                .insert((o.kind.clone(), o.code.clone()), o.clone());
        }
        // The implies of the special permissions name objects of the catalog: once all are known.
        for (o, implies, module) in &specials {
            let owner = Owner {
                module,
                what: format!("спеціальне право «{}»", o.code),
                own_only: false,
            };
            let mut codes = Vec::new();
            for p in *implies {
                if let Some(code) = self.resolve_perm(&owner, *p) {
                    codes.push(("", code));
                }
            }
            if let Some(obj) = self
                .objects
                .get_mut(&("special".to_string(), o.code.clone()))
            {
                obj.implies = codes;
            }
        }
        // Number the permissions in the order of the catalog.
        let mut objects: Vec<&Object> = self.objects.values().collect();
        objects.sort_by(|a, b| {
            (kind_rank(&a.kind), &a.kind, &a.code).cmp(&(kind_rank(&b.kind), &b.kind, &b.code))
        });
        let mut perms = Vec::new();
        let mut index = HashMap::new();
        for o in &objects {
            for (action, action_label, level) in &o.actions {
                let code = code_of(&o.kind, &o.code, action);
                index.insert(code.clone(), perms.len());
                perms.push(PermInfo {
                    code,
                    kind: o.kind.clone(),
                    object: o.code.clone(),
                    action: (o.kind != "special").then(|| action.to_string()),
                    level: *level,
                    object_label: o.label.clone(),
                    action_label: action_label.to_string(),
                    module: o.module.clone(),
                });
            }
        }
        let mut implied: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); perms.len()];
        for o in &objects {
            for (from, to) in &o.implies {
                let from = code_of(&o.kind, &o.code, from);
                if let (Some(&i), Some(&j)) = (index.get(&from), index.get(to))
                    && i != j
                {
                    implied[i].insert(j);
                }
            }
        }
        self.perms = perms;
        self.index = index;
        self.implied = implied;
        let mut catalog = AccessCatalog {
            perms: std::mem::take(&mut self.perms),
            index: std::mem::take(&mut self.index),
            implied: self
                .implied
                .iter()
                .map(|s| s.iter().copied().collect())
                .collect(),
            ..AccessCatalog::default()
        };
        catalog.implied_codes = catalog
            .implied
            .iter()
            .map(|v| v.iter().map(|&j| catalog.perms[j].code.clone()).collect())
            .collect();
        let bricks = self.bricks(&catalog);
        for (i, b) in bricks.iter().enumerate() {
            catalog.brick_index.insert(b.code.clone(), i);
        }
        catalog.bricks = bricks;
        catalog.role_set = self.role_set();
        catalog.declared = self.seeds(&catalog, catalog.role_set.as_deref());
        catalog.seeds = catalog
            .declared
            .iter()
            .filter(|s| !s.owner.is_empty())
            .cloned()
            .collect();
        catalog.seed_version = super::seeds::seed_version(&catalog.seeds);
        catalog.sections = self.object_sections();
        catalog
    }

    /// The menu sections of every object in the registries (the role editor groups the catalog
    /// «розділ → вид → об'єкт»), whatever the object gives to the bricks: a restricted object and a
    /// placement `without_grant` appear in their section too. A section the build lacks is skipped.
    fn object_sections(&self) -> HashMap<(String, String), Vec<String>> {
        let b = self.b;
        let mut out: HashMap<(String, String), Vec<String>> = HashMap::new();
        let mut put = |kind: &str, code: &str, section: &str| {
            if !b.sections.contains_key(section) {
                return;
            }
            let list = out.entry((kind.to_string(), code.to_string())).or_default();
            if !list.iter().any(|s| s == section) {
                list.push(section.to_string());
            }
        };
        for e in b.documents.values() {
            for p in &e.meta.placements {
                put("document", &e.meta.code, &p.section);
            }
        }
        for e in b.catalogs.values() {
            for p in &e.meta.placements {
                put("catalog", &e.meta.code, &p.section);
            }
            // «Довідники» lists every catalog type, as `meta.sections` does
            put("catalog", &e.meta.code, Section::Catalogs.code());
        }
        for e in b.reports.values() {
            for p in &e.meta.placements {
                put("report", &e.meta.code, &p.section);
            }
        }
        for p in b.processors.values() {
            put("processor", &p.code, &p.section);
        }
        if let Some(kinds) = b.slot_ref::<AccessKinds>() {
            let view = BuildView::new(b);
            for (k, _) in &kinds.0 {
                for o in k.objects(&view) {
                    for s in &o.sections {
                        put(k.code(), &o.code, s);
                    }
                }
            }
        }
        out
    }

    /// The objects of the registries: document types, catalog types, reports, processors and the
    /// objects of the platform kinds.
    fn objects_of_registries(&mut self) -> Vec<Object> {
        let b = self.b;
        let mut out = Vec::new();
        for e in b.documents.values() {
            let m = &e.meta;
            let actions: Vec<DocAction> = DocAction::ALL
                .into_iter()
                .filter(|a| match a {
                    DocAction::Read => true,
                    DocAction::Print => m.printable,
                    // A system type is made by the program: reading and printing only.
                    DocAction::Post | DocAction::Unpost => !m.system && m.postable,
                    DocAction::Create | DocAction::Edit | DocAction::MarkDeletion => !m.system,
                })
                .collect();
            let mut implies: Vec<(&'static str, PermCode)> = Vec::new();
            for a in &actions {
                let to = match a {
                    DocAction::Read => None,
                    DocAction::Post => Some(DocAction::Edit),
                    DocAction::Create
                    | DocAction::Edit
                    | DocAction::Unpost
                    | DocAction::MarkDeletion
                    | DocAction::Print => Some(DocAction::Read),
                };
                if let Some(to) = to.filter(|t| actions.contains(t)) {
                    implies.push((a.code(), PermCode::document(&m.code, to)));
                }
            }
            for c in catalog_refs(
                m.fields
                    .iter()
                    .chain(m.tables.iter().flat_map(|t| &t.fields)),
            ) {
                implies.push(("READ", PermCode::catalog(&c, CatAction::Choose)));
            }
            out.push(Object {
                kind: "document".into(),
                code: m.code.clone(),
                label: m.label.clone(),
                module: m.module.clone(),
                actions: actions
                    .into_iter()
                    .map(|a| (a.code(), a.label(), a.level()))
                    .collect(),
                implies,
            });
        }
        let printed_catalogs: HashSet<&str> = b
            .print_forms
            .values()
            .flat_map(|f| f.meta.targets.iter())
            .filter_map(|t| match t {
                PrintTarget::Catalog(c) => Some(c.as_str()),
                PrintTarget::Document(_)
                | PrintTarget::Report(_)
                | PrintTarget::AnyDocument
                | PrintTarget::AnyReport => None,
            })
            .collect();
        for e in b.catalogs.values() {
            let m = &e.meta;
            let actions: Vec<CatAction> = CatAction::ALL
                .into_iter()
                .filter(|a| *a != CatAction::Print || printed_catalogs.contains(m.code.as_str()))
                .collect();
            let mut implies: Vec<(&'static str, PermCode)> = Vec::new();
            for a in &actions {
                let to = match a {
                    CatAction::Choose => None,
                    CatAction::Read => Some(CatAction::Choose),
                    CatAction::Create
                    | CatAction::Edit
                    | CatAction::MarkDeletion
                    | CatAction::Print => Some(CatAction::Read),
                };
                if let Some(to) = to {
                    implies.push((a.code(), PermCode::catalog(&m.code, to)));
                }
            }
            for c in catalog_refs(
                m.fields
                    .iter()
                    .chain(m.tables.iter().flat_map(|t| &t.fields)),
            ) {
                if c != m.code {
                    implies.push(("READ", PermCode::catalog(&c, CatAction::Choose)));
                }
            }
            out.push(Object {
                kind: "catalog".into(),
                code: m.code.clone(),
                label: m.label.clone(),
                module: m.module.clone(),
                actions: actions
                    .into_iter()
                    .map(|a| (a.code(), a.label(), a.level()))
                    .collect(),
                implies,
            });
        }
        for e in b.reports.values() {
            let m = &e.meta;
            if m.drill_only {
                continue;
            }
            out.push(Object {
                kind: "report".into(),
                code: m.code.clone(),
                label: m.label.clone(),
                module: m.module.clone(),
                actions: vec![("RUN", "Запуск", Level::View)],
                implies: catalog_refs(m.params.iter())
                    .into_iter()
                    .map(|c| ("RUN", PermCode::catalog(&c, CatAction::Choose)))
                    .collect(),
            });
        }
        // `RUN` of a processor exists when a method declares it
        let runs: HashSet<&str> = b
            .rpc
            .iter()
            .filter_map(|m| match m.ext().access {
                crate::usecase::Access::Processor(code, ProcAction::Run) => Some(code),
                crate::usecase::Access::Processor(_, ProcAction::View)
                | crate::usecase::Access::Anonymous
                | crate::usecase::Access::Public
                | crate::usecase::Access::SelfOr(..)
                | crate::usecase::Access::Document(..)
                | crate::usecase::Access::Catalog(..)
                | crate::usecase::Access::Owner(..)
                | crate::usecase::Access::Report(_)
                | crate::usecase::Access::Object(..)
                | crate::usecase::Access::Special(_)
                | crate::usecase::Access::Switch(..)
                | crate::usecase::Access::Resolve(_) => None,
            })
            .collect();
        for p in b.processors.values() {
            let mut actions = vec![ProcAction::View];
            let mut implies = Vec::new();
            if runs.contains(p.code.as_str()) {
                actions.push(ProcAction::Run);
                implies.push((
                    ProcAction::Run.code(),
                    PermCode::processor(&p.code, ProcAction::View),
                ));
            }
            out.push(Object {
                kind: "processor".into(),
                code: p.code.clone(),
                label: p.label.clone(),
                module: p.module.clone(),
                actions: actions
                    .into_iter()
                    .map(|a| (a.code(), a.label(), a.level()))
                    .collect(),
                implies,
            });
        }
        if let Some(kinds) = b.slot_ref::<AccessKinds>() {
            let view = BuildView::new(b);
            for (k, owner) in &kinds.0 {
                self.kinds.push((k, owner.as_str().to_string()));
                for o in k.objects(&view) {
                    out.push(Object {
                        kind: k.code().to_string(),
                        code: o.code.clone(),
                        label: o.label.clone(),
                        module: o.module.as_str().to_string(),
                        actions: k
                            .actions()
                            .iter()
                            .map(|a| (a.code, a.label, a.level))
                            .collect(),
                        implies: k
                            .implications()
                            .iter()
                            .map(|(from, to)| (*from, PermCode::object(k, &o.code, to)))
                            .collect(),
                    });
                }
            }
        }
        out
    }

    /// The special permissions contributed to [`Specials`]: one object each, with what it implies
    /// and its module (the caller resolves `implies`).
    fn special_objects(&mut self) -> Vec<(Object, &'static [Perm], String)> {
        let contributions: &[Contribution<Special>] = self.b.contributed::<Specials>();
        let mut out: Vec<(Object, &'static [Perm], String)> = Vec::new();
        for c in contributions {
            let s = c.item();
            let module = c.module().as_str();
            if let Some((_, _, first)) = out.iter().find(|(o, _, _)| o.code == s.code()) {
                self.out.push(declare::access::twice(
                    module,
                    "спеціальне право",
                    s.code(),
                    first,
                ));
                continue;
            }
            out.push((
                Object {
                    kind: "special".into(),
                    code: s.code().to_string(),
                    label: s.label().to_string(),
                    module: module.to_string(),
                    actions: vec![("", s.label(), Level::Work)],
                    implies: Vec::new(),
                },
                s.implied(),
                module.to_string(),
            ));
        }
        out
    }

    /// Whether the marker with the module path `marker` belongs to the crate of `module` or to the
    /// core.
    pub(super) fn marker_of(&self, module: &str, marker: &str) -> bool {
        let krate = crate::typed::origin::crate_of(marker);
        krate == "engine"
            || self
                .b
                .module_crates
                .get(module)
                .is_some_and(|c| *c == krate)
    }

    /// Whether `owner` may name an object of `object_module`: its own or the core's (except in a
    /// grant, which adds only its own). Records finding D06 if it may not.
    pub(super) fn own(&mut self, owner: &Owner<'_>, object_module: &str, reference: &str) -> bool {
        let foreign = if owner.own_only {
            object_module != owner.module
        } else {
            declare::spaces::is_foreign(owner.module, object_module)
        };
        if foreign {
            self.out.push(declare::access::foreign(
                owner.module,
                &owner.what,
                reference,
                object_module,
                owner.own_only,
            ));
        }
        !foreign
    }

    /// Adds the permissions of a part that is not a brick to `set`.
    pub(super) fn part_into(
        &mut self,
        catalog: &AccessCatalog,
        owner: &Owner<'_>,
        part: Part,
        sections: &[BrickInfo],
        set: &mut Bits,
    ) {
        for code in self.part_codes(catalog, owner, part, sections) {
            if let Some(i) = catalog.index(&code) {
                set.insert(i);
            }
        }
    }

    /// The permissions that a part other than a brick gives (a section part gives those of its
    /// brick).
    pub(super) fn part_codes(
        &mut self,
        catalog: &AccessCatalog,
        owner: &Owner<'_>,
        part: Part,
        sections: &[BrickInfo],
    ) -> Vec<PermCode> {
        match part {
            Part::Perm(p) => self.resolve_perm(owner, p).into_iter().collect(),
            Part::Section(s, l) => {
                if owner.own_only {
                    self.own(owner, declare::ENGINE, &format!("section:{}", s.code()));
                    return Vec::new();
                }
                let code = format!("{}_{}", s.code(), l.suffix());
                match sections.iter().find(|b| b.code == code) {
                    Some(b) => b
                        .perms
                        .iter()
                        .map(|&i| catalog.perms[i].code.clone())
                        .collect(),
                    None => {
                        if !self.b.sections.contains_key(s.code()) {
                            self.out.push(declare::access::unresolved(
                                owner.module,
                                &owner.what,
                                &format!("section:{}", s.code()),
                                "розділу немає в збірці",
                                declare::d05_refs::FOREIGN,
                            ));
                        }
                        Vec::new()
                    }
                }
            }
            Part::OwnSections(l) => {
                let own: Vec<String> = self.own_sections(owner.module);
                own.iter()
                    .filter_map(|s| {
                        sections
                            .iter()
                            .find(|b| b.code == format!("{s}_{}", l.suffix()))
                    })
                    .flat_map(|b| b.perms.iter().map(|&i| catalog.perms[i].code.clone()))
                    .collect()
            }
            Part::ByCap(cap, a) => {
                if owner.own_only {
                    self.own(owner, "", &format!("cap:{}", cap().code()));
                }
                self.b
                    .documents_with(cap())
                    .into_iter()
                    .map(|d| PermCode::document(&d, a))
                    .filter(|c| catalog.index(c).is_some())
                    .collect()
            }
            Part::Object(o, l) => self.object_codes(catalog, owner, o, l),
            // The bricks are resolved by the caller.
            Part::Core(_) | Part::Brick(_) => Vec::new(),
        }
    }

    /// The permissions of the object `o` at level `l`.
    pub(super) fn object_codes(
        &mut self,
        catalog: &AccessCatalog,
        owner: &Owner<'_>,
        o: ObjectCode,
        l: Level,
    ) -> Vec<PermCode> {
        let kind = match o.kind {
            ObjectCodeKind::Document => "document",
            ObjectCodeKind::Catalog => "catalog",
            ObjectCodeKind::Report => "report",
        };
        let reference = format!("{kind}:{}", o.code);
        let Some(obj) = self.objects.get(&(kind.to_string(), o.code.to_string())) else {
            let foreign = !o.owner.is_empty() && !self.marker_of(owner.module, o.owner);
            self.out.push(declare::access::unresolved(
                owner.module,
                &owner.what,
                &reference,
                "такого об'єкта немає в збірці",
                if foreign {
                    declare::d05_refs::FOREIGN
                } else {
                    declare::d05_refs::OWN
                },
            ));
            return Vec::new();
        };
        let module = obj.module.clone();
        let codes: Vec<PermCode> = obj
            .actions
            .iter()
            .filter(|(_, _, level)| l.covers(*level))
            .map(|(a, _, _)| code_of(kind, o.code, a))
            .collect();
        if !self.own(owner, &module, &reference) {
            return Vec::new();
        }
        codes
            .into_iter()
            .filter(|c| catalog.index(c).is_some())
            .collect()
    }

    /// The code of `p` named by `owner` when the catalog has it; a finding when it has not, or
    /// when it is another module's.
    pub(super) fn resolve_perm(&mut self, owner: &Owner<'_>, p: Perm) -> Option<PermCode> {
        let (kind, code, action, marker): (String, String, String, &str) = match p.0 {
            PermRepr::Document(o, a) => {
                ("document".into(), o.code.into(), a.code().into(), o.owner)
            }
            PermRepr::Catalog(o, a) => ("catalog".into(), o.code.into(), a.code().into(), o.owner),
            PermRepr::Report(o) => ("report".into(), o.code.into(), "RUN".into(), ""),
            PermRepr::Processor(c, a) => ("processor".into(), c.into(), a.code().into(), ""),
            PermRepr::Object(k, c, a) => {
                if !self.kinds.iter().any(|(x, _)| x.code() == k.code()) {
                    self.out.push(declare::access::unresolved(
                        owner.module,
                        &owner.what,
                        &format!("{}:{c}:{a}", k.code()),
                        "такого виду об'єктів немає в збірці: його оголошує крейт платформи",
                        declare::d05_refs::FOREIGN,
                    ));
                    return None;
                }
                (k.code().into(), c.into(), a.into(), "")
            }
            PermRepr::Special(s) => ("special".into(), s.code().into(), String::new(), ""),
        };
        let key = (kind.clone(), code.clone());
        let reference = if kind == "special" {
            format!("special:{code}")
        } else {
            format!("{kind}:{code}:{action}")
        };
        let Some(o) = self.objects.get(&key) else {
            let foreign = !marker.is_empty() && !self.marker_of(owner.module, marker);
            let why = if kind == "special" {
                "спеціального права не оголошено (внесок у access::Specials)"
            } else {
                "такого об'єкта немає в збірці"
            };
            self.out.push(declare::access::unresolved(
                owner.module,
                &owner.what,
                &reference,
                why,
                if foreign {
                    declare::d05_refs::FOREIGN
                } else {
                    declare::d05_refs::OWN
                },
            ));
            return None;
        };
        if kind != "special" && !o.actions.iter().any(|(a, _, _)| *a == action) {
            self.out.push(declare::access::unresolved(
                owner.module,
                &owner.what,
                &reference,
                "такої дії в об'єкта немає (точний каталог)",
                declare::d05_refs::OWN,
            ));
            return None;
        }
        let module = o.module.clone();
        if !self.own(owner, &module, &reference) {
            return None;
        }
        Some(if kind == "special" {
            PermCode::special(&code)
        } else {
            code_of(&kind, &code, &action)
        })
    }

    /// The sections `module` registered, by code.
    pub(super) fn own_sections(&self, module: &str) -> Vec<String> {
        let Some(owners) = self.b.slot_ref::<SectionOwners>() else {
            // No module registered a section.
            return Vec::new();
        };
        let mut out: Vec<String> = owners
            .0
            .iter()
            .filter(|(_, m)| m.as_str() == module)
            .map(|(s, _)| s.clone())
            .collect();
        out.sort();
        out
    }
}

/// `<kind>:<code>:<ACTION>`, the report `report:<code>:RUN`.
pub(super) fn code_of(kind: &str, code: &str, action: &str) -> PermCode {
    match kind {
        "special" => PermCode::special(code),
        _ => PermCode::parse(&format!("{kind}:{code}:{action}"))
            .unwrap_or_else(|_| PermCode::special(code)),
    }
}

/// The catalog types named by the reference fields of a form (a reference to a document, or one
/// whose type follows another field, implies nothing).
fn catalog_refs<'f>(fields: impl Iterator<Item = &'f FieldMeta>) -> BTreeSet<String> {
    fields
        .filter(|f| f.kind == FieldKind::Ref && f.ref_kind != Some(RefKind::Document))
        .filter_map(|f| f.ref_type.clone())
        .filter(|t| !t.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::platform::access::{Brick, Bricks, CoreBrick, Part};

    const A: Brick = Brick::new("cyc_a", "А", &[Part::Core(CoreBrick::new("cyc_b"))]);
    const B: Brick = Brick::new("cyc_b", "Б", &[Part::Core(CoreBrick::new("cyc_a"))]);

    /// Only the core names its bricks by code (`CoreBrick`): a cycle of them is the finding D02,
    /// not an endless walk.
    #[test]
    fn a_cycle_of_bricks_is_an_error() {
        let err = crate::testing::TestApp::builder()
            .configure_core(|c| {
                c.contribute::<Bricks>(A);
                c.contribute::<Bricks>(B);
            })
            .build_error();
        assert!(
            err.contains("цикл цеглинок: cyc_a → cyc_b → cyc_a"),
            "{err}"
        );
    }
}
