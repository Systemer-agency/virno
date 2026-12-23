// Harness of «Специфікація (JSON)» of a page of «Опис API» (`ApiSpecView`).
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/api_docs/api_spec_view/api_spec_view.dart';

import '../../../harness_core/harness.dart';

class ApiSpecViewHarness extends Harness {
  ApiSpecViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ApiSpecViewHarness>(
    'специфікація (JSON)',
    _isView,
    ApiSpecViewHarness.new,
  );

  static bool _isView(Widget w) => w is ApiSpecView;

  /// «Специфікація методу у форматі OpenRPC — відповідь виклику …».
  String get callLine =>
      byKey(WidgetHarness.kind, const Key('api-spec-call')).text;

  /// What the text is, in one sentence.
  String get note => byKey(WidgetHarness.kind, const Key('api-spec-note')).text;

  /// The answer as a tree.
  JsonTreeHarness get tree => first(JsonTreeHarness.kind);

  /// «Копіювати (Ctrl+C)».
  ButtonHarness get copyButton =>
      first(ActionButtonsHarness.kind).action('copySpec');

  /// «Скопіювати виклик (Ctrl+Shift+C)».
  ButtonHarness get copyCallButton =>
      first(ActionButtonsHarness.kind).action('copyCall');

  /// Where the text is on the screen.
  Rect get textRect =>
      byKey(WidgetHarness.kind, const Key('api-spec-body')).rect;

  /// Puts the keyboard on the tree, as Tab from the search does.
  Future<void> focusText() => tree.focus();

  /// Whether the tree itself (not its search) has the keyboard.
  bool get textHasFocus => tree.hasFocus;

  /// Ctrl+C copies the whole text.
  Future<void> copy() => keys.ctrl(LogicalKeyboardKey.keyC);

  /// Ctrl+Shift+C copies the call.
  Future<void> copyCall() => keys.ctrlShift(LogicalKeyboardKey.keyC);
}
