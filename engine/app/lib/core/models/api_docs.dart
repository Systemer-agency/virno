/// The responses of progressive discovery (`api.overview`, `api.module`,
/// `api.method`, `api.schema`, `api.search`, `api.guide`): projections of the
/// single OpenRPC document of the server, each small enough to read on its own.
/// The «Опис API» screen is built from them, the same way an LLM agent learns
/// the API.
///
/// The models are strict about what a page cannot be built without (the name of
/// a method, the code of a module, the `ref` of a schema): if one is missing,
/// they throw a [FormatException] that names the field rather than show an
/// empty page.
library;

import '../json.dart';
import '../wire_enum.dart';
import 'server_enums.g.dart';

// What `api.search` found (`kind`) is a generated enum: a kind this client does
// not know yet has no value in it, so the hit keeps its wire name
// ([ApiSearchHit.kindWire]) and is shown without a page to open.
export 'server_enums.g.dart' show SearchItemKind;

/// What a method does to the database (`x-effect`).
enum ApiEffect {
  /// Nothing is stored.
  none,

  /// Interface settings, drafts of a wizard, presence.
  preferences,

  /// Catalogs, drafts, parameters, the accounting policy.
  data,

  /// Entries of the general ledger and movements of the registers.
  ledger,

  /// Submissions, the registry of tax invoices, approvals.
  reporting,

  /// Users, roles, sessions, agent tokens: never for an agent.
  access,

  /// The database or the server as a whole: never for an agent.
  admin,

  /// An action outside the program: an issue, the file manager, a shutdown.
  external;

  /// Whether the method writes anything.
  bool get writes => this != none;
}

/// How a list method paginates (its `x-paging.style`): a vocabulary of the
/// `x-paging` extension, not a list the server sends; on the wire it is the
/// Dart name in UPPER_SNAKE_CASE (`OFFSET`).
enum ApiPagingStyle {
  /// Pages by `limit` and `offset`; the total in the field `total`.
  offset,

  /// A cursor: a parameter of the call, the next one in a field of the
  /// answer.
  cursor,
}

/// What the backend does with a call of a method (`x-kind`).
enum ApiMethodKind {
  /// Only reads, changes nothing; its speed is [ApiSpeed].
  query,

  /// A short change of the data with a receipt (`x-receipt`).
  command,

  /// A long change in the background: `jobId`, its progress.
  job,

  /// The database or the server as a whole.
  admin,
}

/// How fast a query is (`x-speed`, only of an [ApiMethodKind.query]).
enum ApiSpeed {
  /// Fast regardless of the amount of data.
  fast,

  /// Grows with the volume of the data: a report over a period.
  slowOnLargeData,

  /// Fast or slow by the params (`x-speedRule`).
  dependsOnParams,

  /// Usually fast; when it has to compute, the server computes and answers
  /// later.
  fastOrComputes,
}

/// Who a method is for (`x-audience`).
enum ApiAudience { public, client }

/// How settled the contract of a method is (`x-stability`).
enum ApiStability { stable, beta, experimental }

/// What `api.module` answered about (`kind`).
enum ApiModuleKind { module, area, namespace }

/// A UI target (`Target`): a screen described as data, with its `kind`
/// (`DOCUMENT_JOURNAL`, `SETTINGS`, `HELP_PAGE` …) and exactly the fields
/// needed to open it. Kept as the server sent it; the client derives the route
/// from it (`/open`, `ui.target.resolve`) elsewhere, not here.
class ApiTarget {
  const ApiTarget({required this.kind, this.fields = const {}});

  /// Returns `null` if the value is not a target (not an object, or without
  /// `kind`).
  static ApiTarget? fromJson(Object? json) {
    if (json is! JsonMap) return null;
    final kind = json['kind'];
    if (kind is! String || kind.isEmpty) return null;
    return ApiTarget(kind: kind, fields: {...json}..remove('kind'));
  }

  /// The screen kind as the server names it (`REPORT`).
  final String kind;

  /// Every field of the target except `kind`, as the server sent them
  /// (`{code: "trade.sales_gross_profit"}`).
  final JsonMap fields;

  /// The target as JSON again: `kind` first, then [fields].
  JsonMap toJson() => {'kind': kind, ...fields};
}

/// What a `ref` of `api.schema` names, by its prefix.
enum ApiSchemaKind {
  doc('doc'),
  catalog('catalog'),
  report('report'),
  regform('regform'),
  schema('schema'),
  error('error'),

  /// A calculation rule: the schema of its explanation with the rule in
  /// `x-calcRule`.
  calcRule('calcRule');

  const ApiSchemaKind(this.prefix);

  final String prefix;

  /// The kind of [ref] (`doc:trade.sales_invoice` → [doc]); a bare name is a
  /// shared schema.
  static ApiSchemaKind of(String ref) {
    final at = ref.indexOf(':');
    if (at < 0) return schema;
    final prefix = ref.substring(0, at);
    return values.where((k) => k.prefix == prefix).firstOrNull ?? schema;
  }

  /// `<prefix>:<code>`.
  String ref(String code) => '$prefix:$code';
}

List<JsonMap> _maps(JsonReader r, String key) => r.mapList(key);

/// Why the caller may not use something (the `api.*` view for the user or agent
/// who asks): the reason of `available: false` (`''` if the answer gives none).
/// `null` if it is available or the answer describes the build with no caller.
String? unavailableOf(JsonMap json) =>
    json['available'] == false ? JsonReader(json).stringOr('reason', '') : null;

/// The `access` of `api.overview` called with a session or a token: who is
/// asking, with which roles and token, and which menu sections the user cannot
/// see («немає доступу», not «у програмі цього немає»).
class ApiAccess {
  const ApiAccess({
    required this.userName,
    required this.roles,
    required this.accessHash,
    this.token,
    this.hiddenSections = const [],
  });

  factory ApiAccess.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiAccess(
      userName: JsonReader(r.mapOr('user')).stringOr('name', ''),
      roles: [
        for (final role in r.mapList('roles'))
          JsonReader(role).stringOr('label', ''),
      ],
      token: r.optString('token'),
      accessHash: r.stringOr('accessHash', ''),
      hiddenSections: r.stringList('hiddenSections'),
    );
  }

  final String userName;

  /// The labels of the roles.
  final List<String> roles;

  /// The access of the agent token (`READ` | `WRITE`); `null` for a user
  /// session.
  final String? token;

  /// The key of what the caller may do: the answers are kept by
  /// `<apiHash>+<accessHash>`.
  final String accessHash;

  /// The labels of the menu sections the user cannot see.
  final List<String> hiddenSections;
}

// ---- api.overview -----------------------------------------------------------

/// `api.overview`: what the system is, its concepts and conventions, what
/// to do on an error, the modules, the namespaces and the first recipes.
class ApiOverview {
  const ApiOverview({
    required this.apiHash,
    required this.system,
    required this.concepts,
    required this.conventions,
    required this.errors,
    required this.modules,
    required this.namespaces,
    required this.start,
    required this.guides,
    this.methodsTotal,
    this.access,
  });

  factory ApiOverview.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiOverview(
      access: switch (r.optMap('access')) {
        final a? => ApiAccess.fromJson(a),
        null => null,
      },
      methodsTotal: JsonReader(asJsonMap(json['system'], 'system'))
          .optInt('methods'),
      apiHash: r.requireString('apiHash'),
      system: ApiSystem.fromJson(asJsonMap(json['system'], 'system')),
      concepts: [for (final c in _maps(r, 'concepts')) ApiConcept.fromJson(c)],
      conventions: [
        for (final c in _maps(r, 'conventions')) ApiConvention.fromJson(c),
      ],
      errors: [for (final e in _maps(r, 'errors')) ApiErrorHint.fromJson(e)],
      modules: [
        for (final m in _maps(r, 'modules')) ApiModuleSummary.fromJson(m),
      ],
      namespaces: [
        for (final n in _maps(r, 'namespaces')) ApiNamespaceSummary.fromJson(n),
      ],
      start: r.stringList('start'),
      guides: [for (final g in _maps(r, 'guides')) ApiGuideRef.fromJson(g)],
    );
  }

  final String apiHash;
  final ApiSystem system;
  final List<ApiConcept> concepts;
  final List<ApiConvention> conventions;
  final List<ApiErrorHint> errors;
  final List<ApiModuleSummary> modules;

  /// Namespaces other than a module's own code, excluding the server-level ones
  /// (which `api.module {code: "server"}` lists).
  final List<ApiNamespaceSummary> namespaces;
  final List<String> start;
  final List<ApiGuideRef> guides;

  /// The number of methods the answer states (`system.methods`); `null` if it
  /// states none.
  final int? methodsTotal;

  /// Who is asking and what they cannot see; `null` for a description of the
  /// build without a caller.
  final ApiAccess? access;

  /// How many methods the build has according to the answer: the stated number,
  /// otherwise the sum of the methods of its modules. These are the methods for
  /// everyone, without the interface plumbing (`api.module` lists that
  /// separately).
  int get methods =>
      methodsTotal ?? modules.fold(0, (sum, m) => sum + m.methods);
}

class ApiSystem {
  const ApiSystem({
    required this.name,
    required this.summary,
    required this.version,
    required this.openrpc,
    required this.http,
    required this.auth,
  });

  factory ApiSystem.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final transport = JsonReader(r.mapOr('transport'));
    return ApiSystem(
      name: r.requireString('name'),
      summary: r.stringOr('summary', ''),
      version: r.requireString('version'),
      openrpc: r.stringOr('openrpc', ''),
      http: transport.stringOr('http', ''),
      auth: transport.stringOr('auth', ''),
    );
  }

  final String name;
  final String summary;
  final String version;
  final String openrpc;
  final String http;
  final String auth;
}

class ApiConcept {
  const ApiConcept({
    required this.code,
    required this.label,
    required this.text,
  });

  factory ApiConcept.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiConcept(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
      text: r.stringOr('text', ''),
    );
  }

  final String code;
  final String label;
  final String text;
}

class ApiConvention {
  const ApiConvention({required this.code, required this.text});

  factory ApiConvention.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiConvention(
      code: r.requireString('code'),
      text: r.stringOr('text', ''),
    );
  }

  final String code;
  final String text;
}

/// What to do on an error: the code, the key of the case
/// (`api.schema {ref: "error:<key>"}`) and the next step.
class ApiErrorHint {
  const ApiErrorHint({
    required this.code,
    required this.key,
    required this.next,
    this.message = '',
  });

  factory ApiErrorHint.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.optInt('code');
    if (code == null) {
      throw const FormatException('Підказка помилки без коду (code)');
    }
    return ApiErrorHint(
      code: code,
      key: r.requireString('key'),
      next: r.stringOr('next', ''),
    );
  }

  final int code;
  final String key;
  final String next;

  /// The name of the error case (`components.errors.<key>.message`), if the
  /// answer includes it (`api.method`).
  final String message;
}

/// A module in `api.overview.modules`: its name and, apart, what it does.
class ApiModuleSummary {
  const ApiModuleSummary({
    required this.code,
    required this.label,
    required this.summary,
    required this.methods,
  });

  factory ApiModuleSummary.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    return ApiModuleSummary(
      code: code,
      label: r.stringOr('label', code),
      summary: r.stringOr('summary', ''),
      methods: r.intOr('methods', 0),
    );
  }

  final String code;

  /// The module name («ПДВ»), by which users know the module.
  final String label;

  /// What the module does, without its name («Податкові накладні, ЄРПН,
  /// декларація»): it explains [label] and never replaces it.
  final String summary;
  final int methods;
}

class ApiNamespaceSummary {
  const ApiNamespaceSummary({
    required this.code,
    required this.label,
    required this.methods,
    this.module = '',
  });

  factory ApiNamespaceSummary.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final code = r.requireString('code');
    return ApiNamespaceSummary(
      code: code,
      label: r.stringOr('label', code),
      methods: r.intOr('methods', 0),
      module: r.stringOr('module', ''),
    );
  }

  /// The prefix of the names (`doc`); `api.module {code: "ns.<code>"}`
  /// answers about the namespace alone.
  final String code;
  final String label;
  final int methods;

  /// The module that owns most of its methods (`api.overview` only).
  final String module;
}

/// A recipe by name (`api.overview`, `api.module`).
class ApiGuideRef {
  const ApiGuideRef({
    required this.topic,
    required this.label,
    this.readOnly,
    this.unavailable,
  });

  factory ApiGuideRef.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiGuideRef(
      topic: r.requireString('topic'),
      label: r.stringOr('label', ''),
      readOnly: json['readOnly'] is bool ? r.boolOr('readOnly', false) : null,
      unavailable: unavailableOf(json),
    );
  }

  final String topic;
  final String label;

  /// The caller may not run it whole ([unavailableOf]).
  final String? unavailable;

  /// Whether every step only reads; `null` if the server does not say.
  final bool? readOnly;
}

// ---- api.module -------------------------------------------------------------

/// A method summarized in one line (`api.module`, `related` of `api.method` and
/// `api.schema`). Flags beyond the effect come from the Method Object, if the
/// answer includes it (`detail: FULL`).
class ApiMethodBrief {
  const ApiMethodBrief({
    required this.name,
    this.summary = '',
    this.kind,
    this.speed,
    this.effect,
    this.confirm = false,
    this.irreversible = false,
    this.audience,
    this.stability,
    this.module,
    this.unavailable,
  });

  factory ApiMethodBrief.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final kind = parseWire(ApiMethodKind.values, json['kind']);
    return ApiMethodBrief(
      name: r.requireString('name'),
      summary: r.stringOr('summary', ''),
      kind: kind,
      effect: parseWire(ApiEffect.values, json['effect']) ?? _effectOf(kind),
      confirm: r.boolOr('confirm', false),
      irreversible: r.boolOr('irreversible', false),
    );
  }

  /// The effect the kind implies by itself, since the one-line record names the
  /// effect only of a method that writes data: a query changes nothing, and
  /// administration affects the database as a whole.
  static ApiEffect? _effectOf(ApiMethodKind? kind) => switch (kind) {
    ApiMethodKind.query => ApiEffect.none,
    ApiMethodKind.admin => ApiEffect.admin,
    _ => null,
  };

  final String name;
  final String summary;

  /// `null` if the record gives no kind or this client does not know it.
  final ApiMethodKind? kind;

  /// The speed of a query (`x-speed`), given only by the Method Object.
  final ApiSpeed? speed;

  /// `null` for an effect this client does not know.
  final ApiEffect? effect;

  /// An agent asks the user before the call (`x-confirmText`).
  final bool confirm;

  /// The call cannot be undone in the usual way (`x-irreversible`, a reason
  /// code); the user is always asked first.
  final bool irreversible;

  /// `null` if the answer does not say (a one-line description).
  final ApiAudience? audience;
  final ApiStability? stability;

  /// The module that owns the method (`x-module`), when known.
  final String? module;

  /// The caller may not call it, and why (`refusals` of `api.module`).
  final String? unavailable;

  /// The prefix of the name: its namespace (`doc` of `doc.post`).
  String get namespace => name.split('.').first;

  /// This method with the flags from its Method Object [method].
  ApiMethodBrief withMarksOf(JsonMap method) => ApiMethodBrief(
    name: name,
    summary: summary,
    kind: kind ?? parseWire(ApiMethodKind.values, method['x-kind']),
    speed: speed ?? parseWire(ApiSpeed.values, method['x-speed']),
    effect: effect ?? parseWire(ApiEffect.values, method['x-effect']),
    confirm: confirm || method['x-confirmText'] is String,
    irreversible: irreversible || method['x-irreversible'] is String,
    audience: parseWire(ApiAudience.values, method['x-audience']),
    stability: parseWire(ApiStability.values, method['x-stability']),
    module: JsonReader(method).optString('x-module'),
    unavailable: unavailable,
  );
}

/// A command of a document form (`x-commands`): a method that takes the
/// document and returns it filled in.
class ApiCommand {
  const ApiCommand({required this.method, required this.label});

  factory ApiCommand.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiCommand(
      method: r.requireString('method'),
      label: r.stringOr('label', ''),
    );
  }

  final String method;
  final String label;
}

/// A type in a module's model: a document, a catalog, a report, a register or a
/// regulated form.
class ApiModelItem {
  const ApiModelItem({
    required this.code,
    required this.label,
    this.module = '',
    this.area = '',
    this.postable,
    this.commands = const [],
    this.required = const [],
  });

  factory ApiModelItem.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiModelItem(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
      module: r.stringOr('module', ''),
      area: r.stringOr('area', ''),
      postable: json['postable'] is bool ? r.boolOr('postable', false) : null,
      commands: [for (final c in _maps(r, 'commands')) ApiCommand.fromJson(c)],
      required: r.stringList('required'),
    );
  }

  final String code;
  final String label;
  final String module;

  /// The module area the type belongs to (`hr` of `payroll`); empty for the
  /// module itself.
  final String area;

  /// A document type that is posted; `null` for the other kinds.
  final bool? postable;
  final List<ApiCommand> commands;

  /// The params a report cannot be run without (`report.run`); the whole
  /// list with the optional ones is in `api.schema {ref: "report:<code>"}`.
  final List<String> required;
}

/// A module processor (`api.module` model): the screen users run it from and
/// the method that does the work.
class ApiModelProcessor {
  const ApiModelProcessor({
    required this.code,
    required this.label,
    this.section = '',
    this.method = '',
    this.area = '',
  });

  factory ApiModelProcessor.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiModelProcessor(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
      section: r.stringOr('section', ''),
      method: r.stringOr('method', ''),
      area: r.stringOr('area', ''),
    );
  }

  final String code;
  final String label;

  /// The module area the processor belongs to (`hr` of `payroll`); empty for
  /// the module itself.
  final String area;

  /// The menu section the processor is in; empty if none.
  final String section;

  /// The method that runs it.
  final String method;
}

/// A section of the menu a module's objects are in (`api.module` model).
class ApiModelSection {
  const ApiModelSection({required this.code, required this.label});

  factory ApiModelSection.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiModelSection(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
    );
  }

  final String code;
  final String label;
}

/// A choice for a setting with the unit `CHOICE`: the value and its label.
class ApiSettingVariant {
  const ApiSettingVariant({required this.code, required this.label});

  factory ApiSettingVariant.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiSettingVariant(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
    );
  }

  final String code;
  final String label;
}

/// A program setting a module declares (`api.module` model; `settings.list`
/// gives the current values): program behavior with a default, not a norm of
/// the law.
class ApiModelSetting {
  const ApiModelSetting({
    required this.code,
    required this.label,
    this.description = '',
    this.module = '',
    this.group = '',
    this.unit = '',
    this.unitLabel = '',
    this.defaultValue,
    this.min,
    this.max,
    this.choices = const [],
    this.level = '',
  });

  factory ApiModelSetting.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiModelSetting(
      code: r.requireString('code'),
      label: r.stringOr('label', ''),
      description: r.stringOr('description', ''),
      module: r.stringOr('module', ''),
      group: r.stringOr('group', ''),
      unit: r.stringOr('unit', ''),
      unitLabel: r.stringOr('unitLabel', ''),
      defaultValue: r['default'],
      min: r.optInt('min'),
      max: r.optInt('max'),
      choices: [
        for (final c in _maps(r, 'choices')) ApiSettingVariant.fromJson(c),
      ],
      level: r.stringOr('level', ''),
    );
  }

  final String code;
  final String label;

  /// What the setting affects.
  final String description;
  final String module;

  /// The accounting area under which the settings list shows it (`INVENTORY`).
  final String group;

  /// What the value counts (`DAYS`, `FLAG`, `CHOICE` …) and its label.
  final String unit;
  final String unitLabel;

  /// The default value as JSON: a number, a flag, the code of a variant or
  /// a list of numbers.
  final Object? defaultValue;
  final int? min;
  final int? max;

  /// The options of a choice, each a code and a label.
  final List<ApiSettingVariant> choices;

  /// `BASE` or `ORGANIZATION`.
  final String level;
}

/// A module's model, grouped by kind.
class ApiModel {
  const ApiModel({
    this.documentTypes = const [],
    this.catalogTypes = const [],
    this.reports = const [],
    this.registers = const [],
    this.regforms = const [],
    this.processors = const [],
    this.sections = const [],
    this.settings = const [],
  });

  factory ApiModel.fromJson(JsonMap json) {
    final r = JsonReader(json);
    List<ApiModelItem> of(String key) => [
      for (final i in _maps(r, key)) ApiModelItem.fromJson(i),
    ];
    return ApiModel(
      documentTypes: of('documentTypes'),
      catalogTypes: of('catalogTypes'),
      reports: of('reports'),
      registers: of('registers'),
      regforms: of('regforms'),
      processors: [
        for (final p in _maps(r, 'processors')) ApiModelProcessor.fromJson(p),
      ],
      sections: [
        for (final s in _maps(r, 'sections')) ApiModelSection.fromJson(s),
      ],
      settings: [
        for (final s in _maps(r, 'settings')) ApiModelSetting.fromJson(s),
      ],
    );
  }

  final List<ApiModelItem> documentTypes;
  final List<ApiModelItem> catalogTypes;
  final List<ApiModelItem> reports;

  /// Registers have no schema (`api.schema` does not know them), so they are
  /// only listed.
  final List<ApiModelItem> registers;
  final List<ApiModelItem> regforms;
  final List<ApiModelProcessor> processors;
  final List<ApiModelSection> sections;

  /// The program settings the module declares; empty if none.
  final List<ApiModelSetting> settings;

  /// Merges the models of several modules, keeping each kind in the given
  /// order. A regulated form is listed once, although both the module
  /// `regforms` (which lists every form of the build) and its owner module list
  /// it.
  factory ApiModel.merged(Iterable<ApiModel> models) {
    final forms = <String>{};
    return ApiModel(
      documentTypes: [for (final m in models) ...m.documentTypes],
      catalogTypes: [for (final m in models) ...m.catalogTypes],
      reports: [for (final m in models) ...m.reports],
      registers: [for (final m in models) ...m.registers],
      regforms: [
        for (final m in models)
          for (final f in m.regforms)
            if (forms.add(f.code)) f,
      ],
      processors: [for (final m in models) ...m.processors],
      sections: [for (final m in models) ...m.sections],
      settings: [for (final m in models) ...m.settings],
    );
  }

  bool get isEmpty =>
      documentTypes.isEmpty &&
      catalogTypes.isEmpty &&
      reports.isEmpty &&
      registers.isEmpty &&
      regforms.isEmpty &&
      processors.isEmpty &&
      sections.isEmpty &&
      settings.isEmpty;
}

/// `api.module {code, detail}`: a module, an area of a module or a
/// namespace with its methods, model and recipes.
class ApiModule {
  const ApiModule({
    required this.apiHash,
    required this.code,
    required this.kind,
    required this.label,
    required this.summary,
    required this.methods,
    this.clientMethods = const [],
    this.namespaces = const [],
    this.model = const ApiModel(),
    this.guides = const [],
    this.next = '',
    this.fullByNamespace = false,
    this.hasMethodObjects = false,
    this.unavailable,
    this.refused = const [],
  });

  factory ApiModule.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final kind = parseWire(ApiModuleKind.values, json['kind']);
    if (kind == null) {
      throw FormatException('Невідомий вид модуля (kind): ${json['kind']}');
    }
    final openrpc = r.optMap('openrpc');
    final objects = <String, JsonMap>{
      if (openrpc != null)
        for (final m in JsonReader(openrpc).mapList('methods'))
          JsonReader(m).requireString('name'): m,
    };
    return ApiModule(
      apiHash: r.requireString('apiHash'),
      code: r.requireString('code'),
      kind: kind,
      label: r.stringOr('label', ''),
      summary: r.stringOr('summary', ''),
      methods: [
        for (final m in _maps(r, 'methods'))
          switch (ApiMethodBrief.fromJson(m)) {
            final brief => switch (objects[brief.name]) {
              final object? => brief.withMarksOf(object),
              null => brief,
            },
          },
      ],
      clientMethods: r.stringList('clientMethods'),
      namespaces: [
        for (final n in _maps(r, 'namespaces')) ApiNamespaceSummary.fromJson(n),
      ],
      model: ApiModel.fromJson(r.mapOr('model')),
      guides: [for (final g in _maps(r, 'guides')) ApiGuideRef.fromJson(g)],
      next: r.stringOr('next', ''),
      fullByNamespace: r.boolOr('fullByNamespace', false),
      hasMethodObjects: openrpc != null,
      unavailable: unavailableOf(json),
      refused: [
        for (final refusal in r.mapOr('refusals').values)
          if (refusal is Map<String, Object?>)
            for (final name in JsonReader(refusal).stringList('methods'))
              ApiMethodBrief(
                name: name,
                unavailable: JsonReader(refusal).stringOr('reason', ''),
              ),
      ],
    );
  }

  final String apiHash;
  final String code;
  final ApiModuleKind kind;
  final String label;
  final String summary;

  /// The methods for everyone, by name.
  final List<ApiMethodBrief> methods;

  /// The interface plumbing (`x-audience: CLIENT`): named, without
  /// descriptions.
  final List<String> clientMethods;

  /// The namespaces of a module whose methods use several prefixes.
  final List<ApiNamespaceSummary> namespaces;
  final ApiModel model;
  final List<ApiGuideRef> guides;
  final String next;

  /// The full descriptions of the methods did not fit the budget of the
  /// answer: they come namespace by namespace.
  final bool fullByNamespace;

  /// Whether the answer carried the Method Objects (`detail: FULL`), so that
  /// the flags of the methods (stability, audience) are known.
  final bool hasMethodObjects;

  /// The caller does not see the module, and why: the answer has no
  /// methods and no model ([unavailableOf]).
  final String? unavailable;

  /// The methods the caller sees but may not call, each with the reason
  /// (`refusals: {key: {reason, need, methods}}`): named, not described.
  final List<ApiMethodBrief> refused;
}

// ---- api.method -------------------------------------------------------------

/// An error a method declares, with what to do next.
class ApiMethodError {
  const ApiMethodError({
    required this.key,
    required this.code,
    required this.message,
    required this.next,
  });

  /// The key of the case (`VALIDATION`): `api.schema {ref: "error:<key>"}`.
  final String key;
  final int? code;
  final String message;
  final String next;
}

/// Example values keyed by parameter name.
typedef ApiExampleParams = Map<String, Object?>;

/// A call from an accounting scenario: the params and the result, or the error.
class ApiExample {
  const ApiExample({
    required this.name,
    required this.description,
    required this.params,
    this.result,
    this.error,
    this.truncated = false,
  });

  final String name;

  /// Where the example comes from (the case and the step).
  final String description;
  final ApiExampleParams params;

  /// The result of a successful call.
  final Object? result;

  /// `{code, message, data}` of a failed call.
  final JsonMap? error;

  /// Long lists of the values are cut (`x-truncated`).
  final bool truncated;

  bool get isError => error != null;

  /// The error code of a failed call.
  int? get errorCode => switch (error) {
    final e? => JsonReader(e).optInt('code'),
    null => null,
  };
}

/// Examples an `api.method` answer left out to stay within its budget
/// (`examplesOmitted`): the number of successful and failed calls, and the call
/// that returns them (`next`:
/// `api.method {name: "policy.set", exampleFrom: 0}`). A method whose
/// description cannot hold even one example (`policy.set`) answers without any:
/// they are available only through `exampleFrom`.
class ApiExamplesOmitted {
  const ApiExamplesOmitted({
    required this.examples,
    required this.errorExamples,
    required this.next,
  });

  factory ApiExamplesOmitted.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiExamplesOmitted(
      examples: r.optInt('examples') ?? 0,
      errorExamples: r.optInt('errorExamples') ?? 0,
      next: r.stringOr('next', ''),
    );
  }

  final int examples;
  final int errorExamples;

  /// The call that returns the rest, as the server writes it.
  final String next;

  /// How many examples are left out.
  int get total => examples + errorExamples;

  /// The `exampleFrom` of [next]; `null` if the server names no call.
  int? get nextFrom =>
      switch (RegExp(r'exampleFrom:\s*(\d+)').firstMatch(next)) {
        final m? => int.parse(m.group(1)!),
        null => null,
      };
}

/// What comes before and after a method (`x-workflow`).
class ApiWorkflow {
  const ApiWorkflow({
    this.requires = const [],
    this.next = const [],
    this.inverse,
    this.preview,
    this.guides = const [],
  });

  factory ApiWorkflow.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiWorkflow(
      requires: r.stringList('requires'),
      next: r.stringList('next'),
      inverse: r.optString('inverse'),
      preview: r.optString('preview'),
      guides: r.stringList('guides'),
    );
  }

  /// The methods called before this one.
  final List<String> requires;

  /// The methods usually called after it.
  final List<String> next;

  /// The method that undoes it.
  final String? inverse;

  /// The same action without writing anything.
  final String? preview;

  /// The recipes that call the method.
  final List<String> guides;
}

/// `api.method {name}`: the Method Object with the components it refers to, how
/// to handle its errors and the methods of the same entity.
class ApiMethodDoc {
  const ApiMethodDoc({
    required this.apiHash,
    required this.method,
    required this.components,
    required this.name,
    required this.summary,
    required this.params,
    required this.result,
    required this.errors,
    required this.examples,
    required this.related,
    this.description = '',
    this.module = '',
    this.namespace = '',
    this.kind,
    this.speed,
    this.speedRule,
    this.effect,
    this.effectWire = '',
    this.irreversible = false,
    this.confirmText,
    this.audience,
    this.stability,
    this.since = '',
    this.permission,
    this.serverModes = const [],
    this.refusals = const [],
    this.documentCommand = const [],
    this.auditKind,
    this.paging,
    this.workflow = const ApiWorkflow(),
    this.paramsFree = false,
    this.examplesFile,
    this.deferredSchemas = const [],
    this.examplesOmitted,
    this.unavailable,
  });

  factory ApiMethodDoc.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final method = asJsonMap(json['method'], 'method');
    final m = JsonReader(method);
    final components = r.mapOr('components');
    final errorCases = JsonReader(components).mapOr('errors');
    final hints = r.mapOr('errorHints');
    final errors = <ApiMethodError>[];
    for (final e in m.mapList('errors')) {
      final ref = JsonReader(e).requireString(r'$ref');
      const prefix = '#/components/errors/';
      if (!ref.startsWith(prefix)) {
        throw FormatException('Помилка методу без посилання на каталог: $ref');
      }
      final key = ref.substring(prefix.length);
      final item = JsonReader(asJsonMap(errorCases[key] ?? const {}, key));
      final hint = JsonReader(asJsonMap(hints[key] ?? const {}, key));
      errors.add(
        ApiMethodError(
          key: key,
          code: item.optInt('code') ?? hint.optInt('code'),
          message: item.stringOr('message', ''),
          next: hint.stringOr('next', ''),
        ),
      );
    }
    ApiExampleParams paramsOf(JsonMap example) => {
      for (final p in JsonReader(example).mapList('params'))
        JsonReader(p).requireString('name'): p['value'],
    };
    bool cut(JsonMap example) {
      if (example['result'] case final Map<Object?, Object?> result
          when result.containsKey('x-truncated')) {
        return true;
      }
      return JsonReader(example)
          .mapList('params')
          .any((p) => p.containsKey('x-truncated'));
    }

    return ApiMethodDoc(
      apiHash: r.requireString('apiHash'),
      method: method,
      components: components,
      name: m.requireString('name'),
      summary: m.stringOr('summary', ''),
      description: m.stringOr('description', ''),
      module: m.stringOr('x-module', ''),
      namespace: m.stringOr('x-namespace', ''),
      kind: parseWire(ApiMethodKind.values, method['x-kind']),
      speed: parseWire(ApiSpeed.values, method['x-speed']),
      speedRule: m.optString('x-speedRule'),
      effect: parseWire(ApiEffect.values, method['x-effect']),
      effectWire: m.stringOr('x-effect', ''),
      irreversible: method['x-irreversible'] is String,
      confirmText: m.optString('x-confirmText'),
      audience: parseWire(ApiAudience.values, method['x-audience']),
      stability: parseWire(ApiStability.values, method['x-stability']),
      since: m.stringOr('x-since', ''),
      permission: m.optString('x-access'),
      serverModes: m.stringList('x-serverModes'),
      refusals: m.stringList('x-refusals'),
      documentCommand: m.stringList('x-documentCommand'),
      auditKind: switch (m.optMap('x-audit')) {
        final a? => JsonReader(a).optString('kind'),
        null => null,
      },
      paging: m.optMap('x-paging'),
      workflow: switch (m.optMap('x-workflow')) {
        final w? => ApiWorkflow.fromJson(w),
        null => const ApiWorkflow(),
      },
      params: m.mapList('params'),
      paramsFree: m.boolOr('x-paramsFree', false),
      result: asJsonMap(method['result'], 'method.result'),
      errors: errors,
      examples: [
        for (final e in m.mapList('examples'))
          ApiExample(
            name: JsonReader(e).stringOr('name', ''),
            description: JsonReader(e).stringOr('description', ''),
            params: paramsOf(e),
            result: JsonReader(e).mapOr('result')['value'],
            truncated: cut(e),
          ),
        for (final e in m.mapList('x-errorExamples'))
          ApiExample(
            name: JsonReader(e).stringOr('name', ''),
            description: JsonReader(e).stringOr('description', ''),
            params: paramsOf(e),
            error: asJsonMap(e['error'], 'x-errorExamples.error'),
            truncated: cut(e),
          ),
      ],
      examplesFile: m.optString('x-examplesFile'),
      related: [
        for (final b in _maps(r, 'related')) ApiMethodBrief.fromJson(b),
      ],
      deferredSchemas: r.stringList('deferredSchemas'),
      examplesOmitted: switch (r.optMap('examplesOmitted')) {
        final o? => ApiExamplesOmitted.fromJson(o),
        null => null,
      },
      unavailable: unavailableOf(json),
    );
  }

  final String apiHash;

  /// The caller may not call the method: the text of the refusal 1007 the
  /// call would give ([unavailableOf]).
  final String? unavailable;

  /// The Method Object as the server gives it.
  final JsonMap method;

  /// `{schemas, errors, tags}` the method refers to.
  final JsonMap components;
  final String name;
  final String summary;
  final String description;
  final String module;
  final String namespace;

  /// How the server handles a call (`x-kind`); `null` for a kind this client
  /// does not know.
  final ApiMethodKind? kind;

  /// The speed of a query (`x-speed`); `null` if not a query or unknown.
  final ApiSpeed? speed;

  /// When a query of [ApiSpeed.dependsOnParams] is fast (`x-speedRule`).
  final String? speedRule;
  final ApiEffect? effect;
  final String effectWire;

  /// The call cannot be undone the ordinary way (`x-irreversible`, a reason
  /// code).
  final bool irreversible;

  /// The question an agent asks the user before the call (`x-confirmText`).
  final String? confirmText;
  final ApiAudience? audience;
  final ApiStability? stability;
  final String since;

  /// The access the method requires (`x-access`): a permission code with a
  /// placeholder for the parameter (`document:{id}:POST`), or `anonymous`,
  /// `public` or `unset` (only a role with every permission).
  final String? permission;
  final List<String> serverModes;

  /// The rejections that carry their own data (`NOT_HIRED`, `OTHER_SESSIONS`).
  final List<String> refusals;

  /// The document types whose form offers the method as a command.
  final List<String> documentCommand;
  final String? auditKind;

  /// `{style: OFFSET | CURSOR, …}` of a method that pages its result.
  final JsonMap? paging;
  final ApiWorkflow workflow;

  /// The Content Descriptors of the params.
  final List<JsonMap> params;

  /// Whether the method takes its params without a schema.
  final bool paramsFree;

  /// The Content Descriptor of the result.
  final JsonMap result;
  final List<ApiMethodError> errors;

  /// The successful calls first, then the failed ones.
  final List<ApiExample> examples;

  /// The repository file with all the examples, if the answer could not hold
  /// them all.
  final String? examplesFile;

  /// The methods of the same entity and namespace.
  final List<ApiMethodBrief> related;

  /// The schemas the components refer to and the answer does not carry.
  final List<String> deferredSchemas;

  /// The examples this answer left out to stay within its budget; `null` if
  /// none.
  final ApiExamplesOmitted? examplesOmitted;

  /// How many examples the method has: those of this answer and those left
  /// out of it.
  int get exampleCount => examples.length + (examplesOmitted?.total ?? 0);

  bool get readOnly => effect == ApiEffect.none;

  /// The table descriptions of the result (`x-tables`).
  List<JsonMap> get tables => JsonReader(result).mapList('x-tables');
}

// ---- api.schema -------------------------------------------------------------

/// An action of a type for the caller (`actions` of `api.schema` with a session
/// or a token: `doc:`, `catalog:`, `report:`, `regform:`).
class ApiSchemaAction {
  const ApiSchemaAction({
    required this.id,
    required this.label,
    this.unavailable,
  });

  factory ApiSchemaAction.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiSchemaAction(
      id: r.requireString('id'),
      label: r.stringOr('label', ''),
      unavailable: unavailableOf(json),
    );
  }

  /// `READ`, `POST`, `RUN`…
  final String id;
  final String label;

  /// The caller may not do it, and why.
  final String? unavailable;
}

/// The answer of `api.schema {ref, purpose}`: the body of a document, a catalog
/// item, the params of a report, a regulated form, a shared schema or the data
/// of an error.
class ApiSchemaDoc {
  const ApiSchemaDoc({
    required this.apiHash,
    required this.ref,
    required this.schema,
    required this.components,
    this.title = '',
    this.module = '',
    this.related = const [],
    this.deferredSchemas = const [],
    this.error,
    this.actions = const [],
  });

  factory ApiSchemaDoc.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final schema = asJsonMap(json['schema'], 'schema');
    final hint = r.optMap('hint');
    final error = r.optMap('error');
    final ref = r.requireString('ref');
    return ApiSchemaDoc(
      apiHash: r.requireString('apiHash'),
      ref: ref,
      title: r.optString('title') ?? JsonReader(schema).stringOr('title', ''),
      module: r.stringOr('module', ''),
      schema: schema,
      components: r.mapOr('components'),
      related: [
        for (final b in _maps(r, 'related')) ApiMethodBrief.fromJson(b),
      ],
      deferredSchemas: r.stringList('deferredSchemas'),
      actions: [
        for (final a in _maps(r, 'actions')) ApiSchemaAction.fromJson(a),
      ],
      error: error == null
          ? null
          : ApiMethodError(
              key: ref.substring(ref.indexOf(':') + 1),
              code: JsonReader(error).optInt('code'),
              message: JsonReader(error).stringOr('message', ''),
              next: JsonReader(hint ?? const {}).stringOr('next', ''),
            ),
    );
  }

  final String apiHash;
  final String ref;
  final String title;
  final String module;

  /// The type's actions for the caller; empty for a description of the build,
  /// or a schema that is not a type.
  final List<ApiSchemaAction> actions;

  /// JSON Schema draft-07 with the extensions of the project.
  final JsonMap schema;
  final JsonMap components;

  /// The methods that take or return the body.
  final List<ApiMethodBrief> related;
  final List<String> deferredSchemas;

  /// The case from the error catalog (`ref: error:<KEY>`).
  final ApiMethodError? error;

  ApiSchemaKind get kind => ApiSchemaKind.of(ref);

  JsonReader get _schema => JsonReader(schema);

  /// Whether a document type is posted (`x-postable`); `null` if not a
  /// document.
  bool? get postable =>
      schema['x-postable'] is bool ? _schema.boolOr('x-postable', false) : null;

  /// The document types this one is entered on the basis of (`x-basedOn`).
  List<String> get basedOn => _schema.stringList('x-basedOn');

  /// The print forms of a document type (`x-printForms`).
  List<String> get printForms => _schema.stringList('x-printForms');

  /// The commands of a document form (`x-commands`).
  List<ApiCommand> get commands => [
    for (final c in _schema.mapList('x-commands')) ApiCommand.fromJson(c),
  ];

  /// Whether the catalog has groups (`x-hierarchical`); `null` if not a
  /// catalog.
  bool? get hierarchical => schema['x-hierarchical'] is bool
      ? _schema.boolOr('x-hierarchical', false)
      : null;

  /// A catalog kept per organization (`x-orgScoped`).
  bool? get orgScoped => schema['x-orgScoped'] is bool
      ? _schema.boolOr('x-orgScoped', false)
      : null;

  /// What a regulated form is (`x-form`: the norm, the kinds of periods,
  /// the dates of action).
  JsonMap? get form => _schema.optMap('x-form');
}

// ---- api.guide --------------------------------------------------------------

/// A recipe in one line (`api.guide` without a topic).
class ApiGuideBrief {
  const ApiGuideBrief({
    required this.topic,
    required this.label,
    required this.module,
    required this.steps,
    this.readOnly,
    this.unavailable,
  });

  factory ApiGuideBrief.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiGuideBrief(
      topic: r.requireString('topic'),
      label: r.stringOr('label', ''),
      module: r.stringOr('module', ''),
      steps: r.intOr('steps', 0),
      readOnly: json['readOnly'] is bool ? r.boolOr('readOnly', false) : null,
      unavailable: unavailableOf(json),
    );
  }

  /// The caller may not run it whole ([unavailableOf]).
  final String? unavailable;

  final String topic;
  final String label;
  final String module;

  /// How many calls.
  final int steps;

  /// Whether every step only reads; `null` if the server does not say.
  final bool? readOnly;
}

/// `api.guide` without a topic.
class ApiGuideList {
  const ApiGuideList({required this.apiHash, required this.items});

  factory ApiGuideList.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiGuideList(
      apiHash: r.requireString('apiHash'),
      items: [for (final g in _maps(r, 'items')) ApiGuideBrief.fromJson(g)],
    );
  }

  final String apiHash;
  final List<ApiGuideBrief> items;
}

/// A call in a recipe.
class ApiGuideStep {
  const ApiGuideStep({
    required this.title,
    required this.call,
    this.params,
    this.save = const {},
    this.expect = const {},
    this.note,
  });

  factory ApiGuideStep.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiGuideStep(
      title: r.stringOr('title', ''),
      call: r.requireString('call'),
      params: json['params'],
      save: r.mapOr('save'),
      expect: r.mapOr('expect'),
      note: r.optString('note'),
    );
  }

  final String title;

  /// The method the step calls.
  final String call;

  /// The params with templates (`$org`, `$today`, `$<name>`).
  final Object? params;

  /// What the step keeps for the next ones: name → JSON Pointer into the
  /// result.
  final JsonMap save;

  /// The values the result must have: JSON Pointer → value.
  final JsonMap expect;
  final String? note;
}

/// `api.guide {topic}`: a recipe with its steps.
class ApiGuide {
  const ApiGuide({
    required this.apiHash,
    required this.topic,
    required this.label,
    required this.steps,
    this.module = '',
    this.summary = '',
    this.demo,
    this.norms = const [],
    this.notes = const [],
    this.templates = '',
    this.readOnly,
    this.unavailable,
  });

  factory ApiGuide.fromJson(JsonMap json) {
    final r = JsonReader(json);
    final guide = JsonReader(asJsonMap(json['guide'], 'guide'));
    return ApiGuide(
      apiHash: r.requireString('apiHash'),
      topic: guide.requireString('topic'),
      label: guide.stringOr('label', ''),
      module: guide.stringOr('module', ''),
      summary: guide.stringOr('summary', ''),
      demo: guide.optString('demo'),
      norms: guide.stringList('norms'),
      notes: guide.stringList('notes'),
      steps: [for (final s in guide.mapList('steps')) ApiGuideStep.fromJson(s)],
      templates: r.stringOr('templates', ''),
      readOnly: json['readOnly'] is bool ? r.boolOr('readOnly', false) : null,
      unavailable: unavailableOf(json),
    );
  }

  /// The caller may not run it: the first step it may not call, and why.
  final String? unavailable;

  final String apiHash;
  final String topic;
  final String label;
  final String module;
  final String summary;

  /// The demo template the recipe is run on.
  final String? demo;

  final List<String> norms;
  final List<String> notes;
  final List<ApiGuideStep> steps;

  /// How to read the templates of the params.
  final String templates;

  /// Whether every step only reads; `null` if the server does not say.
  final bool? readOnly;
}

// ---- api.search -------------------------------------------------------------

/// One hit of `api.search`.
class ApiSearchHit {
  const ApiSearchHit({
    required this.kind,
    required this.ref,
    required this.label,
    required this.module,
    required this.score,
    this.kindWire = '',
    this.summary,
    this.params = const [],
    this.matched = 0,
    this.whole = false,
    this.unavailable = false,
    this.target,
  });

  factory ApiSearchHit.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiSearchHit(
      kind: SearchItemKind.parse(json['kind']),
      kindWire: r.stringOr('kind', ''),
      ref: r.requireString('ref'),
      label: r.stringOr('label', ''),
      summary: r.optString('summary'),
      module: r.stringOr('module', ''),
      params: r.stringList('params'),
      matched: r.intOr('matched', 0),
      whole: r.boolOr('whole', false),
      score: r.intOr('score', 0),
      unavailable: json['available'] == false,
      target: ApiTarget.fromJson(json['target']),
    );
  }

  /// The caller may not call the method or run the recipe; the reason is on
  /// its page (`api.method`, `api.guide`).
  final bool unavailable;

  /// The screen of the hit: a document type opens its journal, a report the
  /// report, a method of a processor the processor, a place of the interface
  /// itself. `null` if the hit has no screen (a recipe, a method without one).
  final ApiTarget? target;

  /// `null` for a kind this client does not know ([kindWire]): the row is
  /// shown, but there is no page to open.
  final SearchItemKind? kind;

  /// The kind as the server named it (`CALC_RULE`).
  final String kindWire;

  /// What to open: the name of a method, the `ref` of a schema, the topic
  /// of a recipe.
  final String ref;
  final String label;
  final String? summary;
  final String module;

  /// The params of `report.run` of a report, in the order of its form; an
  /// optional one ends with `?` (`counterparty?`).
  final List<String> params;

  /// How many words of the query the hit has.
  final int matched;

  /// Whether every word of the query is a word (or a close form of one) of the
  /// hit's name or its BAS words, not just of its description: the palette
  /// takes only such hits.
  final bool whole;
  final int score;
}

/// `api.search {query}`.
class ApiSearchResult {
  const ApiSearchResult({
    required this.items,
    required this.total,
    this.apiHash = '',
    this.words = const [],
    this.hint = '',
  });

  factory ApiSearchResult.fromJson(JsonMap json) {
    final r = JsonReader(json);
    return ApiSearchResult(
      apiHash: r.stringOr('apiHash', ''),
      words: r.stringList('words'),
      items: [for (final i in _maps(r, 'items')) ApiSearchHit.fromJson(i)],
      total: r.intOr('total', 0),
      hint: r.stringOr('hint', ''),
    );
  }

  final String apiHash;

  /// The words of the query the search went by: without the service words,
  /// the numbers and the months, the abbreviations expanded.
  final List<String> words;
  final List<ApiSearchHit> items;

  /// The total number of hits (the answer holds only the best ones).
  final int total;

  /// What the search covers: the description of the API, not the data in the
  /// database (read that with `catalog.list`, `doc.list`).
  final String hint;
}
