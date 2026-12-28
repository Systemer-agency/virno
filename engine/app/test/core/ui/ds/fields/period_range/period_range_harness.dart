import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/format/period_range.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `DsPeriodRangeField`: the frame «Період» with the two date fields of
/// its ends (`field:from`, `field:to`), «▾» (the ready periods, Alt+↓) and
/// the calendar button (the window of the period, F4).
class DsPeriodRangeFieldHarness extends Harness with DecoratedField {
  DsPeriodRangeFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsPeriodRangeFieldHarness>(
    'поле періоду',
    _isPeriod,
    DsPeriodRangeFieldHarness.new,
  );

  static bool _isPeriod(Widget w) => w is DsPeriodRangeField;

  DsPeriodRangeField get _field => widgetAs<DsPeriodRangeField>();

  /// The frame label as shown (with « *» for a required field).
  String? get label => fieldLabelOf(fieldDecorationUnder(element));

  /// The date field of the start.
  FieldHarness get start => field(_field.from.name);

  /// The date field of the end.
  FieldHarness get end => field(_field.to.name);

  /// «01.03.2026 — 31.03.2026»: the texts of both ends.
  @override
  String get text => '${start.text} — ${end.text}';

  /// The gaps around the dash in logical pixels, as laid out: from the end of
  /// the start date to the dash ([before]) and from the dash to the end date
  /// ([after]).
  ({double before, double after}) get dashGaps {
    final dash = tester.getRect(
      find.descendant(of: root, matching: find.text('—')),
    );
    return (
      before: dash.left - _textOf(start).right,
      after: _textOf(end).left - dash.right,
    );
  }

  /// The laid-out rectangle of the date of [end] (global coordinates).
  Rect _textOf(FieldHarness end) {
    RenderEditable? editable;
    void visit(RenderObject o) {
      if (o is RenderEditable) {
        editable ??= o;
        return;
      }
      o.visitChildren(visit);
    }

    end.element.renderObject?.visitChildren(visit);
    final box = editable!;
    final text = box.text?.toPlainText() ?? '';
    final boxes = box.getBoxesForSelection(
      TextSelection(baseOffset: 0, extentOffset: text.length),
    );
    final local = boxes
        .map((b) => b.toRect())
        .reduce((a, b) => a.expandToInclude(b));
    return local.shift(box.localToGlobal(Offset.zero));
  }

  /// The rectangle of the end field (global coordinates); it extends up to the
  /// frame's buttons.
  Rect get endRect => end.rect;

  /// The rectangle of the field's frame (global coordinates).
  Rect get frameRect => tester.getRect(
    find.descendant(of: root, matching: find.byType(InputDecorator)).first,
  );

  /// «▾»: the list of the ready periods.
  DsFieldButtonHarness get presetsButton =>
      byKey(DsFieldButtonHarness.kind, DsPeriodRangeField.presetsKey);

  /// The calendar button: the window of the period.
  DsFieldButtonHarness get calendarButton =>
      byKey(DsFieldButtonHarness.kind, DsPeriodRangeField.calendarKey);

  /// Focus in the start, then F4: the window of the period.
  Future<void> openWindow() async {
    await start.focus();
    await keys.openPicker();
  }

  /// Focus in the start, then Alt+↓: the list of the ready periods.
  Future<void> openPresets() async {
    await start.focus();
    await keys.alt(LogicalKeyboardKey.arrowDown);
  }

  /// The entry for [preset] in the open list of preset periods.
  WidgetHarness menuEntry(PeriodPreset preset) =>
      screen.byKey(WidgetHarness.kind, DsPeriodRangeField.menuKey(preset));

  /// Whether the list of the ready periods is open.
  bool get presetsShown =>
      screen.hasKeyed(DsPeriodRangeField.menuKey(PeriodPreset.values.first));

  /// Opens the list by «▾» and clicks [preset].
  Future<void> choosePreset(PeriodPreset preset) async {
    await presetsButton.tap();
    await menuEntry(preset).tap();
  }
}

/// Lookups of the period field.
extension PeriodRangeLookup on Harness {
  /// The first period field.
  DsPeriodRangeFieldHarness get periodField =>
      first(DsPeriodRangeFieldHarness.kind);

  /// Whether a widget keyed [key] is on the screen.
  bool hasKeyed(Key key) => keyed(key).evaluate().isNotEmpty;
}
