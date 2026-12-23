import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';

import 'payroll_page/payroll_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// Locations of the «Зарплата» pages.
abstract final class PayrollRoutes {
  static const root = '/payroll';
}

/// `/payroll?tab=sheet|payslips|tax` uses the working period. A target's
/// `&period=`, e.g. the first month of «Зарплату не нараховано», becomes the
/// working period that the shell takes (shell/month_of_address.dart).
final payrollRoutes = <RouteBase>[
  GoRoute(
    path: PayrollRoutes.root,
    pageBuilder: (context, state) {
      final q = state.uri.queryParameters;
      final tab = PayrollTab.parse(q['tab']);
      return MenuPage(
        key: state.pageKey,
        child: PayrollPage(key: ValueKey(tab), initialTab: tab),
      );
    },
  ),
];
