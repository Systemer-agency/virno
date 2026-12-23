import 'package:flutter/widgets.dart';
import 'package:go_router/go_router.dart';

import '../../core/format/period.dart';
import '../../shell/routes.dart';
import 'closing_page/closing_page.dart';
import 'cost_mapping_page/cost_mapping_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/closing?period=YYYY-MM` or `/closing?year=YYYY`.
String closingLocation({Period? period, int? year}) => Uri(
  path: AppRoutes.closing,
  queryParameters: {
    if (period != null) 'period': period.toString(),
    if (period == null && year != null) 'year': '$year',
  }.nullIfEmpty,
).toString();

extension on Map<String, String> {
  Map<String, String>? get nullIfEmpty => isEmpty ? null : this;
}

/// Routes of the closing feature.
final closingRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.closing,
    pageBuilder: (context, state) {
      final q = state.uri.queryParameters;
      return MenuPage(
        key: state.pageKey,
        child: ClosingPage(
          key: ValueKey(state.uri.query),
          initialPeriod: Period.tryParse(q['period']),
          initialYear: int.tryParse(q['year'] ?? ''),
          // `?tab=impact` opens «Вплив виправлень минулих періодів».
          initialTab: q['tab'],
        ),
      );
    },
  ),
  // «Відповідність витрат класу 8» (menu «Закриття» → «Довідники», the
  // processor `closing.costMapping` of the server)
  GoRoute(
    path: CostMappingPage.route,
    pageBuilder: (context, state) =>
        MenuPage(key: state.pageKey, child: const CostMappingPage()),
  ),
];
