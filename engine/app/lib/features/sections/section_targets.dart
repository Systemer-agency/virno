import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../core/format/period.dart';
import '../../core/models/target.dart';
import '../../core/modules/active_modules.dart';
import '../../shell/client_screens.dart';
import '../../shell/target_place.dart';
import 'section_slots.dart';
import 'sections_provider.dart';

/// Where [target] of a signal or of an action opens for this user: by their
/// menu, the screens of this client and the pages of its modules, as the menu,
/// Ctrl+K and a link open it. A section page and the list «Що зробити» of the
/// desktop open their targets through it.
TargetPlace placeOfTarget(WidgetRef ref, Target target) {
  final modules = ref.read(activeModulesProvider);
  return targetPlace(
    target,
    sections: ref.read(sectionsProvider).value ?? const [],
    screens: ref.read(clientScreensProvider),
    moduleScreen: (code, period) => processorScreenOf(
      modules,
      code,
    )?.location(period: Period.tryParse(period)),
  );
}
