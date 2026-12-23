//! The seed roles: the contributions to [`RoleSeeds`] together with the parts from the grants, in
//! the form the seed writes into a database, and the hash of that form, which is the seed version.
//! [`RoleSets`], the parameter of the open version, decides which of them a build seeds: all of
//! them with the set of roles, only the open ones (`RoleSeed::open`: «Адміністратор», «Бухгалтер»,
//! «Лише перегляд») without it.

use std::collections::BTreeSet;

use crate::platform::access::catalog::{AccessCatalog, Builder, Owner, SeedInfo};
use crate::platform::access::perm::Level;
use crate::platform::access::points::{
    Bricks, Grant, GrantTarget, Grants, Part, RoleSeed, RoleSeeds, RoleSets,
};
use crate::platform::app::Contribution;
use crate::platform::declare;

impl Builder<'_> {
    /// The module that provides the set of roles: the contributor to [`RoleSets`] (`Optional`).
    pub(super) fn role_set(&self) -> Option<String> {
        self.b
            .contributed::<RoleSets>()
            .first()
            .map(|c| c.module().as_str().to_string())
    }

    /// The seed roles: the contributions to [`RoleSeeds`] together with the parts from
    /// [`Grant::into_role`], in the form the seed writes them. The owner of each in a database
    /// ([`SeedInfo::owner`]) is the declaring module for an open role and `role_set` for the
    /// others; without the set of roles the others have none (are not seeded).
    pub(super) fn seeds(
        &mut self,
        catalog: &AccessCatalog,
        role_set: Option<&str>,
    ) -> Vec<SeedInfo> {
        let contributions: Vec<Contribution<RoleSeed>> = self.b.contributed::<RoleSeeds>().to_vec();
        let grants: Vec<Contribution<Grant>> = self.b.contributed::<Grants>().to_vec();
        let mut out: Vec<SeedInfo> = Vec::new();
        // Roles that read every object of another role ([`RoleSeed::reads_of`]): the index in `out`
        // and the source.
        let mut readers: Vec<(usize, &'static str)> = Vec::new();
        for c in &contributions {
            let seed = c.item();
            let module = c.module().as_str();
            if let Some(first) = out.iter().find(|s| s.code == seed.code()) {
                let first = first.module.clone();
                self.out.push(declare::access::twice(
                    module,
                    "системну роль",
                    seed.code(),
                    &first,
                ));
                continue;
            }
            if let Some(start) = seed.start()
                && !self.b.sections.contains_key(start)
            {
                self.out.push(declare::access::unresolved(
                    module,
                    &format!("роль «{}»", seed.code()),
                    &format!("section:{start}"),
                    "стартового розділу немає в збірці",
                    declare::d05_refs::OWN,
                ));
            }
            let mut includes: BTreeSet<String> = BTreeSet::new();
            let mut granted: BTreeSet<String> = BTreeSet::new();
            let owner = Owner {
                module,
                what: format!("роль «{}»", seed.code()),
                own_only: false,
            };
            for part in seed.parts() {
                self.seed_part(catalog, &owner, *part, &mut includes, &mut granted);
            }
            if let Some(level) = seed.sections() {
                for s in self.b.sections.keys() {
                    if let Some(b) = catalog.brick(&format!("{s}_{}", level.suffix())) {
                        includes.insert(b.code.clone());
                    }
                }
            }
            for g in &grants {
                if !matches!(g.item().target(), GrantTarget::Role(r) if r.code() == seed.code()) {
                    continue;
                }
                let gm = g.module().as_str();
                let owner = Owner {
                    module: gm,
                    what: format!("внесок у роль «{}»", seed.code()),
                    own_only: true,
                };
                for part in g.item().parts() {
                    self.seed_part(catalog, &owner, *part, &mut includes, &mut granted);
                }
            }
            if seed.is_everything() {
                granted = BTreeSet::from(["*".to_string()]);
                includes.clear();
            }
            let owner = if seed.is_open() {
                module.to_string()
            } else {
                // saturate: without the set of the roles the role is declared, not seeded
                role_set.unwrap_or_default().to_string()
            };
            if let Some(source) = seed.reads() {
                readers.push((out.len(), source.code()));
            }
            out.push(SeedInfo {
                code: seed.code().to_string(),
                label: seed.label().to_string(),
                description: seed.description_text().to_string(),
                start_section: seed.start().map(str::to_string),
                includes: includes.into_iter().collect(),
                grants: granted.into_iter().collect(),
                module: module.to_string(),
                owner,
                open: seed.is_open(),
            });
        }
        let reading = reading(catalog);
        for (i, source) in readers {
            let Some(source) = out.iter().find(|s| s.code == source) else {
                continue;
            };
            let reads: Vec<String> = permissions_of(catalog, source)
                .into_iter()
                .filter(|p| reading.contains(p.as_str()))
                .collect();
            let own = permissions_of(catalog, &out[i]);
            let mut granted: BTreeSet<String> = out[i].grants.iter().cloned().collect();
            granted.extend(reads.into_iter().filter(|p| !own.contains(p)));
            out[i].grants = granted.into_iter().collect();
        }
        // A contribution to a core role that the build does not declare is not a finding: the role
        // belongs to a module of another edition that the build lacks (the open version), and the
        // target is a core constant (`engine::access::roles`), so it is never a typo.
        for g in &grants {
            if let GrantTarget::Brick(t) = g.item().target()
                && catalog.brick(t.code()).is_none()
                && !self
                    .b
                    .contributed::<Bricks>()
                    .iter()
                    .any(|c| c.item().code() == t.code())
            {
                self.out.push(declare::access::unresolved(
                    g.module().as_str(),
                    &format!("внесок у цеглинку «{}»", t.code()),
                    &format!("brick:{}", t.code()),
                    "такої цеглинки ядра немає в збірці",
                    declare::d05_refs::OWN,
                ));
            }
        }
        out.sort_by(|a, b| a.code.cmp(&b.code));
        out
    }

    /// A part of a seed role: a brick's code goes among the included ones, a permission's code
    /// among the explicit ones.
    fn seed_part(
        &mut self,
        catalog: &AccessCatalog,
        owner: &Owner<'_>,
        part: Part,
        includes: &mut BTreeSet<String>,
        granted: &mut BTreeSet<String>,
    ) {
        let brick = |code: String| catalog.brick(&code).map(|b| b.code.clone());
        match part {
            Part::Section(s, l) => {
                if owner.own_only {
                    self.own(owner, declare::ENGINE, &format!("section:{}", s.code()));
                } else if !self.b.sections.contains_key(s.code()) {
                    self.out.push(declare::access::unresolved(
                        owner.module,
                        &owner.what,
                        &format!("section:{}", s.code()),
                        "розділу немає в збірці",
                        declare::d05_refs::FOREIGN,
                    ));
                } else if let Some(code) = brick(format!("{}_{}", s.code(), l.suffix())) {
                    includes.insert(code);
                }
            }
            Part::OwnSections(l) => {
                for s in self.own_sections(owner.module) {
                    if let Some(code) = brick(format!("{s}_{}", l.suffix())) {
                        includes.insert(code);
                    }
                }
            }
            Part::Core(c) if owner.own_only => {
                self.own(owner, declare::ENGINE, &format!("brick:{}", c.code()));
            }
            Part::Core(c) => match brick(c.code().to_string()) {
                Some(code) => {
                    includes.insert(code);
                }
                None => self.unknown_brick(owner, c.code()),
            },
            Part::Brick(b) => {
                let declared = self
                    .b
                    .contributed::<Bricks>()
                    .iter()
                    .find(|c| c.item().code() == b.code())
                    .map(|c| c.module().as_str().to_string());
                match declared {
                    Some(m) => {
                        if self.own(owner, &m, &format!("brick:{}", b.code()))
                            && let Some(code) = brick(b.code().to_string())
                        {
                            includes.insert(code);
                        }
                    }
                    None => self.unknown_brick(owner, b.code()),
                }
            }
            other @ (Part::Perm(_) | Part::ByCap(..) | Part::Object(..)) => {
                for code in self.part_codes(catalog, owner, other, &[]) {
                    granted.insert(code.as_str().to_string());
                }
            }
        }
    }

    fn unknown_brick(&mut self, owner: &Owner<'_>, code: &str) {
        // A brick declared without permissions is not built, but it still counts as known.
        if self
            .b
            .contributed::<Bricks>()
            .iter()
            .any(|c| c.item().code() == code)
        {
            return;
        }
        self.out.push(declare::access::unresolved(
            owner.module,
            &owner.what,
            &format!("brick:{code}"),
            "такої цеглинки немає (внесок у access::Bricks)",
            declare::d05_refs::OWN,
        ));
    }
}

/// The hash of the seed roles in their written form.
pub(super) fn seed_version(seeds: &[SeedInfo]) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for s in seeds {
        h.update(s.code.as_bytes());
        h.update([0x1f]);
        h.update(s.label.as_bytes());
        h.update([0x1f]);
        h.update(s.description.as_bytes());
        h.update([0x1f]);
        if let Some(start) = &s.start_section {
            h.update(start.as_bytes());
        }
        h.update([0x1f]);
        h.update(s.includes.join(" ").as_bytes());
        h.update([0x1f]);
        h.update(s.grants.join(" ").as_bytes());
        h.update([0x1f]);
        // The owner in the database: a build that changes it writes it into the roles
        // (`seed_owner`).
        h.update(s.owner.as_bytes());
        h.update([0x1e]);
    }
    hex::encode(&h.finalize()[..8])
}

/// The permissions of a seed role: those of its bricks and its own grants.
fn permissions_of(catalog: &AccessCatalog, s: &SeedInfo) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = s.grants.iter().cloned().collect();
    for b in &s.includes {
        if let Some(b) = catalog.brick(b) {
            out.extend(catalog.brick_perms(b).map(|p| p.code.as_str().to_string()));
        }
    }
    out
}

/// The read-only permissions ([`RoleSeed::reads_of`]): the actions of the «перегляд» level (`READ`,
/// `PRINT`, `CHOOSE`, `VIEW`, and `RUN` of a report; see [`Level::View`]).
fn reading(catalog: &AccessCatalog) -> BTreeSet<&str> {
    catalog
        .perms()
        .filter(|p| p.level == Level::View)
        .map(|p| p.code.as_str())
        .collect()
}
