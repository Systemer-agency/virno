import '../../core/modules/client_module.dart';
import 'production_contributions.dart';
import 'production_routes.dart';

/// The client part of the backend module `production` in `production/`; listed
/// only by `lib/modules.dart`.
final productionModule = ClientModule(
  'production',
  label: 'Виробництво',
  routes: productionRoutes,
  contributes: productionContributions,
);
