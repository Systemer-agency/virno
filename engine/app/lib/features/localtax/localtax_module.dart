import '../../core/modules/client_module.dart';
import 'localtax_contributions.dart';
import 'localtax_routes.dart';

/// The client part of the backend module `localtax` in `localtax/`; listed
/// only by `lib/modules.dart`.
final localTaxModule = ClientModule(
  'localtax',
  label: 'Місцеві податки',
  routes: localTaxRoutes,
  contributes: localTaxContributions,
);
