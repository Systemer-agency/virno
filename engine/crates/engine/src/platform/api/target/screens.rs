//! «Де це в програмі»: what `api.search` finds besides the API description, and the target of every
//! hit ([`ScreenIndex::target_of`]). These screens are the menu sections (`SECTION`), processors
//! (`PROCESSOR`), settings (`SETTING`: program settings, accounting policy options, legal norms)
//! and help pages (`HELP_PAGE`).
//!
//! The BAS/1С words the help knows (`engine/docs/help/synonyms.yaml`: «аудит» — «журнал змін»,
//! «платіжка» — «списання з банківського рахунку») become keywords of the screens whose label has
//! every word of the expansion. The composition root supplies them ([`HelpSynonyms`], like the help
//! page titles); the engine does not read the help.

use std::collections::BTreeMap;

use super::{Settings, Target};
use crate::app::App;
use crate::platform::api::openrpc::discovery::SearchKind;
use crate::platform::api::openrpc::words;

/// What decides whether a caller sees a screen in the search: the rule of the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// A section: something placed there is seen (`meta.sections`).
    Section(String),
    /// A processor's viewing permission (for a «Налаштування» tab, that of its menu item).
    Processor(String),
    /// Everybody (the help).
    Everyone,
}

/// One screen the search finds.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenEntry {
    /// A kind that is a screen ([`SearchKind::is_screen`]).
    pub kind: SearchKind,
    /// `section:<code>`, `processor:<code>`, `setting:<code>`, `policy:<section>.<option>`,
    /// `norm:<code>`, `help:<page>`.
    pub reference: String,
    pub label: String,
    pub module: String,
    /// The BAS words for it.
    pub keywords: Vec<String>,
    pub target: Target,
    pub seen: Seen,
}

/// A build's screens for search, computed once along with the document.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScreenIndex {
    pub entries: Vec<ScreenEntry>,
    /// A method → the processors that run it (`ProcessorMeta::method`), by section and order.
    processor_of_method: BTreeMap<String, Vec<String>>,
    /// A calculation rule → its page of the help and the anchor.
    help_of_rule: BTreeMap<String, (String, String)>,
}

/// The help's BAS/1С words as `(word, expansion)` (`engine/docs/help/synonyms.yaml`), supplied by
/// the layer that has the help.
#[derive(Debug, Default)]
pub struct HelpSynonyms {
    pairs: Vec<(String, String)>,
}

impl HelpSynonyms {
    /// The synonyms of `app` as `(word, expansion)`; empty if the composition root supplied none
    /// (the report builder's source search reads them too).
    pub fn of(app: &App) -> &[(String, String)] {
        app.slot::<HelpSynonyms>()
            // saturate: a composition without the help (the engine alone) has no BAS words, so
            // search uses the words of the query
            .map_or(&[], |s| s.pairs.as_slice())
    }
}

impl crate::app::CoreBuilder<'_> {
    /// Sets the help synonyms used for screen search (`(word, expansion)`).
    pub fn help_synonyms<I>(&mut self, pairs: I) -> &mut Self
    where
        I: IntoIterator<Item = (String, String)>,
    {
        self.app().slot_mut::<HelpSynonyms>().pairs.extend(pairs);
        self
    }
}

impl ScreenIndex {
    /// The screens of `app`.
    pub fn of(app: &App) -> ScreenIndex {
        let synonyms = HelpSynonyms::of(app);
        let expansions: Vec<(&str, Vec<String>)> = synonyms
            .iter()
            .map(|(word, expansion)| (word.as_str(), words::words(expansion)))
            .filter(|(_, e)| !e.is_empty())
            .collect();
        // A BAS word names a screen whose label has every word of its expansion.
        let keywords_of = |label: &str| -> Vec<String> {
            let label = words::words(label);
            expansions
                .iter()
                .filter(|(_, e)| {
                    e.iter()
                        .all(|w| words::best_match(w, &label) != words::Match::No)
                })
                .map(|(word, _)| (*word).to_string())
                .collect()
        };
        let owner_of_section = |code: &str| -> String {
            app.manifests()
                .iter()
                .find(|m| m.code == code || m.area_label(code).is_some())
                .map_or_else(|| "engine".to_string(), |m| m.code.to_string())
        };
        let mut entries = Vec::new();
        let sections = app.sections();
        for s in &sections {
            entries.push(ScreenEntry {
                kind: SearchKind::Section,
                reference: format!("section:{}", s.code),
                label: s.label.clone(),
                module: owner_of_section(&s.code),
                keywords: keywords_of(&s.label),
                target: Target::Section {
                    code: s.code.clone(),
                },
                seen: Seen::Section(s.code.clone()),
            });
        }
        let mut processors: Vec<_> = app.processors().collect();
        processors.sort_by(|a, b| {
            (a.section.as_str(), a.order, &a.code).cmp(&(b.section.as_str(), b.order, &b.code))
        });
        let mut processor_of_method = BTreeMap::new();
        for p in &processors {
            if let Some(m) = &p.method {
                processor_of_method
                    .entry(m.clone())
                    .or_insert_with(Vec::new)
                    .push(p.code.clone());
            }
            entries.push(ScreenEntry {
                kind: SearchKind::Processor,
                reference: format!("processor:{}", p.code),
                label: p.label.clone(),
                module: p.module().to_string(),
                keywords: keywords_of(&p.label),
                target: Target::Processor {
                    code: p.code.clone(),
                    period: None,
                },
                seen: Seen::Processor(p.code.clone()),
            });
        }
        let setting = |tab: Settings| -> Seen {
            match super::resolve::processor_of_route(app, super::resolve::settings_route(&tab)) {
                Some(p) => Seen::Processor(p.code.clone()),
                None => Seen::Everyone,
            }
        };
        for d in app.setting_defs() {
            entries.push(ScreenEntry {
                kind: SearchKind::Setting,
                reference: format!("setting:{}", d.code),
                label: d.label.to_string(),
                // saturate: a core setting belongs to no module
                module: app.setting_owner(d.code).unwrap_or("engine").to_string(),
                keywords: keywords_of(d.label),
                target: Target::Settings(Settings::Program {
                    setting: Some(d.code.to_string()),
                }),
                seen: setting(Settings::Program { setting: None }),
            });
        }
        for o in app.policy_options() {
            let id = format!("{}.{}", o.module, o.field.name);
            let module = if app.manifest(&o.module).is_some() {
                o.module.clone()
            } else {
                "engine".to_string()
            };
            entries.push(ScreenEntry {
                kind: SearchKind::Setting,
                reference: format!("policy:{id}"),
                label: o.field.label.clone(),
                module,
                keywords: keywords_of(&o.field.label),
                target: Target::Settings(Settings::Accounting { option: Some(id) }),
                seen: setting(Settings::Accounting { option: None }),
            });
        }
        for n in app.norm_defs() {
            entries.push(ScreenEntry {
                kind: SearchKind::Setting,
                reference: format!("norm:{}", n.code),
                label: n.label.to_string(),
                // saturate: a core norm belongs to no module
                module: app.norm_owner(n.code).unwrap_or("engine").to_string(),
                keywords: keywords_of(n.label),
                target: Target::Settings(Settings::Norms {
                    norm: Some(n.code.to_string()),
                    date: None,
                }),
                seen: setting(Settings::Norms {
                    norm: None,
                    date: None,
                }),
            });
        }
        for (page, title) in app.help_pages() {
            entries.push(ScreenEntry {
                kind: SearchKind::HelpPage,
                reference: format!("help:{page}"),
                label: title.to_string(),
                module: "engine".to_string(),
                keywords: keywords_of(title),
                target: Target::HelpPage {
                    page: page.to_string(),
                    anchor: None,
                },
                seen: Seen::Everyone,
            });
        }
        let help_of_rule = app
            .calc_rules()
            .iter()
            .filter_map(|r| r.help.clone().map(|h| (r.code.clone(), h)))
            .collect();
        ScreenIndex {
            entries,
            processor_of_method,
            help_of_rule,
        }
    }

    /// The screen for an `api.search` hit: the journal of a document type, the list of a catalog, a
    /// report, a regulated form, the processor of a processor method, the help page of a
    /// calculation rule, or a screen itself. A recipe or a method without a screen has none.
    pub fn target_of(&self, kind: SearchKind, reference: &str) -> Option<Target> {
        let code = || reference.split_once(':').map(|(_, c)| c.to_string());
        match kind {
            SearchKind::DocumentType => code().map(|c| Target::journal(Some(c))),
            SearchKind::CatalogType => code().map(|c| Target::Catalog { catalog_type: c }),
            SearchKind::Report => code().map(|c| Target::Report {
                code: c,
                params: None,
                run: false,
            }),
            SearchKind::Regform => code().map(|c| Target::Regform {
                form: c,
                period: None,
                state: None,
                document: None,
            }),
            SearchKind::CalcRule => {
                code()
                    .and_then(|c| self.help_of_rule.get(&c))
                    .map(|(page, anchor)| Target::HelpPage {
                        page: page.clone(),
                        anchor: Some(anchor.clone()),
                    })
            }
            // The method's first processor; for a caller, the first one they can see
            // (`caller::Sight::search`).
            SearchKind::Method => {
                self.processors_of(reference)
                    .first()
                    .map(|p| Target::Processor {
                        code: p.clone(),
                        period: None,
                    })
            }
            // A recipe has no screen.
            SearchKind::Guide => None,
            SearchKind::Section
            | SearchKind::Processor
            | SearchKind::Setting
            | SearchKind::HelpPage => self.entry(kind, reference).map(|e| e.target.clone()),
        }
    }

    /// The processors that run the method `method`, by section and order.
    pub fn processors_of(&self, method: &str) -> &[String] {
        match self.processor_of_method.get(method) {
            Some(list) => list,
            None => &[],
        }
    }

    /// A screen's entry by its kind and reference.
    pub fn entry(&self, kind: SearchKind, reference: &str) -> Option<&ScreenEntry> {
        self.entries
            .iter()
            .find(|e| e.kind == kind && e.reference == reference)
    }
}
