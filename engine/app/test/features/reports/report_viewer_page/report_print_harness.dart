// Drives the paper preview of «Друк таблиці з екрана» (`ReportPrintPreview`,
// `report_print.dart`).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/reports/report_viewer_page/report_print.dart';

import '../../../harness_core/harness.dart';

/// Drives the paper preview of a report (`ReportPrintPreview`).
class ReportPrintPreviewHarness extends Harness {
  ReportPrintPreviewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ReportPrintPreviewHarness>(
    'попередній перегляд друку',
    _isPreview,
    ReportPrintPreviewHarness.new,
  );

  static bool _isPreview(Widget w) => w is ReportPrintPreview;

  /// The sheet of paper (`print-page`).
  WidgetHarness get sheet => byKey(WidgetHarness.kind, const Key('print-page'));

  /// Every colour on the sheet: its fill, the fills and borders of its boxes
  /// and tables, and the colours of its texts.
  Set<Color> get sheetColours {
    final out = <Color>{};
    void side(BorderSide s) {
      if (s.style != BorderStyle.none) out.add(s.color);
    }

    void box(Decoration? d) {
      if (d is! BoxDecoration) return;
      if (d.color case final c?) out.add(c);
      for (final s in d.boxShadow ?? const <BoxShadow>[]) {
        out.add(s.color);
      }
      if (d.border case final Border b) {
        [b.top, b.right, b.bottom, b.left].forEach(side);
      }
    }

    final root = sheet.element;
    for (final e in [root, ...descendantsOf(root)]) {
      switch (e.widget) {
        case Container(:final color, :final decoration):
          if (color != null) out.add(color);
          box(decoration);
        case DecoratedBox(:final decoration):
          box(decoration);
        case ColoredBox(:final color):
          out.add(color);
        case Table(:final border, :final children):
          for (final row in children) {
            box(row.decoration);
          }
          if (border != null) {
            [
              border.top,
              border.right,
              border.bottom,
              border.left,
              border.horizontalInside,
              border.verticalInside,
            ].forEach(side);
          }
        case RichText(:final text):
          text.visitChildren((span) {
            if (span.style?.color case final c?) out.add(c);
            return true;
          });
      }
    }
    return out;
  }

  /// «Альбомна».
  WidgetHarness get landscapeSwitch =>
      byKey(WidgetHarness.kind, const Key('print-landscape'));

  Future<void> toggleLandscape() => landscapeSwitch.tap();

  /// «Зберегти HTML».
  ButtonHarness get saveButton => button(const Key('action-saveHtml'));

  /// «Друкувати (Ctrl+P)».
  ButtonHarness get printButton => button(const Key('action-print'));

  /// «⋮» of the title bar: on a phone «Зберегти HTML» and the orientation
  /// are there.
  ActionMoreButtonHarness get more => moreActions;

  /// Whether the switch «Альбомна» is in the title bar (not on a phone).
  bool get hasLandscapeSwitch => landscapeSwitch.exists;

  /// Whether nothing in the title bar is cut off or overlaps: «Закрити», the
  /// title, the buttons and «⋮» each fit in the bar, side by side.
  bool get titleBarFits {
    final bar = first(WidgetHarness.ofType<AppBar>()).rect;
    final parts = [
      for (final e in descendantsOf(
        first(WidgetHarness.ofType<AppBar>()).element,
      ))
        if (e.widget is ToolbarIconButton ||
            e.widget is FilledButton ||
            e.widget is OutlinedButton ||
            e.widget is Switch)
          (e.renderObject! as RenderBox).localToGlobal(Offset.zero) &
              (e.renderObject! as RenderBox).size,
    ];
    for (final r in parts) {
      if (r.left < bar.left || r.right > bar.right) return false;
    }
    for (var i = 0; i < parts.length; i++) {
      for (var j = i + 1; j < parts.length; j++) {
        if (parts[i].overlaps(parts[j])) return false;
      }
    }
    return true;
  }
}
