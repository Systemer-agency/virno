import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `GridCellEditor`, the one-line editor over the current cell of a
/// grid.
class GridCellEditorHarness extends Harness {
  GridCellEditorHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridCellEditorHarness>(
    'редактор клітинки',
    _isEditor,
    GridCellEditorHarness.new,
  );

  static bool _isEditor(Widget w) => w is GridCellEditor;

  GridCellEditor get _editor => widgetAs<GridCellEditor>();

  /// The text field of the editor.
  TextFieldHarness get field => first(TextFieldHarness.kind);

  /// The text typed so far.
  String get typed => _editor.controller.text;

  /// The text is aligned to the right (a number).
  bool get alignedRight => _editor.numeric;

  /// The field has the input of the page and shows its caret: Backspace, a
  /// paste and the arrows work in it, not the bare characters only.
  bool get takesTyping {
    EditableTextState? text;
    void visit(Element e) {
      if (e is StatefulElement && e.state is EditableTextState) {
        text = e.state as EditableTextState;
        return;
      }
      e.visitChildElements(visit);
    }

    visit(element);
    return tester.testTextInput.hasAnyClients &&
        (text?.cursorCurrentlyVisible ?? false);
  }
}
