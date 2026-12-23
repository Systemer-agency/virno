//! The bricks of the catalog: the section bricks from the placements, then the bricks contributed
//! to [`Bricks`] with the grant parts, closed under the dependencies and ordered by code.

use std::collections::HashMap;

use crate::platform::access::catalog::{AccessCatalog, BrickInfo, Builder, Owner, code_of};
use crate::platform::access::closure::Bits;
use crate::platform::access::kind::AccessKinds;
use crate::platform::access::perm::{Level, PermCode};
use crate::platform::access::points::{Brick, Bricks, Grant, GrantTarget, Grants, Part};
use crate::platform::access::specials::REPORT_VARIANTS;
use crate::platform::app::{BuildView, Contribution};
use crate::platform::declare;
use crate::platform::meta::sections::{ItemKind, ProcessorGrant, Section};

impl Builder<'_> {
    /// The section bricks, then the declared bricks, ordered by code.
    pub(super) fn bricks(&mut self, catalog: &AccessCatalog) -> Vec<BrickInfo> {
        let grants: Vec<Contribution<Grant>> = self.b.contributed::<Grants>().to_vec();
        let mut sections = self.section_bricks(catalog, &grants);
        let declared = self.declared_bricks(catalog, &sections, &grants);
        sections.extend(declared);
        let mut out: Vec<BrickInfo> = sections
            .into_iter()
            .filter(|b| !b.perms.is_empty())
            .collect();
        out.sort_by(|a, b| a.code.cmp(&b.code));
        out
    }

    /// `<S>_view` and `<S>_work` for every menu section.
    fn section_bricks(
        &mut self,
        catalog: &AccessCatalog,
        grants: &[Contribution<Grant>],
    ) -> Vec<BrickInfo> {
        let b = self.b;
        let marks = self.marks();
        let unlisted = |code: &str| marks.is_some_and(|m| m.unlisted.contains(code));
        let mut out = Vec::new();
        let mut sections: Vec<_> = b.sections.values().collect();
        sections.sort_by(|a, b| a.code.cmp(&b.code));
        for s in sections {
            let mut levels: [Bits; 2] =
                [Bits::with_len(catalog.len()), Bits::with_len(catalog.len())];
            let add = |levels: &mut [Bits; 2], kind: &str, code: &str, only_view: bool| {
                let Some(o) = self.objects.get(&(kind.to_string(), code.to_string())) else {
                    return;
                };
                for (action, _, level) in &o.actions {
                    let Some(i) = catalog.index(&code_of(kind, code, action)) else {
                        continue;
                    };
                    if *level == Level::View {
                        levels[0].insert(i);
                    }
                    if *level == Level::View || !only_view {
                        levels[1].insert(i);
                    }
                }
            };
            for e in b.documents.values() {
                if !self.restricted(ItemKind::Document, &e.meta.code)
                    && e.meta
                        .placements
                        .iter()
                        .any(|p| p.section == s.code && !p.without_grant)
                {
                    add(&mut levels, "document", &e.meta.code, false);
                }
            }
            for e in b.catalogs.values() {
                let code = &e.meta.code;
                let placed = e.meta.placements.iter().any(|p| p.section == s.code && !p.without_grant)
                    // «Довідники» lists every catalog type
                    || (s.code == Section::Catalogs.code() && !unlisted(code));
                if placed && !self.restricted(ItemKind::Catalog, code) {
                    add(&mut levels, "catalog", code, false);
                }
            }
            for e in b.reports.values() {
                if !self.restricted(ItemKind::Report, &e.meta.code)
                    && e.meta
                        .placements
                        .iter()
                        .any(|p| p.section == s.code && !p.without_grant)
                {
                    add(&mut levels, "report", &e.meta.code, false);
                }
            }
            for p in b.processors.values().filter(|p| p.section == s.code) {
                match p.grant {
                    ProcessorGrant::Open => add(&mut levels, "processor", &p.code, false),
                    ProcessorGrant::RestrictedRun => add(&mut levels, "processor", &p.code, true),
                    ProcessorGrant::Restricted => {}
                }
            }
            if let Some(kinds) = b.slot_ref::<AccessKinds>() {
                let view = BuildView::new(b);
                for (k, _) in &kinds.0 {
                    for o in k.objects(&view) {
                        if o.sections.contains(&s.code) {
                            add(&mut levels, k.code(), &o.code, false);
                        }
                    }
                }
            }
            for g in grants {
                let GrantTarget::Section(section, level) = g.item().target() else {
                    continue;
                };
                if section.code() != s.code {
                    continue;
                }
                let owner = Owner {
                    module: g.module().as_str(),
                    what: format!("внесок у цеглинку «{}_{}»", s.code, level.suffix()),
                    own_only: true,
                };
                let mut set = Bits::with_len(catalog.len());
                for part in g.item().parts() {
                    self.part_into(catalog, &owner, *part, &[], &mut set);
                }
                for i in set.ones() {
                    levels[1].insert(i);
                    if level == Level::View {
                        levels[0].insert(i);
                    }
                }
            }
            // A shared variant of a report counts as work, never as reading: it goes into every
            // work brick that gives some work (a section without any keeps no brick).
            if levels[1].ones().next().is_some()
                && let Some(i) = catalog.index(&PermCode::special(REPORT_VARIANTS.code()))
            {
                levels[1].insert(i);
            }
            let [mut view, mut work] = levels;
            catalog.close(&mut view);
            catalog.close(&mut work);
            for (level, set) in [(Level::View, view), (Level::Work, work)] {
                out.push(BrickInfo {
                    code: format!("{}_{}", s.code, level.suffix()),
                    label: format!("{}: {}", s.label, level.label()),
                    module: declare::ENGINE.to_string(),
                    perms: set.ones().collect(),
                });
            }
        }
        // A grant into a section the build lacks (a section of the core is always there, but a test
        // may build an application without sections).
        for g in grants {
            if let GrantTarget::Section(section, level) = g.item().target()
                && !b.sections.contains_key(section.code())
            {
                self.out.push(declare::access::unresolved(
                    g.module().as_str(),
                    &format!("внесок у цеглинку «{}_{}»", section.code(), level.suffix()),
                    &format!("section:{}", section.code()),
                    "розділу немає в збірці",
                    declare::d05_refs::FOREIGN,
                ));
            }
        }
        out
    }

    /// The bricks contributed to [`Bricks`] with the parts of [`Grant::into_brick`].
    fn declared_bricks(
        &mut self,
        catalog: &AccessCatalog,
        sections: &[BrickInfo],
        grants: &[Contribution<Grant>],
    ) -> Vec<BrickInfo> {
        let contributions: Vec<Contribution<Brick>> = self.b.contributed::<Bricks>().to_vec();
        // Unique codes: among the declared bricks and against the section bricks.
        let mut kept: Vec<(&Brick, &str)> = Vec::new();
        for c in &contributions {
            let brick = c.item();
            let module = c.module().as_str();
            if let Some((_, first)) = kept.iter().find(|(b, _)| b.code() == brick.code()) {
                self.out.push(declare::access::twice(
                    module,
                    "цеглинку",
                    brick.code(),
                    first,
                ));
                continue;
            }
            if sections.iter().any(|s| s.code == brick.code()) {
                self.out.push(declare::access::twice(
                    module,
                    "цеглинку",
                    brick.code(),
                    declare::ENGINE,
                ));
                continue;
            }
            kept.push((brick, module));
        }
        let mut resolved: HashMap<String, Bits> = HashMap::new();
        let codes: Vec<(String, String, String)> = kept
            .iter()
            .map(|(b, m)| (b.code().to_string(), b.label().to_string(), m.to_string()))
            .collect();
        for (code, _, _) in &codes {
            let mut path = Vec::new();
            self.brick_bits(
                catalog,
                &kept,
                sections,
                grants,
                code,
                &mut path,
                &mut resolved,
            );
        }
        codes
            .into_iter()
            .map(|(code, label, module)| {
                // A brick in a cycle has no permissions: the cycle is finding D02.
                let perms = match resolved.get(&code) {
                    Some(s) => s.ones().collect(),
                    None => Vec::new(),
                };
                BrickInfo {
                    code,
                    label,
                    module,
                    perms,
                }
            })
            .collect()
    }

    /// The permissions of the declared brick `code` (after the closure), its parts resolved
    /// first; a cycle of bricks is the finding D02.
    #[expect(
        clippy::too_many_arguments,
        reason = "the state of one recursive walk over the declared bricks"
    )]
    fn brick_bits(
        &mut self,
        catalog: &AccessCatalog,
        kept: &[(&Brick, &str)],
        sections: &[BrickInfo],
        grants: &[Contribution<Grant>],
        code: &str,
        path: &mut Vec<String>,
        resolved: &mut HashMap<String, Bits>,
    ) -> Option<Bits> {
        if let Some(set) = resolved.get(code) {
            return Some(set.clone());
        }
        if let Some(s) = sections.iter().find(|s| s.code == code) {
            let mut set = Bits::with_len(catalog.len());
            for &i in &s.perms {
                set.insert(i);
            }
            return Some(set);
        }
        let (brick, module) = kept.iter().find(|(b, _)| b.code() == code)?;
        if path.iter().any(|p| p == code) {
            let mut cycle = path.clone();
            cycle.push(code.to_string());
            self.out
                .push(declare::access::cycle(module, "цеглинок", &cycle));
            return None;
        }
        path.push(code.to_string());
        let mut set = Bits::with_len(catalog.len());
        let owner = Owner {
            module,
            what: format!("цеглинка «{code}»"),
            own_only: false,
        };
        let mut parts: Vec<(Part, Owner<'_>)> =
            brick.parts().iter().map(|p| (*p, owner.clone())).collect();
        let into_this: Vec<(Part, String)> = grants
            .iter()
            .filter(|g| matches!(g.item().target(), GrantTarget::Brick(t) if t.code() == code))
            .flat_map(|g| {
                let m = g.module().as_str().to_string();
                g.item().parts().iter().map(move |p| (*p, m.clone()))
            })
            .collect();
        let grant_owners: Vec<String> = into_this.iter().map(|(_, m)| m.clone()).collect();
        for ((p, _), m) in into_this.iter().zip(&grant_owners) {
            parts.push((
                *p,
                Owner {
                    module: m,
                    what: format!("внесок у цеглинку «{code}»"),
                    own_only: true,
                },
            ));
        }
        for (part, owner) in parts {
            match part {
                Part::Core(c) if owner.own_only => {
                    self.own(&owner, declare::ENGINE, &format!("brick:{}", c.code()));
                }
                Part::Core(c) => {
                    self.nested(
                        catalog,
                        kept,
                        sections,
                        grants,
                        &owner,
                        c.code(),
                        path,
                        resolved,
                        &mut set,
                    );
                }
                Part::Brick(b) => {
                    match kept.iter().find(|(k, _)| k.code() == b.code()) {
                        Some((_, m)) if *m != owner.module => {
                            self.own(&owner, m, &format!("brick:{}", b.code()));
                        }
                        _ => {}
                    }
                    self.nested(
                        catalog,
                        kept,
                        sections,
                        grants,
                        &owner,
                        b.code(),
                        path,
                        resolved,
                        &mut set,
                    );
                }
                other @ (Part::Perm(_)
                | Part::Section(..)
                | Part::OwnSections(_)
                | Part::ByCap(..)
                | Part::Object(..)) => self.part_into(catalog, &owner, other, sections, &mut set),
            }
        }
        path.pop();
        catalog.close(&mut set);
        resolved.insert(code.to_string(), set.clone());
        Some(set)
    }

    /// The brick `code` a part names, added to `set`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the state of one recursive walk over the declared bricks"
    )]
    fn nested(
        &mut self,
        catalog: &AccessCatalog,
        kept: &[(&Brick, &str)],
        sections: &[BrickInfo],
        grants: &[Contribution<Grant>],
        owner: &Owner<'_>,
        code: &str,
        path: &mut Vec<String>,
        resolved: &mut HashMap<String, Bits>,
        set: &mut Bits,
    ) {
        let known = kept.iter().any(|(b, _)| b.code() == code);
        match self.brick_bits(catalog, kept, sections, grants, code, path, resolved) {
            Some(s) => {
                for i in s.ones() {
                    set.insert(i);
                }
            }
            None if !known => self.out.push(declare::access::unresolved(
                owner.module,
                &owner.what,
                &format!("brick:{code}"),
                "такої цеглинки немає (внесок у access::Bricks)",
                declare::d05_refs::OWN,
            )),
            None => {}
        }
    }
}
