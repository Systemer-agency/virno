import '../../core/modules/client_module.dart';
import 'inventory_contributions.dart';
import 'inventory_routes.dart';

/// The client part of the backend module `inventory` in `inventory/`; listed
/// only by `lib/modules.dart`.
final inventoryModule = ClientModule(
  'inventory',
  label: 'Склад і собівартість',
  routes: inventoryRoutes,
  contributes: inventoryContributions,
);
