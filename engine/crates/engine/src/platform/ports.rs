//! Ports: a module provides a service to other modules through a trait defined in the layer below
//! (the accounting core defines the traits of the shared concepts), so modules need no Cargo
//! dependency on each other.
//!
//! **A port is an extension point whose item is a trait** ([`crate::platform::app::Point`]): the
//! core declares it (`impl Point for dyn DebtSettlement`, with its arity), a provider contributes
//! an implementation, and a consumer reads it according to the point's arity:
//!
//! ```ignore
//! m.contribute::<dyn DebtSettlement>(FinanceService);  // the provider
//! if let Some(fin) = ctx.port::<dyn DebtSettlement>() { … }      // a consumer of an `Optional`
//! let costing = ctx.service::<dyn CostingProvider>()?;           // … of a `One`
//! ```
//!
//! A second provider of a single-provider port is error D08 of `build`. A module declares the ports
//! it needs in its manifest (`Manifest::requires` / `uses` / `gathers`), and `build` fails when a
//! required port has no provider.

use crate::app::{App, Contribution, Many, One, Optional, Point};
use crate::ctx::ReadCtx;
use crate::error::Result;

/// A registered provider of a port: the port (the Rust type of its trait) and the module that
/// provides it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortProvider {
    pub port: &'static str,
    pub module: String,
}

/// The build's port providers, in registration order (a slot that `build` fills from the
/// contributions).
#[derive(Default)]
pub(crate) struct PortProviders(pub Vec<PortProvider>);

impl App {
    /// The port providers (the contributions to extension points whose item is a trait), in
    /// registration order.
    pub fn port_providers(&self) -> impl Iterator<Item = &PortProvider> {
        let providers: &[PortProvider] = match self.slot::<PortProviders>() {
            Some(p) => &p.0,
            None => &[],
        };
        providers.iter()
    }
}

impl<'a> ReadCtx<'a> {
    /// The service `P` ([`App::service`]).
    pub fn service<P: ?Sized + Point<Arity = One>>(&self) -> Result<&'a P::Item> {
        self.app().service::<P>()
    }

    /// The optional point `P` ([`App::port`]); `None` if this build does not have the concept.
    pub fn port<P: ?Sized + Point<Arity = Optional>>(&self) -> Option<&'a P::Item> {
        self.app().port::<P>()
    }

    /// The contributions to `P` ([`App::contributions`]).
    pub fn contributions<P: ?Sized + Point<Arity = Many>>(&self) -> &'a [Contribution<P::Item>] {
        self.app().contributions::<P>()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::app::{AppBuilder, Module};

    trait Greeting: Send + Sync {
        fn hello(&self) -> String;
    }

    impl Point for dyn Greeting {
        type Item = dyn Greeting;
        type Arity = Optional;
        const NAME: &'static str = "greeting";
    }

    impl<T: Greeting + 'static> crate::platform::app::Accepts<T> for dyn Greeting {
        fn item(value: T) -> Arc<dyn Greeting> {
            Arc::new(value)
        }
    }

    struct Ukrainian;
    impl Greeting for Ukrainian {
        fn hello(&self) -> String {
            "Добрий день".into()
        }
    }

    /// The owner of the point (the core in the application).
    struct Owner;
    impl Module for Owner {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("owner", "owner")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            m.app().core().point::<dyn Greeting>();
        }
    }

    #[repr(transparent)]
    struct Provider(&'static str);
    impl Module for Provider {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            m.contribute::<dyn Greeting>(Ukrainian);
        }
    }

    #[test]
    fn a_port_is_provided_once_and_looked_up_by_its_trait() {
        let app = AppBuilder::new().module(Owner).build().unwrap();
        assert!(app.port::<dyn Greeting>().is_none());
        let app = AppBuilder::new()
            .module(Owner)
            .module(Provider("a"))
            .build()
            .unwrap();
        assert_eq!(app.port::<dyn Greeting>().unwrap().hello(), "Добрий день");
        let providers: Vec<&PortProvider> = app.port_providers().collect();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].module, "a");
        assert!(providers[0].port.ends_with("Greeting"), "{providers:?}");
        let err = match AppBuilder::new()
            .module(Owner)
            .module(Provider("a"))
            .module(Provider("b"))
            .build()
        {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains("D08 [b] точка «greeting» має лише один внесок, а внесли «a» і «b»"),
            "{err}"
        );
    }

    #[test]
    fn a_port_without_its_owner_in_the_build_is_dropped_with_a_report() {
        let app = AppBuilder::new().module(Provider("a")).build().unwrap();
        assert!(app.port::<dyn Greeting>().is_none());
        assert_eq!(app.port_providers().count(), 0);
        let keys: Vec<String> = app
            .declaration_findings()
            .iter()
            .filter(|f| f.check == crate::platform::declare::Check::D05)
            .map(|f| f.key())
            .collect();
        assert_eq!(keys, ["D05\ta\tpoint:greeting"]);
    }
}
