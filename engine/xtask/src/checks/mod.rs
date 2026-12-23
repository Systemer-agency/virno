//! The checks of `cargo xtask check-deps`. Each is a pure function of the [`Input`] that returns
//! its findings; the ratchet compares them with `allow/<name>.txt`.

pub mod analytics_decomposition;
pub mod area_refs;
pub mod blank_fills;
pub mod cached_writes;
pub mod connection_state;
pub mod coupling;
pub mod db_opens;
pub mod deps;
pub mod diia_regime;
pub mod doc_readctx_hooks;
pub mod domain_pure;
pub mod edition;
pub mod engine_root;
pub mod even_digit;
pub mod fold_reads;
pub mod fold_savepoints;
pub mod foreign_sql;
pub mod law_literals;
pub mod layers;
pub mod layout;
pub mod leaves;
pub mod ledger_writes;
pub mod module_api;
pub mod module_surface;
pub mod module_tree;
pub mod modules;
pub mod name_order;
pub mod no_replace;
pub mod norm_fallback;
pub mod norm_readers;
pub mod ports;
pub mod raw_sql;
pub mod settings_scope;
pub mod silent_fallbacks;
pub mod sql_format;
pub mod sqlite_dialect;
pub mod staff_days;
pub mod writer_sql;

use crate::ratchet::Findings;
use crate::workspace::Input;

pub struct Check {
    pub name: &'static str,
    /// What the check enforces (the header of its allowlist).
    pub about: &'static str,
    pub run: fn(&Input) -> Result<Findings, String>,
    /// For a list that only shrinks even when rewritten: the environment variable that lets
    /// `--write-allowlists` raise a count or add a key (its value says why and is written after
    /// `# growth:`). `None` means the rewrite takes the tree as it is.
    pub growth_env: Option<&'static str>,
}

pub const CHECKS: &[Check] = &[
    Check {
        name: "deps",
        about: "Cargo dependencies between workspace crates follow the layers: no \
                mod-* -> mod-* in [dependencies] or [dev-dependencies]; kernel, \
                store, engine below the modules, print and regforms; the contract `channel` on \
                no workspace crate, a channel `channel-*` only on `channel`, neither on rusqlite \
                or libsqlite3-sys. Key: `<from> -> <to> <kind>`. The \
                test features: an entry turns `test-stubs` on only in [dev-dependencies] \
                (key `<from> -> <to> <kind> feature test-stubs`), and no crate of the normal graph \
                of an edition has it (key `<edition> normal graph: <crate>/test-stubs`). The engine \
                knows no module: server and golden-tests name a mod-* or an edition-* \
                only in [dev-dependencies]; an edition-* (the table of the modules and the binary \
                ledgerd) may depend on anything.",
        run: deps::run,
        growth_env: None,
    },
    Check {
        name: "layers",
        about: "engine/src/platform/** does not reference engine::accounting, directly or through \
                a root alias (layers.txt and the `pub use accounting::…` of lib.rs). Key: file, \
                count of references.",
        run: layers::run,
        growth_env: None,
    },
    Check {
        name: "raw-sql",
        about: "mod-*/src string literals with raw SQL on the core engine tables (FROM/JOIN/INTO/\
                UPDATE <table>), outside #[cfg(test)]. Key: file, count \
                of literals.",
        run: raw_sql::run,
        growth_env: None,
    },
    Check {
        name: "foreign-sql",
        about: "Raw SQL on the tables of another module: string \
                literals outside #[cfg(test)] of mod-*, print, regforms, report-builder, \
                channel*, engine, server that write (INSERT/REPLACE INTO, UPDATE, DELETE FROM) or \
                read (FROM, JOIN, a name in a query of sqlite_master) a table owned by another \
                module — the tables of the core by the CREATE TABLE of engine, the others by the \
                longest prefix (module code, manifest .area/.table_prefix). Kinds write, read; \
                core-write, core-read — in a module or the platform, a core table that raw-sql \
                does not count. Key: `<kind> <file> -> <owner>`, count of table references. The \
                rewrite only lowers; a growth needs FOREIGN_SQL_ALLOW_GROWTH='why'.",
        run: foreign_sql::run,
        growth_env: Some(foreign_sql::GROWTH_ENV),
    },
    Check {
        name: "engine-root",
        about: "engine/src root holds only lib.rs, platform/, accounting/ and pub-use re-export \
                files. Keys: root files and directories that are \
                not; `lib-lines engine/crates/engine/src/lib.rs N` counts the lines of lib.rs that are \
                not pub use / mod declarations / comments.",
        run: engine_root::run,
        growth_env: None,
    },
    Check {
        name: "layout",
        about: "The standard module layout: `lib-lines` lib.rs over 150 \
                lines, `file-lines` any file over 1500 lines, `<Trait> <file> N` impls of \
                DocumentType/ClosingStep/Report/PrintForm/Calculator/Query/Command/Trial*/\
                CatalogType/SetupStep/Invariant/Extension outside documents/, closing/, \
                reports/, documents|reports|print/, calculators/, usecases/, model/, setup/, \
                rules|invariants|registers/, extensions/. The core (engine): only Extension \
                outside extensions/.",
        run: layout::run,
        growth_env: None,
    },
    Check {
        name: "module-tree",
        about: "Every mod-* crate except the application crates mod-demo and mod-migration has \
                the folders of the module guide: `folder <path>` a folder of src/ or of an \
                area (mod-payroll hr, payroll; mod-vat invoices, vat_return, sea, control) that \
                is not model, domain, registers, documents, calculators, closing, reports, \
                regforms, print, queries, rules, ports, extensions, import, usecases, setup; `file \
                <path>` a file \
                there other than lib.rs, sections.rs (src/) or mod.rs (area); `missing <path>` \
                no model/.",
        run: module_tree::run,
        growth_env: None,
    },
    Check {
        name: "domain-pure",
        about: "Files under domain/ of mod-* crates are pure: no ctx / \
                …Ctx, SQL (rusqlite, store::, SQL literals), today() / X::now(), file, network, \
                env, process or console I/O, and no path into the application layer \
                (crate::[area::]usecases|queries|setup|ports|closing|calculators|sections). \
                Key: `<kind> <file>`, count; kinds ctx, sql, today, io, app-layer.",
        run: domain_pure::run,
        growth_env: None,
    },
    Check {
        name: "coupling",
        about: "Places naming another module. Kinds: \
                `code` — a string literal equal to a code another module owns (ownership.json, \
                the namespace of its RPC methods, a `code: \"…\"` it declares, also `@…`); \
                `module` — a literal equal to the code of a module, where it names one (an \
                identifier with `module`, a match over a module, a policy section) and, in the \
                core, the platform, server and the channels, anywhere but as a word of an allowed \
                owner (the engine namespace `closing`, a core section) or a path segment; \
                `crate` — `mod_x::…` or \"mod-x\"; `prefix` — a dotted literal that is no code \
                but starts with a namespace of another module and a dot (\"vat.erpn\", \
                \"statements.\"), but for the namespace of a core concept (`demo`) and a processor \
                code of a core section. A mod-* crate may name its own module and \
                engine, print, regforms; engine, print, regforms, report-builder only their own \
                and engine; server, channel, channel-* the core modules; the table of an edition \
                (a crate edition-*) is not scanned. Key: file, count of places. The rewrite only \
                lowers; a growth needs COUPLING_ALLOW_GROWTH='why'.",
        run: coupling::run,
        growth_env: Some(coupling::GROWTH_ENV),
    },
    Check {
        name: "ports",
        about: "A mod-* crate reads only the points its manifest declares, by the verb of the \
                point's arity: a reading outside \
                #[cfg(test)] — service::<P> / port::<P> / port_arc::<P> / contributions::<P> / \
                provides::<P>, or a helper of the core that reads a point for its caller \
                (stock_card, input_rows, supply_rows, daily_invoice_group, valued_registers, \
                ClosingHooks::{inputs, snapshots, year_checks}, estimate_issues, sale_store, \
                the cash order numbers, regforms::registry::{find, require, version_for, all, \
                area_of}; HELPERS) — \
                needs requires::<P> (One) / uses::<P> (Optional) / gathers::<P> (Many) of the same \
                crate; its own contribute::<P> excuses a reading of a One or Optional point only. \
                The arity comes from the declarations of the points in the core and the platform; \
                two points with one last segment, or a stale helper, fail outright. Key: \
                `<crate> -> <Point>`; `<crate> -> ?` — a lookup without a turbofish, which names \
                no point.",
        run: ports::run,
        growth_env: None,
    },
    Check {
        name: "diia-regime",
        about: "Copies of «is the organization a Дія Сіті resident on a date / how is its profit \
                taxed» outside the one source ctx.tax_regime \
                (engine/src/accounting/tax_profile/): a function of mod-*, \
                engine or the platform, outside #[cfg(test)], that reads the raw status record \
                (diia_city_status(…), diia_city_history(…), \"diia_city_status\") and decides by \
                its fields (.resident in a condition, .profit_regime compared, .status_date \
                compared or filtered), or calls the removed is_diia_city_resident(…). Key: file, \
                count of functions. The rewrite only lowers; a growth needs \
                DIIA_REGIME_ALLOW_GROWTH='why'.",
        run: diia_regime::run,
        growth_env: Some(diia_regime::GROWTH_ENV),
    },
    Check {
        name: "area-refs",
        about: "References between the areas of mod-payroll, «Кадри» src/hr and «Зарплата» \
                src/payroll: a path crate::hr::… in src/payroll/** or \
                crate::payroll::… in src/hr/**, outside #[cfg(test)], each leaf of a use group \
                once, `deep` — into a folder or file of the other area (crate::hr::queries::…), \
                or of a namespace its facade re-exports whole (also through the name a use of \
                the file binds to it). A path through the facade (an item of the area's \
                mod.rs, crate::hr::Employee) is the declared face of the area, not a finding. \
                Key: `deep <from>-><to> <file>`, count. The list is empty and stays so (a ban).",
        run: area_refs::run,
        growth_env: None,
    },
    Check {
        name: "module-api",
        about: "The old registration API in the modules: \
                in the code of every mod-* crate outside #[cfg(test)], `AppBuilder` — every \
                occurrence of the identifier (a `&mut AppBuilder` of a helper, a use) — and \
                `legacy` — every call `.legacy(` of the ModuleBuilder (also by path, \
                `ModuleBuilder::legacy(m)`); the target is 0 and no legacy(). \
                `old-port` — requires_port / optional_port, and `Meta::new` — \
                DocumentTypeMeta::new / ReportMeta::new / CatalogTypeMeta::new (a module writes \
                `::of`). `.core(` and `ModuleBuilder::core`, `CoreBuilder`, `impl Registry for`, \
                `WriteCtx::new`, `WriteCtx::with_actor`, `ReadCtx::new`, `cap_kind!` in a mod-* \
                crate fail outright, with no allowlist. Key: \
                `<AppBuilder|legacy|old-port|Meta::new> <file>`, count. The rewrite only lowers; a \
                growth needs MODULE_API_ALLOW_GROWTH='why'.",
        run: module_api::run,
        growth_env: Some(module_api::GROWTH_ENV),
    },
    Check {
        name: "blank-fills",
        about: "A field filled by code «when it is blank»: in the production code \
                (outside #[cfg(test)]) of mod-* and engine, an `if` whose condition asks \
                <x>.blank_at(<field>) (not negated) and whose block writes the same field \
                (write / set / put / insert naming it by its identifier or its JSON key). A \
                dependent, derived or default value is declared in the metadata: a derived field \
                (FieldMeta::derived and the rule of its layer, engine::meta::derived) or a \
                default_value. Key: file, count. The list is empty and stays so (a ban).",
        run: blank_fills::run,
        growth_env: None,
    },
    Check {
        name: "silent-fallbacks",
        about: "Silent fallbacks in the production code (outside #[cfg(test)]) of mod-*, engine, \
                kernel, regforms, print, report-builder, server, channel, channel-*, rpc-kit, \
                uk-words, mcp-protocol: .unwrap_or(, \
                .unwrap_or_default(, .map_or(, .unwrap_or_else(|| <literal>), .ok() not followed \
                by ? or .ok_or…, a match arm Err(_) => <empty value> without a guard (None, \
                false, a zero, \"\", String::new(), Vec::new(), Default::default(), vec![], (), {}, \
                also in Ok(…), a block or after return); the error of a reader of a stored \
                value dropped (a reader of Fields or of the typed layer — read, read_or_default, \
                read_code, text_at, flag_at… — under let Ok(…) =, matches!(…, Ok(…)), \
                .is_ok_and(, .unwrap_or_else(|_| …) or a match arm Err(_) => …); a raw JSON \
                mark .as_bool() / Value::as_bool. Not counted: a \
                place with `// saturate: <why>` on its line or in the comment lines right above \
                it. Key: file, count. The rewrite only lowers; a growth needs \
                SILENT_FALLBACKS_ALLOW_GROWTH='why'.",
        run: silent_fallbacks::run,
        growth_env: Some(silent_fallbacks::GROWTH_ENV),
    },
    Check {
        name: "law-literals",
        about: "Norms of Ukrainian law written in the code (replaces \
                law-constants): in the production code of \
                engine/src/accounting, mod-* (not the demo data), regforms and print — a date, a \
                number in a constructor of a quantity type or a named constant of a term, a shift \
                of a date by a literal, an age compared with a literal, a list of literals (the \
                forms: ce/engine/xtask/src/checks/law_literals.rs, README). Not counted: 0, 1, 100, a \
                shift by one, the named operations of the calendar in kernel, the redaction date \
                of a basis, the default and the bounds in the declaration of a setting \
                (`Setting::days(..)`) and the default of an option of a policy (the serde default \
                function of a field of `policy.rs`). Key: `<file or pattern> | <fragment> | <kind>`, the count of the \
                fragment (token by token) in the production code of the matching files; every \
                finding overlaps an occurrence of a line. Kinds: `pending <package>` (a norm not \
                yet in data; none by the release of epoch 8) and the exceptions `form`, \
                `algorithm`, `technical` (each with its reason after `#`, added only by the \
                owner); no kind for a habit of the program, it becomes a setting. A new \
                finding: it is a norm, declare it and add its version to a data file. The rewrite \
                only lowers; a growth needs LAW_LITERALS_ALLOW_GROWTH='why' and writes `pending \
                ?` — name the package.",
        run: law_literals::run,
        growth_env: Some(law_literals::GROWTH_ENV),
    },
    Check {
        name: "sql-format",
        about: "SQL text composed of data: in the code outside \
                #[cfg(test)] of engine, mod-*, print, regforms, report-builder, server, store, a \
                template of format!/write! with the shape of SQL (keywords, a JSON function, \
                ?{n}, d{n}/r{n}), one into a buffer of SQL, and push_str/+= into it, whose \
                substitution is not a SCREAMING_CASE constant, a literal, a number, a call of a \
                helper sql::… or a method of SqlParams (engine/src/platform/sql.rs, which is not \
                scanned), a parameter &'static str, or a variable of the function bound only \
                with such values. Key: file, count of templates. The rewrite only lowers; a \
                growth needs SQL_FORMAT_ALLOW_GROWTH='why'.",
        run: sql_format::run,
        growth_env: Some(sql_format::GROWTH_ENV),
    },
    Check {
        name: "sqlite-dialect",
        about: "Constructions of SQLite that PostgreSQL does not have, outside the layer of the \
                dialect: in the production \
                code of engine, mod-*, print, regforms, report-builder, server, channel, \
                channel-* — not the crate store, engine/src/platform/sql.rs or a schema.rs — the \
                kinds ifnull (IFNULL), pragma (PRAGMA, \
                pragma_…(), rusqlite pragma_update/pragma_query*), sqlite_master \
                (sqlite_master, sqlite_schema), insert-or (INSERT OR REPLACE|IGNORE|…), \
                last_insert_rowid (in SQL and the rusqlite call), vacuum-into (VACUUM INTO). Key: \
                `<kind> <file>`, count of places. A new place names the helper of the layer to \
                take. The rewrite only lowers; a growth needs SQLITE_DIALECT_ALLOW_GROWTH='why'.",
        run: sqlite_dialect::run,
        growth_env: Some(sqlite_dialect::GROWTH_ENV),
    },
    Check {
        name: "doc-readctx-hooks",
        about: "The invariants of a document type still on the old signature with &ReadCtx: \
                in an `impl … DocInvariants for T` of a mod-* \
                crate or of engine, outside #[cfg(test)], the method check (it becomes \
                check_reads with &dyn PostingReads, which cannot write); the target is 0, then \
                the old method and this list go. Key: \
                `<file> <T>`, count of the old methods. The rewrite only lowers; a growth needs \
                DOC_READCTX_HOOKS_ALLOW_GROWTH='why'.",
        run: doc_readctx_hooks::run,
        growth_env: Some(doc_readctx_hooks::GROWTH_ENV),
    },
    Check {
        name: "norm-fallback",
        about: "Readings of a norm of the legislation with a fallback value \
                in mod-*, engine, print, regforms, outside #[cfg(test)]: a \
                reading by a string (the engine's own) or by a SCREAMING_CASE key (KEY.on(, \
                KEY.month() followed in its chain by .unwrap_or(, .unwrap_or_else(, \
                .unwrap_or_default(, .map_or( or .map_or_else( (Norm::opt is gone: the \
                compiler refuses it). A norm declares what a date without a version \
                means instead. The list is empty and stays so (a ban). Key: file, count of \
                readings. The rewrite only lowers; a growth needs NORM_FALLBACK_ALLOW_GROWTH='why'.",
        run: norm_fallback::run,
        growth_env: Some(norm_fallback::GROWTH_ENV),
    },
    Check {
        name: "cached-writes",
        about: "The platform never caches a write statement (write_guard.rs): in \
                the production code of engine and server, a call prepare_cached( whose first \
                string literal is INSERT, UPDATE, DELETE or REPLACE, or that names a constant \
                of such a text — a statement allowed for \
                the platform would be handed from the cache of the connection to any caller \
                with the same text. A write is Connection::execute or a prepare dropped inside \
                platform_write; the one exception is the insert of a row of the books \
                (ledger::columns::insert_row). The list is empty and stays so (a ban). Key: file, \
                count of statements.",
        run: cached_writes::run,
        growth_env: None,
    },
    Check {
        name: "ledger-writes",
        about: "The rows of the books (led_core_*) are written only by the writer of the books \
                (engine/src/platform/ledger/, opened by a token LedgerCap): \
                in the production code of every crate, a string literal that writes a table of \
                the books (led_core_gl_entries, led_core_reg_movements, led_core_costing_requests: \
                INSERT INTO, UPDATE, DELETE FROM, REPLACE INTO) outside \
                engine/crates/engine/src/platform/ledger/. The compiler keeps every crate but engine \
                out of the writer; this is the second line inside engine. The list is empty and \
                stays so (a ban). Key: file, count of literals.",
        run: ledger_writes::run,
        growth_env: None,
    },
    Check {
        name: "writer-sql",
        about: "A table is written only by the module of its writer: \
                the writer comes from the declaration table! (writer: a group \
                of store::table::Writer; a table of a module — its owner's crate), each group maps \
                to the files of its writer (engine/xtask/src/checks/writer_sql.rs, GROUPS; a group \
                without files is a finding). In the production code of every scanned crate, a \
                string literal that writes a declared table (INSERT INTO, REPLACE INTO, UPDATE, \
                DELETE FROM) outside those files; the texts of the migrations seed their rows. \
                The list is empty and stays so (a ban). Key: file, count of literals.",
        run: writer_sql::run,
        growth_env: None,
    },
    Check {
        name: "analytics-decomposition",
        about: "A value of analytics finds its place on a side of an entry (a slot of the \
                subconto, the cost object, a pair of the set) only in engine::platform::analytics: \
                outside \
                engine/crates/engine/src/platform/analytics/, a slot placed by its kind \
                (subconto_index followed by an indexed assignment in its statement), a function \
                named subs_by_kind or subconto_for, a string literal of SQL naming \
                led_core_dim_set. The list is empty and stays so (a ban). Key: file, count.",
        run: analytics_decomposition::run,
        growth_env: None,
    },
    Check {
        name: "no-replace",
        about: "No SQL of the product replaces a row: INSERT OR REPLACE and \
                REPLACE INTO delete the row in the way past the meaning of the guard triggers \
                (recursive_triggers=ON); a change is an UPDATE or an upsert ON CONFLICT DO \
                UPDATE. In the production code of every scanned crate, a string literal with OR \
                REPLACE or REPLACE INTO. The list is empty and stays so (a ban). Key: file, \
                count of literals.",
        run: no_replace::run,
        growth_env: None,
    },
    Check {
        name: "db-opens",
        about: "A connection of the program is opened only by the functions of opening of \
                store::profile: every connection has \
                its profile. In the production code of every scanned crate, the path \
                Connection::open… outside engine/crates/store/src/profile.rs. The list is empty and \
                stays so (a ban). Key: file, count.",
        run: db_opens::run,
        growth_env: None,
    },
    Check {
        name: "fold-reads",
        about: "The tables of the folds of the books (the declarations kind: DerivedKind::Fold) \
                are read only through engine's ledger::folds::Folds, which writes the buffer of \
                the connection into them first: a string literal of the \
                production code that reads such a table, or a name tables::NAME of one inside a \
                function (the name put into a format!), in a function that neither takes a Folds \
                nor calls folds( counts. The list is empty and stays so (a ban). Key: file, count.",
        run: fold_reads::run,
        growth_env: None,
    },
    Check {
        name: "fold-savepoints",
        about: "Every savepoint of engine and server goes through the code of the buffer of the \
                folds: a string literal SAVEPOINT / ROLLBACK TO (after leading \
                comments, any whitespace), a call .savepoint( / .transaction( and the \
                associated rusqlite::Savepoint::new / with_name, Transaction::new / \
                new_unchecked of the production code of engine and server in a \
                function that names nothing of the buffer (folds::, Savepoint::, open_scope) \
                counts. The list is empty and stays so (a ban). Key: file, count.",
        run: fold_savepoints::run,
        growth_env: None,
    },
    Check {
        name: "connection-state",
        about: "What changes the state of an SQLite connection lives in store::profile only: \
                in the production code of every scanned \
                crate outside engine/crates/store/src/{profile,perf}.rs, a call of pragma_update, \
                create_scalar_function, create_collation, authorizer, a hook or handler, \
                busy_timeout, set_db_config, … and a string literal that sets a pragma \
                (PRAGMA name=…). The list is empty and stays so (a ban). Key: file, count.",
        run: connection_state::run,
        growth_env: None,
    },
    Check {
        name: "even-digit",
        about: "The rounding to the even digit has one owner, kernel::Rounding::even_digit \
                (Інструкція № 286, додаток, п. 3): the identifier MidpointNearestEven \
                in the production code of every crate but kernel. The list is empty and stays \
                so (a ban). Key: file, count.",
        run: even_digit::run,
        growth_env: None,
    },
    Check {
        name: "name-order",
        about: "A list the accountant reads by names is sorted by the key of the Ukrainian \
                alphabet, engine::catalog::uk_sort_key (Names::sort_key): the codes of «і», «ї», \
                «є», «ґ» come after «я». A call sort_by… / sort_unstable_by… of engine and mod-* \
                that reads a name (name, …_name, title, label) without the key, and \
                names.get(…).to_lowercase(). A list nobody reads by the alphabet says so at its \
                place, // byte order: <why>. Key: file, count.",
        run: name_order::run,
        growth_env: None,
    },
    Check {
        name: "staff-days",
        about: "The days a person is on a list of a month have one owner, \
                mod-payroll/src/hr/queries/staff_days.rs (Інструкція № 286, \
                п. 2.6.1, 3.2, 3.3): the identifier previous_working_day and a definition fn \
                staff_days / fn listed_card / fn non_staff_days in the production code of \
                mod-payroll outside it. The list is empty and stays so (a ban). Key: file, count.",
        run: staff_days::run,
        growth_env: None,
    },
    Check {
        name: "norm-readers",
        about: "A declared typed key of a norm of the legislation (a const of Norm<…>, \
                NormSeries<…>, NormSwitch, NormChoice<…>, NormList<…>, NormFamilyKey<…> in \
                engine or mod-*, or a line of the macro norms! of the core) has a reader: a \
                mention of its name outside its declaration, NAME.def() and #[cfg(test)]. \
                Key: `<file> <NAME>` of a key nothing reads.",
        run: norm_readers::run,
        growth_env: None,
    },
    Check {
        name: "settings-scope",
        about: "A setting of the program is not read where the books are made: a \
                mention of a key (a const of Setting<…> in engine or \
                mod-*) outside its declaration and NAME.def(), or a call .setting_value(, in the \
                production code of a file under a folder or a file named posting, calc, \
                calculators, closing, regforms, or of the crate regforms, fails outright — no \
                allowlist accepts it (a setting that shapes an entry is a norm or the policy).",
        run: settings_scope::run,
        growth_env: None,
    },
    Check {
        name: "edition",
        about: "The program and its release do not know the assistant service, a Cargo \
                workspace of its own in the folder `assistant` of the repository. \
                By text: a line of ce/ that names that \
                folder (with a slash, or as a segment of a path) outside the exceptions of \
                checks/edition.rs (a line each by its fingerprint, with the reason); a symbolic \
                link out of ce/. By substance: a path dependency out of ce/; an \
                include, #[path], #[folder] or a literal of a build script that leaves its crate \
                outside the listed ones; a crate of the service in ce/Cargo.lock. The \
                release of Community: what `make -n` prints for release-ce, release-ce-plan and \
                the make calls of release/build-ce.sh, and that script and the scripts it sources \
                or runs (but the shared release/build.sh), say `assistant` or `ee`. Fails \
                outright — no allowlist accepts it.",
        run: edition::run,
        growth_env: None,
    },
    Check {
        name: "modules",
        about: "The manifests of the modules (ce/modules/<code>/module.toml, cargo xtask modules) \
                match their modules: a file that reads, its code the name of its folder, its \
                crate in backend/ (`mod-<code>` for a ledger module; the tier `extension` and the \
                code in [package.metadata.oblik] for an extension), its type in the crate root, \
                its client files declaring their client modules, its requirements those of the \
                build and its name the name in its code (the table of engine/docs/api/README.md); \
                every `mod-*` crate and every extension has one, no code twice. Every edition \
                crate ([package.metadata.oblik.edition]) lists what `cargo xtask modules sync` \
                writes. Key: `<file>: <problem>`. Fails outright — no allowlist accepts it.",
        run: modules::run,
        growth_env: None,
    },
];

pub fn find(name: &str) -> Option<&'static Check> {
    CHECKS.iter().find(|c| c.name == name)
}

#[cfg(test)]
pub(crate) mod fake {
    //! A fake workspace for the unit tests of the checks.

    use crate::workspace::{Crate, Dep, DepKind, Input, Unit};

    pub fn krate(name: &str) -> Crate {
        Crate {
            name: name.to_string(),
            dir: crate::workspace::crate_dir(name),
            deps: Vec::new(),
            external: Vec::new(),
            tier: crate::workspace::Tier::ByName,
        }
    }

    pub fn with_deps(name: &str, deps: &[(&str, DepKind)]) -> Crate {
        Crate {
            deps: deps
                .iter()
                .map(|(n, k)| Dep {
                    name: n.to_string(),
                    kind: *k,
                })
                .collect(),
            ..krate(name)
        }
    }

    /// An input with the crates and the files (`crate`, path under `src/`, text).
    pub fn input(crates: Vec<Crate>, files: &[(&str, &str, &str)]) -> Input {
        let mut input = Input {
            crates,
            ..Input::default()
        };
        for (krate, path, text) in files {
            input
                .sources
                .entry(krate.to_string())
                .or_default()
                .push(Unit::new(
                    &format!("{}/src/{path}", crate::workspace::crate_dir(krate)),
                    text,
                ));
        }
        input
    }
}
