import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsMessageField`: the field of a message in a conversation.
class DsMessageFieldHarness extends Harness {
  DsMessageFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsMessageFieldHarness>(
    'поле повідомлення',
    _isMessage,
    DsMessageFieldHarness.new,
  );

  static bool _isMessage(Widget w) => w is DsMessageField;

  @override
  String get text => widgetAs<DsMessageField>().controller.text;

  String? get hint => widgetAs<DsMessageField>().hint;

  /// Whether the keyboard writes here.
  bool get writes => fieldEditableUnder(element)?.focusNode.hasFocus ?? false;

  /// Writes [message] in place of the text, without sending it.
  Future<void> write(String message) async {
    await tester.enterText(fieldEditableFinder(this), message);
    await tester.pump();
  }

  /// Presses Enter; with [shift] Shift+Enter.
  Future<void> enter({bool shift = false}) async {
    if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.pump();
  }
}
