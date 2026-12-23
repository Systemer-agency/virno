import 'package:go_router/go_router.dart';

import '../../core/ui/page_frame/page_frame.dart';
import '../../shell/routes.dart';
import 'costing_check_page/costing_check_page.dart';

/// Locations of the «Склад» pages.
abstract final class InventoryRoutes {
  /// The module's section (`mod-inventory`, `SECTION`).
  static const section = 'inventory';

  /// «Перевірка собівартості» (`inventory.costing.check`, and
  /// `inventory.costing.recalculate`, which the page offers after the
  /// check).
  static const costingCheck = '/inventory/costing-check';
}

/// `/inventory/costing-check` is «Перевірка собівартості», a page over the one
/// it is opened from: «←» goes back there. Opened directly (a link, a reload),
/// «←» goes to the «Склад» page, because `/inventory` itself has no page.
final inventoryRoutes = <RouteBase>[
  PageBack.parentRoute(
    path: '/inventory',
    to: (state) => AppRoutes.section(InventoryRoutes.section),
    routes: [
      GoRoute(
        path: 'costing-check',
        builder: (context, state) => const CostingCheckPage(),
      ),
    ],
  ),
];
