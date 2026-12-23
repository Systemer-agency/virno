import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `MarkupEditor`: the tools, «Скасувати», «Очистити» and the picture drawn
/// on; `showMarkupEditor` is it in a full-window dialog (`dialog:markup`).
class MarkupEditorHarness extends Harness {
  MarkupEditorHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<MarkupEditorHarness>(
    'редактор позначок',
    _isEditor,
    MarkupEditorHarness.new,
  );

  static bool _isEditor(Widget w) => w is MarkupEditor;

  /// The picture drawn on.
  MarkedImageHarness get canvas =>
      byKey(MarkedImageHarness.kind, const Key('markup-canvas'));

  /// The tool switcher.
  AppSegmentedHarness get tools =>
      byKey(AppSegmentedHarness.kind, const Key('markup-tools'));

  /// The label of the chosen tool («Овал (2)»).
  String? get tool => tools.selectedLabel;

  /// The marks drawn, in picture pixels.
  List<ScreenshotMark> get marks => canvas.marks;

  /// «Позначок: N» or the hint how to draw.
  String get status =>
      byKey(WidgetHarness.kind, const Key('markup-count')).text;

  ButtonHarness get undoButton => button(const Key('markup-undo'));
  ButtonHarness get clearButton => button(const Key('markup-clear'));

  /// Clicks the tool [label] («Прямокутник (3)»).
  Future<void> chooseTool(String label) => tools.select(label);

  /// Draws from [from] to [to] (pixels of the picture) with the chosen
  /// tool.
  Future<void> draw(Offset from, Offset to) => canvas.draw(from, to);

  /// Ctrl+Z.
  Future<void> undo() => keys.ctrl(LogicalKeyboardKey.keyZ);

  /// «Очистити».
  Future<void> clear() => clearButton.tap();
}

extension MarkupLookup on Harness {
  /// The dialog of `showMarkupEditor` (`dialog:markup`).
  AppDialogHarness get markupDialog => screen.dialogWithId('markup');

  /// The open screenshot markup editor.
  MarkupEditorHarness get markupEditor =>
      screen.first(MarkupEditorHarness.kind);

  /// «Готово (Ctrl+Enter)» of the editor's dialog.
  ButtonHarness get markupDone => screen.button(const Key('markup-done'));
}
