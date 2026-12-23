import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `GridFooter`: totals under the rows.
class GridFooterHarness extends Harness {
  GridFooterHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridFooterHarness>(
    'підвал таблиці',
    _isFooter,
    GridFooterHarness.new,
  );

  static bool _isFooter(Widget w) => w is GridFooter;
}
