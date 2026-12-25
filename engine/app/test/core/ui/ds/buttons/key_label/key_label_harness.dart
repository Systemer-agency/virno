import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `KeyLabel`: the label of a button with its key.
class KeyLabelHarness extends Harness {
  KeyLabelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<KeyLabelHarness>(
    'підпис із клавішею',
    _isLabel,
    KeyLabelHarness.new,
  );

  static bool _isLabel(Widget w) => w is KeyLabel;

  Text get _text => tester.widget<Text>(inside(find.byType(Text)));

  /// All of the label, as it is read.
  String get label => _text.data ?? _text.textSpan!.toPlainText();

  /// The key that steps back at the end of the label («(Ins)»), without the
  /// space before it; empty for a label without a key.
  String get steppedBack => switch (_text.textSpan) {
    TextSpan(children: [TextSpan(:final text?)]) => text.trim(),
    _ => '',
  };
}
