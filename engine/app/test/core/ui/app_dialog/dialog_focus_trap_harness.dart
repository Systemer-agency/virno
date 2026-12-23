// Drives the dialog focus-trap tests (dialog_focus_trap_test): the row in the
// database list of the login screen that the first case taps.
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';

/// The row of the database [id] in the database list (`base-row-<id>`).
WidgetHarness baseRow(Harness screen, String id) =>
    screen.byKey(WidgetHarness.kind, Key('base-row-$id'));

/// The database list of the login screen (`bases-manager`).
WidgetHarness basesList(Harness screen) =>
    screen.byKey(WidgetHarness.kind, const Key('bases-manager'));
