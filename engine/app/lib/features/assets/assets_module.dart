import '../../core/modules/client_module.dart';
import 'assets_contributions.dart';
import 'assets_routes.dart';

/// The client part of the backend module `assets` in `assets/`; listed
/// only by `lib/modules.dart`.
final assetsModule = ClientModule(
  'assets',
  label: 'Необоротні активи',
  routes: assetsRoutes,
  contributes: assetsContributions,
);
