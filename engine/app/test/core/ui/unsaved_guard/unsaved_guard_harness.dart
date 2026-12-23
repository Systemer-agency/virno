// Harness of `UnsavedGuard`, the part of a page or dialog that holds typed
// data, and of the question it asks before that data is lost.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/unsaved_guard/unsaved_guard.dart';

import '../../../harness_core/harness.dart';

/// The typed-data guard: its question («Закрити …?») is in the overlay, over
/// the page.
class UnsavedGuardHarness extends Harness {
  UnsavedGuardHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UnsavedGuardHarness>(
    'захист незаписаного',
    _isGuard,
    UnsavedGuardHarness.new,
  );

  static bool _isGuard(Widget w) => w is UnsavedGuard;

  /// The question the guard asks (`page-unsaved-dialog`).
  UnsavedChangesDialogHarness get question => screen.byKey(
    UnsavedChangesDialogHarness.kind,
    const Key('page-unsaved-dialog'),
  );
}
