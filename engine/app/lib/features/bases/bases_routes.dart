import 'package:go_router/go_router.dart';

import '../../shell/routes.dart';
import 'base_page/base_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/admin/base` is «Адміністрування → Ця база», the open database. The
/// database list and new database are on the login screen (`/login?bases=1`).
final basesRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.baseAdmin,
    pageBuilder: (context, state) =>
        MenuPage(key: state.pageKey, child: const BasePage()),
  ),
];
