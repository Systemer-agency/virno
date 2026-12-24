import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `GridSheet`: the sheet of a table that fills the body of a page.
class GridSheetHarness extends Harness {
  GridSheetHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridSheetHarness>(
    'аркуш таблиці',
    _isSheet,
    GridSheetHarness.new,
  );

  static bool _isSheet(Widget w) => w is GridSheet;

  /// Whether the table stands on a card (not in a phone window).
  bool get isCard => inside(find.byType(Card)).evaluate().isNotEmpty;

  /// What the sheet shows.
  WidgetHarness get content => child(
    WidgetHarness.kind,
    ComputedFinder(
      () => exists
          ? find.byWidget(widgetAs<GridSheet>().child).evaluate()
          : const [],
      'вміст аркуша',
    ),
    'вміст',
  );
}
