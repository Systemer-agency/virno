//! The declarations of a module over the books in the registries of the core: their checks
//! ([`findings`]) and their registration ([`register`]).

use std::sync::Arc;

use engine::app::Menu;
use engine::catalog::CatalogType;
use engine::error::Result;
use engine::meta::{CatalogTypeMeta, FieldMeta, ReportMeta};
use engine::platform::access::ProcAction;
use engine::platform::analytics::AnalyticTypeDecl;
use engine::platform::extension_module::{HostMethod, HostRead, HostWrite, validate};
use engine::platform::meta::sections::{AccountingArea, ProcessorMeta, SectionMeta};
use engine::usecase::Access;
use engine::{Column, InfoRegisterDef, ModuleBuilder, Overlap, ReportResult, ReportRow, RowStyle};
use module_sdk::decl::{AnalyticValues, FieldDecl, FieldKind, Place};
use module_sdk::host::{Host, ReadHost};
use module_sdk::registrar::Declarations;
use module_sdk::report::{ColumnKind, ReportTable};
use module_sdk::{SDK_VERSION, SdkError};
use serde_json::{Map, Value, json};

use crate::host::{Bridge, Owned};
use crate::intern;

/// At most this many dimensions in a register of information of the core (`d1..d3`).
const MAX_DIMENSIONS: usize = 3;

/// The code of the module screen whose rights apply to the module's methods (see the module docs).
fn workspace(module: &str) -> String {
    format!("{module}.workspace")
}

/// Everything wrong with a module's declarations, in Ukrainian: the contract version, the
/// declarations the registrar rejected, the references that do not resolve in this build.
pub fn findings(d: &Declarations, m: &ModuleBuilder<'_>) -> Vec<String> {
    let module = d.manifest.code.as_str();
    let mut out = d.findings.clone();
    if !d.manifest.sdk.is_met_by(SDK_VERSION) {
        out.push(format!(
            "модуль «{module}» потребує module-sdk {}, а ця збірка дає {SDK_VERSION}",
            d.manifest.sdk
        ));
    }
    let own_catalogs: Vec<&str> = d.catalogs.iter().map(|c| c.code.as_str()).collect();
    let own_sections: Vec<&str> = d.sections.iter().map(|s| s.code.as_str()).collect();
    let catalog_known = |code: &str| {
        if code
            .split_once('.')
            .is_some_and(|(space, _)| space == module)
        {
            own_catalogs.contains(&code)
        } else {
            m.knows_catalog(code)
        }
    };
    let section_known = |code: &str| own_sections.contains(&code) || m.knows_section(code);
    let mut fields: Vec<(String, &FieldDecl)> = Vec::new();
    for c in &d.catalogs {
        fields.extend(
            c.fields
                .iter()
                .map(|f| (format!("довідник «{}»", c.code), f)),
        );
    }
    for r in &d.registers {
        let at = format!("регістр «{}»", r.code);
        fields.extend(r.dimensions.iter().map(|f| (at.clone(), f)));
        fields.extend(r.resources.iter().map(|f| (at.clone(), f)));
        if r.dimensions.len() > MAX_DIMENSIONS {
            out.push(format!(
                "модуль «{module}»: {at} має {} вимірів, а регістр відомостей ядра — щонайбільше {MAX_DIMENSIONS}",
                r.dimensions.len()
            ));
        }
    }
    for r in &d.reports {
        let at = format!("звіт «{}»", r.decl.code);
        fields.extend(r.decl.params.iter().map(|f| (at.clone(), f)));
    }
    let methods = d
        .queries
        .iter()
        .map(|q| &q.decl)
        .chain(d.commands.iter().map(|c| &c.decl));
    for decl in methods {
        let at = format!("метод «{}»", decl.name);
        fields.extend(decl.params.iter().map(|f| (at.clone(), f)));
    }
    for (at, f) in fields {
        if let FieldKind::Ref { catalog } = &f.kind
            && !catalog_known(catalog)
        {
            out.push(format!(
                "модуль «{module}»: {at}, поле «{}» посилається на довідник «{catalog}», якого немає у збірці",
                f.code
            ));
        }
    }
    for t in &d.analytic_types {
        if let AnalyticValues::Catalog { catalog } = &t.values
            && !catalog_known(catalog.as_str())
        {
            out.push(format!(
                "модуль «{module}»: вид аналітики «{}» бере значення з довідника «{catalog}», якого немає у збірці",
                t.code
            ));
        }
    }
    let places = d
        .analytic_types
        .iter()
        .filter_map(|t| {
            t.place
                .as_ref()
                .map(|p| (format!("вид аналітики «{}»", t.code), p))
        })
        .chain(d.catalogs.iter().filter_map(|c| {
            c.place
                .as_ref()
                .map(|p| (format!("довідник «{}»", c.code), p))
        }))
        .chain(d.reports.iter().filter_map(|r| {
            r.decl
                .place
                .as_ref()
                .map(|p| (format!("звіт «{}»", r.decl.code), p))
        }));
    for (at, p) in places {
        if !section_known(&p.section) {
            out.push(format!(
                "модуль «{module}»: {at} розміщено в розділі меню «{}», якого немає у збірці",
                p.section
            ));
        }
    }
    if (!d.queries.is_empty() || !d.commands.is_empty()) && d.sections.is_empty() {
        out.push(format!(
            "модуль «{module}» має методи, але не має власного розділу меню: права на методи — права екрана модуля в його розділі"
        ));
    }
    out
}

/// The LIVR rules of a field.
fn rules(f: &FieldDecl) -> Value {
    let rule = match &f.kind {
        FieldKind::String | FieldKind::Text => json!("string"),
        FieldKind::Date => json!("date"),
        FieldKind::Amount => json!("amount"),
        FieldKind::Qty => json!("qty"),
        FieldKind::Int => json!("integer"),
        FieldKind::Bool => json!("boolean"),
        FieldKind::Ref { .. } => json!("uuid"),
        FieldKind::Enum { values } => {
            let codes: Vec<&str> = values.iter().map(|v| v.code.as_str()).collect();
            json!({"one_of": codes})
        }
    };
    if f.required {
        json!(["required", rule])
    } else {
        rule
    }
}

/// The LIVR schema of the fields as an input and their labels.
fn input(fields: &[FieldDecl]) -> (Value, &'static [(&'static str, &'static str)]) {
    let mut schema = Map::new();
    let mut labels: Vec<(String, String)> = Vec::new();
    for f in fields {
        schema.insert(f.code.to_string(), rules(f));
        labels.push((f.code.to_string(), f.label.clone()));
    }
    (Value::Object(schema), intern::labels(&labels))
}

/// Converts a field declaration to core field metadata.
fn field_meta(f: &FieldDecl) -> FieldMeta {
    let (code, label) = (f.code.as_str(), f.label.as_str());
    let meta = match &f.kind {
        FieldKind::String => FieldMeta::string(code, label),
        FieldKind::Text => FieldMeta::text(code, label),
        FieldKind::Date => FieldMeta::date(code, label),
        FieldKind::Amount => FieldMeta::amount(code, label),
        FieldKind::Qty => FieldMeta::qty(code, label),
        FieldKind::Int => FieldMeta::int(code, label),
        FieldKind::Bool => FieldMeta::boolean(code, label),
        FieldKind::Ref { catalog } => FieldMeta::reference(code, label, catalog),
        FieldKind::Enum { values } => {
            let pairs: Vec<(&str, &str)> = values
                .iter()
                .map(|v| (v.code.as_str(), v.label.as_str()))
                .collect();
            FieldMeta::enumeration(code, label, &pairs)
        }
    };
    if f.required { meta.required() } else { meta }
}

/// A module's catalog as a core catalog type: metadata only.
struct HostCatalog(CatalogTypeMeta);

impl CatalogType for HostCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        self.0.clone()
    }
}

/// Converts a module's report table to a core report result. A core report may show only notices
/// from a notice catalogue, while the contract carries texts without a code. A module that returns
/// such a text is therefore rejected, rather than shown without a code or silently dropped.
/// Over-ledger modules cannot declare notice codes yet.
fn report_result(t: ReportTable, module: &str) -> Result<ReportResult> {
    if let Some(text) = t.notices.first() {
        return Err(engine::error::Error::internal(format!(
            "модуль «{module}»: звіт «{}» дав повідомлення без коду каталогу («{text}»): \
             контракт модуля поки не передає повідомлень звіту",
            t.title
        )));
    }
    let columns = t
        .columns
        .iter()
        .map(|c| {
            let kind = match c.kind {
                ColumnKind::String => engine::platform::report::ColumnKind::String,
                ColumnKind::Text => engine::platform::report::ColumnKind::Text,
                ColumnKind::Amount => engine::platform::report::ColumnKind::Amount,
                ColumnKind::Qty => engine::platform::report::ColumnKind::Qty,
                ColumnKind::Price => engine::platform::report::ColumnKind::Price,
                ColumnKind::Rate => engine::platform::report::ColumnKind::Rate,
                ColumnKind::Date => engine::platform::report::ColumnKind::Date,
                ColumnKind::Int => engine::platform::report::ColumnKind::Int,
            };
            Column::of_kind(&c.key, &c.label, kind)
        })
        .collect();
    let mut result = ReportResult::new(t.title, t.subtitle, columns);
    result.rows = t
        .rows
        .into_iter()
        .map(|line| {
            let mut row = ReportRow::new(line.level);
            row.cells = line.cells;
            row.style = match line.style {
                module_sdk::report::RowStyle::Normal => RowStyle::Normal,
                module_sdk::report::RowStyle::Group => RowStyle::Group,
                module_sdk::report::RowStyle::Total => RowStyle::Total,
            };
            row
        })
        .collect();
    result.totals = t.totals;
    Ok(result)
}

/// Registers the module's declarations in the core (after [`findings`]).
pub fn register(d: &Declarations, m: &mut ModuleBuilder<'_>) {
    let module = d.manifest.code.to_string();
    let owned = Arc::new(Owned {
        module: module.clone(),
        registers: d.registers.clone(),
        catalogs: d.catalogs.iter().map(|c| c.code.to_string()).collect(),
    });
    for s in &d.sections {
        let help = d
            .help
            .first()
            .map_or_else(|| module.clone(), |p| p.slug.to_string());
        m.menu(Menu::section(SectionMeta::new(
            s.code.as_str(),
            &s.label,
            "insights",
            s.order,
            &help,
            AccountingArea::Reporting,
            &d.manifest.summary,
        )));
    }
    for t in &d.analytic_types {
        let code = intern::text(t.code.as_str());
        let label = intern::text(&t.label);
        let place = |p: &Option<Place>| p.as_ref().map(|p| (intern::text(&p.section), p.order));
        match &t.values {
            AnalyticValues::OwnList => {
                let mut decl = AnalyticTypeDecl::own_list(code).label(label, label);
                if t.cost_object {
                    decl = decl.cost_object();
                }
                if t.hierarchy {
                    decl = decl.hierarchy();
                }
                if let Some((section, order)) = place(&t.place) {
                    decl = decl.place(section, order);
                }
                m.analytic_type(decl);
            }
            AnalyticValues::Catalog { catalog } => {
                let mut decl = AnalyticTypeDecl::catalog_code(code, intern::text(catalog.as_str()))
                    .label(label, label);
                if let Some((section, order)) = place(&t.place) {
                    decl = decl.place(section, order);
                }
                m.analytic_type(decl);
            }
        }
    }
    for c in &d.catalogs {
        let mut meta = CatalogTypeMeta::of(c.code.as_str(), &c.label, &c.label_plural);
        meta.hierarchical = c.hierarchical;
        meta.org_scoped = c.org_scoped;
        meta.fields = c.fields.iter().map(field_meta).collect();
        let decl = m.catalog(HostCatalog(meta));
        if let Some(p) = &c.place {
            decl.place(&p.section, p.order);
        }
    }
    for r in &d.registers {
        // The closing does not depend on over-ledger modules and does not read their registers: the
        // class is `protected`, the only one the engine allows such a module
        // (`engine::platform::extension_module::findings`). A build without the module treats its
        // records the same way (`modules_seen::is_of_absent`).
        let mut def = InfoRegisterDef::new(
            r.code.as_str(),
            &r.label,
            Overlap::Exclusive,
            engine::typed::DataClass::Protected,
        );
        for dim in &r.dimensions {
            let ref_type = match &dim.kind {
                FieldKind::Ref { catalog } => Some(catalog.as_str()),
                FieldKind::String
                | FieldKind::Text
                | FieldKind::Date
                | FieldKind::Amount
                | FieldKind::Qty
                | FieldKind::Int
                | FieldKind::Bool
                | FieldKind::Enum { .. } => None,
            };
            def = def.dim(dim.code.as_str(), &dim.label, ref_type);
        }
        for res in &r.resources {
            def = def.value(field_meta(res));
        }
        m.register(def);
    }
    if let Some(section) = d.sections.first() {
        let first = d
            .queries
            .first()
            .map(|q| &q.decl)
            .or(d.commands.first().map(|c| &c.decl));
        if let Some(first) = first {
            m.menu(Menu::processor(
                ProcessorMeta::new(
                    &workspace(&module),
                    &d.manifest.label,
                    section.code.as_str(),
                    1000,
                )
                .method(first.name.as_str()),
            ));
        }
    }
    let screen = intern::text(&workspace(&module));
    for r in &d.reports {
        let (schema, labels) = input(&r.decl.params);
        let meta = ReportMeta::of(r.decl.code.as_str(), &r.decl.label)
            .params(r.decl.params.iter().map(field_meta).collect());
        let handler = r.handler.clone();
        let owned = owned.clone();
        let decl = m.extension_report(
            meta,
            Arc::new(
                move |host: &HostRead<'_, '_>, params: &Value| -> Result<ReportResult> {
                    let params = validate(host.ctx().app(), &schema, labels, params.clone())?;
                    let mut bridge = Bridge::of_report(host, owned.clone());
                    let calls: &mut dyn ReadHost = &mut bridge;
                    match handler.run(calls, &params) {
                        Ok(table) => report_result(table, &owned.module),
                        Err(e) => Err(bridge.origins.back(e, &owned.module)),
                    }
                },
            ),
        );
        if let Some(p) = &r.decl.place {
            decl.place(&p.section, p.order);
        }
    }
    for q in &d.queries {
        let (schema, labels) = input(&q.decl.params);
        let handler = q.handler.clone();
        let owned = owned.clone();
        m.extension_method(HostMethod {
            name: q.decl.name.to_string(),
            description: q.decl.label.clone(),
            reads: true,
            access: Access::processor(screen, ProcAction::View),
            input: schema,
            labels,
            run: Arc::new(
                move |w: &mut HostWrite<'_, '_>, params: Value| -> Result<Value> {
                    let mut bridge = Bridge::of_method(w, owned.clone());
                    let calls: &mut dyn ReadHost = &mut bridge;
                    let r: std::result::Result<Value, SdkError> = handler.call(calls, params);
                    r.map_err(|e| bridge.origins.back(e, &owned.module))
                },
            ),
        });
    }
    for c in &d.commands {
        let (schema, labels) = input(&c.decl.params);
        let handler = c.handler.clone();
        let owned = owned.clone();
        m.extension_method(HostMethod {
            name: c.decl.name.to_string(),
            description: c.decl.label.clone(),
            reads: false,
            access: Access::processor(screen, ProcAction::Run),
            input: schema,
            labels,
            run: Arc::new(
                move |w: &mut HostWrite<'_, '_>, params: Value| -> Result<Value> {
                    let mut bridge = Bridge::of_method(w, owned.clone());
                    let calls: &mut dyn Host = &mut bridge;
                    let r: std::result::Result<Value, SdkError> = handler.call(calls, params);
                    // If the host found a write to the books, the call fails whatever the handler
                    // did with the error, and the method's transaction is rolled back.
                    let r = match bridge.breach.take() {
                        Some(breach) => Err(breach),
                        None => r,
                    };
                    r.map_err(|e| bridge.origins.back(e, &owned.module))
                },
            ),
        });
    }
    for page in &d.help {
        m.help_page(page.slug.as_str(), &page.title, &page.markdown);
    }
}
