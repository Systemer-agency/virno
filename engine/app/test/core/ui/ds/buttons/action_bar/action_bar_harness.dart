import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `ActionBar`: the row of commands above a list, a form or a report.
class ActionBarHarness extends Harness {
  ActionBarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ActionBarHarness>(
    'панель команд',
    _isBar,
    ActionBarHarness.new,
  );

  static bool _isBar(Widget w) => w is ActionBar;

  ActionBar get _bar => widgetAs<ActionBar>();

  /// How many commands the bar holds at its start and at its right edge.
  int get leadingCount => _bar.children.length;
  int get trailingCount => _bar.trailing.length;

  /// The buttons of the bar, in order.
  List<ButtonHarness> get buttons => all(ButtonHarness.kind);

  /// The labels of its buttons, in order.
  List<String> get labels => [for (final b in buttons) b.label];

  /// Where the command with [key] is (global coordinates).
  Rect boxOf(Key key) => tester.getRect(inside(find.byKey(key)));
}
