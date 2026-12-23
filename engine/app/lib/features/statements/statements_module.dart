import '../../core/modules/client_module.dart';
import 'statements_contributions.dart';
import 'statements_routes.dart';

/// The client part of the backend module `statements` in `statements/`; listed
/// only by `lib/modules.dart`.
final statementsModule = ClientModule(
  'statements',
  label: 'Фінансова звітність',
  routes: statementsRoutes,
  contributes: statementsContributions,
);
