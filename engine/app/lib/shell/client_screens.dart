import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';

import '../core/modules/active_modules.dart';

/// First path segments of the generic features' screens: the routes of
/// `router.dart` (`shellRoutesOf`) and the login (`authRoutes`).
/// test/shell/router_test.dart keeps this set equal to those routes. Module
/// screens come from the registry ([clientScreensProvider]).
const genericClientScreens = {
  '',
  'documents',
  'catalogs',
  'reports',
  'closing',
  'settings',
  'section',
  'processor',
  'setup',
  'help',
  'accounts',
  'regforms',
  'login',
  'admin',
  'api-docs',
  'open',
};

/// First path segments of [routes] (`/vat` → `vat`, `/hr/staffing` → `hr`, `/`
/// → ``): of every [GoRoute] at the top level or in a [ShellRoute]. Sub-routes
/// are skipped because their paths are relative.
Set<String> screensOf(Iterable<RouteBase> routes) => {
  for (final r in routes)
    ...switch (r) {
      GoRoute(:final path) => {_firstSegment(Uri.parse(path))},
      ShellRouteBase(:final routes) => screensOf(routes),
      _ => const <String>{},
    },
};

String _firstSegment(Uri uri) =>
    uri.pathSegments.where((s) => s.isNotEmpty).firstOrNull ?? '';

/// Whether [route] (`/vat?tab=registry`) opens a screen of this client
/// ([screens] comes from [clientScreensProvider]). It may not: a module can
/// route a processor to a screen of a newer client, or of a module that this
/// build lacks.
bool isClientRoute(String route, Set<String> screens) {
  final uri = Uri.tryParse(route);
  if (uri == null) return false;
  return screens.contains(_firstSegment(uri));
}

/// First path segments of this client's screens: the generic ones and those of
/// the client modules (`ActiveModules.routes`).
Set<String> clientScreensOf(ActiveModules modules) => {
  ...genericClientScreens,
  ...screensOf(modules.routes),
};

/// This client's screens ([clientScreensOf] applied to
/// [activeModulesProvider]).
final clientScreensProvider = Provider<Set<String>>(
  (ref) => clientScreensOf(ref.watch(activeModulesProvider)),
);
