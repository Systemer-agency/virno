//! The modules a demo template needs besides those that write its parts.
//!
//! The modules of a template are the modules of its parts (`demo.template.list` → `modules`): the
//! demo application crate keeps no list of modules. A module that writes no part of a template but
//! still shapes its database contributes its membership to [`DemoMembers`]. An example is the
//! closing module, whose inputs go into the fingerprint of every month the template closes:
//!
//! ```ignore
//! m.contribute::<engine::demo::DemoMembers>(engine::demo::member(
//!     "demo_fop3",
//!     "входи відбитку закритого місяця",
//! ));
//! ```

use crate::app::{App, Many, Point};

/// Module memberships in the demo templates (`Many`, a platform extension point).
pub struct DemoMembers;

/// A module's contribution to [`DemoMembers`]: the template it takes part in without writing a part
/// of it, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DemoMember {
    /// Code of the template (`demo_fop3`).
    pub template: &'static str,
    /// What the module does in the database of the template.
    pub why: &'static str,
}

// surface: the point DemoMembers — module memberships in the demo templates (`Many`, a platform
// extension point)
impl Point for DemoMembers {
    type Item = DemoMember;
    type Arity = Many;
    const NAME: &'static str = "demo_members";
}

/// A [`DemoMembers`] contribution that makes the module a member of `template`.
pub fn member(template: &'static str, why: &'static str) -> DemoMember {
    DemoMember { template, why }
}

impl App {
    /// The modules of `template`, in application order: those that write a part of it
    /// ([`App::demo_parts`]) or contribute their membership ([`DemoMembers`]). `except` is the demo
    /// application crate, whose parts do not make it a module the template needs.
    pub fn demo_modules(&self, template: &str, except: &str) -> Vec<String> {
        let parts = self.demo_parts(template);
        let members = self.contributions::<DemoMembers>();
        self.modules()
            .iter()
            .map(|m| m.code.as_str())
            .filter(|code| *code != except)
            .filter(|code| {
                parts.iter().any(|p| p.module == *code)
                    || members
                        .iter()
                        .any(|c| c.module().as_str() == *code && c.item().template == template)
            })
            .map(str::to_string)
            .collect()
    }
}
