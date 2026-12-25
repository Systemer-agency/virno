import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../core/modules/active_modules.dart';
import '../core/ui/actions/page_back_keys/menu_route_layers.dart';
import '../core/ui/async_view/async_view.dart';
import '../core/ui/ds/ds.dart';
import '../core/ui/page_frame/page_frame.dart';
import '../core/ui/pages_focus_scope/pages_focus_scope.dart';
import '../features/accounts/accounts_routes.dart';
import '../features/analytics/analytics_routes.dart';
import '../features/api_docs/api_docs_routes.dart';
import '../features/auth/auth_gate.dart';
import '../features/auth/auth_routes.dart';
import '../features/bases/bases_routes.dart';
import '../features/catalogs/catalogs_routes.dart';
import '../features/closing/closing_routes.dart';
import '../features/dashboard/dashboard_routes.dart';
import '../features/documents/documents_routes.dart';
import '../features/help/help_routes.dart';
import '../features/history/history_routes.dart';
import '../features/regforms/regforms_routes.dart';
import '../features/reports/reports_routes.dart';
import '../features/sections/sections_provider.dart';
import '../features/sections/sections_routes.dart';
import '../features/settings/settings_routes.dart';
import '../features/users/users_routes.dart';
import '../features/setup/setup_routes.dart';
import 'app_shell/app_shell.dart';
import 'month_of_address.dart';
import 'open_target_page/open_target_page.dart';
import 'routes.dart';
import '../core/ui/page_transition/page_transition.dart';
import '../core/ui/unload_guard.dart';

/// The pages of the generic features, rendered inside [AppShell]. Every feature
/// owns its route list in `lib/features/<feature>/<feature>_routes.dart`.
/// Module pages are not listed here; they come from the registry
/// (`ActiveModules.routes`). Through its slot, a generic feature may take pages
/// of [modules] under its own location (the report builder under `/reports`).
List<RouteBase> shellRoutesOf(ActiveModules modules) => [
  ...dashboardRoutes,
  ...documentsRoutes,
  // Before the catalogs: `/catalogs/analytics` is not a catalog `:type`.
  ...analyticsRoutes,
  ...catalogsRoutes,
  ...reportsRoutesOf(modules),
  ...closingRoutes,
  ...settingsRoutes,
  ...sectionsRoutes,
  ...basesRoutes,
  ...setupRoutes,
  ...helpRoutes,
  ...accountsRoutes,
  // Regforms is the platform, not a module (module_zones.dart).
  ...regformsRoutes,
  ...usersRoutes,
  ...historyRoutes,
  ...apiDocsRoutes,
  // A screen named as data by a link (`/open?t=…`).
  ...openTargetRoutes,
];

/// The pages that take the month in their address as the working period
/// ([MonthOfAddress]): the processor screens of the client [modules] and the
/// form of a processor built from its method.
MonthOfAddress monthOfAddressOf(ActiveModules modules) =>
    MonthOfAddress([...modules.routes, processorFormRoute]);

/// Builds the application router: the login ([authRoutes]) and, inside
/// [AppShell], the generic pages ([shellRoutesOf]) and the pages of the client
/// [modules] (`ActiveModules.routes`).
///
/// [shellObservers] observe the page navigator (the [SectionTrail] of the side
/// navigation).
GoRouter createRouter({
  String initialLocation = AppRoutes.dashboard,
  List<NavigatorObserver> shellObservers = const [],
  required ActiveModules modules,
}) {
  final month = monthOfAddressOf(modules);
  return GoRouter(
    initialLocation: initialLocation,
    // The same page with different address parameters asks before its typed
    // input is lost (`UnsavedGuard`); if the page stays, it then takes the
    // month of its address (a target with a month).
    redirect: (context, state) {
      final stay = LeaveGuards.redirect(context, state);
      if (stay is Future<String?>) {
        return stay.then((stay) {
          if (stay != null) return stay;
          // The router may be gone by the time the page has asked.
          if (!context.mounted) return null;
          return month.redirect(context, state);
        });
      }
      return stay ?? month.redirect(context, state);
    },
    // A popup menu on either navigator is a layer of «назад».
    observers: [MenuRouteLayers()],
    routes: [
      ...authRoutes,
      ShellRoute(
        observers: [...shellObservers, MenuRouteLayers()],
        // No page calls the server before the client knows its session. The
        // shell appears after sign-in without animation: the page transition of
        // the theme (core/ui/page_transition) is for an object opened over a
        // page, not for the program itself.
        pageBuilder: (context, state, child) => MenuPage(
          child: AuthGate(
            location: state.uri,
            child: AppShell(
              location: state.uri.path,
              uri: state.uri,
              // A newly shown page does not take the keyboard from a text field
              // outside the pages (core/ui/pages_focus_scope).
              child: PagesFocusScope(child: child),
            ),
          ),
        ),
        routes: [...shellRoutesOf(modules), ...modules.routes],
      ),
    ],
    errorBuilder: (context, state) => Scaffold(
      body: PageFrame(
        title: 'Сторінку не знайдено',
        child: EmptyState(
          icon: DsIcons.searchOff,
          message: 'Адреса «${state.uri}» не існує.',
          action: FilledButton(
            onPressed: () => context.go(AppRoutes.dashboard),
            child: const Text('На головну'),
          ),
        ),
      ),
    ),
  );
}

final routerProvider = Provider<GoRouter>((ref) {
  final router = createRouter(
    shellObservers: [ref.read(sectionTrailProvider).observer],
    modules: ref.read(activeModulesProvider),
  );
  ref.onDispose(router.dispose);
  return router;
});
