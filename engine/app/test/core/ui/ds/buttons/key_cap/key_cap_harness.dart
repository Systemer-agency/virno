import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `KeyCap`: the key of a button drawn as a small key cap.
class KeyCapHarness extends Harness {
  KeyCapHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<KeyCapHarness>(
    'клавіша',
    _isCap,
    KeyCapHarness.new,
  );

  static bool _isCap(Widget w) => w is KeyCap;

  /// The key it names («Ctrl+K»).
  String get label => widgetAs<KeyCap>().text;

  /// The colour of the letters.
  Color get ink =>
      (inside(find.byType(Text)).evaluate().first.widget as Text).style!.color!;
}
