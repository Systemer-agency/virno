// This is how the client of a build is composed. The shell knows no module, so
// the rule for removing modules lives here, and the modules and their
// requirements come from the entry point of an edition (`lib/modules.dart` of
// the open program).
import 'client_module.dart';

/// The code of the core: every build has it, and it cannot be removed.
const coreModule = 'engine';

/// [modules] without the modules named in [off] (comma-separated codes,
/// surrounding spaces ignored) and without those that require them ([requires]:
/// the edition's server modules, each with the modules it requires,
/// transitively, as `server::modules::requires` publishes them). Client modules
/// with the same code (`hr/`, `payroll/` and `diia_city/` are all `payroll`)
/// are removed together. The core code, or a code that is neither a server
/// module nor in [modules], throws a [StateError] at startup: a misspelt code
/// must not build a client that silently keeps the module.
List<ClientModule> composeClientModules(
  List<ClientModule> modules, {
  required Map<String, Set<String>> requires,
  required String off,
}) {
  final codes = {
    for (final c in off.split(','))
      if (c.trim().isNotEmpty) c.trim(),
  };
  if (codes.isEmpty) return modules;
  final known = {...requires.keys, ...modules.map((m) => m.code)};
  for (final c in codes) {
    if (c == coreModule) {
      throw StateError(
        'OBLIK_MODULES_OFF: the core module `$coreModule` cannot be taken off',
      );
    }
    if (!known.contains(c)) {
      throw StateError(
        'OBLIK_MODULES_OFF: unknown module `$c` (known: '
        '${(known.toList()..sort()).join(', ')})',
      );
    }
  }
  final taken = {
    ...codes,
    for (final MapEntry(key: code, value: needs) in requires.entries)
      if (needs.any(codes.contains)) code,
  };
  return [
    for (final m in modules)
      if (!taken.contains(m.code)) m,
  ];
}
