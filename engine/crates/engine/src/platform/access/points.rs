//! The extension points for permissions, for what a module's registrations do not show: a special
//! permission ([`Specials`]), its own brick ([`Bricks`]), a seed role ([`RoleSeeds`]) and its part
//! of a brick or a role of the core ([`Grants`]). These are four platform points of arity `Many`;
//! their items are `const` values, written next to the code they are about. The builder sets the
//! contributing module, and `build` checks the contributions across the whole application (D02,
//! D03, D05, D06, D13: [`crate::platform::declare::access`]).

use crate::meta::capabilities::Capability;
use crate::platform::app::{Many, Optional, Point};
use crate::platform::meta::sections::Section;
use crate::typed::{CapKind, Kind, RefTarget};

use super::perm::{DocAction, Level, ObjectCode, Perm, Special};

/// The special permissions of the core and of the modules.
pub struct Specials;
// surface: a restricted object is an attribute on the handle its registration returns (5 handles:
// DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the registrations do
// not show is a contribution to the four extension points of permissions (Specials, Bricks,
// RoleSeeds, Grants); there is no new verb
impl Point for Specials {
    type Item = Special;
    type Arity = Many;
    const NAME: &'static str = "access_specials";
}

/// The bricks of the core and of the modules (the section bricks are generated, not declared).
pub struct Bricks;
// surface: a restricted object is an attribute on the handle its registration returns (5 handles:
// DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the registrations do
// not show is a contribution to the four extension points of permissions (Specials, Bricks,
// RoleSeeds, Grants); there is no new verb
impl Point for Bricks {
    type Item = Brick;
    type Arity = Many;
    const NAME: &'static str = "access_bricks";
}

/// The seed roles of the core and of the modules.
pub struct RoleSeeds;
// surface: a restricted object is an attribute on the handle its registration returns (5 handles:
// DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the registrations do
// not show is a contribution to the four extension points of permissions (Specials, Bricks,
// RoleSeeds, Grants); there is no new verb
impl Point for RoleSeeds {
    type Item = RoleSeed;
    type Arity = Many;
    const NAME: &'static str = "access_role_seeds";
}

/// The set of seed roles (the open version: Community seeds three fixed system roles that are not
/// edited, «Адміністратор», «Бухгалтер», «Лише перегляд»; the set of the 15 area roles and a
/// database's own roles belong to Enterprise). The module that contributes it makes the build seed
/// every role of [`RoleSeeds`] and give a user any role of the database; it owns those roles in a
/// database (`seed_owner`, [`super::seed`]). Without it a build seeds only the open roles
/// ([`RoleSeed::open`]) and gives a user only those besides the roles they already have. The other
/// seed roles stay declared (the targets of the module grants, the help) and are not written. A
/// database seeded by a build with the set keeps its system roles in a build without it, unchanged
/// and in force.
pub struct RoleSets;
// surface: the seed parameter of the open version: the Enterprise module of the roles contributes
// the set, and the open build has none
impl Point for RoleSets {
    type Item = RoleSet;
    type Arity = Optional;
    const NAME: &'static str = "access_role_set";
}

/// The contribution to [`RoleSets`]: the set of seed roles, identified by its label (the snapshot
/// of the catalog).
#[derive(Debug, Clone, Copy)]
pub struct RoleSet {
    label: &'static str,
}

impl RoleSet {
    /// The set labelled `label`.
    pub const fn new(label: &'static str) -> RoleSet {
        RoleSet { label }
    }

    pub const fn label(&self) -> &'static str {
        self.label
    }
}

/// The parts of a module in a brick, a role or a section brick of the core.
pub struct Grants;
// surface: a restricted object is an attribute on the handle its registration returns (5 handles:
// DocDecl, TypedDocDecl, CatDecl, TypedCatDecl, RepDecl ::restricted). What the registrations do
// not show is a contribution to the four extension points of permissions (Specials, Bricks,
// RoleSeeds, Grants); there is no new verb
impl Point for Grants {
    type Item = Grant;
    type Arity = Many;
    const NAME: &'static str = "access_grants";
}

/// A part of a brick, a role or a contribution.
#[derive(Debug, Clone, Copy)]
pub enum Part {
    /// One permission: of an object of the module, of the core, a special one.
    Perm(Perm),
    /// The brick of a section of the core (`cash_view`, `cash_work`).
    Section(Section, Level),
    /// The bricks of the sections the contributing module registers (`Menu::section`).
    OwnSections(Level),
    /// A special brick of the core: only a constant of `engine::access::bricks`.
    Core(CoreBrick),
    /// A brick of the module's own crate (a constant). A brick of another module cannot be named,
    /// because there is no Cargo dependency between modules.
    Brick(&'static Brick),
    /// The documents of every type with the capability: the only way to name a document of another
    /// module ([`Part::by_cap`]).
    ByCap(fn() -> Capability, DocAction),
    /// Every action of a level on a document type or a catalog type of the module or of the core
    /// ([`Part::doc`], [`Part::cat`]).
    Object(ObjectCode, Level),
}

impl Part {
    /// The action `a` on the documents of every type with the capability of the marker `C`.
    pub const fn by_cap<C: CapKind>(a: DocAction) -> Part {
        Part::ByCap(C::capability, a)
    }

    /// Every action of level `l` on the document type of the marker `K`: `View` gives `READ` and
    /// `PRINT`, `Work` every action of its exact catalog.
    pub const fn doc<K: Kind>(l: Level) -> Part {
        const {
            assert!(
                matches!(K::TARGET, RefTarget::Document),
                "a document marker"
            )
        };
        Part::Object(ObjectCode::of::<K>(), l)
    }

    /// Every action of level `l` on the catalog type of the marker `K`: `View` gives `CHOOSE`,
    /// `READ` and `PRINT`, `Work` every action.
    pub const fn cat<K: Kind>(l: Level) -> Part {
        const { assert!(matches!(K::TARGET, RefTarget::Catalog), "a catalog marker") };
        Part::Object(ObjectCode::of::<K>(), l)
    }
}

/// A special brick of the core, the target a module may name (`engine::access::bricks`): only
/// the core builds one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct CoreBrick(&'static str);

impl CoreBrick {
    /// The brick `code` of the core.
    pub(crate) const fn new(code: &'static str) -> CoreBrick {
        CoreBrick(code)
    }

    pub const fn code(self) -> &'static str {
        self.0
    }
}

/// A seed role of the core, a target that a module may name (`engine::access::roles`); only the
/// core creates one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct CoreRole(&'static str);

impl CoreRole {
    /// The seed role `code` of the core.
    pub(crate) const fn new(code: &'static str) -> CoreRole {
        CoreRole(code)
    }

    pub const fn code(self) -> &'static str {
        self.0
    }
}

/// A brick: a named set of permissions roles are made of.
#[derive(Debug, Clone, Copy)]
pub struct Brick {
    code: &'static str,
    label: &'static str,
    parts: &'static [Part],
}

impl Brick {
    /// The brick `code` labelled `label` made of `parts`.
    pub const fn new(code: &'static str, label: &'static str, parts: &'static [Part]) -> Brick {
        Brick { code, label, parts }
    }

    pub const fn code(&self) -> &'static str {
        self.code
    }

    pub const fn label(&self) -> &'static str {
        self.label
    }

    /// The parts.
    pub const fn parts(&self) -> &'static [Part] {
        self.parts
    }
}

/// A role of the seed: the program writes it into a database as a system role. A build without the
/// set of roles ([`super::RoleSets`]) seeds only the open ones.
#[derive(Debug, Clone, Copy)]
pub struct RoleSeed {
    code: &'static str,
    label: &'static str,
    description: &'static str,
    start_section: Option<&'static str>,
    parts: &'static [Part],
    all: bool,
    every_section: Option<Level>,
    open: bool,
    reads_of: Option<CoreRole>,
}

impl RoleSeed {
    /// The role `code` labelled `label` made of `parts`.
    pub const fn new(code: &'static str, label: &'static str, parts: &'static [Part]) -> RoleSeed {
        RoleSeed {
            code,
            label,
            description: "",
            start_section: None,
            parts,
            all: false,
            every_section: None,
            open: false,
            reads_of: None,
        }
    }

    /// The description of the role.
    pub const fn description(self, text: &'static str) -> RoleSeed {
        RoleSeed {
            description: text,
            ..self
        }
    }

    /// The section the client starts in (a code of a registered section, D05).
    pub const fn start_section(self, s: &'static str) -> RoleSeed {
        RoleSeed {
            start_section: Some(s),
            ..self
        }
    }

    /// Every permission of the catalog, including future ones (`*`). Only for the «Адміністратор»
    /// role of the core.
    pub(crate) const fn everything(self) -> RoleSeed {
        RoleSeed { all: true, ..self }
    }

    /// Seeded by every build, the open program included (the three fixed roles of Community:
    /// «Адміністратор», «Бухгалтер», «Лише перегляд»); the other seed roles only with the role set
    /// ([`RoleSets`]). For the roles of the core only.
    pub(crate) const fn open(self) -> RoleSeed {
        RoleSeed { open: true, ..self }
    }

    /// Every reading permission of the role `r`, in addition to the role's own parts: `READ`,
    /// `PRINT` and `CHOOSE` of the documents and catalogs, `VIEW` of the processors and screens,
    /// `RUN` of the reports; never a write, a post, a processor run or a special permission («Лише
    /// перегляд» reads every object «Бухгалтер» works with, including the objects the modules add
    /// to its bricks). For the roles of the core only.
    pub(crate) const fn reads_of(self, r: CoreRole) -> RoleSeed {
        RoleSeed {
            reads_of: Some(r),
            ..self
        }
    }

    /// The level `l` bricks of every section of the build, the sections of the modules included,
    /// without naming them (the chief accountant, the manager). For the roles of the core only.
    pub(crate) const fn every_section(self, l: Level) -> RoleSeed {
        RoleSeed {
            every_section: Some(l),
            ..self
        }
    }

    pub const fn code(&self) -> &'static str {
        self.code
    }

    pub const fn label(&self) -> &'static str {
        self.label
    }

    /// The description (empty if none).
    pub const fn description_text(&self) -> &'static str {
        self.description
    }

    /// The start section.
    pub const fn start(&self) -> Option<&'static str> {
        self.start_section
    }

    /// The parts.
    pub const fn parts(&self) -> &'static [Part] {
        self.parts
    }

    /// Whether the role has every permission (`*`).
    pub const fn is_everything(&self) -> bool {
        self.all
    }

    /// Whether every build seeds the role ([`RoleSeed::open`]).
    pub const fn is_open(&self) -> bool {
        self.open
    }

    /// The role whose reading permissions this role has ([`RoleSeed::reads_of`]).
    pub const fn reads(&self) -> Option<CoreRole> {
        self.reads_of
    }

    /// The level at which the role includes the bricks of every section.
    pub const fn sections(&self) -> Option<Level> {
        self.every_section
    }
}

/// What a [`Grant`] adds to.
#[derive(Debug, Clone, Copy)]
pub enum GrantTarget {
    Brick(CoreBrick),
    Role(CoreRole),
    Section(Section, Level),
}

/// A module's part in a brick or a role of the core: «add my objects or my section to the brick /
/// role of the core X». Only the module's own objects (D06).
#[derive(Debug, Clone, Copy)]
pub struct Grant {
    into: GrantTarget,
    parts: &'static [Part],
}

impl Grant {
    /// Into the special brick of the core `b`.
    pub const fn into_brick(b: CoreBrick, parts: &'static [Part]) -> Grant {
        Grant {
            into: GrantTarget::Brick(b),
            parts,
        }
    }

    /// Into the seed role `r` of the core.
    pub const fn into_role(r: CoreRole, parts: &'static [Part]) -> Grant {
        Grant {
            into: GrantTarget::Role(r),
            parts,
        }
    }

    /// Into the brick of level `l` of the core section `s` (a part added to `View` goes to `Work`
    /// too, which has everything `View` has). For an object without a place in the menu of that
    /// section (the cards of the natural persons in «Кадри»).
    pub const fn into_section(s: Section, l: Level, parts: &'static [Part]) -> Grant {
        Grant {
            into: GrantTarget::Section(s, l),
            parts,
        }
    }

    /// The target.
    pub const fn target(&self) -> GrantTarget {
        self.into
    }

    /// The parts.
    pub const fn parts(&self) -> &'static [Part] {
        self.parts
    }
}
