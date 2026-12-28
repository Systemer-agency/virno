// Zones of `engine/app/lib/` for the module boundaries guard
// (module_boundaries_test.dart): every file of the client is generic, platform
// or the client part of one backend module. The table is exhaustive: every file
// of `lib/` is in exactly one zone (a new file outside them fails the guard),
// and every zone names something that exists. There is no list of exceptions:
// whatever the rules let through is stated here, as a zone or a set with its
// reason.

/// What a zone is.
enum ZoneKind {
  /// The shell, the core and the generic features: they name no module, whether
  /// by an import, a method prefix or a type code.
  generic,

  /// A part of the platform (a backend crate every build has, such as
  /// `regforms`): bound by the same rules as the generic code, and the
  /// modules may import it.
  platform,

  /// The client part of the backend module [Zone.module].
  module,

  /// `lib/modules.dart`: the one file that imports every module folder.
  registry,
}

/// One zone: its kind and, for a module, the code of its backend module
/// (`system.info.modules[].code`).
final class Zone {
  const Zone.generic() : kind = ZoneKind.generic, module = null;

  /// A folder of the platform; with [module] it also declares a
  /// `ClientModule` of that backend crate (for its additions to the slots
  /// of the generic screens), in `<x>_module.dart`.
  const Zone.platform({this.module}) : kind = ZoneKind.platform;

  /// A module folder `features/<x>/`: it declares its `ClientModule` in
  /// `<x>_module.dart`, and `lib/modules.dart` lists it.
  const Zone.module(String this.module) : kind = ZoneKind.module;

  const Zone.registry() : kind = ZoneKind.registry, module = null;

  final ZoneKind kind;

  /// The backend module of a module folder; for a folder of the platform,
  /// the crate whose `ClientModule` it declares. Every folder with a
  /// [module] declares its `ClientModule` in `<x>_module.dart`.
  final String? module;

  /// Bound by MODIMPORT, MODRPC, MODCODE and MODROUTE.
  bool get generic => kind == ZoneKind.generic || kind == ZoneKind.platform;

  @override
  String toString() => switch (kind) {
    ZoneKind.module => 'module $module',
    _ => kind.name,
  };
}

/// Folders (ending with `/`) and files, relative to `engine/app/lib/` → zone.
/// The entries do not overlap.
const moduleZones = <String, Zone>{
  'app.dart': Zone.generic(),
  // The start of the client with a list of modules (`runOblik`): what
  // `main.dart` and the entry point of another edition share.
  'bootstrap.dart': Zone.generic(),
  'main.dart': Zone.generic(),
  'modules.dart': Zone.registry(),
  'core/': Zone.generic(),
  'shell/': Zone.generic(),

  // Generic features: screens of the engine, rendered from the metadata.
  'features/accounts/': Zone.generic(),
  // «Довідники → Аналітика» of the core, no module's
  'features/analytics/': Zone.generic(),
  'features/api_docs/': Zone.generic(),
  'features/attachments/': Zone.generic(),
  'features/auth/': Zone.generic(),
  'features/bases/': Zone.generic(),
  'features/bug_report/': Zone.generic(),
  'features/catalogs/': Zone.generic(),
  // `closing.*` is the engine's; the module `closing` (`profitTax.*`)
  // adds to its page from `features/profit_tax/`.
  'features/closing/': Zone.generic(),
  'features/dashboard/': Zone.generic(),
  'features/documents/': Zone.generic(),
  'features/help/': Zone.generic(),
  'features/history/': Zone.generic(),
  'features/print/': Zone.generic(),
  // The consent of the first start and the new versions of a build for download
  // (`server.consent.*`, `server.updateCheck.*`).
  'features/program_updates/': Zone.generic(),
  'features/reports/': Zone.generic(),
  'features/sections/': Zone.generic(),
  'features/settings/': Zone.generic(),
  'features/setup/': Zone.generic(),
  // The support page of a hosted server, in a frame over the program.
  'features/support_desk/': Zone.generic(),
  'features/users/': Zone.generic(),

  // Platform: regulated forms are a crate that every build has, and `vat`
  // imports it. Its `ClientModule` has no pages (they stay in the router) and
  // adds the menu «XML для ДПС» to a document's form
  // (`regforms_contributions.dart`).
  'features/regforms/': Zone.platform(module: 'regforms'),
  // «Помічник»: a panel of the shell that answers questions about any screen.
  // Its server side is an extension of the server (`hosting/helper`), not a
  // module of the backend, so its `ClientModule` is the engine's and cannot be
  // switched off.
  'features/helper/': Zone.platform(module: 'engine'),

  // Module folders, by the backend module they are the client of.
  'features/assets/': Zone.module('assets'),
  'features/bank/': Zone.module('cash'),
  // Diia City: payroll compliance and the closing tax; it stays one module
  // until it is decided where the regime belongs.
  'features/diia_city/': Zone.module('payroll'),
  'features/finance/': Zone.module('finance'),
  'features/fop/': Zone.module('fop'),
  'features/fuel/': Zone.module('fuel'),
  'features/hr/': Zone.module('payroll'),
  'features/inventory/': Zone.module('inventory'),
  'features/localtax/': Zone.module('localtax'),
  'features/migration/': Zone.module('migration'),
  'features/payroll/': Zone.module('payroll'),
  'features/production/': Zone.module('production'),
  // The module `closing` (mod-closing): the profit tax (`profitTax.*`) and
  // the journal of the closing, additions to «Закриття періоду»; the page
  // itself (`closing.*`) is the engine's, in `features/closing/`.
  'features/profit_tax/': Zone.module('closing'),
  'features/retail/': Zone.module('retail'),
  'features/statements/': Zone.module('statements'),
  'features/trade/': Zone.module('trade'),
  'features/vat/': Zone.module('vat'),
};

/// The platform's backend crates (`docs/api/<crate>.md`): the engine, the
/// crates every build has and the server. Their method prefixes and type codes
/// do not belong to a module.
const platformCrates = {'engine', 'print', 'regforms', 'server'};

/// Backend modules whose client is the platform: the generic screens call them,
/// and no folder of `lib/` belongs to them. As with [platformCrates], their
/// method prefixes and type codes do not belong to a module.
///
/// * `demo`: filling a database with the demo data of a template (`demo.seed`,
///   `demo.template.list`) is a function of the databases screen
///   (`features/bases/`: «Перший запуск», «Нова база»), just like the databases
///   themselves (the server's `infobase.*`, which seeds a new database with the
///   same templates). The module has no screen, no type and nothing to add to a
///   slot (docs/api/demo.md: no documents, no reports), so a folder
///   `features/demo/` would hold one call taken out of the screen that makes
///   it.
const platformModules = {'demo'};

/// The [moduleZones] entries that contain [path] (relative to
/// `engine/app/lib/`): exactly one for every file of the client.
List<String> zoneEntriesOf(String path) => [
  for (final key in moduleZones.keys)
    if (key.endsWith('/') ? path.startsWith(key) : path == key) key,
];

/// The zone of [path] (relative to `engine/app/lib/`); `null` if no entry, or
/// more than one, contains it.
Zone? zoneOf(String path) {
  final entries = zoneEntriesOf(path);
  return entries.length == 1 ? moduleZones[entries.single] : null;
}
