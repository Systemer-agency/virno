import '../../core/modules/client_module.dart';
import 'fuel_contributions.dart';

/// The client part of the backend module `fuel` in `fuel/`; listed
/// only by `lib/modules.dart`.
final fuelModule = ClientModule(
  'fuel',
  label: 'Транспорт і ПММ',
  contributes: fuelContributions,
);
