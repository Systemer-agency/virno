import 'package:go_router/go_router.dart';

import 'localtax_calendar_page/localtax_calendar_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// Locations of the «Місцеві податки» pages.
abstract final class LocalTaxRoutes {
  /// «Податковий календар місцевих податків» (mod-localtax).
  static const calendar = '/localtax/calendar';
}

/// `/localtax/calendar` — «Податковий календар місцевих податків».
final localTaxRoutes = <RouteBase>[
  GoRoute(
    path: LocalTaxRoutes.calendar,
    pageBuilder: (context, state) =>
        MenuPage(key: state.pageKey, child: const LocalTaxCalendarPage()),
  ),
];
