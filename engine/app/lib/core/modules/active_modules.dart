import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'client_module.dart';
import 'slot.dart';

/// The client modules that screens read their additions from: every compiled
/// module, in `lib/modules.dart` order.
final class ActiveModules {
  ActiveModules(List<ClientModule> modules)
    : modules = List.unmodifiable(modules);

  final List<ClientModule> modules;

  /// The modules' additions to [slot], ordered by module and then by each
  /// module's list. Without [code], these are the additions for every object
  /// ([Slot.add]); with it, those for the object [code] ([Slot.on]).
  List<T> of<T extends Object>(Slot<T> slot, [String? code]) => [
    for (final m in modules)
      for (final c in m.contributes)
        if (identical(c.slot, slot) && c.code == code) c.value as T,
  ];

  /// Every per-object addition to [slot] ([Slot.on]) with the code of its
  /// object, in the order of [of]: for a host that renders the additions of all
  /// the objects it has (the agent channels a build serves) rather than of one
  /// object it knows.
  List<(String, T)> byCode<T extends Object>(Slot<T> slot) => [
    for (final m in modules)
      for (final c in m.contributes)
        if (identical(c.slot, slot) && c.code != null) (c.code!, c.value as T),
  ];

  /// The pages of all modules, in module order.
  List<RouteBase> get routes => [for (final m in modules) ...m.routes];
}

/// The compiled client modules. Empty by default: `runOblik` (`bootstrap.dart`)
/// fills it with the list from its entry point (`main.dart` passes
/// `clientModules` of `lib/modules.dart`), and a test provides the modules it
/// needs (`clientModulesProvider.overrideWithValue([...])`). The core never
/// imports `lib/modules.dart` (test/architecture/module_boundaries_test.dart).
final clientModulesProvider = Provider<List<ClientModule>>((_) => const []);

/// The registry that screens read their additions from: the compiled modules
/// that are currently on ([ClientModule.shownWhen]).
final activeModulesProvider = Provider<ActiveModules>(
  (ref) => ActiveModules([
    for (final m in ref.watch(clientModulesProvider))
      if (m.shownWhen?.call(ref) ?? true) m,
  ]),
);
