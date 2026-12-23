import 'package:go_router/go_router.dart';

import 'statements_page/statements_page.dart';
import '../../core/ui/page_transition/page_transition.dart';
import '../../core/ui/unload_guard.dart';

/// Locations of the pages of «Фінансова звітність».
abstract final class StatementsRoutes {
  static const root = '/statements';
}

/// `/statements?tab=comparatives&to=2026-12-31` — «Фінансова звітність».
final statementsRoutes = <RouteBase>[
  GoRoute(
    path: StatementsRoutes.root,
    // With unsaved comparatives, leaving the page through the side menu,
    // Ctrl+K, Alt+digit or the browser «Назад» asks first.
    onExit: LeaveGuards.onExit,
    pageBuilder: (context, state) {
      final q = state.uri.queryParameters;
      return MenuPage(
        key: state.pageKey,
        child: StatementsPage(
          initialTab: StatementsTab.parse(q['tab']),
          initialTo: q['to'],
          leaveKey: state.pageKey,
        ),
      );
    },
  ),
];
