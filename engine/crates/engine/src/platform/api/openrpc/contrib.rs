//! The contributions of the modules to the API document: the generator of the OpenRPC document
//! calls them where it once wrote what only one part of the program knows — the extensions of a
//! method (`x-calcRules` of the explanations), the components of the full document
//! (`calcRule:<code>`), the extensions of the bodies made of the data (`x-calcRules` of
//! `doc:<type>`) and the lines of `x-model`. The open build has none; a module of another edition
//! adds its own without an edit of the generator.

use serde_json::{Map, Value};

use super::Publish;
use crate::app::{App, Many, Point};

/// What a module adds to the API document (module docs). Every function sees the built
/// application and writes into the part it is given; the order of the contributions is the order
/// of the modules.
pub struct DiscoveryExtension {
    /// The components of the full document (`components.schemas`): the generator gives them
    /// after the bodies made of the data (`doc:<type>`, before `catalog:<type>`), so a
    /// contribution adds its own and extends a body.
    pub schemas: fn(app: &App, schemas: &mut Map<String, Value>),
    /// The object of the method `name` with the description `info`, before its examples; a
    /// problem the contribution finds (a code of the method that names nothing) goes to
    /// `problems` as `method: what` — a finding of the generator the tests turn into a failure.
    pub method: MethodContribution,
    /// `x-model` of the document (`rpc.discover`, `api.model`): the keys the contribution adds.
    pub model: fn(app: &App, model: &mut Map<String, Value>),
    /// The text the published form says about the components it leaves out of the contribution
    /// (`x-unpublished`), when the full document has any of them: «правил розрахунку (…)».
    pub unpublished_note: Option<&'static str>,
}

/// [`DiscoveryExtension::method`]: `(app, name, info, the object of the method, problems)`.
pub type MethodContribution =
    fn(&App, &str, &dyn Publish, &mut Map<String, Value>, &mut Vec<String>);

/// The contributions to the API document ([`DiscoveryExtension`]), in the order of the modules.
pub struct DiscoveryExtensions;

// surface: the point DiscoveryExtensions — what a module adds to the API document (the extensions
// of its methods, its components, the lines of x-model) without an edit of the generator
impl Point for DiscoveryExtensions {
    type Item = DiscoveryExtension;
    type Arity = Many;
    const NAME: &'static str = "discovery_extensions";
}

// Each function runs as the module that contributed it (`Contribution::run`).

/// [`DiscoveryExtension::schemas`] of every contribution.
pub(crate) fn schemas(app: &App, schemas: &mut Map<String, Value>) {
    for c in app.contributions::<DiscoveryExtensions>() {
        c.run(|x| (x.schemas)(app, schemas));
    }
}

/// [`DiscoveryExtension::method`] of every contribution.
pub(crate) fn method(
    app: &App,
    name: &str,
    info: &dyn Publish,
    method: &mut Map<String, Value>,
    problems: &mut Vec<String>,
) {
    for c in app.contributions::<DiscoveryExtensions>() {
        c.run(|x| (x.method)(app, name, info, method, problems));
    }
}

/// [`DiscoveryExtension::model`] of every contribution.
pub(crate) fn model(app: &App, model: &mut Map<String, Value>) {
    for c in app.contributions::<DiscoveryExtensions>() {
        c.run(|x| (x.model)(app, model));
    }
}

/// [`DiscoveryExtension::unpublished_note`] of every contribution that has one.
pub(crate) fn unpublished_notes(app: &App) -> Vec<&'static str> {
    app.contributions::<DiscoveryExtensions>()
        .iter()
        .filter_map(|c| c.item().unpublished_note)
        .collect()
}
