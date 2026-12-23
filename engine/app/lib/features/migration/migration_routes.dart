import 'package:go_router/go_router.dart';

import 'migration_page/migration_page.dart';
import '../../core/ui/page_transition/page_transition.dart';

/// Locations of the «Перенесення з BAS / 1С» pages.
abstract final class MigrationRoutes {
  static const root = '/migration';
}

/// Routes of the migration from BAS / 1С («Головне → Перенесення з BAS / 1С»).
final migrationRoutes = <RouteBase>[
  GoRoute(
    path: MigrationRoutes.root,
    pageBuilder: (context, state) => const MenuPage(child: MigrationPage()),
  ),
];
