import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `ArrowFocus`, the area whose entries the arrows move through (a
/// dialog, the explanation card); a text field inside it keeps the arrows.
class ArrowFocusHarness extends Harness {
  ArrowFocusHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ArrowFocusHarness>(
    'стрілки між елементами',
    _isArrowFocus,
    ArrowFocusHarness.new,
  );

  static bool _isArrowFocus(Widget w) => w is ArrowFocus;

  /// By direction or in the order of reading.
  ArrowFocusOrder get order => widgetAs<ArrowFocus>().order;

  /// The text field with [key] under the part.
  TextFieldHarness textField(Key key) => byKey(TextFieldHarness.kind, key);

  /// The button with [key] under the part.
  ButtonHarness buttonWithKey(Key key) => byKey(ButtonHarness.kind, key);
}
