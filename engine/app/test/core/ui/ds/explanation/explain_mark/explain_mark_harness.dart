import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `ExplainMark`, the corner mark of a number that has an explanation.
/// It has no semantics identifier, so a cell harness reads it as a state.
class ExplainMarkHarness extends Harness {
  ExplainMarkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ExplainMarkHarness>(
    'позначка пояснення',
    _isMark,
    ExplainMarkHarness.new,
  );

  static bool _isMark(Widget w) => w is ExplainMark;

  /// Whether the cell is marked.
  bool get isMarked => widgetAs<ExplainMark>().marked;

  /// The box of the corner on screen (the corner is drawn over the cell
  /// content, so it is the last thing the mark paints); `null` without the
  /// mark.
  Rect? get cornerRect =>
      isMarked ? last(WidgetHarness.ofType<CustomPaint>()).rect : null;
}

/// Drives `ExplainButton`, the «?» of the current cell or of a field: a mouse
/// helper for Shift+F1.
class ExplainButtonHarness extends ButtonHarness {
  ExplainButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ExplainButtonHarness>(
    'кнопка пояснення',
    _isButton,
    ExplainButtonHarness.new,
  );

  static bool _isButton(Widget w) => w is ExplainButton;

  /// The field the button belongs to; `null` for the current cell.
  String? get field => widgetAs<ExplainButton>().field;

  /// Whether the button stays out of the keyboard focus order (Shift+F1
  /// does the same).
  bool get excludedFromFocus =>
      first(WidgetHarness.ofType<ExcludeFocus>())
          .widgetAs<ExcludeFocus>()
          .excluding;
}
