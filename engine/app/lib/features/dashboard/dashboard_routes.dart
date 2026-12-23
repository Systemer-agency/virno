import 'package:go_router/go_router.dart';

import '../../shell/routes.dart';
import 'dashboard_page/dashboard_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// Routes of the dashboard feature (add sub-routes under this entry).
final dashboardRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.dashboard,
    pageBuilder: (context, state) => const MenuPage(child: DashboardPage()),
  ),
];
