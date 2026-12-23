import '../../core/modules/client_module.dart';
import 'migration_contributions.dart';
import 'migration_routes.dart';

/// The client part of the backend module `migration` in `migration/`; listed
/// only by `lib/modules.dart`.
final migrationModule = ClientModule(
  'migration',
  label: 'Перенесення з BAS / 1С',
  routes: migrationRoutes,
  contributes: migrationContributions,
);
