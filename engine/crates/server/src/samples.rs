//! Sample PDFs of every print form on the demo data (`ledgerd print-samples`).
//!
//! [`print_samples`] seeds the demo year into a database without data (or uses the demo
//! organization already there) and prints through the same `print.*` RPC methods the clients use:
//!
//! * every form registered for a document type, with a document of that type that the form
//!   [applies](engine::PrintForm::applies) to, a posted one if there is one;
//! * every form registered for a report, with parameters of the demo year;
//! * the generic forms: `generic_document` for every document type of the demo year and
//!   `generic_report` for every report (unless [`SampleOptions::generic`] is off).
//!
//! The PDFs go into one directory as `<module>--<form>[--<target>].pdf` (a multilingual form also
//! as `…--uk_en.pdf` and `…--en.pdf`) with `index.tsv` (the file, the form, its target, what was
//! printed, the page count and whether the form is the default there); `README.md` lists the same
//! in Markdown tables by module.
//!
//! The demo scenario has no documents of a few types (a customs declaration, a currency sale, an
//! asset liquidation, the salary for the first half of a month, a timesheet, and the documents of
//! production, retail, the newer payroll orders, write-downs, doubtful debts and loan schedules).
//! For their forms, sample December documents are created on top of the demo data and printed
//! inside a savepoint that is rolled back, so the database is not changed. A module's documents
//! come from its sample builder ([`print::samples`], registered by the module; the server names no
//! module here). A report whose required parameter has no catalog item in the demo (a shop for the
//! goods report) is printed in the same savepoint, after the samples have created one. A form still
//! without data and a form that fails to print are reported, not silently skipped.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use engine::accounts::acc;
use engine::{App, PrintTarget};
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::ServerError;

/// The demo year printed by default.
pub const DEFAULT_YEAR: i32 = 2025;

/// The fixed clock of the samples (like `today` in an accounting scenario): 10:00 Kyiv time on 1
/// March of the year after the demo year, by which the year's annual statements are due. «Today» in
/// the books and the timestamps shown to the user (the month closing run in the closing journal)
/// come from it, so two runs of the same binary produce byte-identical PDFs.
pub fn sample_moment(year: i32) -> Result<chrono::DateTime<chrono::Utc>, ServerError> {
    let date = year
        .checked_add(1)
        .and_then(|next| chrono::NaiveDate::from_ymd_opt(next, 3, 1))
        .ok_or_else(|| engine::Error::business(format!("Рік демо-даних {year} поза календарем")))?;
    // 10:00 in Kyiv is 08:00 UTC in March (winter time, `kernel::business_time`)
    Ok(engine::kernel::business_time::day_start(date) + chrono::TimeDelta::hours(10))
}

/// The application of the samples: the modules of `composition` with the server level and the
/// clock fixed on [`sample_moment`].
pub fn sample_app(
    composition: &crate::Composition,
    db_path: &str,
    year: i32,
) -> Result<App, ServerError> {
    let moment = sample_moment(year)?;
    Ok(composition
        .app_builder()?
        .reference_packs(crate::reference_data::load())
        .db_path(db_path)
        .today(engine::kernel::business_time::date_at(moment))
        .now(moment)
        .build()?)
}

/// Makes this process give the documents and items it creates ids from a sequence of the
/// [`sample_moment`] ([`engine::kernel::Id::use_sequence`]), because the ledger fingerprint on the
/// financial statements («контрольна сума …») hashes them. Only for a run on an in-memory database:
/// on a file the ids would repeat between runs.
pub fn use_sample_ids(year: i32) -> Result<(), ServerError> {
    match u64::try_from(sample_moment(year)?.timestamp_millis()) {
        Ok(millis) if millis > 0 => {
            engine::kernel::Id::use_sequence(millis);
            Ok(())
        }
        _ => Err(engine::Error::business(format!("Рік демо-даних {year} раніший за 1970")).into()),
    }
}

/// What to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SampleOptions {
    /// Year of the demo data (seeded when the database has none) and of the report periods.
    pub year: i32,
    /// Also print the generic forms for every document type and report.
    pub generic: bool,
}

impl Default for SampleOptions {
    fn default() -> Self {
        SampleOptions {
            year: DEFAULT_YEAR,
            generic: true,
        }
    }
}

/// A printed sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    /// Module that registered the form.
    pub module: String,
    pub form: String,
    pub label: String,
    /// `document:<type>` or `report:<code>`.
    pub target: String,
    /// What was printed: the document (`Реалізація товарів і послуг РН-000012 від
    /// 15.03.2026`) or the report (its title and period).
    pub source: String,
    /// The file in the output directory.
    pub file: String,
    /// The file name the server offers to the user.
    pub file_name: String,
    pub pages: usize,
    /// The form is the default for what was printed.
    pub default: bool,
}

/// A form that could not be printed: no data in the demo or an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub form: String,
    pub target: String,
    pub message: String,
}

/// The result of [`print_samples`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SamplesReport {
    pub out_dir: PathBuf,
    /// Whether the demo data was seeded by this run.
    pub seeded: bool,
    pub samples: Vec<Sample>,
    /// Forms of a document type without a document of that type in the demo data.
    pub missing: Vec<Problem>,
    /// Forms that failed to print.
    pub failed: Vec<Problem>,
}

impl SamplesReport {
    /// Whether every specific form was printed and nothing failed.
    pub fn is_complete(&self) -> bool {
        self.missing.is_empty() && self.failed.is_empty()
    }

    /// A short summary in Ukrainian for the console.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "`writeln!` into a `String` does not fail"
    )]
    pub fn summary(&self) -> String {
        let mut s = String::new();
        let pages: usize = self.samples.iter().map(|x| x.pages).sum();
        let _ = writeln!(
            s,
            "Надруковано {} PDF ({} стор.) у {}{}",
            self.samples.len(),
            pages,
            self.out_dir.display(),
            if self.seeded {
                " (демо-дані створено)"
            } else {
                ""
            }
        );
        for p in &self.missing {
            let _ = writeln!(s, "  без зразка: {} ({}) — {}", p.form, p.target, p.message);
        }
        for p in &self.failed {
            let _ = writeln!(s, "  ПОМИЛКА: {} ({}) — {}", p.form, p.target, p.message);
        }
        s
    }
}

/// Seeds the demo year when the database has no demo organization, then prints the samples
/// into `out_dir` (created when missing; files of a previous run are overwritten).
pub fn print_samples(
    app: &mut App,
    conn: &mut Connection,
    out_dir: &Path,
    options: &SampleOptions,
) -> Result<SamplesReport, ServerError> {
    std::fs::create_dir_all(out_dir)?;
    let mut run = Run {
        app,
        conn,
        out_dir,
        report: SamplesReport {
            out_dir: out_dir.to_path_buf(),
            ..Default::default()
        },
        pending: Vec::new(),
        pending_reports: Vec::new(),
        built_samples: Default::default(),
        builders_run: Default::default(),
    };
    let org = match run.demo_org()? {
        Some(org) => org,
        None => {
            let seed = crate::templates::seed_method(run.app)?.to_string();
            let seeded = run.call(&seed, json!({"year": options.year}))?;
            run.report.seeded = true;
            str_of(&seeded["org"])
        }
    };
    let forms: Vec<engine::PrintFormMeta> = run.app.print_form_metas().cloned().collect();
    let types = run.call("meta.documentTypes", json!({}))?;
    let reports = run.call("meta.reports", json!({}))?;
    for meta in &forms {
        for target in &meta.targets {
            match target {
                PrintTarget::Document(ty) => run.document_sample(meta, ty, &org)?,
                PrintTarget::Report(code) => {
                    let Some(rmeta) = find_code(&reports, code) else {
                        continue;
                    };
                    run.report_sample(meta, rmeta, &org, options.year)?;
                }
                PrintTarget::AnyDocument if options.generic => {
                    for ty in list(&types) {
                        run.generic_document_sample(meta, &str_of(&ty["code"]), &org)?;
                    }
                }
                PrintTarget::AnyReport if options.generic => {
                    for rmeta in list(&reports) {
                        run.report_sample(meta, &rmeta, &org, options.year)?;
                    }
                }
                // The generic forms only with `--generic`; no form prints a catalog item yet (a new
                // one needs its sample here).
                PrintTarget::AnyDocument | PrintTarget::AnyReport | PrintTarget::Catalog(_) => {}
            }
        }
    }
    run.supplement(&org, options.year)?;
    run.write_index()?;
    run.write_readme(options.year)?;
    Ok(run.report)
}

struct Run<'a> {
    /// `&mut`: the sample builders write as their module ([`App::write_as_module`], the root's).
    app: &'a mut App,
    conn: &'a mut Connection,
    out_dir: &'a Path,
    report: SamplesReport,
    /// Forms of document types the demo year has no document for (see [`Run::supplement`]).
    pending: Vec<Pending>,
    /// Reports with a required catalog parameter the demo has no item for: printed after the
    /// sample documents (which create such items) in [`Run::supplement`].
    pending_reports: Vec<(engine::PrintFormMeta, Value)>,
    /// Sample documents made by the module builders in the savepoint, by type.
    built_samples: std::collections::BTreeMap<String, String>,
    /// Builders already run in the savepoint (by the first document type they cover), with
    /// their error, if any.
    builders_run: std::collections::BTreeMap<String, Option<String>>,
}

/// A form waiting for a sample document.
struct Pending {
    meta: engine::PrintFormMeta,
    doc_type: String,
    message: String,
}

/// A document to print: id and title.
struct Candidate {
    id: String,
    title: String,
}

impl Run<'_> {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, ServerError> {
        Ok(self.app.call(self.conn, method, params)?.0)
    }

    /// The demo organization, if the database already has it: the organization of the template
    /// `demo.seed` seeds by default ([`crate::templates::DEMO_TRADE`]), found by the name
    /// `demo.template.list` gives. There is none without the demo module.
    fn demo_org(&mut self) -> Result<Option<String>, ServerError> {
        let Some(method) = crate::templates::templates_method(self.app).map(str::to_string) else {
            return Ok(None);
        };
        let templates = self.call(&method, json!({}))?;
        let Some(name) = list(&templates)
            .into_iter()
            .find(|t| t["code"] == crate::templates::DEMO_TRADE)
            .and_then(|t| t["orgName"].as_str().map(str::to_string))
        else {
            return Ok(None);
        };
        let orgs = self.call(
            "catalog.list",
            json!({"type": "organization", "limit": 1000}),
        )?;
        Ok(list(&orgs["items"])
            .into_iter()
            .find(|i| i["name"] == name.as_str())
            .map(|i| str_of(&i["id"])))
    }

    /// Documents of a type: posted ones first, the earliest first (up to 50 of each).
    fn candidates(&mut self, org: &str, ty: &str) -> Result<Vec<Candidate>, ServerError> {
        let mut out: Vec<Candidate> = Vec::new();
        for status in [json!("POSTED"), Value::Null] {
            let list = self.call(
                "doc.list",
                json!({"org": org, "types": [ty], "status": status, "ascending": true, "limit": 50}),
            )?;
            for d in list["items"].as_array().into_iter().flatten() {
                let id = str_of(&d["id"]);
                if out.iter().any(|c| c.id == id) {
                    continue;
                }
                out.push(Candidate {
                    id,
                    title: doc_title(d),
                });
            }
        }
        Ok(out)
    }

    fn document_sample(
        &mut self,
        meta: &engine::PrintFormMeta,
        ty: &str,
        org: &str,
    ) -> Result<(), ServerError> {
        let candidates = self.candidates(org, ty)?;
        for c in &candidates {
            if self.print_document_form(meta, ty, c)? {
                return Ok(());
            }
        }
        let message = if candidates.is_empty() {
            "у демо-даних немає документа цього типу".to_string()
        } else {
            format!(
                "форма не застосовується до жодного з {} документів демо-даних",
                candidates.len()
            )
        };
        self.pending.push(Pending {
            meta: meta.clone(),
            doc_type: ty.to_string(),
            message,
        });
        Ok(())
    }

    /// Prints the form with the document when it applies to it; `false` when it does not.
    fn print_document_form(
        &mut self,
        meta: &engine::PrintFormMeta,
        ty: &str,
        c: &Candidate,
    ) -> Result<bool, ServerError> {
        let forms = self.call("print.form.list", json!({"document": c.id}))?;
        let Some(entry) = find_code(&forms, &meta.code) else {
            return Ok(false);
        };
        let default = entry["default"] == true;
        let file = sample_file(&meta.module, &meta.code, multi(meta).then_some(ty));
        let params = json!({"id": c.id, "form": meta.code});
        let target = format!("document:{ty}");
        self.print(
            meta,
            target.clone(),
            c.title.clone(),
            file.clone(),
            default,
            "print.document",
            params.clone(),
        );
        self.print_languages(meta, &target, &c.title, &file, "print.document", &params);
        Ok(true)
    }

    /// Prints a multilingual form's other languages: the same sample bilingual and in English, as
    /// `<file>--uk_en.pdf` and `<file>--en.pdf`.
    fn print_languages(
        &mut self,
        meta: &engine::PrintFormMeta,
        target: &str,
        source: &str,
        file: &str,
        method: &str,
        params: &Value,
    ) {
        for language in &meta.languages {
            if *language == engine::PrintLanguage::Uk {
                continue;
            }
            let mut params = params.clone();
            params["language"] = json!(language.code());
            let file = format!(
                "{}--{}.pdf",
                file.trim_end_matches(".pdf"),
                language.code().to_lowercase()
            );
            self.print(
                meta,
                target.to_string(),
                source.to_string(),
                file,
                false,
                method,
                params,
            );
        }
    }

    /// Forms with no document in the demo year: creates sample December documents on top of the
    /// demo data (with the period lock lifted), prints them and rolls them back with everything
    /// else in this step, so the database stays as it was.
    fn supplement(&mut self, org: &str, year: i32) -> Result<(), ServerError> {
        let pending = std::mem::take(&mut self.pending);
        if pending.is_empty() && self.pending_reports.is_empty() {
            return Ok(());
        }
        // Never kept: the buffered folds of the samples are discarded with their rollback.
        let folds = engine::platform::ledger::folds::Savepoint::opening(self.conn)?;
        self.conn
            .execute_batch("SAVEPOINT print_samples")
            .map_err(engine::Error::from)?;
        let result = self.supplement_in_savepoint(pending, org, year);
        let rollback = self
            .conn
            .execute_batch("ROLLBACK TO print_samples; RELEASE print_samples");
        drop(folds);
        result?;
        rollback.map_err(engine::Error::from)?;
        Ok(())
    }

    fn supplement_in_savepoint(
        &mut self,
        pending: Vec<Pending>,
        org: &str,
        year: i32,
    ) -> Result<(), ServerError> {
        self.call("period.lock.set", json!({"org": org, "date": null}))?;
        // The module builders first: they may create catalog items (a shop) that the pending
        // reports need as well. A builder on demand runs when its form is printed (below).
        for p in &pending {
            self.run_builder(&p.doc_type, org, year, false)?;
        }
        let mut built: Vec<(String, Result<Option<Candidate>, String>)> = Vec::new();
        for p in pending {
            let pos = match built.iter().position(|(t, _)| *t == p.doc_type) {
                Some(i) => i,
                None => {
                    let doc = match self.module_sample(&p.doc_type, org, year) {
                        Ok(Some(d)) => Ok(Some(Candidate {
                            id: str_of(&d["id"]),
                            title: doc_title(&d),
                        })),
                        Ok(None) => Ok(None),
                        Err(e) => Err(e.to_string()),
                    };
                    built.push((p.doc_type.clone(), doc));
                    built.len() - 1
                }
            };
            let target = format!("document:{}", p.doc_type);
            let problem = |message: String| Problem {
                form: p.meta.code.clone(),
                target: target.clone(),
                message,
            };
            match &built[pos].1 {
                Ok(Some(c)) => {
                    let c = Candidate {
                        id: c.id.clone(),
                        title: format!("{} (зразок поверх демо-даних, не зберігається)", c.title),
                    };
                    if !self.print_document_form(&p.meta, &p.doc_type, &c)?
                        && !self.print_variant(&p.meta, &p.doc_type)?
                    {
                        self.report.missing.push(problem(format!(
                            "{}; форма не застосовується і до зразка",
                            p.message
                        )));
                    }
                }
                Ok(None) => self.report.missing.push(problem(p.message)),
                Err(e) => self.report.failed.push(problem(format!(
                    "не вдалося створити зразок документа: {e}"
                ))),
            }
        }
        for (meta, rmeta) in std::mem::take(&mut self.pending_reports) {
            if !self.report_sample_now(&meta, &rmeta, org, year)? {
                self.report.missing.push(Problem {
                    form: meta.code.clone(),
                    target: format!("report:{}", str_of(&rmeta["code"])),
                    message: "у демо-даних і зразках немає елемента довідника для обов'язкового параметра звіту"
                        .into(),
                });
            }
        }
        Ok(())
    }

    /// A builder may return several sample documents of one type under keys `<type>#<variant>`
    /// (e.g. the waybill of a car and of a truck, printed by different forms); the form is printed
    /// with the first variant it applies to.
    fn print_variant(
        &mut self,
        meta: &engine::PrintFormMeta,
        ty: &str,
    ) -> Result<bool, ServerError> {
        let prefix = format!("{ty}#");
        let ids: Vec<String> = self
            .built_samples
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(_, id)| id.clone())
            .collect();
        for id in ids {
            let d = self.call("doc.get", json!({"id": id}))?;
            let c = Candidate {
                id: str_of(&d["id"]),
                title: format!(
                    "{} (зразок поверх демо-даних, не зберігається)",
                    doc_title(&d)
                ),
            };
            if self.print_document_form(meta, ty, &c)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Runs the module's sample builder that covers `doc_type` once in the savepoint and remembers
    /// the documents it posted by type. A builder on demand (`print::samples::on_demand`) runs only
    /// when `on_demand` is set, that is, when its form is printed.
    fn run_builder(
        &mut self,
        doc_type: &str,
        org: &str,
        year: i32,
        on_demand: bool,
    ) -> Result<(), ServerError> {
        let registered = print::samples::builders(self.app);
        let Some(b) = registered.for_type(doc_type) else {
            return Ok(());
        };
        if b.on_demand && !on_demand {
            return Ok(());
        }
        let Some(key) = b.doc_types.first().cloned() else {
            return Ok(());
        };
        let build = b.build.clone();
        if self.builders_run.contains_key(&key) {
            return Ok(());
        }
        let org_id = engine::kernel::Id::parse(org).map_err(engine::Error::from)?;
        // The builder writes on behalf of the module that contributed it, and the rules of the
        // books apply to sample documents as to any RPC call; a violation drops the builder's
        // documents.
        let module = b.module.clone();
        let result = self
            .app
            .write_as_module(self.conn, &module, |c| build(c, org_id, year));
        let error = match result {
            Ok(docs) => {
                for (ty, id) in docs {
                    self.built_samples.insert(ty, id.to_string());
                }
                None
            }
            Err(e) => Some(e.to_string()),
        };
        self.builders_run.insert(key, error);
        Ok(())
    }

    /// The sample document for a type: made by a module builder (a builder on demand runs now),
    /// otherwise by a [`Run::sample_document`] recipe.
    fn module_sample(
        &mut self,
        ty: &str,
        org: &str,
        year: i32,
    ) -> Result<Option<Value>, ServerError> {
        self.run_builder(ty, org, year, true)?;
        if let Some(id) = self.built_samples.get(ty).cloned() {
            return Ok(Some(self.call("doc.get", json!({"id": id}))?));
        }
        let registered = print::samples::builders(self.app);
        let key = registered
            .for_type(ty)
            .and_then(|b| b.doc_types.first().cloned());
        if let Some(key) = key {
            return match self.builders_run.get(&key).cloned().flatten() {
                Some(error) => Err(ServerError::from(engine::Error::business(error))),
                None => Ok(None),
            };
        }
        self.sample_document(ty, org, year)
    }

    /// A posted sample document, dated December of the demo year, for a core type the demo scenario
    /// lacks (`None` if there is no sample for the type). Module documents come from their builders
    /// ([`print::samples`]).
    fn sample_document(
        &mut self,
        ty: &str,
        org: &str,
        year: i32,
    ) -> Result<Option<Value>, ServerError> {
        let date = |day: u32| format!("{year}-12-{day:02}");
        let save =
            |run: &mut Self, doc: Value| run.call("doc.save", json!({"doc": doc, "post": true}));
        Ok(Some(match ty {
            // The import VAT of the year is a customs declaration, so the demo has no manual
            // operation: one entry of the customs VAT the way it was booked before
            // (trade-vat-demo-01).
            "manual_operation" => {
                let Some((customs, contract)) = self.customs_office()? else {
                    return Ok(None);
                };
                let taxes = self.call("catalog.list", json!({"type": "tax", "limit": 1000}))?;
                let Some(vat) = list(&taxes["items"])
                    .into_iter()
                    .find(|t| t["code"] == "vat")
                    .map(|t| str_of(&t["id"]))
                else {
                    return Ok(None);
                };
                save(
                    self,
                    json!({"type": ty, "org": org, "date": date(12),
                           "comment": "ПДВ при ввезенні товарів за митною декларацією (зразок ручної операції)",
                           "header": {},
                           "tables": {"entries": [{"dr": acc::TAXES.code(), "drSub1": vat,
                                                   "cr": acc::OTHER_DEBTORS.code(),
                                                   "crSub1": customs, "crSub2": contract,
                                                   "amount": "100",
                                                   "content": "ПДВ при ввезенні товарів"}]}}),
                )?
            }
            _ => return Ok(None),
        }))
    }

    /// The customs office among the counterparties and its contract.
    fn customs_office(&mut self) -> Result<Option<(String, String)>, ServerError> {
        let parties = self.call(
            "catalog.list",
            json!({"type": "counterparty", "limit": 1000}),
        )?;
        let Some(customs) = list(&parties["items"])
            .into_iter()
            .find(|p| str_of(&p["name"]).to_lowercase().contains("митниц"))
        else {
            return Ok(None);
        };
        let contracts = self.call("catalog.list", json!({"type": "contract", "limit": 1000}))?;
        Ok(list(&contracts["items"])
            .into_iter()
            .find(|c| c["data"]["counterparty"] == customs["id"])
            .map(|c| (str_of(&customs["id"]), str_of(&c["id"]))))
    }

    fn generic_document_sample(
        &mut self,
        meta: &engine::PrintFormMeta,
        ty: &str,
        org: &str,
    ) -> Result<(), ServerError> {
        let Some(c) = self.candidates(org, ty)?.into_iter().next() else {
            return Ok(()); // a type without documents in the demo year
        };
        let forms = self.call("print.form.list", json!({"document": c.id}))?;
        let default = find_code(&forms, &meta.code).is_some_and(|f| f["default"] == true);
        let file = sample_file(&meta.module, &meta.code, Some(ty));
        let params = json!({"id": c.id, "form": meta.code});
        self.print(
            meta,
            format!("document:{ty}"),
            c.title,
            file,
            default,
            "print.document",
            params,
        );
        Ok(())
    }

    fn report_sample(
        &mut self,
        meta: &engine::PrintFormMeta,
        rmeta: &Value,
        org: &str,
        year: i32,
    ) -> Result<(), ServerError> {
        if !self.report_sample_now(meta, rmeta, org, year)? {
            self.pending_reports.push((meta.clone(), rmeta.clone()));
        }
        Ok(())
    }

    /// Prints a report sample; `false` when a required catalog parameter has no item yet.
    fn report_sample_now(
        &mut self,
        meta: &engine::PrintFormMeta,
        rmeta: &Value,
        org: &str,
        year: i32,
    ) -> Result<bool, ServerError> {
        let code = str_of(&rmeta["code"]);
        let Some(mut params) = self.report_params(rmeta, org, year)? else {
            return Ok(false);
        };
        // What the form does not give (the spec of the report builder): the sample params of the
        // report (`ReportMeta::sample_params`).
        if let Some(Value::Object(sample)) = self
            .app
            .report_meta(&code)
            .and_then(|m| m.sample_params.clone())
        {
            for (k, v) in sample {
                params[k.as_str()] = v;
            }
        }
        let default =
            find_code(&rmeta["printForms"], &meta.code).is_some_and(|f| f["default"] == true);
        let generic = meta.targets.contains(&PrintTarget::AnyReport);
        let file = sample_file(
            &meta.module,
            &meta.code,
            (generic || multi(meta)).then_some(&code),
        );
        // What was printed is named by the file name of the printout (title and period).
        let source = String::new();
        let rpc = json!({"code": code, "params": params, "form": meta.code});
        let target = format!("report:{code}");
        self.print(
            meta,
            target.clone(),
            source.clone(),
            file.clone(),
            default,
            "print.report",
            rpc.clone(),
        );
        self.print_languages(meta, &target, &source, &file, "print.report", &rpc);
        Ok(true)
    }

    /// Report parameters for the demo year: the organization, the year as the period, the last
    /// month and a value for every other required parameter (its default, the first option or a
    /// typical item of the demo data). `None` if a required catalog parameter has no item in the
    /// database.
    fn report_params(
        &mut self,
        meta: &Value,
        org: &str,
        year: i32,
    ) -> Result<Option<Value>, ServerError> {
        let mut p = serde_json::Map::new();
        for f in list(&meta["params"]) {
            let name = str_of(&f["name"]);
            let kind = str_of(&f["kind"]);
            // The parameter's metadata flag (`FieldMeta::required`): a non-boolean value is a
            // metadata error, not an optional parameter.
            let required = engine::fields::value::boolean(
                "required",
                &format!("Обов'язковий параметр «{name}»"),
                Some(&f["required"]),
            )
            .map_err(ServerError::from)?
            // saturate: the API document: a parameter is optional unless it says otherwise
            .unwrap_or(false);
            let value = match (name.as_str(), kind.as_str()) {
                ("org", _) => json!(org),
                ("from", "DATE") => json!(format!("{year}-01-01")),
                ("to", "DATE") | (_, "DATE") => json!(format!("{year}-12-31")),
                ("year", "INT") => json!(year),
                (_, "PERIOD") => json!(format!("{year}-12")),
                _ if !f["default"].is_null() => f["default"].clone(),
                _ if !required => continue,
                (_, "ENUM") => f["enumValues"][0]["value"].clone(),
                (_, "ACCOUNT") => json!("361"),
                (_, "REF") if f["refKind"] == "DOCUMENT" => {
                    let types = match f["refType"].as_str() {
                        Some("document") | None => Value::Null,
                        Some(t) => json!([t]),
                    };
                    let docs = self.call(
                        "doc.list",
                        json!({"org": org, "types": types, "limit": 1, "status": "POSTED"}),
                    )?;
                    docs["items"][0]["id"].clone()
                }
                // A value whose type follows the subconto kind chosen above («Значення» of «Картка
                // аналітики»): an item of that kind's catalog.
                (_, "REF") if f["refTypeOf"].is_string() => {
                    let Some(kind) = p.get(&str_of(&f["refTypeOf"])).map(str_of) else {
                        return Ok(None);
                    };
                    let kinds = self.call("meta.subcontoKinds", json!({}))?;
                    let Some(catalog) = find_code(&kinds, &kind).map(|k| str_of(&k["refType"]))
                    else {
                        return Ok(None);
                    };
                    match self.typical_item(&catalog, org)? {
                        Value::Null => return Ok(None),
                        v @ (Value::Bool(_)
                        | Value::Number(_)
                        | Value::String(_)
                        | Value::Array(_)
                        | Value::Object(_)) => v,
                    }
                }
                (_, "REF") => match self.typical_item(&str_of(&f["refType"]), org)? {
                    Value::Null => return Ok(None),
                    v @ (Value::Bool(_)
                    | Value::Number(_)
                    | Value::String(_)
                    | Value::Array(_)
                    | Value::Object(_)) => v,
                },
                _ => continue,
            };
            p.insert(name, value);
        }
        Ok(Some(Value::Object(p)))
    }

    /// An item of a catalog for a report parameter: the busiest counterparty (the most
    /// documents), otherwise the first item.
    fn typical_item(&mut self, catalog: &str, org: &str) -> Result<Value, ServerError> {
        let items = self.call("catalog.list", json!({"type": catalog, "limit": 1000}))?;
        let items: Vec<Value> = list(&items["items"])
            .into_iter()
            .filter(|i| i["isGroup"] != true)
            .collect();
        if catalog == "counterparty" {
            let mut best: Option<(i64, Value)> = None;
            for i in &items {
                let docs = self.call(
                    "doc.list",
                    json!({"org": org, "counterparty": i["id"], "limit": 1}),
                )?;
                // saturate: a list without a total has none
                let n = docs["total"].as_i64().unwrap_or(0);
                if best.as_ref().is_none_or(|(m, _)| n > *m) {
                    best = Some((n, i["id"].clone()));
                }
            }
            if let Some((_, id)) = best {
                return Ok(id);
            }
        }
        Ok(items
            .first()
            .map(|i| i["id"].clone())
            // saturate: a list without rows has no first id (null)
            .unwrap_or(Value::Null))
    }

    /// Prints with `print.document` / `print.report`, checks and saves the PDF.
    #[expect(
        clippy::too_many_arguments,
        reason = "the separate inputs of one step; grouping them is a separate refactor"
    )]
    fn print(
        &mut self,
        meta: &engine::PrintFormMeta,
        target: String,
        source: String,
        file: String,
        default: bool,
        method: &str,
        params: Value,
    ) {
        let fail = |message: String| Problem {
            form: meta.code.clone(),
            target: target.clone(),
            message,
        };
        let printed = match self.app.call(self.conn, method, params) {
            Ok((v, _)) => v,
            Err(e) => {
                self.report.failed.push(fail(e.to_string()));
                return;
            }
        };
        let pdf = match base64::engine::general_purpose::STANDARD
            // saturate: a print response without the PDF text decodes to nothing (the check below
            // reports it)
            .decode(printed["base64"].as_str().unwrap_or_default())
        {
            Ok(pdf) if pdf.starts_with(b"%PDF") => pdf,
            _ => {
                self.report
                    .failed
                    .push(fail("відповідь не містить PDF".into()));
                return;
            }
        };
        if let Err(e) = std::fs::write(self.out_dir.join(&file), &pdf) {
            self.report
                .failed
                .push(fail(format!("не вдалося записати {file}: {e}")));
            return;
        }
        let Some(pages) = printed["pages"]
            .as_u64()
            // saturate: a count above usize is none
            .and_then(|n| usize::try_from(n).ok())
        else {
            self.report
                .failed
                .push(fail("відповідь не містить кількості сторінок".into()));
            return;
        };
        let file_name = str_of(&printed["fileName"]);
        let source = if source.is_empty() {
            file_name.trim_end_matches(".pdf").to_string()
        } else {
            source
        };
        self.report.samples.push(Sample {
            module: meta.module.clone(),
            form: meta.code.clone(),
            label: meta.label.clone(),
            target,
            source,
            file,
            file_name,
            pages,
            default,
        });
    }

    /// `index.tsv`: one line per sample, then the forms without a sample.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "`writeln!` into a `String` does not fail"
    )]
    fn write_index(&self) -> Result<(), ServerError> {
        let clean = |s: &str| s.replace(['\t', '\n'], " ");
        let mut s =
            String::from("file\tmodule\tform\tlabel\ttarget\tdefault\tpages\tfileName\tsource\n");
        for x in &self.report.samples {
            let _ = writeln!(
                s,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                x.file,
                x.module,
                x.form,
                clean(&x.label),
                x.target,
                if x.default { "так" } else { "" },
                x.pages,
                clean(&x.file_name),
                clean(&x.source)
            );
        }
        for (kind, list) in [
            ("без зразка", &self.report.missing),
            ("помилка", &self.report.failed),
        ] {
            for p in list {
                let _ = writeln!(
                    s,
                    "-\t\t{}\t{kind}\t{}\t\t0\t\t{}",
                    p.form,
                    p.target,
                    clean(&p.message)
                );
            }
        }
        std::fs::write(self.out_dir.join("index.tsv"), s)?;
        Ok(())
    }

    /// `README.md`: the samples in Markdown tables with links to the PDFs, first the own forms by
    /// module, then the generic ones.
    #[expect(
        clippy::let_underscore_must_use,
        reason = "`writeln!` into a `String` does not fail"
    )]
    fn write_readme(&self, year: i32) -> Result<(), ServerError> {
        let cell = |s: &str| s.replace('|', "\\|").replace(['\t', '\n'], " ");
        let mut s = String::from("# Зразки друкованих форм\n\n");
        let _ = writeln!(
            s,
            "PDF усіх друкованих форм на демо-даних {year} року: ТОВ «Приклад Трейд», \
             контрагенти й працівники вигадані. Файли створює `ledgerd print-samples`, той самий код, що друкує форми в клієнті. Друк \
             детермінований: ті самі дані дають ті самі байти (змінюється лише час \
             виконання кроків у журналі закриття періодів). Перелік у машинному вигляді — \
             `index.tsv`.\n"
        );
        let _ = writeln!(
            s,
            "Документи, яких немає в демо-сценарії (митна декларація, продаж валюти, \
             ліквідація ОЗ, аванс за першу половину місяця, табель), створено як зразки поверх \
             демо-даних і не збережено в базі.\n"
        );
        let own: Vec<&Sample> = self
            .report
            .samples
            .iter()
            .filter(|x| x.module != "print" || !x.form.starts_with("generic_"))
            .collect();
        let _ = writeln!(
            s,
            "Власних форм: {}, зразків: {}; загальних зразків: {}.\n",
            own.iter()
                .map(|x| x.form.as_str())
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            own.len(),
            self.report.samples.len() - own.len()
        );
        let table = |s: &mut String, rows: &[&Sample]| {
            s.push_str("| Код форми | Назва | Надруковано | Стор. | Файл |\n");
            s.push_str("|---|---|---|---:|---|\n");
            for x in rows {
                let default = if x.default { " (типова)" } else { "" };
                let _ = writeln!(
                    s,
                    "| `{}` | {}{default} | {} | {} | [{}]({}) |",
                    x.form,
                    cell(&x.label),
                    cell(&x.source),
                    x.pages,
                    x.file,
                    x.file
                );
            }
            s.push('\n');
        };
        // The groups the modules contribute (`print::samples::SampleGroups`), in their order, then
        // the other modules under their codes.
        let mut modules: Vec<(String, String)> = print::samples::groups(self.app);
        for x in &own {
            if !modules.iter().any(|(m, _)| *m == x.module) {
                modules.push((x.module.clone(), x.module.clone()));
            }
        }
        s.push_str("## Власні форми\n\n");
        for (module, title) in modules {
            let rows: Vec<&Sample> = own.iter().copied().filter(|x| x.module == module).collect();
            if rows.is_empty() {
                continue;
            }
            let _ = writeln!(s, "### {title} (`{module}`)\n");
            table(&mut s, &rows);
        }
        for (form, title) in [
            (
                "generic_document",
                "Загальна форма документа (`generic_document`)",
            ),
            ("generic_report", "Загальна форма звіту (`generic_report`)"),
        ] {
            let rows: Vec<&Sample> = self
                .report
                .samples
                .iter()
                .filter(|x| x.module == "print" && x.form == form)
                .collect();
            if rows.is_empty() {
                continue;
            }
            let _ = writeln!(s, "## {title}\n");
            table(&mut s, &rows);
        }
        std::fs::write(
            self.out_dir.join("README.md"),
            s.trim_end().to_string() + "\n",
        )?;
        Ok(())
    }
}

/// Whether a form has several separate targets (its samples are then named by target).
fn multi(meta: &engine::PrintFormMeta) -> bool {
    meta.targets.len() > 1
}

/// `trade--sales_waybill.pdf`, `print--generic_report--trial_balance.pdf`.
fn sample_file(module: &str, form: &str, target: Option<&str>) -> String {
    match target {
        Some(t) => format!("{module}--{form}--{t}.pdf"),
        None => format!("{module}--{form}.pdf"),
    }
}

/// «Видаткова накладна РН-000012 від 15.03.2026» of a `doc.list` item.
fn doc_title(d: &Value) -> String {
    let date = str_of(&d["date"]);
    let date = match engine::kernel::parse_date(&date) {
        Ok(d) => engine::kernel::format_date_ua(d),
        Err(_) => date,
    };
    let label = d
        .get("typeLabel")
        .and_then(Value::as_str)
        // saturate: a document without its kind of a sample is named by its type
        .unwrap_or_else(|| d["type"].as_str().unwrap_or_default());
    format!("{label} {} від {date}", str_of(&d["number"]))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn str_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other @ (Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            other.to_string()
        }
    }
}

fn list(v: &Value) -> Vec<Value> {
    // saturate: a value that is not a list has no entries
    v.as_array().cloned().unwrap_or_default()
}

/// The element with the given code in an array of `{code, …}`.
fn find_code<'v>(v: &'v Value, code: &str) -> Option<&'v Value> {
    v.as_array()?.iter().find(|x| x["code"] == code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_clock_is_fixed_on_the_year_after_the_demo_year() {
        let moment = sample_moment(2025).unwrap();
        assert_eq!(moment.to_rfc3339(), "2026-03-01T08:00:00+00:00");
        assert_eq!(
            engine::kernel::business_time::at(moment).to_rfc3339(),
            "2026-03-01T10:00:00+02:00"
        );
        assert_eq!(sample_moment(2025).unwrap(), moment);
        assert!(use_sample_ids(1960).is_err());
    }

    #[test]
    fn sample_files_are_named_by_module_form_and_target() {
        assert_eq!(
            sample_file("trade", "trade.sales_waybill", None),
            "trade--trade.sales_waybill.pdf"
        );
        assert_eq!(
            sample_file("print", "generic_report", Some("trial_balance")),
            "print--generic_report--trial_balance.pdf"
        );
    }

    /// Sample documents come from the modules: a builder for a module's document type is registered
    /// by that module (for a core document, by any module), and a document type has at most one
    /// builder (lookup by type takes the first).
    #[test]
    fn sample_builders_belong_to_the_modules_of_their_documents() {
        let app = crate::build_app_of(&edition_community::EDITION, None).expect("app");
        let mut seen = std::collections::BTreeSet::new();
        let builders = print::samples::builders(&app);
        assert!(!builders.all().is_empty());
        for b in builders.all() {
            for ty in &b.doc_types {
                assert!(seen.insert(ty.clone()), "two sample builders of «{ty}»");
                let meta = app
                    .document_meta(ty)
                    .unwrap_or_else(|| panic!("a sample builder of an unknown type «{ty}»"));
                // A core document is built by the module whose data it needs (payroll builds the
                // month closing for its payroll steps).
                if meta.module() != crate::modules::CORE {
                    assert_eq!(meta.module(), b.module, "the sample builder of «{ty}»");
                }
            }
        }
    }

    #[test]
    fn document_titles_use_the_ukrainian_date() {
        let d = json!({"type": "trade.sales_invoice", "typeLabel": "Реалізація товарів і послуг",
                       "number": "РН-000012", "date": "2025-03-15"});
        assert_eq!(
            doc_title(&d),
            "Реалізація товарів і послуг РН-000012 від 15.03.2025"
        );
    }
}
