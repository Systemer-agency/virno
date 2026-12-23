import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import '../../shell/routes.dart';
import 'help_page/help_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/help`, `/help/:id?anchor=…&section=…&q=…` (the anchor is also read from
/// the URL fragment: `/help/sales#doc-trade.sales_invoice`). The pages of the
/// book of accounting rules are `/help/book`, `/help/book/:area` and
/// `/help/book/:area/:part` (their ids are paths: `book/trade/trade-1`).
final helpRoutes = <RouteBase>[
  GoRoute(
    path: '${AppRoutes.helpRoot}/book/:area/:part',
    pageBuilder: (context, state) => _page(
      state,
      'book/${state.pathParameters['area']}/${state.pathParameters['part']}',
    ),
  ),
  GoRoute(
    path: '${AppRoutes.helpRoot}/book/:area',
    pageBuilder: (context, state) =>
        _page(state, 'book/${state.pathParameters['area']}'),
  ),
  GoRoute(
    path: AppRoutes.helpRoot,
    pageBuilder: (context, state) => MenuPage(
      key: state.pageKey,
      child: HelpPage(
        key: ValueKey('help:${state.uri}'),
        anchor: state.uri.queryParameters['anchor'],
        section: state.uri.queryParameters['section'],
        query: state.uri.queryParameters['q'],
      ),
    ),
    routes: [
      GoRoute(
        path: ':id',
        pageBuilder: (context, state) =>
            _page(state, state.pathParameters['id']!),
      ),
    ],
  ),
];

Page<void> _page(GoRouterState state, String id) {
  final q = state.uri.queryParameters;
  final fragment = state.uri.fragment;
  return MenuPage(
    key: state.pageKey,
    child: HelpPage(
      key: ValueKey('help:$id'),
      id: id,
      anchor: q['anchor'] ?? (fragment.isEmpty ? null : fragment),
      section: q['section'],
      query: q['q'],
    ),
  );
}
