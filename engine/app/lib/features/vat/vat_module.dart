import '../../core/modules/client_module.dart';
import 'vat_contributions.dart';
import 'vat_routes.dart';

/// The client part of the backend module `vat` in `vat/`; listed
/// only by `lib/modules.dart`.
final vatModule = ClientModule(
  'vat',
  label: 'ПДВ',
  routes: vatRoutes,
  contributes: vatContributions,
);
