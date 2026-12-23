// The routes of the app (`createRouter` of the client modules): the pages the
// run of the screens opens (screens_pages_test.dart).
import 'package:go_router/go_router.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/modules.dart';
import 'package:oblik/shell/router.dart';

/// Every path of the router, parents first: `/documents`, `/documents/:id`.
List<String> routePaths() {
  final router = createRouter(
    initialLocation: '/',
    modules: ActiveModules(clientModules),
  );
  final out = <String>[];
  void walk(List<RouteBase> routes, String base) {
    for (final r in routes) {
      switch (r) {
        case GoRoute(:final path, :final routes):
          final full = path.startsWith('/')
              ? path
              : '${base.endsWith('/') ? base : '$base/'}$path';
          if (!out.contains(full)) out.add(full);
          walk(routes, full);
        case ShellRouteBase(:final routes):
          walk(routes, base);
      }
    }
  }

  walk(router.configuration.routes, '');
  router.dispose();
  return out;
}
