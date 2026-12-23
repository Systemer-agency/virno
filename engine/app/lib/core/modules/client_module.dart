import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import 'slot.dart';

/// The client part of one backend module: its screens and what it adds to the
/// slots of the generic screens. It is declared in its feature folder
/// (`features/<x>/<x>_module.dart`); only `lib/modules.dart` names it, and
/// `runOblik` (`bootstrap.dart`) passes the list from its entry point to
/// [clientModulesProvider] (`core/modules/active_modules.dart`).
///
/// Several client modules may share one [code]: the folders `hr/`, `payroll/`
/// and `diia_city/` all belong to the server module `payroll`, and `bank/` to
/// `cash`.
///
/// An edition module without a backend module (its service lives outside the
/// program) is allowed only outside `engine/app/`, in the package of that
/// edition, listed by the edition's own entry point. Its [code] names no server
/// module, and nothing in the client compares it with `system.info.modules`.
final class ClientModule {
  const ClientModule(
    this.code, {
    required this.label,
    this.routes = const [],
    this.contributes = const [],
    this.shownWhen,
  });

  /// The code of the backend module, as in `system.info.modules[].code` (an
  /// edition module outside `engine/app/` has its own code).
  final String code;

  /// The module name shown to the accountant, as the server labels it (for an
  /// edition module, as its package labels it).
  final String label;

  /// The module's pages (rendered inside the shell).
  final List<RouteBase> routes;

  /// What the module adds to the slots of the generic screens.
  final List<Contribution> contributes;

  /// Whether the module is on now (always, if `null`). What it watches through
  /// [ref] turns it on and off while the client runs; while it is off,
  /// `activeModulesProvider` contains none of its additions or pages. At
  /// startup the keys of every module are checked, on or off
  /// (`startOverrides`).
  final bool Function(Ref ref)? shownWhen;

  @override
  String toString() => 'ClientModule($code)';
}
