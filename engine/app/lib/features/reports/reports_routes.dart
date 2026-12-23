import 'package:flutter/widgets.dart';
import 'package:go_router/go_router.dart';

import '../../core/modules/active_modules.dart';
import '../../shell/routes.dart';
import 'report_list_page/report_list_page.dart';
import 'report_slots.dart';
import 'report_viewer_page/report_viewer_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/reports` and `/reports/:code?<params>&run=1`; the pages modules add
/// under `/reports` ([ReportExtension.pages], the report builder) come
/// before `/reports/:code`, and a module may send `/reports/<code>`
/// elsewhere ([ReportExtension.redirect]).
List<RouteBase> reportsRoutesOf(ActiveModules modules) => [
  GoRoute(
    path: AppRoutes.reports,
    pageBuilder: (context, state) => const MenuPage(child: ReportListPage()),
    routes: [
      ...reportExtensionsOf(modules).pages,
      GoRoute(
        path: ':code',
        redirect: (context, state) => reportExtensionsOf(
          modules,
          state.pathParameters['code'],
        ).redirect(state.uri.queryParameters),
        pageBuilder: (context, state) => MenuPage(
          key: state.pageKey,
          child: ReportViewerPage(
            // Another report or other URL parameters start a fresh viewer.
            key: ValueKey('${state.pathParameters['code']}?${state.uri.query}'),
            code: state.pathParameters['code']!,
            query: state.uri.queryParameters,
          ),
        ),
      ),
    ],
  ),
];
