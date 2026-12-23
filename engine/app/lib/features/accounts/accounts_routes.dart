import 'package:go_router/go_router.dart';

import '../../shell/routes.dart';
import 'accounts_page/accounts_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/accounts` — «План рахунків».
final accountsRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.accounts,
    pageBuilder: (context, state) =>
        MenuPage(key: state.pageKey, child: const AccountsPage()),
  ),
];
