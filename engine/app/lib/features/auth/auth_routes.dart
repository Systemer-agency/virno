import 'package:go_router/go_router.dart';

import '../../core/ui/unload_guard.dart';

import '../../shell/routes.dart';
import 'login_page/login_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// `/login?base=&name=&from=&bases=1` and `/login/first-user?base=&from=` are outside
/// the shell: no side menu and no top bar before the login. With `bases=1`, the
/// screen opens on its list of databases; `name=` fills in the name of the
/// database (`AppRoutes.loginLink`).
final authRoutes = <RouteBase>[
  GoRoute(
    path: AppRoutes.login,
    // Makes the first run ask before what has been typed for a new database is
    // lost (`UnsavedGuard`).
    onExit: LeaveGuards.onExit,
    pageBuilder: (context, state) => MenuPage(
      key: state.pageKey,
      child: LoginPage(
        baseId: state.uri.queryParameters['base'],
        baseName: state.uri.queryParameters['name'],
        from: state.uri.queryParameters['from'],
        bases: state.uri.queryParameters['bases'] == '1',
      ),
    ),
    routes: [
      GoRoute(
        path: 'first-user',
        pageBuilder: (context, state) => MenuPage(
          key: state.pageKey,
          child: FirstUserPage(
            baseId: state.uri.queryParameters['base'] ?? '',
            from: state.uri.queryParameters['from'],
          ),
        ),
      ),
    ],
  ),
];
