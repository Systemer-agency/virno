import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/matrix_grid/matrix_grid.dart';
import 'package:oblik/features/documents/table_section_grid.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../../../harness_core/harness.dart';

/// What a grid looks like, measured on the screen.
typedef GridLook = ({
  double headerHeight,
  double rowHeight,
  double? headerFontSize,
  FontWeight? headerWeight,
  bool headerColoured,
  bool firstRowSelected,
  bool secondRowStriped,
});

/// What a theme paints on a grid (`GridPaint`, taking no room in the layout):
/// the vertical rules between columns (of the header, the rows and the footer),
/// the lines under rows, the bars of a selected row and the rules above a
/// footer other than its own thin line.
typedef GridLines = ({
  int columnRules,
  int rowRules,
  int selectionBars,
  Set<GridFooterRule> footerRules,
});

/// Measures a grid engine (`DenseTable`, `ReportTable`, `TableSectionGrid`,
/// `MatrixGrid`). The measured parts are the texts the gallery puts into it (a
/// header label, the first cell of two rows): the engines' rows have no common
/// key, so the test measures exactly those texts.
class GridLookHarness extends Harness {
  GridLookHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridLookHarness>(
    'сітка',
    _isGrid,
    GridLookHarness.new,
  );

  static bool _isGrid(Widget w) =>
      w is DenseTable ||
      w is ReportTable ||
      w is TableSectionGrid ||
      w is MatrixGrid;

  /// The first `Text` showing exactly [value] inside the grid.
  WidgetHarness textOf(String value) => child(
    WidgetHarness.kind,
    firstOf(inside(find.text(value))),
    'текст «$value»',
  );

  /// Colours painted by the containers around [part] (up to the grid).
  Set<Color> coloursAround(Harness part) {
    final colours = <Color>{};
    final ancestors = find.ancestor(
      of: part.root,
      matching: find.byType(Container),
    );
    for (final e in ancestors.evaluate()) {
      if (inside(find.byWidget(e.widget)).evaluate().isEmpty) continue;
      final c = e.widget as Container;
      if (c.color case final color?) colours.add(color);
      if (c.decoration case BoxDecoration(color: final color?)) {
        colours.add(color);
      }
      // The fill of an engine's row lies under the theme's rules.
      if (c.decoration case GridPaint(fill: final color?)) colours.add(color);
    }
    return colours;
  }

  /// What the theme paints on the grid: every `GridPaint` under it,
  /// counted.
  GridLines get lines {
    var columnRules = 0, rowRules = 0, bars = 0;
    final footer = <GridFooterRule>{};
    for (final e in descendantsOf(element)) {
      final w = e.widget;
      if (w is! DecoratedBox) continue;
      final d = w.decoration;
      if (d is! GridPaint) continue;
      if (d.ruleColor != null) columnRules += d.rules.length;
      if (d.underline != null) rowRules++;
      if (d.bar != null) bars++;
      if (d.overline case final o? when o != GridFooterRule.single) {
        footer.add(o);
      }
    }
    return (
      columnRules: columnRules,
      rowRules: rowRules,
      selectionBars: bars,
      footerRules: footer,
    );
  }

  /// Measures the grid: [header] is a header label, [row0] / [row1] texts
  /// of the first two rows (vertically centred in their rows). The colours
  /// expected behind the header and the selection come from [scheme], the
  /// stripe from the roles of the theme the grid is drawn in
  /// (`DsColors.gridStripe`).
  GridLook look({
    required String header,
    required String row0,
    required String row1,
    required ColorScheme scheme,
  }) {
    final top = rect.top;
    final h = textOf(header);
    final r0 = textOf(row0);
    final r1 = textOf(row1);
    final c0 = r0.rect.center.dy;
    final c1 = r1.rect.center.dy;
    final rowHeight = c1 - c0;
    final style = h.widgetAs<Text>().style;
    return (
      headerHeight: c0 - rowHeight / 2 - top,
      rowHeight: rowHeight,
      headerFontSize: style?.fontSize,
      headerWeight: style?.fontWeight,
      headerColoured: coloursAround(h).contains(scheme.gridHeader),
      firstRowSelected: coloursAround(r0).contains(scheme.gridSelection),
      secondRowStriped: coloursAround(r1)
          .contains(DsColors.of(element).gridStripe),
    );
  }
}
