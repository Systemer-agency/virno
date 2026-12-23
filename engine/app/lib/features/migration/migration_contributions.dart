import '../../core/modules/slot.dart';
import '../setup/setup_slots.dart';
import 'migration_setup/migration_setup.dart';

/// What the client module `migration` of `migration/` adds to the slots of the
/// generic screens (`migration_module.dart`).
final migrationContributions = <Contribution>[
  // Adds the «З BAS / 1С» tab to the balances of «Нове підприємство».
  for (final part in migrationSetupParts) setupPart.add(part),
];
