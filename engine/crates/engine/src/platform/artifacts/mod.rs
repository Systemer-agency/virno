//! Immutable artifacts and conditional reads: what depends only on the build (the model,
//! `rpc.discover`, the `api.*` levels, the `meta.*` lists) is built **once per key** and kept with
//! its bytes, their tag and their compressed forms ([`Baked`]). The menu and chart of a database
//! (`meta.sections`, `meta.accounts`) and the key balances of «Головна» are built once per key of
//! their database.
//!
//! * **An artifact** ([`Artifact`]) is a read method with a level ([`ScopeKind`]): of the build
//!   (`Scope = OfBuild`: it gets only the [`App`], so it **cannot** read a database; a call of it
//!   takes no connection, `server::rpc`), of the build and the caller's rights (`OfCaller`), or of
//!   a database and its date (`OfBase`, with its input classes [`Artifact::CLASSES`] and «сьогодні»
//!   [`Artifact::TODAY`]). Without a database (a call without a session), every artifact returns
//!   its view of the build.
//! * **The key** ([`ArtifactKey`]): the name, the params (without `ifNoneMatch`) and the level
//!   part: nothing (the build: one process is one build), the hash of the caller's rights, or the
//!   database (its file, its generation), the rights, the class mark ([`ClassMarks`]) and the
//!   database date.
//! * **The cache** ([`KeyedCache`]) is one per process for all databases, bounded in bytes
//!   ([`CACHE_BYTES`]), evicting the least recently used first; a key is built once even when many
//!   callers miss it together.
//! * **`ifNoneMatch`** is a param of every artifact, added at registration
//!   ([`ModuleBuilder::artifact`](crate::app::ModuleBuilder)): with it the response is
//!   `{etag, value}`, or `{notModified: true, etag}` when the caller holds the current tag; without
//!   it, the plain value.
//! * **`buildId`** ([`App::build_id`]): SHA-256 of the fingerprints of **every** registered
//!   artifact ([`Artifact::fingerprint`]: by default its view of the build), computed lazily on the
//!   first call that needs it. A new field label, LIVR rule or method text changes it without a
//!   migration. **`metaHash`** ([`App::meta_hash`]) is `buildId` and the caller's rights: the
//!   client keeps the artifacts between sessions under it.

mod baked;
mod cache;
mod marks;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

pub use baked::{Baked, Encoded, Encoder, Encodings, Etag, Served, conditional_prefix};
pub use cache::{KeyedCache, Weighed};
pub use marks::{ChangeClass, ClassMarks, FeedMarks};

use crate::app::App;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::usecase::{
    Access, Audience, ErrorCode, InputCtx, IntoMethod, Query, SpeedClass, Stability, Validate,
};

/// The byte bound of the artifact cache: the artifacts of the build (≈ 12 MB with their compressed
/// forms) and the views of the callers and databases, on a Raspberry Pi too.
pub const CACHE_BYTES: usize = 48 * 1024 * 1024;

/// The param of every artifact for the conditional response, with its label and rule.
pub const IF_NONE_MATCH: (&str, &str) = ("ifNoneMatch", "Відбиток (etag)");

const IF_NONE_MATCH_MAX: usize = 200;

/// The speed of an artifact's reads ([`SpeedClass`]): what its build gets from a database, either
/// the bounded reads of [`crate::usecase::Fast`] (a scan of the books does not compile in it) or
/// the full read of [`crate::usecase::SlowOnLargeData`], and the way back to the engine's read
/// context, which the cache key reads. The classes belong to the engine.
pub trait ArtifactClass: SpeedClass {
    #[doc(hidden)]
    fn back<'c>(reads: &'c Self::Reads<'c>) -> &'c ReadCtx<'c>;
    /// The view of a read context that the speed gives to the build.
    #[doc(hidden)]
    fn reads<'c>(ctx: &'c ReadCtx<'c>) -> &'c Self::Reads<'c>;
    /// The result of the artifact's query.
    #[doc(hidden)]
    fn done<T>(answer: T) -> Self::Out<T>;
}

impl ArtifactClass for crate::usecase::Fast {
    fn back<'c>(reads: &'c Self::Reads<'c>) -> &'c ReadCtx<'c> {
        crate::platform::document::posting::reads::reads_of(reads)
    }
    fn reads<'c>(ctx: &'c ReadCtx<'c>) -> &'c Self::Reads<'c> {
        ctx
    }
    fn done<T>(answer: T) -> T {
        answer
    }
}

impl ArtifactClass for crate::usecase::SlowOnLargeData {
    fn back<'c>(reads: &'c ReadCtx<'c>) -> &'c ReadCtx<'c> {
        reads
    }
    fn reads<'c>(ctx: &'c ReadCtx<'c>) -> &'c ReadCtx<'c> {
        ctx
    }
    fn done<T>(answer: T) -> T {
        answer
    }
}

/// What an artifact is built from: only the application, or the reads of its class on a database
/// (`R` is from [`ArtifactClass`]: the bounded reads by default).
pub enum Src<'a, R: ?Sized + 'a = dyn crate::InteractiveReads + 'a> {
    /// No database: the view of the build.
    Build(&'a App),
    /// A call on a database.
    Base { app: &'a App, reads: &'a R },
}

impl<'a, R: ?Sized + 'a> Clone for Src<'a, R> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'a, R: ?Sized + 'a> Copy for Src<'a, R> {}

impl<'a, R: ?Sized + 'a> Src<'a, R> {
    pub fn app(&self) -> &'a App {
        match self {
            Src::Build(app) | Src::Base { app, .. } => app,
        }
    }

    /// The database read, or `None` for the view of the build.
    pub fn ctx(&self) -> Option<&'a R> {
        match self {
            Src::Build(_) => None,
            Src::Base { reads, .. } => Some(*reads),
        }
    }
}

/// An artifact's level kind as a type: what its [`Artifact::build`] gets for its read class `C`.
pub trait ScopeKind: 'static {
    /// What the build of an artifact at this level gets.
    type Src<'a, C: ArtifactClass>;
    /// The level, without the classes of a database.
    const LEVEL: Level;
    fn src<'a, C: ArtifactClass>(app: &'a App, ctx: Option<&'a ReadCtx<'a>>) -> Self::Src<'a, C>;
}

/// The database view of class `C`, or the view of the build.
fn base_src<'a, C: ArtifactClass>(
    app: &'a App,
    ctx: Option<&'a ReadCtx<'a>>,
) -> Src<'a, C::Reads<'a>> {
    match ctx {
        None => Src::Build(app),
        Some(c) => Src::Base {
            app,
            reads: C::reads(c),
        },
    }
}

/// An artifact's level: what its key holds besides the name and params, which is nothing (the
/// build), the caller's rights, or the database with its input classes ([`Artifact::CLASSES`]) and
/// its date ([`Artifact::TODAY`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Build,
    Access,
    Base,
}

/// The build level: the build gets the [`App`] and nothing from a database.
pub struct OfBuild;

impl ScopeKind for OfBuild {
    type Src<'a, C: ArtifactClass> = &'a App;
    const LEVEL: Level = Level::Build;
    fn src<'a, C: ArtifactClass>(app: &'a App, _ctx: Option<&'a ReadCtx<'a>>) -> &'a App {
        app
    }
}

/// The level of the build and the caller's rights.
pub struct OfCaller;

impl ScopeKind for OfCaller {
    type Src<'a, C: ArtifactClass> = Src<'a, C::Reads<'a>>;
    const LEVEL: Level = Level::Access;
    fn src<'a, C: ArtifactClass>(
        app: &'a App,
        ctx: Option<&'a ReadCtx<'a>>,
    ) -> Src<'a, C::Reads<'a>> {
        base_src::<C>(app, ctx)
    }
}

/// The level of a database and its date.
pub struct OfBase;

impl ScopeKind for OfBase {
    type Src<'a, C: ArtifactClass> = Src<'a, C::Reads<'a>>;
    const LEVEL: Level = Level::Base;
    fn src<'a, C: ArtifactClass>(
        app: &'a App,
        ctx: Option<&'a ReadCtx<'a>>,
    ) -> Src<'a, C::Reads<'a>> {
        base_src::<C>(app, ctx)
    }
}

/// An artifact: a method of reading built once per key (module documentation). Its
/// description is that of a [`Query`]; `ifNoneMatch` is added by the registration.
pub trait Artifact: Send + Sync + 'static {
    const NAME: &'static str;
    const DESCRIPTION: &'static str;
    const DETAILS: &'static str = "";
    const ACCESS: Access;
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    const HINTS: &'static [(&'static str, &'static str)] = &[];
    const ERRORS: &'static [ErrorCode] = &[];
    const AUDIENCE: Audience = Audience::Public;
    const STABILITY: Stability = Stability::Stable;
    const SINCE: &'static str = crate::usecase::API_BASELINE;
    /// The input classes of a database artifact (`OfBase`): a change to any of them changes its
    /// key. Required for `OfBase`: a database artifact without classes does not compile
    /// ([`ModuleBuilder::artifact`](crate::app::ModuleBuilder)), because its mark would never move
    /// once the marks tell classes apart.
    const CLASSES: &'static [ChangeClass] = &[];
    /// The artifact reads «сьогодні» (`App::today`, `ctx.today()`), so the date is in its key at
    /// every level. Its view of the build changes with the date, so such an artifact provides its
    /// own [`Artifact::fingerprint`], without the date.
    const TODAY: bool = false;
    type Scope: ScopeKind;
    /// The speed of its reads ([`ArtifactClass`]): [`crate::usecase::Fast`] means it is built by
    /// the bounded reads; [`crate::usecase::SlowOnLargeData`] means a computation over a period
    /// (its build may scan, and the read connection pool counts the call as heavy). There is no
    /// default: every artifact declares it, as every read use case does.
    type Speed: ArtifactClass;
    type Input: Validate;
    type Output: Serialize;

    fn build(
        &self,
        input: Self::Input,
        src: <Self::Scope as ScopeKind>::Src<'_, Self::Speed>,
    ) -> Result<Self::Output>;

    /// The JSON Schema of the value.
    fn result_schema() -> Option<Value> {
        None
    }

    /// What the artifact contributes to `buildId`. `None` (the default) means its view of the build
    /// without params, baked through the cache (the first `buildId` warms the cache). An artifact
    /// that has no value without params (`api.method {name}`) names what its views are made of; one
    /// that reads «сьогодні» ([`Artifact::TODAY`]) gives its view without the date (`buildId` does
    /// not change at midnight).
    fn fingerprint(&self, _app: &App) -> Result<Option<Value>> {
        Ok(None)
    }
}

/// An artifact's input with `ifNoneMatch` taken out: the tag the caller holds and the key of the
/// params.
#[derive(Debug)]
pub struct Conditional<I> {
    pub input: I,
    pub tag: Option<String>,
    /// SHA-256 of the canonical JSON of the params without `ifNoneMatch`.
    key: String,
}

impl<I: Validate> Validate for Conditional<I> {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        let mut data = match data {
            Value::Object(m) => m,
            Value::Null => Map::new(),
            // The artifact's input rejects a non-object with its own message.
            other @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_)) => {
                return Ok(Conditional {
                    input: I::validate(other, ctx)?,
                    tag: None,
                    key: String::new(),
                });
            }
        };
        let tag = match data.remove(IF_NONE_MATCH.0) {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) if s.trim().chars().count() <= IF_NONE_MATCH_MAX => {
                Some(s.trim().to_string()).filter(|s| !s.is_empty())
            }
            Some(_) => {
                return Err(Error::field(
                    IF_NONE_MATCH.0,
                    format!("Має бути рядком до {IF_NONE_MATCH_MAX} символів"),
                ));
            }
        };
        let data = Value::Object(data);
        let key = content_hash(&data);
        Ok(Conditional {
            input: I::validate(data, ctx)?,
            tag,
            key,
        })
    }

    fn schema() -> Value {
        let mut schema = I::schema();
        if let Value::Object(m) = &mut schema {
            m.insert(
                IF_NONE_MATCH.0.into(),
                json!(["trim", "string", {"max_length": IF_NONE_MATCH_MAX}]),
            );
        }
        schema
    }

    fn objects() -> &'static [crate::usecase::ObjectParam] {
        I::objects()
    }
}

/// The schema of an artifact's response: its value or the conditional form. What a
/// `usecase::result_schema_of` schema keeps at its root for the whole document (`components`, the
/// shared definitions that the OpenRPC document generator moves into it, and `$schema`) stays at
/// the root.
fn answer_schema(value: Option<Value>) -> Value {
    // One shared component for all artifacts (to limit the size of the discovery levels).
    let conditional = json!({
        "type": "object",
        "title": "ArtifactAnswer",
        "required": ["etag"],
        "properties": {"etag": {"type": "string"}, "notModified": {"type": "boolean"}, "value": {}},
    });
    let reference = json!({"$ref": format!("#/components/schemas/{ANSWER_SCHEMA}")});
    let mut root = Map::new();
    let mut alternatives = vec![reference];
    if let Some(mut value) = value {
        if let Value::Object(m) = &mut value {
            for key in ["components", "$schema"] {
                if let Some(v) = m.remove(key) {
                    root.insert(key.to_string(), v);
                }
            }
        }
        alternatives.insert(0, value);
    }
    let components = root.entry("components").or_insert_with(|| json!({}));
    if let Value::Object(c) = components {
        let schemas = c.entry("schemas").or_insert_with(|| json!({}));
        if let Value::Object(schemas) = schemas {
            schemas.insert(ANSWER_SCHEMA.to_string(), conditional);
        }
    }
    root.insert("anyOf".into(), Value::Array(alternatives));
    Value::Object(root)
}

/// The name of the shared schema of the conditional response.
const ANSWER_SCHEMA: &str = "ArtifactAnswer";

/// The current state of the artifact cache ([`App::artifact_stats`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ArtifactStats {
    /// The bytes kept (the JSON and the compressed forms).
    pub bytes: usize,
    /// The values kept.
    pub values: usize,
    /// The bound in bytes.
    pub limit: usize,
    /// The artifacts baked since the start: each one built, serialized and compressed once.
    pub bakes: u64,
}

/// The key of a cached artifact.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ArtifactKey {
    name: &'static str,
    params: String,
    scope: ScopeKey,
    /// «Сьогодні» of an artifact that reads it ([`Artifact::TODAY`]).
    today: Option<chrono::NaiveDate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ScopeKey {
    Build,
    Access(String),
    Base { place: String, rest: String },
}

/// The application's artifacts: a slot of the core.
pub struct Artifacts {
    entries: Vec<Arc<dyn Erased>>,
    cache: KeyedCache<ArtifactKey, Baked>,
    build_id: OnceLock<String>,
    encoder: OnceLock<Encoder>,
    marks: FeedMarks,
    /// How many artifacts were baked (built, serialized and compressed) in this process.
    bakes: AtomicU64,
}

impl Default for Artifacts {
    fn default() -> Self {
        Artifacts {
            entries: Vec::new(),
            cache: KeyedCache::new(CACHE_BYTES),
            build_id: OnceLock::new(),
            encoder: OnceLock::new(),
            marks: FeedMarks,
            bakes: AtomicU64::new(0),
        }
    }
}

impl Artifacts {
    fn entry(&self, name: &str) -> Option<&Arc<dyn Erased>> {
        self.entries.iter().find(|e| e.name() == name)
    }
}

/// An artifact without its types: what the registry and the dispatcher call.
trait Erased: Send + Sync {
    fn name(&self) -> &'static str;
    fn level(&self) -> Level;
    fn serve(
        &self,
        reg: &Artifacts,
        app: &App,
        ctx: Option<&ReadCtx<'_>>,
        params: Value,
    ) -> Result<Served>;
    /// The artifact's part of `buildId` (`Artifact::fingerprint`).
    fn fingerprint(&self, reg: &Artifacts, app: &App) -> Result<String>;
}

struct Typed<A>(Arc<A>);

impl<A: Artifact> Erased for Typed<A> {
    fn name(&self) -> &'static str {
        A::NAME
    }

    fn level(&self) -> Level {
        A::Scope::LEVEL
    }

    fn serve(
        &self,
        reg: &Artifacts,
        app: &App,
        ctx: Option<&ReadCtx<'_>>,
        params: Value,
    ) -> Result<Served> {
        let params = crate::platform::api::usecase::object_params(params)?;
        let input = Conditional::<A::Input>::validate(params, &InputCtx::new(app, A::LABELS))?;
        serve(&*self.0, reg, app, ctx, input)
    }

    fn fingerprint(&self, reg: &Artifacts, app: &App) -> Result<String> {
        if let Some(own) = self.0.fingerprint(app)? {
            return Ok(content_hash(&own));
        }
        let input = Conditional::<A::Input>::validate(json!({}), &InputCtx::new(app, A::LABELS))?;
        match serve(&*self.0, reg, app, None, input)? {
            Served::Fresh { baked, .. } => Ok(baked.etag().to_string()),
            Served::NotModified(etag) => Ok(etag.to_string()),
        }
    }
}

/// The only way to an artifact's value: from the cache, or built and cached.
fn serve<A: Artifact>(
    artifact: &A,
    reg: &Artifacts,
    app: &App,
    ctx: Option<&ReadCtx<'_>>,
    input: Conditional<A::Input>,
) -> Result<Served> {
    let Conditional { input, tag, key } = input;
    let build = || -> Result<Baked> {
        let value = artifact.build(input, A::Scope::src::<A::Speed>(app, ctx))?;
        reg.bakes.fetch_add(1, Ordering::Relaxed);
        Baked::bake(&value, reg.encoder.get().copied())
    };
    let baked = match scope_key::<A>(reg, ctx)? {
        Some(scope) => {
            let key = ArtifactKey {
                name: A::NAME,
                params: key,
                scope,
                today: A::TODAY.then(|| ctx.map_or_else(|| app.today(), ReadCtx::today)),
            };
            reg.cache.get_or_try_insert(&key, build)?
        }
        // For a database with no location to key it by (a tool's in-memory database), the artifact
        // is built every time.
        None => Arc::new(build()?),
    };
    Ok(Served::of(baked, tag.as_deref()))
}

/// The level part of the key of `A`, or `None` if the database has no location to key it by.
fn scope_key<A: Artifact>(reg: &Artifacts, ctx: Option<&ReadCtx<'_>>) -> Result<Option<ScopeKey>> {
    let Some(ctx) = ctx else {
        return Ok(Some(ScopeKey::Build));
    };
    Ok(match A::Scope::LEVEL {
        Level::Build => Some(ScopeKey::Build),
        Level::Access => Some(ScopeKey::Access(access_hash(ctx)?)),
        Level::Base => {
            let Some(place) = ctx.base_place() else {
                return Ok(None);
            };
            let generation = ctx.base_generation()?;
            let marks = reg.marks.class_mark(ctx, A::CLASSES)?;
            Some(ScopeKey::Base {
                place,
                rest: format!("{generation}|{}|{marks}", access_hash(ctx)?),
            })
        }
    })
}

/// The rights hash of the caller in `ctx` (`accessHash`). For «Система» it is `system`. For a user
/// it covers the database generation, the version of its permissions, the user (the views name
/// them), the level of an agent token and the permissions view. The generation tells databases
/// apart: the `api.*` levels are cached by this hash alone, and a copy of a database has the same
/// users, versions and rights but its own roles (and its own `metaHash` in the client).
pub fn access_hash(ctx: &ReadCtx<'_>) -> Result<String> {
    let actor = ctx.actor();
    if actor.is_system() {
        return Ok("system".to_string());
    }
    let level = match actor.agent.as_ref() {
        Some(g) => g.access.code(),
        None => "-",
    };
    Ok(access_hash_of(
        &ctx.base_generation()?,
        ctx.access_version()?,
        &actor.user_id,
        level,
        ctx.access().hash(),
    ))
}

/// [`access_hash`] of its parts.
fn access_hash_of(
    generation: &str,
    version: i64,
    user: &kernel::Id,
    level: &str,
    view: impl std::fmt::Display,
) -> String {
    let mut h = Sha256::new();
    h.update(format!("{generation}\n{version}\n{user}\n{level}\n{view}"));
    format!(
        "acc:{}",
        hex::encode(h.finalize().iter().take(8).copied().collect::<Vec<u8>>())
    )
}

/// `metaHash` of build `build` for the rights `access` (`None` without a session).
fn meta_hash_of_build(build: &str, access: Option<&str>) -> String {
    let mut h = Sha256::new();
    // saturate: no session gets its own value, `-`, which no rights hash can be (they are `system`,
    // `acc:…`)
    h.update(format!("{build}\n{}", access.unwrap_or("-")));
    format!(
        "m1:{}",
        hex::encode(h.finalize().iter().take(16).copied().collect::<Vec<u8>>())
    )
}

/// SHA-256 (hex) of the canonical JSON of `v`: the keys of every object are sorted, so the hash
/// does not depend on the order in which a map was filled.
pub fn content_hash(v: &Value) -> String {
    let mut text = String::new();
    canonical(v, &mut text);
    hex::encode(Sha256::digest(text.as_bytes()))
}

fn canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push(':');
                if let Some(item) = m.get(k) {
                    canonical(item, out);
                }
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canonical(item, out);
            }
            out.push(']');
        }
        scalar @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => {
            out.push_str(&scalar.to_string());
        }
    }
}

/// An artifact as a read method: its description and its handler on a database.
struct ArtifactUseCase<A>(Arc<A>);

impl<A: Artifact> Query for ArtifactUseCase<A> {
    const NAME: &'static str = A::NAME;
    const DESCRIPTION: &'static str = A::DESCRIPTION;
    const DETAILS: &'static str = A::DETAILS;
    const ACCESS: Access = A::ACCESS;
    const LABELS: &'static [(&'static str, &'static str)] = A::LABELS;
    const HINTS: &'static [(&'static str, &'static str)] = A::HINTS;
    const ERRORS: &'static [ErrorCode] = A::ERRORS;
    const AUDIENCE: Audience = A::AUDIENCE;
    const STABILITY: Stability = A::STABILITY;
    const SINCE: &'static str = A::SINCE;
    /// The artifact's speed ([`Artifact::Speed`]): its build gets these reads, while its cache key
    /// reads the database through the engine.
    type Speed = A::Speed;
    type Input = Conditional<A::Input>;
    type Output = Value;

    fn execute<'c>(
        &self,
        input: Conditional<A::Input>,
        ctx: &'c <A::Speed as SpeedClass>::Reads<'c>,
    ) -> Result<<A::Speed as SpeedClass>::Out<Value>> {
        let ctx = <A::Speed as ArtifactClass>::back(ctx);
        let app = ctx.app();
        let reg = registry(app)?;
        let answer = serve(&*self.0, reg, app, Some(ctx), input)?.into_value()?;
        Ok(<A::Speed as ArtifactClass>::done(answer))
    }

    fn result_schema() -> Option<Value> {
        Some(answer_schema(A::result_schema()))
    }
}

fn registry(app: &App) -> Result<&Artifacts> {
    app.slot::<Artifacts>()
        .ok_or_else(|| Error::internal("реєстр артефактів не заповнено"))
}

impl crate::app::ModuleBuilder<'_> {
    /// An artifact of the build, the caller or a database (see the module documentation): a read
    /// method whose response is cached by its key; its params get `ifNoneMatch`.
    // surface: the verb artifact, a read method whose response is built once per key (build,
    // caller, database) and cached with its etag and compressed forms; adds ifNoneMatch and serves
    // the cached bytes (`platform::artifacts`)
    pub fn artifact<A: Artifact>(&mut self, artifact: A) -> &mut Self {
        const {
            assert!(
                !(matches!(A::Scope::LEVEL, Level::Base) && A::CLASSES.is_empty()),
                "an artifact of a base declares the classes of its input (Artifact::CLASSES)"
            );
        }
        let artifact = Arc::new(artifact);
        let method = ArtifactUseCase(artifact.clone())
            .into_method()
            .with_info(|info| {
                if !info.labels.iter().any(|(k, _)| k == IF_NONE_MATCH.0) {
                    info.labels
                        .push((IF_NONE_MATCH.0.to_string(), IF_NONE_MATCH.1.to_string()));
                }
            });
        let app = self.app();
        app.slot_mut::<Artifacts>()
            .entries
            .push(Arc::new(Typed(artifact)));
        app.rpc_usecase(method);
        self
    }
}

impl App {
    /// The level of artifact `name`, or `None` if it is not an artifact.
    pub fn artifact_level(&self, name: &str) -> Option<Level> {
        self.slot::<Artifacts>()?.entry(name).map(|e| e.level())
    }

    /// Artifact names, in registration order.
    pub fn artifact_names(&self) -> Vec<&'static str> {
        self.slot::<Artifacts>()
            .map(|r| r.entries.iter().map(|e| e.name()).collect())
            // saturate: the first registered artifact creates the slot, so an application without
            // it has no artifacts and the list is empty
            .unwrap_or_default()
    }

    /// The response of artifact `name` without a database: its view of the build (`params` with
    /// `ifNoneMatch`), which the server returns for a call of a build artifact without taking a
    /// connection. `None` if `name` is not an artifact.
    pub fn serve_artifact(&self, name: &str, params: Value) -> Option<Result<Served>> {
        let reg = self.slot::<Artifacts>()?;
        let entry = reg.entry(name)?;
        Some(entry.serve(reg, self, None, params))
    }

    /// The compression of the baked artifacts for the transport (the server, once at its start;
    /// a second one is ignored).
    pub fn set_artifact_encoder(&self, encoder: Encoder) {
        if let Some(reg) = self.slot::<Artifacts>() {
            let installed = reg.encoder.set(encoder).is_ok();
            tracing::debug!(installed, "стиснення артефактів");
        }
    }

    /// Forgets the cached artifacts of the database of `conn`, after the server has written it
    /// bypassing the change feed (the seeding of the demo data) or replaced its file.
    pub fn forget_base_artifacts(&self, conn: &rusqlite::Connection) {
        let Some(reg) = self.slot::<Artifacts>() else {
            return;
        };
        // Nothing from any database is cached (the seeding of a new database), so the connection is
        // not read.
        if !reg.cache.any(|k| matches!(k.scope, ScopeKey::Base { .. })) {
            return;
        }
        let Some(place) = crate::platform::access::base_place(conn) else {
            return;
        };
        reg.cache
            .retain(|k| !matches!(&k.scope, ScopeKey::Base { place: p, .. } if *p == place));
    }

    /// The current state of the artifact cache (`/health`, the budget tests).
    pub fn artifact_stats(&self) -> ArtifactStats {
        self.slot::<Artifacts>()
            .map(|r| ArtifactStats {
                bytes: r.cache.bytes(),
                values: r.cache.len(),
                limit: r.cache.limit(),
                bakes: r.bakes.load(Ordering::Relaxed),
            })
            // saturate: an application without artifacts caches nothing: zero bytes, zero values
            .unwrap_or_default()
    }

    /// `buildId`: `b1:` followed by SHA-256 (32 hex) of the fingerprints of all artifacts, ordered
    /// by name. Computed once, on the first call that needs it (building an `App` in the core tests
    /// bakes nothing).
    pub fn build_id(&self) -> Result<String> {
        let reg = registry(self)?;
        if let Some(id) = reg.build_id.get() {
            return Ok(id.clone());
        }
        let mut parts: Vec<(&'static str, String)> = Vec::with_capacity(reg.entries.len());
        for e in &reg.entries {
            parts.push((e.name(), e.fingerprint(reg, self)?));
        }
        parts.sort();
        let mut h = Sha256::new();
        for (name, hash) in &parts {
            h.update(format!("{name}\n{hash}\n"));
        }
        let id = format!(
            "b1:{}",
            hex::encode(h.finalize().iter().take(16).copied().collect::<Vec<u8>>())
        );
        // Two first callers compute the same text, so whichever is kept is the right one.
        Ok(reg.build_id.get_or_init(|| id).clone())
    }

    /// `metaHash` for a caller with the rights `access` (`None` without a session): the client
    /// keeps its artifacts between sessions under it.
    pub fn meta_hash(&self, access: Option<&str>) -> Result<String> {
        Ok(meta_hash_of_build(&self.build_id()?, access))
    }

    /// [`App::meta_hash`] once `buildId` is known (the server's warm-up computed it), `None` before
    /// that: a request never waits for the build artifacts to be baked. Until then `/health`,
    /// `changes.since` and a login respond without `metaHash`.
    pub fn meta_hash_ready(&self, access: Option<&str>) -> Option<String> {
        let build = self.slot::<Artifacts>()?.build_id.get()?;
        Some(meta_hash_of_build(build, access))
    }

    /// [`App::meta_hash_ready`] for the caller of `ctx`.
    pub fn meta_hash_of(&self, ctx: &dyn crate::InteractiveReads) -> Result<Option<String>> {
        let ctx = crate::platform::document::posting::reads::reads_of(ctx);
        if self.meta_hash_ready(None).is_none() {
            return Ok(None);
        }
        Ok(self.meta_hash_ready(Some(&access_hash(ctx)?)))
    }

    /// [`App::meta_hash_ready`] for user `user` of the database of `conn` (no agent token): the
    /// response of a login, the same as the user's first `changes.since` gives.
    pub fn meta_hash_for_user(
        &self,
        conn: &rusqlite::Connection,
        user: &kernel::Id,
    ) -> Result<Option<String>> {
        if self.meta_hash_ready(None).is_none() {
            return Ok(None);
        }
        let view = self.user_access_view(conn, user)?;
        let generation = crate::platform::base_meta::generation(conn)?;
        let version = crate::platform::base_meta::access_version(conn)?;
        Ok(self.meta_hash_ready(Some(&access_hash_of(
            &generation,
            version,
            user,
            "-",
            view.hash(),
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_does_not_depend_on_the_order_of_the_keys() {
        let a: Value = serde_json::from_str(r#"{"b":1,"a":[{"y":2,"x":1}]}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"a":[{"x":1,"y":2}],"b":1}"#).unwrap();
        assert_eq!(content_hash(&a), content_hash(&b));
        assert_ne!(content_hash(&a), content_hash(&json!({"b": 2})));
    }
}
