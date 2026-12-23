// Harness for the new-version mark in the header (`UpdateMark`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/top_bar/update_mark/update_mark.dart';

import '../../../../harness_core/harness.dart';

class UpdateMarkHarness extends Harness {
  UpdateMarkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<UpdateMarkHarness>(
    'позначка нової версії',
    _isMark,
    UpdateMarkHarness.new,
  );

  static bool _isMark(Widget w) => w is UpdateMark;

  /// The button; absent without a newer version.
  ToolbarIconButtonHarness get button =>
      byKey(ToolbarIconButtonHarness.kind, const Key('update-mark'));

  /// Opens «Про програму».
  Future<void> open() => button.tap();
}

/// The mark on any harness.
extension UpdateMarkLookup on Harness {
  UpdateMarkHarness get updateMark => screen.first(UpdateMarkHarness.kind);
}
