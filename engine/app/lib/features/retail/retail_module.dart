import '../../core/modules/client_module.dart';
import 'retail_contributions.dart';
import 'retail_routes.dart';

/// The client part of the backend module `retail` in `retail/`; listed
/// only by `lib/modules.dart`.
final retailModule = ClientModule(
  'retail',
  label: 'Роздрібна торгівля',
  routes: retailRoutes,
  contributes: retailContributions,
);
