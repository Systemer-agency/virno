import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/ui/page_transition/page_transition.dart';
import 'analytic_values_page/analytic_values_page.dart';
import 'analytics_page/analytics_page.dart';

/// Routes of «Довідники → Аналітика» (the processor `catalogs.analytics`): the
/// tabbed page (`?tab=rules`) and the value list of a type, which the row of
/// the type and a module's shortcut open. They are listed before the catalog
/// routes, because `/catalogs/analytics` is not a catalog `/catalogs/:type`.
final analyticsRoutes = <RouteBase>[
  GoRoute(
    path: AnalyticsPage.route,
    pageBuilder: (context, state) => MenuPage(
      key: state.pageKey,
      child: AnalyticsPage(tab: state.uri.queryParameters['tab']),
    ),
    routes: [
      GoRoute(
        path: ':type',
        pageBuilder: (context, state) {
          final type = state.pathParameters['type']!;
          return MenuPage(
            key: state.pageKey,
            child: AnalyticValuesPage(key: ValueKey(type), type: type),
          );
        },
      ),
    ],
  ),
];
