import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/actions/action_target/action_target.dart';

import '../../../../harness_core/harness.dart';

/// Drives `ActionTarget`: a screen's own button as the target of actions.
class ActionTargetHarness extends Harness {
  ActionTargetHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ActionTargetHarness>(
    'ціль дій',
    _isTarget,
    ActionTargetHarness.new,
  );

  static bool _isTarget(Widget w) => w is ActionTarget;

  /// The ids of the actions it draws.
  Set<String> get ids => widgetAs<ActionTarget>().ids;
}
