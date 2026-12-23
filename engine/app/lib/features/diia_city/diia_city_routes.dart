import 'package:go_router/go_router.dart';

import 'capital_tax_page/capital_tax_page.dart';
import 'diia_city_compliance_page/diia_city_compliance_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// Locations of the Дія Сіті pages.
abstract final class DiiaCityRoutes {
  /// «Дія Сіті: відповідність вимогам».
  static const compliance = '/diia-city/compliance';

  /// «Податок на виведений капітал (Дія Сіті)».
  static const capitalTax = '/diia-city/capital-tax';
}

/// `/diia-city/compliance` — «Дія Сіті: відповідність вимогам» (menu
/// «Зарплата»), `/diia-city/capital-tax` — «Податок на виведений капітал»
/// (menu «Закриття»).
final diiaCityRoutes = <RouteBase>[
  GoRoute(
    path: DiiaCityRoutes.compliance,
    // A target's (an indicator's) `?period=2026-01` becomes the working period
    // that the shell takes (shell/month_of_address.dart).
    pageBuilder: (context, state) =>
        MenuPage(key: state.pageKey, child: const DiiaCityCompliancePage()),
  ),
  GoRoute(
    path: DiiaCityRoutes.capitalTax,
    pageBuilder: (context, state) =>
        MenuPage(key: state.pageKey, child: const CapitalTaxPage()),
  ),
];
