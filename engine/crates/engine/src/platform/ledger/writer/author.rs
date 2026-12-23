//! Authorship of writes: every ledger entry, movement of an accumulation register, record of an
//! information register and document version names the **module and its version** that wrote it, in
//! the column `author`, a link to a row of `sys_core_module_versions`
//! ([`crate::platform::storage::tables::MODULE_VERSIONS`]).
//!
//! * **Who writes the column.** Only the writers of the platform, from what the frame knows about
//!   the write, never from a value a module passes: a module returns rows
//!   ([`crate::document::MovementSet`]) or calls the public writers of a calculator or a step
//!   ([`crate::platform::ledger::derived::DerivedTx`]), and none of them takes an author. The
//!   author of a movement set is the module of its writer ([`WriteCtx::writer_author`]): the
//!   calculator or closing step of the source, otherwise the module of the document type (the
//!   source `primary`). A row that an extension contributed to the posting of another module's
//!   document belongs to the extension ([`crate::platform::extension::runtime::contribute`] marks
//!   it). A direct record of an information register is written by the module of the call (the
//!   derived writer open now, otherwise the module of the RPC method); a record of the core API, by
//!   the core (`engine`). [`Author`] has no public constructor.
//! * **The version.** The version a module declares in its manifest (`Manifest::version`; the
//!   modules of `module-sdk` give the version of their crate), otherwise the version of the build
//!   ([`crate::app::App::release`]: every module of the workspace shares it). The frame of the
//!   opening writes a row for every module of the build ([`crate::platform::modules_seen`]), so the
//!   row exists before anything is written. A row never changes: after a program update a movement
//!   keeps the version of the module that wrote it.
//! * **Why an integer column on every row.** Every movement must name its author, and a big
//!   database has millions of movements. An integer link costs a byte or two per row (SQLite stores
//!   a small integer in one byte plus a byte of the header), the insert binds one more value and no
//!   index is added, because what reads it (the guard below, «хто записав») reads the rows of one
//!   recorder by the recorder index. A column is also the only form that names the author of each
//!   row: the rows of one source of one document may come from two modules (an extension's
//!   movements in a posting). The column is `NOT NULL` with a foreign key, so the database itself
//!   rejects a row without an author or with an author it does not know.
//! * **Not a fact of the books.** `author` is of the class `technical` (`ledger::columns`): no
//!   canonical line, journal or closing fingerprint reads it, so a module update changes no closed
//!   month and seals nothing anew. A repost writes the rows of the document again, by the current
//!   version of the module; a write that keeps a row as it was (`WriteCtx::replace_changed`, a
//!   calculator that leaves an unchanged key) keeps the author that wrote it.
//! * **A module the build lacks** ([`WriteCtx::guard_absent_authors`], the mode «модуль
//!   відсутній»): a row written by a module that the build does not have is never deleted or
//!   replaced. A repost, an unposting or a replay that would drop it is rejected, naming the module
//!   and its version. Any other version difference (an older or a newer version of a module that
//!   the build has) rejects nothing.

use std::collections::HashMap;

use kernel::Id;

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::ledger::info::InfoWriter;
use crate::platform::manifest::ModuleId;

/// The version of the module that wrote a row: the id of its row in `sys_core_module_versions`.
/// Made only by the writers of the platform ([`WriteCtx::author_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Author(i64);

impl Author {
    /// The author of a row built only to compare its canonical line with a stored one (the
    /// line has no `author`): never inserted.
    pub(crate) const COMPARED_ONLY: Author = Author(0);

    /// The id of the `sys_core_module_versions` row.
    pub fn id(self) -> i64 {
        self.0
    }
}

impl rusqlite::ToSql for Author {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        Ok(rusqlite::types::ToSqlOutput::from(self.0))
    }
}

/// The module and its version that wrote a version of a document or a row of the books
/// («хто записав»: `doc.version.list`, `doc.movements.get`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModuleRef {
    /// The module code (`trade`; the core is `engine`).
    pub code: String,
    /// Its Ukrainian name.
    pub label: String,
    /// Its version then.
    pub version: String,
}

impl crate::ctx::ReadCtx<'_> {
    /// The modules and versions that wrote the book rows of `recorder` (its entries, movements and
    /// information register records), ordered by code, then by when the database first saw the
    /// version.
    pub fn recorder_authors(&self, recorder: &Id) -> Result<Vec<ModuleRef>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT v.code, v.version, coalesce(m.label, v.code)
               FROM sys_core_module_versions v
               LEFT JOIN sys_core_modules m ON m.code = v.code
              WHERE v.id IN (SELECT author FROM led_core_gl_entries WHERE recorder_id = ?1
                             UNION SELECT author FROM led_core_reg_movements WHERE recorder_id = ?1
                             UNION SELECT author FROM pri_core_info_records WHERE recorder_id = ?1)
              ORDER BY v.code, v.id",
        )?;
        let rows = stmt.query_map([recorder], |r| {
            Ok(ModuleRef {
                code: r.get(0)?,
                version: r.get(1)?,
                label: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

/// A module version that the database knows and the build lacks; it wrote some of the rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AbsentAuthor {
    id: i64,
    version: String,
    label: String,
}

/// The authors of one transaction: the rows of the modules, read once.
#[derive(Debug, Default)]
pub(crate) struct Authors {
    by_module: HashMap<String, Author>,
    /// The versions of the modules the build lacks, read on the first deletion of rows.
    absent: Option<Vec<AbsentAuthor>>,
}

/// The code of the core as an author: a write outside a module (`""` of [`InfoWriter`]).
fn module_code(module: &str) -> &str {
    if module.is_empty() {
        ModuleId::ENGINE.as_str()
    } else {
        module
    }
}

impl WriteCtx<'_> {
    /// The author of a row written by `module` (`""` is the core): the row of its version in this
    /// build. Every module of the build has one, written at opening.
    pub(crate) fn author_of(&mut self, module: &str) -> Result<Author> {
        let code = module_code(module);
        if let Some(a) = self.authors.by_module.get(code) {
            return Ok(*a);
        }
        let app = self.app();
        let Some(version) = app.module_version(code) else {
            return Err(Error::internal(format!(
                "запис від імені модуля «{code}», якого немає в цій збірці програми"
            )));
        };
        let id: Option<i64> = {
            use rusqlite::OptionalExtension;
            self.conn()
                .prepare_cached(
                    "SELECT id FROM sys_core_module_versions WHERE code = ?1 AND version = ?2",
                )?
                .query_row([code, version], |r| r.get(0))
                .optional()?
        };
        let Some(id) = id else {
            return Err(Error::internal(format!(
                "версію {version} модуля «{code}» не записано в базу під час її відкриття"
            )));
        };
        let author = Author(id);
        self.authors.by_module.insert(code.to_string(), author);
        Ok(author)
    }

    /// The author of the rows that a writer of `source` writes for `recorder`: the module of the
    /// calculator or closing step of the source, otherwise the module of the document type
    /// (`primary`), otherwise the core (a recorder that is not a document of a module).
    pub(crate) fn writer_author(&mut self, recorder: &Id, source: &str) -> Result<Author> {
        let app = self.app();
        let module = if let Some(m) = app.calculator_module(source) {
            m.to_string()
        } else if let Some(m) = app.closing_step_module(source) {
            m.to_string()
        } else {
            let ty = self.recorder_type(recorder)?;
            match ty.as_deref().and_then(|t| app.document_meta(t)) {
                Some(meta) => meta.module.clone(),
                // A recorder that is no document of a type of the build (a recorder of a test): the
                // core writes its rows.
                None => String::new(),
            }
        };
        self.author_of(&module)
    }

    /// The author of a record of an information register by `writer` (the judge of its owner,
    /// [`InfoWriter`]): the module, or the core when it is not known (a seeder, a test).
    pub(crate) fn info_author(&mut self, writer: &InfoWriter) -> Result<Author> {
        match writer {
            InfoWriter::Module(m) | InfoWriter::Document { module: m, .. } => {
                let m = m.clone();
                self.author_of(&m)
            }
            InfoWriter::Unknown => self.author_of(""),
        }
    }

    /// The author of a version of a document of the type `doc_type`: the module of the type.
    pub(crate) fn document_author(&mut self, doc_type: &str) -> Result<Author> {
        let module = match self.app().document_meta(doc_type) {
            Some(meta) => meta.module.clone(),
            // A type no module of the build declares (a test document): the core writes it.
            None => String::new(),
        };
        self.author_of(&module)
    }

    /// The module versions that the database knows and the build lacks. In the common case there
    /// are none, since the build has every module of the database; this is one small read per
    /// transaction.
    fn absent_authors(&mut self) -> Result<Vec<AbsentAuthor>> {
        if let Some(absent) = &self.authors.absent {
            return Ok(absent.clone());
        }
        {
            let app = self.app();
            let mut stmt = self.conn().prepare_cached(
                "SELECT v.id, v.code, v.version, coalesce(m.label, v.code)
                   FROM sys_core_module_versions v
                   LEFT JOIN sys_core_modules m ON m.code = v.code
                  ORDER BY v.id",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            let mut absent = Vec::new();
            for row in rows {
                let (id, code, version, label) = row?;
                if !app.has_module(&code) {
                    absent.push(AbsentAuthor { id, version, label });
                }
            }
            self.authors.absent = Some(absent.clone());
            Ok(absent)
        }
    }

    /// Rejects a deletion of the rows of `recorder` in `table` when one of them was written by a
    /// module the build lacks (the mode «модуль відсутній»): those rows stay as they are, and the
    /// document is not reposted, unposted or replayed. The rows are those the deletion filters: by
    /// `source`, the line `line_no` and, for movements, the register `register` when given; a table
    /// without these (the records of the information registers) is filtered by the recorder alone.
    /// Nothing is read when the database knows no such module.
    pub(crate) fn guard_absent_authors(
        &mut self,
        table: AuthoredTable,
        recorder: &Id,
        source: Option<&str>,
        line_no: Option<i64>,
        register: Option<&str>,
    ) -> Result<()> {
        let absent = self.absent_authors()?;
        if absent.is_empty() {
            return Ok(());
        }
        let ids =
            serde_json::Value::from(absent.iter().map(|a| a.id).collect::<Vec<_>>()).to_string();
        let found: Option<i64> = {
            use rusqlite::OptionalExtension;
            let sql = match table {
                AuthoredTable::Entries => {
                    "SELECT author FROM led_core_gl_entries WHERE recorder_id = ?1
                       AND (?2 IS NULL OR source = ?2) AND (?3 IS NULL OR line_no = ?3)
                       AND ?5 IS NULL
                       AND author IN (SELECT value FROM json_each(?4)) LIMIT 1"
                }
                AuthoredTable::Movements => {
                    "SELECT author FROM led_core_reg_movements WHERE recorder_id = ?1
                       AND (?2 IS NULL OR source = ?2) AND (?3 IS NULL OR line_no = ?3)
                       AND (?5 IS NULL OR register = ?5)
                       AND author IN (SELECT value FROM json_each(?4)) LIMIT 1"
                }
                AuthoredTable::Records => {
                    "SELECT author FROM pri_core_info_records WHERE recorder_id = ?1
                       AND ?2 IS NULL AND ?3 IS NULL AND ?5 IS NULL
                       AND author IN (SELECT value FROM json_each(?4)) LIMIT 1"
                }
            };
            self.conn()
                .prepare_cached(sql)?
                .query_row(
                    rusqlite::params![recorder, source, line_no, ids, register],
                    |r| r.get(0),
                )
                .optional()?
        };
        let Some(found) = found else {
            return Ok(());
        };
        let absent = self.absent_authors()?;
        let Some(a) = absent.iter().find(|a| a.id == found) else {
            return Ok(());
        };
        Err(Error::business(absent_author_text(&a.label, &a.version)))
    }
}

/// The error message of a [`WriteCtx::guard_absent_authors`] rejection.
pub(crate) fn absent_author_text(label: &str, version: &str) -> String {
    format!(
        "Рухи документа записав модуль «{label}» версії {version}, якого немає в цій збірці \
         програми: перепровести документ чи скасувати його проведення не можна. Відкрийте базу \
         збіркою з цим модулем"
    )
}

/// A table whose rows name their author and are deleted by their recorder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthoredTable {
    /// `led_core_gl_entries`.
    Entries,
    /// `led_core_reg_movements`.
    Movements,
    /// `pri_core_info_records`.
    Records,
}

#[cfg(test)]
impl WriteCtx<'_> {
    /// [`WriteCtx::insert_gl_entry`] of a unit test, by the author the writer of `source` would
    /// take.
    pub(in crate::platform::ledger) fn test_insert_gl_entry(
        &mut self,
        recorder: &crate::Recorder,
        source: &crate::MovementSource,
        e: &crate::GlEntry,
        chart: &crate::Chart,
    ) -> Result<Option<i64>> {
        let author = self.writer_author(&recorder.id, source)?;
        self.insert_gl_entry(recorder, source, e, chart, author)
    }

    /// [`WriteCtx::insert_movement`] of a unit test, by the author the writer of `source` would
    /// take.
    pub(in crate::platform::ledger) fn test_insert_movement(
        &mut self,
        recorder: &crate::Recorder,
        source: &crate::MovementSource,
        m: &crate::RegMovement,
    ) -> Result<i64> {
        let author = self.writer_author(&recorder.id, source)?;
        self.insert_movement(recorder, source, m, author)
    }
}

#[cfg(test)]
mod tests {
    use kernel::{Amount, Moment};

    use crate::platform::app::Module;
    use crate::platform::ledger::registers::{Recorder, RegMovement};
    use crate::registers::{RegisterDef, ResourceKind};
    use crate::testing::TestApp;

    /// A test module with its own accumulation register.
    struct Extension;
    impl Module for Extension {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("auth_unit_ext", "auth_unit_ext")
                .applies_to_all("тестова реєстрація")
                .version("0.7.0")
                .of_tests()
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            for code in ["auth_unit", "auth_unit_b"] {
                m.register(
                    RegisterDef::balance(code, "Регістр розширення")
                        .dim("note", "Примітка", None)
                        .resource("amount", "Сума", ResourceKind::Amount),
                );
            }
        }
    }

    /// A movement that an extension contributed (`RegMovement::by`) is written as its module's by
    /// whichever writer passes it on with its own author (the posting, a replacement of the changed
    /// rows, or the rewrite of the settlements of a document in `settlements::split`): the single
    /// insert of a movement applies the rule, not each caller.
    #[test]
    fn a_contributed_movement_keeps_its_module_whatever_writer_passes_it_on() {
        let mut t = TestApp::builder().module(Extension).build();
        let org = t.org("ТОВ «Автори»");
        // A document from the database as the recorder (the books refer to it).
        let doc = t.manual(org, "2026-03-03", &[("361", "703", "100")]);
        let rec = Recorder {
            id: doc,
            org,
            moment: Moment::new(crate::testing::date("2026-03-03"), 1),
        };
        let (core, ext) = t.write(|ctx| {
            let core = ctx.author_of("")?;
            let ext = ctx.author_of("auth_unit_ext")?;
            for (line, by) in [(1, Some("auth_unit_ext")), (2, None)] {
                let mut m = RegMovement::receipt("auth_unit")
                    .dim("note", "рух")
                    .amount("amount", Amount::from_int(5));
                m.line_no = line;
                m.by = by.map(str::to_string);
                // The writer passes its own author (here the core), as `split` passes the module of
                // the document type.
                ctx.insert_movement(&rec, &"auth_unit_test".into(), &m, core)?;
            }
            Ok((core, ext))
        });
        assert_ne!(core, ext);
        let authors: Vec<(i64, i64)> = t
            .conn
            .prepare(
                "SELECT line_no, author FROM led_core_reg_movements WHERE recorder_id = ?1
                    AND source = 'auth_unit_test' ORDER BY line_no",
            )
            .unwrap()
            .query_map([rec.id], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(authors, vec![(1, ext.id()), (2, core.id())]);
    }

    /// The guard of the mode «модуль відсутній» checks the rows the deletion takes. A line of one
    /// register is deleted when only the same line of another register was written by a module the
    /// build lacks (a line of a table keeps its number across the registers), and stays when that
    /// module wrote it.
    #[test]
    fn the_guard_of_an_absent_module_judges_the_register_of_the_line() {
        let mut t = TestApp::builder().module(Extension).build();
        let org = t.org("ТОВ «Автори»");
        let doc = t.manual(org, "2026-03-03", &[("361", "703", "100")]);
        let rec = Recorder {
            id: doc,
            org,
            moment: Moment::new(crate::testing::date("2026-03-03"), 1),
        };
        // A module version that this build does not have, as a database opened by a fuller build
        // keeps it.
        crate::testing::unguarded(|| {
            t.conn.execute(
                "INSERT INTO sys_core_module_versions(code, version, tier)
                 VALUES ('auth_gone', '9.9.9', 'LEDGER')",
                [],
            )
        })
        .unwrap();
        let gone: i64 = t
            .conn
            .query_row(
                "SELECT id FROM sys_core_module_versions WHERE code = 'auth_gone'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        t.write(|ctx| {
            let core = ctx.author_of("")?;
            for (register, author) in [("auth_unit", super::Author(gone)), ("auth_unit_b", core)] {
                let mut m = RegMovement::receipt(register)
                    .dim("note", "рух")
                    .amount("amount", Amount::from_int(5));
                m.line_no = 1;
                ctx.insert_movement(&rec, &"auth_unit_test".into(), &m, author)?;
            }
            Ok(())
        });
        let gone_line =
            t.try_write(|ctx| ctx.delete_register_line(&rec.id, "auth_unit_test", 1, "auth_unit"));
        let refusal = gone_line.unwrap_err().to_string();
        assert!(
            refusal.contains("модуль «auth_gone» версії 9.9.9, якого немає в цій збірці"),
            "{refusal}"
        );
        let deleted =
            t.write(|ctx| ctx.delete_register_line(&rec.id, "auth_unit_test", 1, "auth_unit_b"));
        assert_eq!(deleted, 1);
    }

    /// `MovementSet::extend` keeps the authors of the records an extension contributed with
    /// their records (`info_by` names the first records of `info`).
    #[test]
    fn extending_a_set_keeps_the_authors_of_its_records() {
        let record = |register: &str| crate::InfoWrite {
            register: register.into(),
            org: None,
            period: crate::testing::date("2026-03-01"),
            dims: vec![],
            value: serde_json::json!({}),
        };
        let mut set = crate::document::MovementSet::new();
        set.info(record("own_a"));
        set.info(record("own_b"));
        let mut contributed = crate::document::MovementSet::new();
        contributed.info(record("ext"));
        contributed.info(record("own_c"));
        contributed.info_by = vec![Some("ext_module".into())];
        set.extend(contributed);
        assert_eq!(set.info.len(), 4);
        assert_eq!(
            set.info_by,
            vec![None, None, Some("ext_module".to_string())],
            "the third record is the extension's; the rest are the writer's"
        );
    }
}
